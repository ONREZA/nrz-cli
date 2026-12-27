//! Ephemeral provider for one frozen Source V2 operation and absolute lifetime.
use anyhow::{Context as _, ensure};
use bao_tree::{
    BaoTree, ChunkRanges,
    io::{
        outboard::PreOrderOutboard,
        sync::{CreateOutboard, encode_ranges_validated},
    },
};
use bytes::Bytes;
use iroh::{
    Endpoint, EndpointAddr, EndpointId,
    endpoint::{
        ConnectOptions, Connection, ConnectionError, QuicTransportConfig, ReadExactError, VarInt,
        WriteError, presets,
    },
};
use iroh_blobs::protocol::{ChunkRangesSeq, GetManyRequest, Request};
use nrz_contract::artifact_ingress_v1::{self as wire, Open, Reply, Resume};
use nrz_runtime_artifact::ArtifactRoot;
use std::{
    collections::BTreeMap,
    fs::File,
    future::Future,
    io::{self, BufWriter, Read as _, Seek as _, SeekFrom, Write},
    net::SocketAddr,
    ops::{Bound, RangeBounds as _},
    path::PathBuf,
    pin::Pin,
    time::Duration,
};
use tokio::{sync::mpsc, time::Instant};
use uuid::Uuid;

#[path = "ingress_v2_diagnostics.rs"]
mod diagnostics;
#[path = "ingress_v2_relay.rs"]
mod relay;
use diagnostics::OpeningProgress;
pub use diagnostics::{OpenNotSent, PreOpenDiagnostic, PreOpenStage};
pub use relay::TransportObservation;
#[path = "ingress_v2_network.rs"]
pub mod network;

pub use nrz_contract::artifact_ingress_v1::{
    MAX_GROUP_BYTES, MAX_GROUP_FILE_BYTES, MAX_GROUP_FILES,
};

const NO_LIVE_OWNER_CLOSE_CODE: VarInt = VarInt::from_u32(0x4e52);
const INGRESS_FAILED_CLOSE_CODE: VarInt = VarInt::from_u32(1);

/// The caller freezes these files before admission. The selected receiver still
/// independently verifies each byte; a producer's filesystem is not authority.
pub struct FrozenBlob {
    pub hash: [u8; 32],
    pub bytes: u64,
    pub file: File,
}
/// A member of an owned frozen directory, opened only when requested.
pub struct FrozenTreeBlob {
    pub hash: [u8; 32],
    pub bytes: u64,
    pub path: PathBuf,
}
struct CatalogBlob {
    hash: [u8; 32],
    bytes: u64,
    source: BlobSource,
}
enum BlobSource {
    File(File),
    Rooted(ArtifactRoot, PathBuf),
}
impl BlobSource {
    fn open(&self) -> io::Result<File> {
        match self {
            Self::File(file) => file.try_clone(),
            Self::Rooted(root, path) => root.open_file(path),
        }
    }
}
pub struct TransferTarget {
    pub endpoint_id: String,
    pub direct_addresses: Vec<SocketAddr>,
    pub operation_id: Uuid,
    pub session_id: Uuid,
    pub manifest_blake3: String,
}
#[derive(Debug, PartialEq, Eq)]
pub enum PublicationOutcome {
    Published,
    /// The exact authenticated admit body must be reconciled; never start a new operation.
    Reconcile,
}

// The receiver interprets a zero close code as confirmation of the exact Published
// frame. An implicit close on cancellation or a truncated reply must not acknowledge it.
struct PublicationConnection {
    paths: relay::PathObservation,
    connection: Connection,
    observed: bool,
}

impl Drop for PublicationConnection {
    fn drop(&mut self) {
        self.paths.finish(&self.connection);
        if self.observed {
            self.connection.close(0u32.into(), b"publication observed");
        } else {
            self.connection
                .close(1u32.into(), b"publication unconfirmed");
        }
    }
}

const MAX_FAST_GENERATIONS: u32 = 4;
const MAX_FAST_GENERATION_TIME: Duration = Duration::from_secs(5);

fn retry_time(failures: u32, unavailable: u32, deadline: Instant) -> Instant {
    let now = Instant::now();
    now + resume_delay(
        failures,
        unavailable,
        deadline.saturating_duration_since(now),
    )
}

fn resume_delay(failures: u32, unavailable: u32, remaining: Duration) -> Duration {
    if failures < MAX_FAST_GENERATIONS {
        return Duration::from_millis(100u64 << (failures - 1));
    }
    // A missing live owner can persist until the original operation expires.
    // Back off repeated refusals, preserving normal recovery after a disconnect
    // and a final opportunity to observe publication close to the deadline.
    let slow = Duration::from_secs(5);
    let shift = unavailable.saturating_sub(MAX_FAST_GENERATIONS).min(3);
    (slow * (1 << shift))
        .min(Duration::from_secs(30))
        .min(remaining.saturating_sub(slow).max(slow))
}

#[derive(Debug, thiserror::Error)]
#[error("Source V2 opening deadline")]
struct OpeningDeadlineElapsed;

type Reconciliation = Box<
    dyn FnMut() -> Pin<Box<dyn Future<Output = anyhow::Result<PublicationOutcome>> + Send>> + Send,
>;

pub struct TransferProvider {
    observation: TransportObservation,
    relay: Option<iroh::RelayUrl>,
    relay_token: String,
    #[cfg(test)]
    test_ca: Option<iroh_relay::tls::CaTlsConfig>,
    key: iroh::SecretKey,
    endpoint: Option<Endpoint>,
    closing: tokio::task::JoinSet<()>,
    blobs: BTreeMap<[u8; 32], CatalogBlob>,
    _frozen: Option<tempfile::TempDir>,
    #[cfg(test)]
    pub(crate) encoder_gate: std::sync::Mutex<Option<EncoderGate>>,
}
#[cfg(test)]
pub(crate) type EncoderGate = (
    tokio::sync::oneshot::Sender<()>,
    std::sync::mpsc::Receiver<()>,
    tokio::sync::oneshot::Sender<()>,
);
impl TransferProvider {
    /// Construct before API admission so its fresh peer ID is part of that input.
    pub async fn bind(blobs: impl IntoIterator<Item = FrozenBlob>) -> anyhow::Result<Self> {
        let mut catalog = Vec::new();
        for blob in blobs {
            let metadata = blob.file.metadata()?;
            ensure!(
                metadata.is_file() && metadata.len() == blob.bytes,
                "frozen blob size changed"
            );
            catalog.push(CatalogBlob {
                hash: blob.hash,
                bytes: blob.bytes,
                source: BlobSource::File(blob.file),
            });
        }
        Self::bind_catalog(catalog, None).await
    }
    /// Retain the frozen tree through transfer, reconciliation, and encoder retirement.
    pub async fn bind_frozen_tree(
        frozen: tempfile::TempDir,
        blobs: impl IntoIterator<Item = FrozenTreeBlob>,
    ) -> anyhow::Result<Self> {
        let root = ArtifactRoot::open(frozen.path())?;
        let blobs = blobs
            .into_iter()
            .map(|blob| CatalogBlob {
                hash: blob.hash,
                bytes: blob.bytes,
                source: BlobSource::Rooted(root.clone(), blob.path),
            })
            .collect::<Vec<_>>();
        Self::bind_catalog(blobs, Some(frozen)).await
    }
    async fn bind_catalog(
        blobs: impl IntoIterator<Item = CatalogBlob>,
        frozen: Option<tempfile::TempDir>,
    ) -> anyhow::Result<Self> {
        let mut catalog = BTreeMap::new();
        for blob in blobs {
            if let Some(old) = catalog.insert(blob.hash, blob) {
                ensure!(
                    old.bytes == catalog[&old.hash].bytes,
                    "duplicate hash size mismatch"
                );
            }
        }
        Ok(Self {
            key: iroh::SecretKey::generate(),
            endpoint: None,
            observation: TransportObservation::default(),
            relay: None,
            relay_token: String::new(),
            #[cfg(test)]
            test_ca: None,
            closing: tokio::task::JoinSet::new(),
            blobs: catalog,
            _frozen: frozen,
            #[cfg(test)]
            encoder_gate: std::sync::Mutex::new(None),
        })
    }
    fn endpoint_builder(key: iroh::SecretKey) -> iroh::endpoint::Builder {
        let transport = QuicTransportConfig::builder()
            .max_concurrent_bidi_streams(VarInt::from_u32(4))
            .max_concurrent_uni_streams(VarInt::from_u32(0))
            .datagram_receive_buffer_size(None)
            .datagram_send_buffer_size(0);
        #[cfg(feature = "qlog")]
        let transport = transport.qlog_from_env("nrz-publish");
        let transport = transport.build();
        Endpoint::builder(presets::Minimal)
            .secret_key(key)
            .relay_mode(iroh::RelayMode::Disabled)
            .alpns(vec![wire::ALPN.to_vec()])
            .transport_config(transport)
    }

    async fn wait_for_retry(&mut self, retry_at: Instant, lost_path: bool) {
        // Keep an in-progress WSS handshake. If both routes failed, renew
        // the UDP mapping without losing the relay configuration.
        if lost_path && (self.relay.is_none() || self.relay_failed()) {
            self.rebind_before_retry(retry_at).await;
        }
        tokio::time::sleep_until(retry_at).await;
    }

    // A stale UDP mapping can blackhole every retry on the same socket.
    // Reuse the admitted key and spend only the retry backoff on a new path.
    async fn rebind_before_retry(&mut self, retry_at: Instant) {
        let binding = match &self.relay {
            Some(url) => self.relay_builder(url),
            None => Self::endpoint_builder(self.key.clone()),
        }
        .bind();
        if let Ok(Ok(endpoint)) = tokio::time::timeout_at(retry_at, binding).await {
            self.observe_relay();
            self.observation.rebound();
            self.replace_endpoint(endpoint);
        }
    }

    fn replace_endpoint(&mut self, endpoint: Endpoint) {
        if let Some(previous) = self.endpoint.replace(endpoint) {
            self.closing.spawn(async move { previous.close().await });
        }
    }

    pub fn endpoint_id(&self) -> String {
        self.key.public().to_string()
    }
    pub async fn publish(
        self,
        target: TransferTarget,
        grant: String,
        deadline: Instant,
    ) -> anyhow::Result<()> {
        self.publish_with_deadlines(target, grant, deadline, deadline)
            .await
    }
    /// Legacy receivers retain the original single-connection wire and behavior.
    pub async fn publish_with_deadlines(
        self,
        target: TransferTarget,
        grant: String,
        opening_deadline: Instant,
        deadline: Instant,
    ) -> anyhow::Result<()> {
        self.run(target, grant, opening_deadline, deadline, false, None)
            .await?;
        Ok(())
    }
    pub async fn publish_resume_with_deadlines(
        self,
        target: TransferTarget,
        grant: String,
        opening_deadline: Instant,
        deadline: Instant,
    ) -> anyhow::Result<PublicationOutcome> {
        self.run(target, grant, opening_deadline, deadline, true, None)
            .await
    }
    /// Reconcile ambiguous transport results without retiring the frozen producer.
    /// `Reconcile` from the callback means the original operation is still active.
    /// The callback retries transient observation failures within `deadline`; an
    /// error ends publication and retires the producer.
    pub async fn publish_resume_with_reconciliation<F, Fut>(
        self,
        target: TransferTarget,
        grant: String,
        opening_deadline: Instant,
        deadline: Instant,
        mut reconcile: F,
    ) -> anyhow::Result<PublicationOutcome>
    where
        F: FnMut() -> Fut + Send + 'static,
        Fut: Future<Output = anyhow::Result<PublicationOutcome>> + Send + 'static,
    {
        self.run(
            target,
            grant,
            opening_deadline,
            deadline,
            true,
            Some(Box::new(move || Box::pin(reconcile()))),
        )
        .await
    }
    async fn run(
        mut self,
        target: TransferTarget,
        grant: String,
        opening_deadline: Instant,
        deadline: Instant,
        resume: bool,
        mut reconcile: Option<Reconciliation>,
    ) -> anyhow::Result<PublicationOutcome> {
        ensure!(
            opening_deadline <= deadline,
            "opening exceeds operation deadline"
        );
        // The detached owner drains its encoder even when its observer is cancelled.
        tokio::spawn(async move {
            let mut producer = FileProducer {
                observation: self.observation.clone(),
                ..Default::default()
            };
            #[cfg(test)]
            {
                producer.gate = self.encoder_gate.lock().unwrap().take();
            }
            let mut attempted = false;
            let operation_id = target.operation_id;
            let mut opening_progress =
                OpeningProgress::new(if resume { MAX_FAST_GENERATIONS } else { 1 });
            opening_progress.enter(PreOpenStage::EndpointBind);
            let result = tokio::time::timeout_at(deadline, async {
                if Instant::now() >= opening_deadline {
                    opening_progress.enter(PreOpenStage::OpeningDeadline);
                    anyhow::bail!("source admission expired before opening");
                }
                self.bind_admitted(opening_deadline).await?;
                opening_progress.enter(PreOpenStage::TargetValidation);
                self.publish_inner(
                    target,
                    grant,
                    opening_deadline,
                    deadline,
                    resume,
                    &mut attempted,
                    &mut opening_progress,
                    &mut producer,
                    &mut reconcile,
                )
                .await
            })
            .await;
            let deadline_elapsed = result.is_err();
            let result = match result {
                Ok(result) => result,
                Err(_) if resume && attempted => Ok(PublicationOutcome::Reconcile),
                Err(error) if attempted => Err(anyhow::Error::new(error)
                    .context("Source V2 transfer deadline; original operation may remain pending")),
                Err(error) => Err(error.into()),
            };
            if !attempted && let Err(error) = &result {
                opening_progress.record(error);
            }
            self.observe_relay();
            self.observation
                .finish(&opening_progress, &result, deadline_elapsed);
            let retired = producer.retire().await;
            let closing = Instant::now();
            if let Some(endpoint) = self.endpoint {
                endpoint.close().await;
            }
            // Draining a timed-out handshake can take several seconds. Overlap
            // that work with retries and finish it before retiring the provider.
            while self.closing.join_next().await.is_some() {}
            if let Err(error) = retired
                && !consumer_closed(&error)
            {
                return Err(error);
            }

            if attempted {
                result
            } else {
                result.map_err(|error| {
                    error.context(OpenNotSent {
                        operation_id,
                        diagnostic: opening_progress.finish(
                            operation_id,
                            opening_deadline,
                            deadline,
                            resume.then_some(MAX_FAST_GENERATION_TIME),
                            closing.elapsed(),
                        ),
                    })
                })
            }
        })
        .await?
    }
    #[allow(clippy::too_many_arguments)]
    async fn publish_inner(
        &mut self,
        target: TransferTarget,
        grant: String,
        opening_deadline: Instant,
        deadline: Instant,
        resume: bool,
        attempted: &mut bool,
        opening_progress: &mut OpeningProgress,
        producer: &mut FileProducer,
        reconcile: &mut Option<Reconciliation>,
    ) -> anyhow::Result<PublicationOutcome> {
        ensure!(
            !target.operation_id.is_nil() && !target.session_id.is_nil(),
            "admitted operation identity required"
        );
        ensure!(
            !target.direct_addresses.is_empty() && target.direct_addresses.len() <= 8,
            "direct target addresses required"
        );
        let peer: EndpointId = target.endpoint_id.parse()?;
        let mut address = EndpointAddr::new(peer);
        for direct in &target.direct_addresses {
            ensure!(
                direct.port() != 0 && !direct.ip().is_unspecified() && !direct.ip().is_multicast(),
                "invalid admitted address"
            );
            address = address.with_ip_addr(*direct);
        }
        opening_progress.enter(PreOpenStage::GrantValidation);
        let open = Open {
            transfer_grant: grant,
        };
        ensure!(open.validate(), "bounded signed grant required");
        opening_progress.enter(PreOpenStage::OpeningDeadline);
        ensure!(
            Instant::now() < opening_deadline,
            "source admission expired before opening"
        );
        let mut resumable = resume;
        let mut selected_alpn = if resume {
            None
        } else {
            Some(wire::ALPN.to_vec())
        };
        let mut attaching = false;
        let mut accepted = false;
        let mut replayed_open = false;
        let mut failures = 0u32;
        let mut unavailable = 0u32;
        let can_reconcile = reconcile.is_some();
        loop {
            let until = if attaching {
                deadline
            } else {
                opening_deadline
            };
            if !*attempted {
                if Instant::now() >= until {
                    opening_progress.enter(PreOpenStage::OpeningDeadline);
                    anyhow::bail!("source admission expired before opening");
                }
                opening_progress.begin_attempt();
            }
            let attempt_deadline = if resume {
                until.min(Instant::now() + MAX_FAST_GENERATION_TIME)
            } else {
                until
            };
            let address = if let Some(url) = &self.relay {
                address.clone().with_relay_url(url.clone())
            } else {
                address.clone()
            };
            let prior_relay_failures = self.relay_failures();
            self.observation.attempt(attaching);
            let prior_unavailable = unavailable;
            let mut attach_refused = false;
            let generation = async {
                let connection = tokio::time::timeout_at(attempt_deadline, async {
                    let connection = if let Some(alpn) = &selected_alpn {
                        self.connect_opening(
                            &address,
                            alpn,
                            ConnectOptions::new(),
                            opening_progress,
                        )
                        .await?
                    } else {
                        let negotiated = self
                            .connect_opening(
                                &address,
                                wire::GROUP_ALPN,
                                ConnectOptions::new()
                                    .with_additional_alpns(vec![wire::RESUME_ALPN.to_vec()]),
                                opening_progress,
                            )
                            .await;
                        match negotiated {
                            Ok(connection) => connection,
                            Err(error) if unsupported_alpn(error.as_ref()) => {
                                opening_progress.record(&error);
                                self.connect_opening(
                                    &address,
                                    wire::ALPN,
                                    ConnectOptions::new(),
                                    opening_progress,
                                )
                                .await?
                            }
                            Err(error) => return Err(error),
                        }
                    };
                    Ok::<_, anyhow::Error>(connection)
                })
                .await??;
                let attempt_deadline = if resume {
                    until.min(Instant::now() + MAX_FAST_GENERATION_TIME)
                } else {
                    until
                };
                let opening = tokio::time::timeout_at(attempt_deadline, async {
                    let pending = PublicationConnection {
                        paths: self.observation.watch(&connection),
                        connection,
                        observed: false,
                    };
                    let connection = &pending.connection;
                    opening_progress.enter(PreOpenStage::Alpn);
                    let alpn = connection.alpn();
                    ensure!(
                        [wire::GROUP_ALPN, wire::RESUME_ALPN, wire::ALPN].contains(&alpn),
                        "receiver negotiated an unsupported source protocol"
                    );
                    resumable = alpn != wire::ALPN;
                    selected_alpn = Some(alpn.to_vec());
                    opening_progress.enter(PreOpenStage::PeerVerification);
                    ensure!(
                        connection.remote_id() == peer,
                        "admission target peer changed"
                    );
                    opening_progress.enter(PreOpenStage::OpenStream);
                    let (mut send, mut receive) = connection.open_bi().await?;
                    if Instant::now() >= attempt_deadline {
                        return Err(OpeningDeadlineElapsed.into());
                    }
                    self.observation.stage("open");
                    if attaching {
                        write_frame(
                            &mut send,
                            &Resume {
                                operation_id: target.operation_id,
                                session_id: target.session_id,
                            },
                            wire::MAX_OPEN_BYTES,
                        )
                        .await?;
                    } else {
                        // A failed or cancelled write can still reach the receiver.
                        *attempted = true;
                        write_frame(&mut send, &open, wire::MAX_OPEN_BYTES).await?;
                    }
                    send.finish()?;
                    let first: Reply = match read_frame(&mut receive, wire::MAX_REPLY_BYTES).await {
                        Err(error) if can_reconcile && truncated_reply(&error) => {
                            return Ok(None);
                        }
                        reply => reply?,
                    };
                    if Instant::now() >= attempt_deadline {
                        return Err(OpeningDeadlineElapsed.into());
                    }
                    if (attaching || can_reconcile) && matches!(first, Reply::Unavailable) {
                        unavailable += 1;
                        return Ok(None);
                    }
                    ensure!(
                        matches!(first, Reply::Accepted {operation_id,session_id}
                    if operation_id == target.operation_id && session_id == target.session_id),
                        "receiver did not accept exact granted session"
                    );
                    accepted = true;
                    unavailable = 0;
                    Ok::<_, anyhow::Error>(Some((pending, receive)))
                })
                .await?;
                let Some((mut pending, mut receive)) = opening? else {
                    return Ok(PublicationOutcome::Reconcile);
                };
                self.observation.path(&pending.connection, false);
                let result = self
                    .serve_generation(
                        &pending.connection,
                        &mut receive,
                        &target,
                        producer,
                        resumable,
                        can_reconcile,
                    )
                    .await;
                self.observation.path(&pending.connection, false);
                pending.observed = matches!(result, Ok(PublicationOutcome::Published));
                result
            }
            .await;
            if *attempted {
                self.observation.interrupted(
                    opening_progress,
                    &generation,
                    unavailable > prior_unavailable,
                );
            }
            let mut lost_path = false;
            match generation {
                Ok(PublicationOutcome::Published) => return Ok(PublicationOutcome::Published),
                Ok(PublicationOutcome::Reconcile) => failures += 1,
                Err(error)
                    if can_reconcile
                        && attaching
                        && matches!(connection_error(&error), Some(ConnectionError::ApplicationClosed(close))
                    if close.error_code == NO_LIVE_OWNER_CLOSE_CODE) =>
                {
                    attach_refused = true;
                    failures += 1;
                    unavailable += 1;
                }
                // The receiver can close instead of either the opening or terminal reply.
                // Only an attempted Open permits authenticated reconciliation.
                Err(error)
                    if can_reconcile
                        && *attempted
                        && matches!(connection_error(&error), Some(ConnectionError::ApplicationClosed(close))
                            if close.error_code == INGRESS_FAILED_CLOSE_CODE) =>
                {
                    failures += 1;
                    unavailable += 1;
                }
                Err(error)
                    if resume
                        && (retryable_connection(&error)
                            || error.is::<tokio::time::error::Elapsed>()
                            || error.is::<OpeningDeadlineElapsed>()) =>
                {
                    failures += 1;
                    if *attempted && resumable {
                        lost_path = error.is::<tokio::time::error::Elapsed>()
                            || matches!(connection_error(&error), Some(ConnectionError::TimedOut));
                    }
                    if failures < MAX_FAST_GENERATIONS && (!*attempted || resumable) {
                        let retry_at = retry_time(failures, unavailable, deadline);
                        if !*attempted {
                            if retry_at >= opening_deadline {
                                return Err(error);
                            }
                            lost_path = opening_progress.record(&error).handshake_timed_out();
                            opening_progress.enter(PreOpenStage::RetryDelay);
                        }
                        attaching = *attempted;
                        let renew = lost_path
                            && (self.relay.is_none()
                                || self.relay_failures() > prior_relay_failures);
                        self.wait_for_retry(retry_at, renew).await;
                        continue;
                    }
                    if !*attempted {
                        return Err(error);
                    }
                }
                Err(error) => return Err(error),
            }
            self.observation.stage("reconcile");
            let Some(reconcile) = reconcile else {
                return Ok(PublicationOutcome::Reconcile);
            };
            loop {
                if reconcile().await? == PublicationOutcome::Published {
                    return Ok(PublicationOutcome::Published);
                }
                // ACTIVE permits the same owner's continuation, without renewing its deadline or fast retries.
                if resumable {
                    let retry_at = retry_time(failures, unavailable, deadline);
                    let renew = lost_path
                        && (self.relay.is_none() || self.relay_failures() > prior_relay_failures);
                    self.wait_for_retry(retry_at, renew).await;
                    // If the original frame never arrived, Resume cannot create
                    // its owner. Only a refused Resume followed by exact ACTIVE
                    // permits one replay of the same still-valid signed Open.
                    let retry_open = attach_refused
                        && !accepted
                        && !replayed_open
                        && Instant::now() < opening_deadline;
                    replayed_open |= retry_open;
                    attaching = !retry_open;
                    break;
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
    async fn connect_opening(
        &self,
        address: &EndpointAddr,
        alpn: &[u8],
        options: ConnectOptions,
        progress: &mut OpeningProgress,
    ) -> anyhow::Result<Connection> {
        progress.enter(PreOpenStage::ConnectSetup);
        let connecting = self
            .endpoint
            .as_ref()
            .context("missing bound source endpoint")?
            .connect_with_opts(address.clone(), alpn, options)
            .await?;
        progress.enter(PreOpenStage::QuicHandshake);
        let connection = connecting.await?;
        self.observation.connected(&connection);
        Ok(connection)
    }
    fn requested_members(
        &self,
        request: Request,
        resumable: bool,
        grouped: bool,
    ) -> anyhow::Result<Vec<(&CatalogBlob, ChunkRanges)>> {
        match request {
            Request::Get(request) => {
                let blob = self
                    .blobs
                    .get(request.hash.as_bytes())
                    .context("requested blob is outside frozen operation")?;
                let ranges = if resumable {
                    suffix_ranges(&request.ranges, blob.bytes)?
                } else {
                    ensure!(
                        request.ranges == ChunkRangesSeq::from_ranges([ChunkRanges::all()]),
                        "only one whole raw root is supported"
                    );
                    ChunkRanges::all()
                };
                Ok(vec![(blob, ranges)])
            }
            Request::GetMany(request) => {
                ensure!(grouped, "blob groups require the grouped source protocol");
                ensure!(
                    !request.hashes.is_empty() && request.hashes.len() <= MAX_GROUP_FILES,
                    "bounded nonempty blob group required"
                );
                let canonical = request.hashes.iter().copied().collect::<GetManyRequest>();
                ensure!(
                    request == canonical,
                    "only canonical distinct whole raw roots are supported in a group"
                );
                let mut bytes = 0_u64;
                let mut members = Vec::with_capacity(request.hashes.len());
                for hash in request.hashes {
                    let blob = self
                        .blobs
                        .get(hash.as_bytes())
                        .context("requested blob is outside frozen operation")?;
                    ensure!(
                        blob.bytes <= MAX_GROUP_FILE_BYTES,
                        "group member exceeds byte limit"
                    );
                    bytes = bytes
                        .checked_add(blob.bytes)
                        .context("blob group byte overflow")?;
                    ensure!(bytes <= MAX_GROUP_BYTES, "blob group exceeds byte limit");
                    members.push((blob, ChunkRanges::all()));
                }
                Ok(members)
            }
            _ => anyhow::bail!("only exact raw Get or GetMany is supported"),
        }
    }
    #[allow(clippy::too_many_arguments)]
    async fn serve_generation(
        &self,
        connection: &Connection,
        receive: &mut iroh::endpoint::RecvStream,
        target: &TransferTarget,
        producer: &mut FileProducer,
        resumable: bool,
        can_reconcile: bool,
    ) -> anyhow::Result<PublicationOutcome> {
        // Keep a partial framed control read alive while serially serving blobs.
        let terminal = read_frame::<Reply>(receive, wire::MAX_REPLY_BYTES);
        tokio::pin!(terminal);
        loop {
            tokio::select! {
                terminal = &mut terminal => {
                    let reply = match terminal {
                        Err(error) if can_reconcile && truncated_reply(&error) => return Ok(PublicationOutcome::Reconcile),
                        Err(error) if error.is::<serde_json::Error>() => {
                            anyhow::bail!("invalid terminal source reply")
                        }
                        reply => reply?,
                    };
                    ensure!(matches!(reply, Reply::Published {operation_id,session_id,manifest_blake3}
                        if operation_id == target.operation_id && session_id == target.session_id
                        && manifest_blake3 == target.manifest_blake3), "exact family publication not confirmed");
                    return Ok(PublicationOutcome::Published);
                }
                streams = connection.accept_bi() => {
                    let (mut writer, mut reader) = streams?;
                    let (request, _) = Request::read_async(&mut reader).await?;
                    // Validate every requested member before emitting any response bytes.
                    let members = self.requested_members(request, resumable, connection.alpn() == wire::GROUP_ALPN)?;
                    self.observation.path(connection,true);
                    let encoded = async {
                        for (blob, ranges) in members {
                            serve_file(blob, ranges, &mut writer, producer).await?;
                        }
                        Ok::<_, anyhow::Error>(())
                    }.await;
                    match encoded {
                        Ok(()) => { writer.finish()?; }
                        Err(error) if resumable && stream_interrupted(&error) => {}
                        Err(error) => return Err(error),
                    }
                }
            }
        }
    }
}
#[derive(Default)]
struct FileProducer {
    observation: TransportObservation,
    // At most one verified outboard, shared only with the serial encoder for this frozen input.
    outboard: std::sync::Arc<std::sync::Mutex<Option<PreOrderOutboard<File>>>>,
    task: Option<tokio::task::JoinHandle<anyhow::Result<()>>>,
    #[cfg(test)]
    gate: Option<EncoderGate>,
    #[cfg(test)]
    joined: Option<tokio::sync::oneshot::Sender<()>>,
}
impl FileProducer {
    async fn retire(&mut self) -> anyhow::Result<()> {
        let Some(task) = &mut self.task else {
            return Ok(());
        };
        let result = task.await;
        self.task = None;
        #[cfg(test)]
        if let Some(joined) = self.joined.take() {
            let _ = joined.send(());
        }
        result?
    }
}
async fn serve_file(
    blob: &CatalogBlob,
    ranges: ChunkRanges,
    writer: &mut iroh::endpoint::SendStream,
    producer: &mut FileProducer,
) -> anyhow::Result<()> {
    let mut file = blob.source.open()?;
    let expected = blob.hash;
    let size = blob.bytes;
    let (tx, mut rx) = mpsc::channel::<Bytes>(1);
    ensure!(
        producer.task.is_none(),
        "previous file encoder has not retired"
    );
    #[cfg(test)]
    let gate = producer.gate.take().map(|(entered, release, joined)| {
        producer.joined = Some(joined);
        (entered, release)
    });
    let cached = producer.outboard.clone();
    let observation = producer.observation.clone();
    producer.task = Some(tokio::task::spawn_blocking(
        move || -> anyhow::Result<()> {
            #[cfg(test)]
            if let Some((entered, release)) = gate {
                let _ = entered.send(());
                release.recv().context("injected file encoder release")?;
            }
            file.seek(SeekFrom::Start(0))?;
            ensure!(file.metadata()?.len() == size, "frozen blob changed");
            if size <= iroh_blobs::store::IROH_BLOCK_SIZE.bytes() as u64
                && ranges == ChunkRanges::all()
            {
                // A whole Bao block has one leaf and no parent/outboard bytes.
                let mut encoded = vec![0; 8 + usize::try_from(size)?];
                encoded[..8].copy_from_slice(&size.to_le_bytes());
                file.read_exact(&mut encoded[8..])?;
                ensure_file_end(&mut file, size)?;
                ensure!(
                    bao_tree::blake3::hash(&encoded[8..]).as_bytes() == &expected,
                    "frozen blob hash changed"
                );
                tx.blocking_send(Bytes::from(encoded))
                    .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, ConsumerClosed))?;
                return Ok(());
            }
            let tree = BaoTree::new(size, iroh_blobs::store::IROH_BLOCK_SIZE);
            let mut slot = cached
                .lock()
                .map_err(|_| anyhow::anyhow!("source encoder interrupted"))?;
            let outboard = if let Some(verified) = slot
                .take()
                .filter(|o| o.tree == tree && o.root.as_bytes() == &expected)
            {
                observation.reused();
                verified
            } else {
                let mut outboard = PreOrderOutboard {
                    root: [0; 32].into(),
                    tree,
                    data: tempfile::tempfile()?,
                };
                outboard.init_from(&mut file)?;
                ensure!(
                    outboard.root.as_bytes() == &expected,
                    "frozen blob hash changed"
                );
                outboard
            };
            ensure_file_end(&mut file, size)?;
            // Coalesce Bao parent and leaf writes before crossing the blocking/async boundary.
            let mut output = BufWriter::with_capacity(64 * 1024, ChunkWriter(tx));
            output.write_all(&size.to_le_bytes())?;
            let encoded = encode_ranges_validated(&file, &outboard, &ranges, &mut output);
            if tree.outboard_size() <= 8 * 1024 * 1024 {
                *slot = Some(outboard);
            }
            encoded?;
            ensure_file_end(&mut file, size)?;
            output.flush()?;
            Ok(())
        },
    ));
    let mut error = None;
    while let Some(chunk) = rx.recv().await {
        if let Err(cause) = writer.write_all(&chunk).await {
            error = Some(cause);
            break;
        }
        producer.observation.sent(chunk.len());
    }
    drop(rx);
    // Join the actual file reader even if QUIC cancellation closed its channel.
    let produced = producer.retire().await;
    if let Err(produced_error) = produced
        && (!consumer_closed(&produced_error) || error.is_none())
    {
        return Err(produced_error);
    }
    if let Some(error) = error {
        return Err(error.into());
    }
    Ok(())
}
fn ensure_file_end(file: &mut File, size: u64) -> anyhow::Result<()> {
    file.seek(SeekFrom::Start(size))?;
    ensure!(
        file.metadata()?.len() == size && file.read(&mut [0])? == 0,
        "frozen blob changed"
    );
    Ok(())
}

fn suffix_ranges(sequence: &ChunkRangesSeq, bytes: u64) -> anyhow::Result<ChunkRanges> {
    let (root, ranges) = sequence
        .as_single()
        .context("only one raw root is supported")?;
    ensure!(root == 0, "only raw root index zero is supported");
    let mut iter = ranges.iter();
    let range = iter.next().context("empty raw root range")?;
    ensure!(
        iter.next().is_none() && matches!(range.end_bound(), Bound::Unbounded),
        "only one contiguous raw root suffix is supported"
    );
    let Bound::Included(start) = range.start_bound() else {
        anyhow::bail!("invalid suffix start");
    };
    ensure!(
        start.0 == 0 || start.0 < bytes.div_ceil(1024),
        "suffix starts past frozen root"
    );
    Ok(ranges.clone())
}
#[derive(Debug, thiserror::Error)]
#[error("provider observer closed")]
struct ConsumerClosed;
fn consumer_closed(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<io::Error>()
            .and_then(|error| error.get_ref())
            .is_some_and(|error| error.is::<ConsumerClosed>())
    })
}
fn truncated_reply(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<ReadExactError>(),
        Some(ReadExactError::FinishedEarly(_))
    )
}
fn stream_interrupted(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(cause.downcast_ref::<WriteError>(),
        Some(WriteError::Stopped(code)) if *code == VarInt::from_u32(0))
    })
}
fn retryable_connection(error: &anyhow::Error) -> bool {
    match connection_error(error) {
        Some(ConnectionError::Reset | ConnectionError::TimedOut) => true,
        Some(ConnectionError::ApplicationClosed(close)) => close.error_code == VarInt::from_u32(0),
        _ => false,
    }
}

fn connection_error(error: &anyhow::Error) -> Option<&ConnectionError> {
    error.chain().find_map(|cause| cause.downcast_ref())
}

fn unsupported_alpn(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(current) = cause {
        if matches!(current.downcast_ref::<ConnectionError>(),
            Some(ConnectionError::ConnectionClosed(close)) if u64::from(close.error_code) == 0x178)
            || matches!(current.downcast_ref::<ConnectionError>(),
                Some(ConnectionError::TransportError(error)) if u64::from(error.code) == 0x178)
        {
            return true;
        }
        cause = current.source();
    }
    false
}

struct ChunkWriter(mpsc::Sender<Bytes>);
impl Write for ChunkWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for chunk in bytes.chunks(64 * 1024) {
            self.0
                .blocking_send(Bytes::copy_from_slice(chunk))
                .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, ConsumerClosed))?;
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub async fn write_frame<T: serde::Serialize>(
    writer: &mut iroh::endpoint::SendStream,
    value: &T,
    limit: usize,
) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= limit,
        "oversized ingress frame"
    );
    writer
        .write_all(&(u32::try_from(bytes.len())?).to_be_bytes())
        .await?;
    writer.write_all(&bytes).await?;
    Ok(())
}
pub async fn read_frame<T: serde::de::DeserializeOwned>(
    reader: &mut iroh::endpoint::RecvStream,
    limit: usize,
) -> anyhow::Result<T> {
    let mut length = [0; 4];
    reader.read_exact(&mut length).await?;
    let length = u32::from_be_bytes(length) as usize;
    ensure!(length > 0 && length <= limit, "oversized ingress frame");
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
#[path = "ingress_v2_continuation_tests.rs"]
mod continuation_tests;

#[cfg(test)]
#[path = "ingress_v2_resume_tests.rs"]
mod resume_tests;

#[cfg(test)]
#[path = "ingress_v2_catalog_tests.rs"]
mod catalog_tests;

#[cfg(test)]
#[path = "ingress_v2_group_tests.rs"]
mod group_tests;
