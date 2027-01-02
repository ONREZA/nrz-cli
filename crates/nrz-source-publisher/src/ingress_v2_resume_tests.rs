use super::*;
use bao_tree::{ChunkNum, io::BaoContentItem};
use iroh_blobs::{Hash, get::fsm, protocol::GetRequest};

pub(super) async fn receiver(alpn: &[u8]) -> Endpoint {
    receiver_builder(alpn).bind().await.unwrap()
}

fn receiver_builder(alpn: &[u8]) -> iroh::endpoint::Builder {
    Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .relay_mode(iroh::RelayMode::Disabled)
        .alpns(vec![alpn.to_vec()])
}
pub(super) fn target(receiver: &Endpoint, hash: Hash) -> TransferTarget {
    TransferTarget {
        endpoint_id: receiver.id().to_string(),
        direct_addresses: receiver.addr().ip_addrs().copied().collect(),
        operation_id: Uuid::from_u128(1),
        session_id: Uuid::from_u128(2),
        manifest_blake3: hash.to_string(),
    }
}
pub(super) struct PausedEncoder {
    pub entered: tokio::sync::oneshot::Receiver<()>,
    pub release: std::sync::mpsc::Sender<()>,
    pub joined: tokio::sync::oneshot::Receiver<()>,
}

pub(super) fn pause_encoder(provider: &TransferProvider) -> PausedEncoder {
    let (entered, entered_rx) = tokio::sync::oneshot::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let (joined, joined_rx) = tokio::sync::oneshot::channel();
    *provider.encoder_gate.lock().unwrap() = Some((entered, release_rx, joined));
    PausedEncoder {
        entered: entered_rx,
        release,
        joined: joined_rx,
    }
}

async fn fixture() -> (TransferProvider, Hash, Vec<u8>) {
    let bytes: Vec<u8> = (0..2 * 1024 * 1024).map(|n| (n % 251) as u8).collect();
    let hash = Hash::from(*bao_tree::blake3::hash(&bytes).as_bytes());
    let frozen = tempfile::tempdir().unwrap();
    std::fs::write(frozen.path().join("blob"), &bytes).unwrap();
    let provider = TransferProvider::bind_frozen_tree(
        frozen,
        [FrozenTreeBlob {
            hash: *hash.as_bytes(),
            bytes: bytes.len() as u64,
            path: "blob".into(),
        }],
    )
    .await
    .unwrap();
    (provider, hash, bytes)
}
pub(super) fn start_publish(
    provider: TransferProvider,
    receiver: &Endpoint,
    hash: Hash,
) -> tokio::task::JoinHandle<anyhow::Result<PublicationOutcome>> {
    let deadline = Instant::now() + Duration::from_secs(8);
    tokio::spawn(provider.publish_resume_with_deadlines(
        target(receiver, hash),
        "original-grant".into(),
        deadline,
        deadline,
    ))
}
pub(super) async fn accept(
    receiver: &Endpoint,
    resumed: bool,
) -> (Connection, iroh::endpoint::SendStream) {
    let connection = receiver.accept().await.unwrap().await.unwrap();
    accept_open(connection, resumed).await
}

async fn accept_open(
    connection: Connection,
    resumed: bool,
) -> (Connection, iroh::endpoint::SendStream) {
    let (mut send, mut receive) = connection.accept_bi().await.unwrap();
    if resumed {
        let request: Resume = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
            .await
            .unwrap();
        assert_eq!(request.operation_id, Uuid::from_u128(1));
        assert_eq!(request.session_id, Uuid::from_u128(2));
    } else {
        let request: Open = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
            .await
            .unwrap();
        assert_eq!(request.transfer_grant, "original-grant");
    }
    write_frame(
        &mut send,
        &Reply::Accepted {
            operation_id: Uuid::from_u128(1),
            session_id: Uuid::from_u128(2),
        },
        wire::MAX_REPLY_BYTES,
    )
    .await
    .unwrap();
    (connection, send)
}
pub(super) async fn published(send: &mut iroh::endpoint::SendStream, hash: Hash) {
    write_frame(
        send,
        &Reply::Published {
            operation_id: Uuid::from_u128(1),
            session_id: Uuid::from_u128(2),
            manifest_blake3: hash.to_string(),
        },
        wire::MAX_REPLY_BYTES,
    )
    .await
    .unwrap();
    send.finish().unwrap();
}
pub(super) async fn fetch(
    connection: &Connection,
    hash: Hash,
    start: u64,
    interrupt: bool,
) -> Vec<u8> {
    let state = fsm::start(
        connection.clone(),
        GetRequest::blob_ranges(hash, ChunkRanges::from(ChunkNum(start / 1024)..)),
        Default::default(),
    )
    .next()
    .await
    .unwrap();
    let fsm::ConnectedNext::StartRoot(root) = state.next().await.unwrap() else {
        panic!("raw root");
    };
    let (mut content, _) = root.next().next().await.unwrap();
    let mut bytes = Vec::new();
    loop {
        match content.next().await {
            fsm::BlobContentNext::More((next, item)) => {
                if let BaoContentItem::Leaf(leaf) = item.unwrap() {
                    assert_eq!(leaf.offset, start + bytes.len() as u64);
                    bytes.extend_from_slice(&leaf.data);
                    if interrupt {
                        drop(next);
                        return bytes;
                    }
                }
                content = next;
            }
            fsm::BlobContentNext::Done(end) => {
                let fsm::EndBlobNext::Closing(closing) = end.next() else {
                    panic!("raw root end");
                };
                closing.next().await.unwrap();
                return bytes;
            }
        }
    }
}
#[test]
fn suffix_requests_are_bounded_to_one_nonempty_root() {
    for start in [0, 1, 31] {
        let ranges = ChunkRanges::from(ChunkNum(start)..);
        assert_eq!(
            suffix_ranges(&ChunkRangesSeq::from_ranges([ranges.clone()]), 32768).unwrap(),
            ranges
        );
    }
    for ranges in [
        ChunkRanges::empty(),
        ChunkRanges::from(ChunkNum(32)..),
        ChunkRanges::from(ChunkNum(0)..ChunkNum(4)),
    ] {
        assert!(suffix_ranges(&ChunkRangesSeq::from_ranges([ranges]), 32768).is_err());
    }
    assert!(suffix_ranges(&ChunkRangesSeq::all(), 32768).is_err());
    assert!(
        suffix_ranges(
            &ChunkRangesSeq::from_ranges([ChunkRanges::all(), ChunkRanges::all()]),
            32768
        )
        .is_err()
    );
    assert!(
        suffix_ranges(
            &ChunkRangesSeq::from_ranges([ChunkRanges::empty(), ChunkRanges::all()]),
            32768
        )
        .is_err()
    );
    assert!(suffix_ranges(&ChunkRangesSeq::root(), 0).is_ok());
}
#[tokio::test]
async fn interrupted_stream_resumes_a_verified_suffix_on_same_connection() {
    tokio::time::timeout(Duration::from_secs(10), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, bytes) = fixture().await;
        let task = start_publish(provider, &receiver, hash);
        let (connection, mut control) = accept(&receiver, false).await;
        let mut received = fetch(&connection, hash, 0, true).await;
        let suffix = fetch(&connection, hash, received.len() as u64, false).await;
        received.extend(suffix);
        assert_eq!(received, bytes);
        published(&mut control, hash).await;
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        receiver.close().await;
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn lost_connection_attaches_same_identity_and_resumes_verified_suffix() {
    tokio::time::timeout(Duration::from_secs(10), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, bytes) = fixture().await;
        let task = start_publish(provider, &receiver, hash);
        let (connection, _control) = accept(&receiver, false).await;
        let mut received = fetch(&connection, hash, 0, true).await;
        let identity = connection.remote_id();
        connection.close(0u32.into(), b"injected lost connection");
        let (connection, mut control) = accept(&receiver, true).await;
        assert_eq!(identity, connection.remote_id());
        received.extend(fetch(&connection, hash, received.len() as u64, false).await);
        assert_eq!(received, bytes);
        published(&mut control, hash).await;
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        receiver.close().await;
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn resume_unavailable_requires_authenticated_reconciliation() {
    tokio::time::timeout(Duration::from_secs(10), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, _) = fixture().await;
        let observation = provider.observation.clone();
        let task = start_publish(provider, &receiver, hash);
        let (connection, _control) = accept(&receiver, false).await;
        connection.close(0u32.into(), b"published receipt lost");
        let connection = receiver.accept().await.unwrap().await.unwrap();
        let (mut send, mut receive) = connection.accept_bi().await.unwrap();
        let request: Resume = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
            .await
            .unwrap();
        assert_eq!(request.session_id, Uuid::from_u128(2));
        write_frame(&mut send, &Reply::Unavailable, wire::MAX_REPLY_BYTES)
            .await
            .unwrap();
        send.finish().unwrap();
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Reconcile);
        let report = observation.report().unwrap();
        assert_eq!(report["result"], "reconcile");
        assert_eq!(report["reason"], "reply_lost");
        assert_eq!(report["stage"], "reconcile");
        assert_eq!(report["resumed"], true);
        let interruptions = report["failures"].as_array().unwrap();
        assert_eq!(
            interruptions.last().unwrap()["reason"],
            "receiver_unavailable"
        );
        assert_eq!(interruptions.last().unwrap()["stage"], "open");
        receiver.close().await;
    })
    .await
    .unwrap();
}
#[tokio::test]
async fn initial_unavailable_preserves_legacy_error_and_opt_in_reconciliation() {
    tokio::time::timeout(Duration::from_secs(6), async {
        for reconcile in [false, true] {
            let receiver = receiver(wire::RESUME_ALPN).await;
            let (provider, hash, _) = fixture().await;
            let task = if reconcile {
                let deadline = Instant::now() + Duration::from_secs(4);
                tokio::spawn(provider.publish_resume_with_reconciliation(
                    target(&receiver, hash),
                    "original-grant".into(),
                    deadline,
                    deadline,
                    || async { Ok(PublicationOutcome::Published) },
                ))
            } else {
                start_publish(provider, &receiver, hash)
            };
            let connection = receiver.accept().await.unwrap().await.unwrap();
            let (mut send, mut receive) = connection.accept_bi().await.unwrap();
            let request: Open = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
                .await
                .unwrap();
            assert_eq!(request.transfer_grant, "original-grant");
            write_frame(&mut send, &Reply::Unavailable, wire::MAX_REPLY_BYTES)
                .await
                .unwrap();
            send.finish().unwrap();
            let result = task.await.unwrap();
            if reconcile {
                assert_eq!(result.unwrap(), PublicationOutcome::Published);
            } else {
                assert_eq!(
                    result.unwrap_err().to_string(),
                    "receiver did not accept exact granted session"
                );
            }
            receiver.close().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn unsupported_resume_alpn_falls_back_to_legacy_open_only() {
    tokio::time::timeout(Duration::from_secs(10), async {
        let receiver = receiver(wire::ALPN).await;
        let (provider, hash, _) = fixture().await;
        let task = start_publish(provider, &receiver, hash);
        assert!(receiver.accept().await.unwrap().await.is_err());
        let (connection, mut control) = accept(&receiver, false).await;
        assert_eq!(connection.alpn(), wire::ALPN);
        published(&mut control, hash).await;
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        receiver.close().await;
    })
    .await
    .unwrap();
}
#[test]
fn application_stream_codes_are_not_blanket_retryable() {
    assert!(stream_interrupted(&WriteError::Stopped(0u32.into()).into()));
    assert!(!stream_interrupted(
        &WriteError::Stopped(42u32.into()).into()
    ));
    assert!(!retryable_connection(
        &iroh::endpoint::ReadError::Reset(0u32.into()).into()
    ));
    assert!(!retryable_connection(
        &serde_json::from_str::<Open>("{}").err().unwrap().into()
    ));
}

#[tokio::test]
async fn frozen_integrity_failure_and_malformed_request_are_terminal() {
    for corrupt in [false, true] {
        tokio::time::timeout(Duration::from_secs(5), async {
            let receiver = receiver(wire::RESUME_ALPN).await;
            let (provider, hash, _) = fixture().await;
            if corrupt {
                let path = provider._frozen.as_ref().unwrap().path().join("blob");
                let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
                file.write_all(&[255]).unwrap();
            }
            let deadline = Instant::now() + Duration::from_secs(4);
            let task = tokio::spawn(provider.publish_resume_with_deadlines(
                target(&receiver, hash),
                "original-grant".into(),
                deadline,
                deadline,
            ));
            let (connection, _control) = accept(&receiver, false).await;
            if corrupt {
                let state = fsm::start(
                    connection.clone(),
                    GetRequest::blob(hash),
                    Default::default(),
                )
                .next()
                .await
                .unwrap();
                let fsm::ConnectedNext::StartRoot(root) = state.next().await.unwrap() else {
                    panic!("raw root");
                };
                assert!(root.next().next().await.is_err());
            } else {
                let (mut send, _receive) = connection.open_bi().await.unwrap();
                send.write_all(&[255]).await.unwrap();
                send.finish().unwrap();
            }
            let error = task.await.unwrap().unwrap_err();
            if corrupt {
                assert!(error.to_string().contains("frozen blob hash changed"));
            } else {
                assert!(
                    error
                        .to_string()
                        .contains("failed to deserialize request type")
                );
            }
            assert!(
                tokio::time::timeout(Duration::from_millis(50), receiver.accept())
                    .await
                    .is_err()
            );
            receiver.close().await;
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn admitted_ipv6_only_receiver_accepts_the_direct_transfer() {
    if std::net::UdpSocket::bind("[::1]:0").is_err() {
        return; // IPv6 is optional on the client host.
    }
    let receiver = Endpoint::builder(presets::Minimal)
        .clear_ip_transports()
        .bind_addr("[::1]:0")
        .unwrap()
        .relay_mode(iroh::RelayMode::Disabled)
        .alpns(vec![wire::RESUME_ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let (provider, hash, _) = fixture().await;
    let transfer = start_publish(provider, &receiver, hash);
    let (_connection, mut reply) =
        tokio::time::timeout(Duration::from_secs(3), accept(&receiver, false))
            .await
            .expect("direct IPv6 handshake");
    published(&mut reply, hash).await;
    assert_eq!(
        transfer.await.unwrap().unwrap(),
        PublicationOutcome::Published
    );
    receiver.close().await;
}

#[tokio::test]
async fn exhausted_handshakes_stop_at_the_fast_retry_limit_without_open() {
    let sink = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (mut provider, hash, _) = fixture().await;
    let observation = provider.observe_transport(None, String::new());
    let target = TransferTarget {
        endpoint_id: iroh::SecretKey::generate().public().to_string(),
        direct_addresses: vec![sink.local_addr().unwrap()],
        operation_id: Uuid::from_u128(1),
        session_id: Uuid::from_u128(2),
        manifest_blake3: hash.to_string(),
    };
    let deadline = Instant::now() + Duration::from_secs(40);
    let transfer = tokio::spawn(provider.publish_resume_with_reconciliation(
        target,
        "original-grant".into(),
        deadline,
        deadline,
        || async { panic!("no Open reached the sink") },
    ));
    let mut packet = [0; 2048];
    let mut last = None;
    for _ in 0..MAX_FAST_GENERATIONS {
        let from = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let (_, from) = sink.recv_from(&mut packet).await.unwrap();
                if Some(from) != last {
                    return from;
                }
            }
        })
        .await
        .expect("a new UDP path for each attempt");
        last = Some(from);
        tokio::time::pause();
        tokio::time::advance(MAX_FAST_GENERATION_TIME).await;
        tokio::time::resume();
    }
    let error = transfer.await.unwrap().unwrap_err();
    let report = observation.report().unwrap();
    assert_eq!(report["stage"], "quic_handshake");
    assert_eq!(report["reason"], "deadline_elapsed");
    assert_eq!(report["attempts"], 4);
    assert_eq!(report["firstPath"], "unknown");
    assert_eq!(report["failures"].as_array().unwrap().len(), 4);
    let proof = error.downcast_ref::<OpenNotSent>().unwrap();
    assert!(proof.diagnostic().quic_handshake_timed_out());
    let diagnostic = serde_json::json!(proof.diagnostic());
    assert_eq!(diagnostic["openingAttempts"], MAX_FAST_GENERATIONS);
    assert_eq!(
        diagnostic["failures"].as_array().unwrap().len(),
        MAX_FAST_GENERATIONS as usize
    );
}

#[tokio::test]
async fn handshake_retry_uses_a_fresh_udp_path_with_the_admitted_identity() {
    recover_udp_path(false, TestRelay::Disabled).await;
}

#[tokio::test]
async fn lost_path_after_acceptance_resumes_on_a_fresh_socket() {
    recover_udp_path(true, TestRelay::Disabled).await;
}

#[tokio::test]
async fn failed_relay_still_allows_udp_mapping_recovery() {
    recover_udp_path(false, TestRelay::Unreachable).await;
}

#[tokio::test]
async fn connected_relay_without_a_peer_still_allows_udp_mapping_recovery() {
    recover_udp_path(false, TestRelay::Unpaired).await;
}

enum TestRelay {
    Disabled,
    Unreachable,
    Unpaired,
}

async fn recover_udp_path(after_acceptance: bool, relay: TestRelay) {
    let receiver = receiver_builder(wire::RESUME_ALPN)
        .transport_config(
            QuicTransportConfig::builder()
                .max_idle_timeout(Some(Duration::from_secs(3).try_into().unwrap()))
                .build(),
        )
        .bind()
        .await
        .unwrap();
    let (mut provider, hash, _) = fixture().await;
    let _guard;
    if matches!(relay, TestRelay::Unpaired) {
        // The sender can reach WSS but the receiver is direct-only.
        let (url, ca, cfg) = relay_fixture();
        _guard = iroh_relay::server::Server::spawn(cfg).await.unwrap();
        provider.test_ca = Some(ca);
        provider.relay = Some(url);
    } else if matches!(relay, TestRelay::Unreachable) {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        provider.relay = Some(format!("https://{port}/").parse().unwrap());
    }
    let original = provider.key.public();
    let observation = provider.observation.clone();
    let mut target = target(&receiver, hash);
    let server = target.direct_addresses[0];
    let proxy = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    target.direct_addresses = vec![proxy.local_addr().unwrap()];
    // Blackhole only the original mapping, either immediately or during transfer.
    let drop_original = std::cell::Cell::new(!after_acceptance);
    let fresh_path = std::cell::Cell::new(false);
    let forward = async {
        let mut packet = [0; 65536];
        let mut original_flow = None;
        let mut client = None;
        loop {
            let (len, from) = proxy.recv_from(&mut packet).await.unwrap();
            let to = if from == server {
                client.unwrap()
            } else {
                original_flow.get_or_insert(from);
                if Some(from) != original_flow {
                    fresh_path.set(true);
                }
                client = Some(from);
                server
            };
            if drop_original.get() && client == original_flow {
                continue;
            }
            proxy.send_to(&packet[..len], to).await.unwrap();
        }
    };
    let deadline = Instant::now() + 2 * MAX_FAST_GENERATION_TIME + Duration::from_secs(5);
    let transfer = provider.publish_resume_with_reconciliation(
        target,
        "original-grant".into(),
        deadline,
        deadline,
        || async { panic!("expected fast path recovery") },
    );
    let serve = async {
        if after_acceptance {
            let (connection, _reply) = accept(&receiver, false).await;
            assert_eq!(connection.remote_id(), original);
            assert!(!fetch(&connection, hash, 0, true).await.is_empty());
            drop_original.set(true);
            connection.closed().await;
        }
        let (connection, mut reply) = accept(&receiver, after_acceptance).await;
        assert_eq!(connection.remote_id(), original);
        published(&mut reply, hash).await;
        connection
    };
    tokio::select! {
        () = forward => unreachable!(),
        (result, _connection) = async { tokio::join!(transfer, serve) } => {
            assert_eq!(result.unwrap(), PublicationOutcome::Published);
            assert!(fresh_path.get(), "resume bypassed the UDP proxy");
            let report = observation.report().unwrap();
            assert_eq!(report["socketRebound"], true);
            if matches!(relay, TestRelay::Unpaired) {
                assert!(report["wssConnected"].as_u64().unwrap() > 0, "{report}");
                assert_eq!(report["acceptedPath"], "direct");
            }
        }
        () = tokio::time::sleep_until(deadline + Duration::from_secs(1)) => panic!("retry timed out"),
    }
    receiver.close().await;
}

#[tokio::test]
async fn exhausted_connections_report_the_exact_operation_as_unopened() {
    let socket = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (provider, hash, _) = fixture().await;
    let target = TransferTarget {
        endpoint_id: iroh::SecretKey::generate().public().to_string(),
        direct_addresses: vec![socket.local_addr().unwrap()],
        operation_id: Uuid::from_u128(1),
        session_id: Uuid::from_u128(2),
        manifest_blake3: hash.to_string(),
    };
    let operation_id = target.operation_id;
    let now = Instant::now();
    let opening_deadline = now + Duration::from_secs(2);
    let publication = tokio::spawn(provider.publish_resume_with_reconciliation(
        target,
        "original-grant".into(),
        opening_deadline,
        now + Duration::from_secs(6),
        || async { panic!("an unopened operation cannot require reconciliation") },
    ));
    let mut packet = [0; 2048];
    tokio::time::timeout_at(opening_deadline, socket.recv_from(&mut packet))
        .await
        .expect("an actual QUIC handshake must start before its deadline")
        .unwrap();
    let error = publication.await.unwrap().unwrap_err();
    let proof = error.downcast_ref::<OpenNotSent>().unwrap();
    assert_eq!(proof.operation_id(), operation_id);
    assert!(error.is::<tokio::time::error::Elapsed>());
    let diagnostic = serde_json::json!(proof.diagnostic());
    assert_eq!(diagnostic["openingAttempts"], 1);
    assert_eq!(diagnostic["maxOpeningAttempts"], 4);
    assert_eq!(diagnostic["maxAttemptMs"], 5000);
    assert!(diagnostic["openingBudgetMs"].is_u64());
    assert!(diagnostic["operationBudgetMs"].is_u64());
    assert!(diagnostic["endpointCloseMs"].is_u64());
    let failures = diagnostic["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0]["stage"], "quic_handshake");
    assert_eq!(failures[0]["reason"], "deadline_elapsed");
    assert_eq!(failures[0]["attempt"], 1);
    assert!(!diagnostic.to_string().contains("127.0.0.1"));
    assert!(!diagnostic.to_string().contains("original-grant"));
}

#[test]
fn a_later_open_stream_failure_supersedes_a_handshake_timeout() {
    let now = Instant::now();
    let mut progress = OpeningProgress::new(MAX_FAST_GENERATIONS);
    progress.begin_attempt();
    progress.enter(PreOpenStage::QuicHandshake);
    assert!(
        progress
            .record(&OpeningDeadlineElapsed.into())
            .handshake_timed_out()
    );
    progress.begin_attempt();
    progress.enter(PreOpenStage::OpenStream);
    assert!(
        !progress
            .record(&OpeningDeadlineElapsed.into())
            .handshake_timed_out()
    );
    let diagnostic = progress.finish(Uuid::from_u128(1), now, now, None, Duration::ZERO);
    assert!(!diagnostic.quic_handshake_timed_out());
}

#[tokio::test]
async fn legacy_fallback_and_stream_timeout_report_distinct_opening_stages() {
    let receiver = receiver_builder(wire::ALPN)
        .transport_config(
            QuicTransportConfig::builder()
                .max_concurrent_bidi_streams(VarInt::from_u32(0))
                .build(),
        )
        .bind()
        .await
        .unwrap();
    let (provider, hash, _) = fixture().await;
    let now = Instant::now();
    let deadline = now + Duration::from_secs(2);
    let publication = tokio::spawn(provider.publish_resume_with_deadlines(
        target(&receiver, hash),
        "original-grant".into(),
        deadline,
        deadline,
    ));
    let _connection = tokio::time::timeout(Duration::from_secs(3), async {
        assert!(receiver.accept().await.unwrap().await.is_err());
        receiver.accept().await.unwrap().await.unwrap()
    })
    .await
    .unwrap();
    let error = publication.await.unwrap().unwrap_err();
    let proof = error.downcast_ref::<OpenNotSent>().unwrap();
    let diagnostic = serde_json::json!(proof.diagnostic());
    assert_eq!(diagnostic["openingAttempts"], 1);
    assert_eq!(diagnostic["failures"][0]["stage"], "alpn");
    assert_eq!(diagnostic["failures"][0]["reason"], "unsupported_alpn");
    assert_eq!(diagnostic["failures"][1]["stage"], "open_stream");
    assert_eq!(diagnostic["failures"][1]["reason"], "deadline_elapsed");
    receiver.close().await;
}

#[tokio::test]
async fn truncated_terminal_uses_exact_readback_but_wrong_publication_fails() {
    for fragment in [Some(vec![0, 0]), Some(vec![0, 0, 0, 10, b'{']), None] {
        tokio::time::timeout(Duration::from_secs(5), async {
            let receiver = receiver(wire::RESUME_ALPN).await;
            let (provider, hash, _) = fixture().await;
            let deadline = Instant::now() + Duration::from_secs(4);
            let (readback_started, readback_observed) = tokio::sync::oneshot::channel();
            let mut readback_started = Some(readback_started);
            let task = tokio::spawn(provider.publish_resume_with_reconciliation(
                target(&receiver, hash),
                "original-grant".into(),
                deadline,
                deadline,
                move || {
                    readback_started.take().unwrap().send(()).unwrap();
                    async { Ok(PublicationOutcome::Published) }
                },
            ));
            let (connection, mut send) = accept(&receiver, false).await;
            if let Some(fragment) = fragment {
                send.write_all(&fragment).await.unwrap();
                send.finish().unwrap();
                readback_observed.await.unwrap();
                assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
            } else {
                published(&mut send, Hash::from([0; 32])).await;
                assert!(
                    task.await
                        .unwrap()
                        .unwrap_err()
                        .to_string()
                        .contains("exact family publication not confirmed")
                );
                assert!(readback_observed.await.is_err());
            }
            assert!(matches!(connection.closed().await,
                ConnectionError::ApplicationClosed(close) if close.error_code != VarInt::from_u32(0)));
            receiver.close().await;
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn truncated_acceptance_checks_custody_before_resuming() {
    let receiver = receiver(wire::RESUME_ALPN).await;
    let (provider, hash, _) = fixture().await;
    let observation = provider.observation.clone();
    let deadline = Instant::now() + Duration::from_secs(5);
    let (started, observed) = tokio::sync::oneshot::channel();
    let mut started = Some(started);
    let task = tokio::spawn(provider.publish_resume_with_reconciliation(
        target(&receiver, hash),
        "original-grant".into(),
        deadline,
        deadline,
        move || {
            started.take().unwrap().send(()).unwrap();
            async { Ok(PublicationOutcome::Reconcile) }
        },
    ));
    tokio::time::timeout_at(deadline, async {
        let first = receiver.accept().await.unwrap().await.unwrap();
        let (mut send, mut receive) = first.accept_bi().await.unwrap();
        let _: Open = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
            .await
            .unwrap();
        send.write_all(&[0, 0]).await.unwrap();
        send.finish().unwrap();
        observed.await.unwrap();
        assert!(matches!(first.closed().await,
            ConnectionError::ApplicationClosed(close) if close.error_code != VarInt::from_u32(0)));
        let (next, mut reply) = accept(&receiver, true).await;
        assert_eq!(next.remote_id(), first.remote_id());
        published(&mut reply, hash).await;
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        assert!(matches!(next.closed().await,
            ConnectionError::ApplicationClosed(close) if close.error_code == VarInt::from_u32(0)));
    })
    .await
    .unwrap();
    let report = observation.report().unwrap();
    assert_eq!(report["resumed"], true);
    assert_eq!(report["failures"][0]["reason"], "reply_lost");
    assert_eq!(report["failures"][0]["stage"], "open");
    assert_eq!(report["firstAcceptedAttempt"], 2);
    receiver.close().await;
}

#[tokio::test]
async fn a_lost_accepted_reply_uses_resume_and_connection_failures_are_bounded() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, _) = fixture().await;
        let deadline = Instant::now() + Duration::from_secs(4);
        let task = tokio::spawn(provider.publish_resume_with_deadlines(
            target(&receiver, hash),
            "original-grant".into(),
            deadline,
            deadline,
        ));
        let mut identity = None;
        for generation in 0..4 {
            let connection = receiver.accept().await.unwrap().await.unwrap();
            let (_, mut receive) = connection.accept_bi().await.unwrap();
            if generation == 0 {
                let _: Open = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
                    .await
                    .unwrap();
                identity = Some(connection.remote_id());
            } else {
                let request: Resume = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
                    .await
                    .unwrap();
                assert_eq!(request.operation_id, Uuid::from_u128(1));
                assert_eq!(request.session_id, Uuid::from_u128(2));
                assert_eq!(identity, Some(connection.remote_id()));
            }
            connection.close(0u32.into(), b"injected lost acceptance");
        }
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Reconcile);
        assert!(
            tokio::time::timeout(Duration::from_millis(50), receiver.accept())
                .await
                .is_err()
        );
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn active_encoder_is_actually_joined_before_reconnect_generation() {
    tokio::time::timeout(Duration::from_secs(8), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, bytes) = fixture().await;
        let (entered, entered_rx) = tokio::sync::oneshot::channel();
        let (release, release_rx) = std::sync::mpsc::channel();
        let (joined, mut joined_rx) = tokio::sync::oneshot::channel();
        *provider.encoder_gate.lock().unwrap() = Some((entered, release_rx, joined));
        let deadline = Instant::now() + Duration::from_secs(6);
        let task = tokio::spawn(provider.publish_resume_with_deadlines(
            target(&receiver, hash),
            "original-grant".into(),
            deadline,
            deadline,
        ));
        let (connection, _control) = accept(&receiver, false).await;
        let request = tokio::spawn({
            let connection = connection.clone();
            async move {
                let connected = fsm::start(connection, GetRequest::blob(hash), Default::default())
                    .next()
                    .await
                    .unwrap();
                let fsm::ConnectedNext::StartRoot(root) = connected.next().await.unwrap() else {
                    panic!("raw root");
                };
                assert!(root.next().next().await.is_err());
            }
        });
        entered_rx.await.unwrap();
        // The blocking file worker is alive when QUIC dies, without a prior STOP_SENDING.
        connection.close(0u32.into(), b"injected active encoder disconnect");
        assert!(
            tokio::time::timeout(Duration::from_millis(100), receiver.accept())
                .await
                .is_err()
        );
        assert!(matches!(
            joined_rx.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ));
        release.send(()).unwrap();
        let (connection, mut control) = accept(&receiver, true).await;
        assert!(
            joined_rx.try_recv().is_ok(),
            "new generation started before actual encoder join"
        );
        assert_eq!(fetch(&connection, hash, 0, false).await, bytes);
        published(&mut control, hash).await;
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        request.await.unwrap();
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn active_reconciliation_keeps_frozen_producer_until_publication() {
    tokio::time::timeout(Duration::from_secs(8), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let frozen = tempfile::tempdir().unwrap();
        let path = frozen.path().join("original");
        let bytes = b"exact frozen input across authenticated reconciliation";
        std::fs::write(&path, bytes).unwrap();
        let hash = Hash::from(*bao_tree::blake3::hash(bytes).as_bytes());
        let provider = TransferProvider::bind_frozen_tree(
            frozen,
            [FrozenTreeBlob {
                hash: *hash.as_bytes(),
                bytes: bytes.len() as u64,
                path: "original".into(),
            }],
        )
        .await
        .unwrap();
        let identity = provider.endpoint_id();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reconciliations = calls.clone();
        let retained_path = path.clone();
        let deadline = Instant::now() + Duration::from_secs(6);
        let task = tokio::spawn(provider.publish_resume_with_reconciliation(
            target(&receiver, hash),
            "original-grant".into(),
            deadline,
            deadline,
            move || {
                assert!(retained_path.exists());
                assert!(Instant::now() < deadline);
                let active = reconciliations.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
                async move {
                    Ok(if active {
                        PublicationOutcome::Reconcile
                    } else {
                        PublicationOutcome::Published
                    })
                }
            },
        ));
        let (connection, _control) = accept(&receiver, false).await;
        assert_eq!(connection.remote_id().to_string(), identity);
        connection.close(0u32.into(), b"lost first acceptance");
        for active in [true, false] {
            let connection = receiver.accept().await.unwrap().await.unwrap();
            assert_eq!(connection.remote_id().to_string(), identity);
            let (mut send, mut receive) = connection.accept_bi().await.unwrap();
            let request: Resume = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
                .await
                .unwrap();
            assert_eq!(request.operation_id, Uuid::from_u128(1));
            assert_eq!(request.session_id, Uuid::from_u128(2));
            write_frame(&mut send, &Reply::Unavailable, wire::MAX_REPLY_BYTES)
                .await
                .unwrap();
            send.finish().unwrap();
            connection.closed().await;
            if active {
                let (connection, _control) = accept(&receiver, true).await;
                assert_eq!(connection.remote_id().to_string(), identity);
                assert_eq!(fetch(&connection, hash, 0, false).await, bytes);
                assert!(path.exists(), "ACTIVE retired the frozen tree");
                connection.close(0u32.into(), b"publication receipt lost");
            }
        }
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert!(!path.exists(), "terminal publication retained frozen input");
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn close_before_acceptance_reconciles_the_original_open_and_resume() {
    tokio::time::timeout(Duration::from_secs(8), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, _) = fixture().await;
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut calls = 0;
        let mut task = tokio::spawn(provider.publish_resume_with_reconciliation(
            target(&receiver, hash),
            "original-grant".into(),
            deadline,
            deadline,
            move || {
                calls += 1;
                async move {
                    if calls == 1 {
                        Ok(PublicationOutcome::Reconcile)
                    } else {
                        anyhow::bail!("authenticated terminal failure")
                    }
                }
            },
        ));
        let connection = receiver.accept().await.unwrap().await.unwrap();
        let (_send, mut receive) = connection.accept_bi().await.unwrap();
        let _: Open = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
            .await
            .unwrap();
        connection.close(1u32.into(), b"lost opening reply");
        let resumed = tokio::select! {
            result = receiver.accept() => result.unwrap().await.unwrap(),
            result = &mut task => panic!("missing authenticated reconciliation: {result:?}"),
        };
        assert_eq!(resumed.remote_id(), connection.remote_id());
        let (_send, mut receive) = resumed.accept_bi().await.unwrap();
        let request: Resume = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
            .await
            .unwrap();
        assert_eq!(request.operation_id, Uuid::from_u128(1));
        assert_eq!(request.session_id, Uuid::from_u128(2));
        resumed.close(1u32.into(), b"lost resume reply");
        assert_eq!(
            task.await.unwrap().unwrap_err().to_string(),
            "authenticated terminal failure"
        );
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn accepted_ingress_failure_reaches_authenticated_reconciliation() {
    tokio::time::timeout(Duration::from_secs(8), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, bytes) = fixture().await;
        let deadline = Instant::now() + Duration::from_secs(5);
        let task = tokio::spawn(provider.publish_resume_with_reconciliation(
            target(&receiver, hash),
            "original-grant".into(),
            deadline,
            deadline,
            || async { anyhow::bail!("authenticated terminal failure") },
        ));
        let (connection, _control) = accept(&receiver, false).await;
        assert_eq!(fetch(&connection, hash, 0, false).await, bytes);
        connection.close(1u32.into(), b"ingress failed; custody retained");
        assert_eq!(
            task.await.unwrap().unwrap_err().to_string(),
            "authenticated terminal failure"
        );
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[test]
fn repeated_unavailable_backs_off_without_delaying_a_live_reconnect() {
    let remaining = Duration::from_secs(1800);
    let delays = (1..=8)
        .map(|failures| resume_delay(failures, failures, remaining).as_millis())
        .collect::<Vec<_>>();
    assert_eq!(delays, [100, 200, 400, 5000, 10000, 20000, 30000, 30000]);
    assert_eq!(resume_delay(9, 0, remaining), Duration::from_secs(5));
    assert_eq!(
        resume_delay(9, 9, Duration::from_secs(12)),
        Duration::from_secs(7)
    );
}

#[tokio::test]
async fn active_reconciliation_never_renews_transport_budget_or_operation_deadline() {
    tokio::time::timeout(Duration::from_secs(5), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, _) = fixture().await;
        let frozen = tempfile::tempdir().unwrap();
        let path = frozen.path().to_owned();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reconciliations = calls.clone();
        let deadline = Instant::now() + Duration::from_secs(3);
        let task = tokio::spawn(provider.publish_resume_with_reconciliation(
            target(&receiver, hash),
            "original-grant".into(),
            deadline,
            deadline,
            move || {
                assert!(frozen.path().exists());
                reconciliations.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async { Ok(PublicationOutcome::Reconcile) }
            },
        ));
        for generation in 0..4 {
            let connection = receiver.accept().await.unwrap().await.unwrap();
            let (_, mut receive) = connection.accept_bi().await.unwrap();
            if generation == 0 {
                let _: Open = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
                    .await
                    .unwrap();
            } else {
                let request: Resume = read_frame(&mut receive, wire::MAX_OPEN_BYTES)
                    .await
                    .unwrap();
                assert_eq!(request.operation_id, Uuid::from_u128(1));
                assert_eq!(request.session_id, Uuid::from_u128(2));
            }
            connection.close(0u32.into(), b"exhaust original transport budget");
        }
        assert!(
            tokio::time::timeout(Duration::from_millis(200), receiver.accept())
                .await
                .is_err()
        );
        assert!(path.exists());
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Reconcile);
        assert!(Instant::now() >= deadline);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(!path.exists());
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn active_reconciliation_reattaches_after_four_connection_failures() {
    tokio::time::timeout(Duration::from_secs(14), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, bytes) = fixture().await;
        let identity = provider.endpoint_id();
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let reconciliations = calls.clone();
        let opening = Instant::now() + Duration::from_secs(2);
        let deadline = Instant::now() + Duration::from_secs(11);
        let task = tokio::spawn(provider.publish_resume_with_reconciliation(
            target(&receiver, hash),
            "original-grant".into(),
            opening,
            deadline,
            move || {
                reconciliations.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async { Ok(PublicationOutcome::Reconcile) }
            },
        ));
        for generation in 0..4 {
            let (connection, _control) = accept(&receiver, generation > 0).await;
            assert_eq!(connection.remote_id().to_string(), identity);
            connection.close(0u32.into(), b"injected retryable connection failure");
        }
        let exhausted_at = Instant::now();
        let (connection, mut control) =
            tokio::time::timeout(Duration::from_secs(7), accept(&receiver, true))
                .await
                .expect("ACTIVE must permit useful continuation after four transport failures");
        assert!(Instant::now() - exhausted_at >= Duration::from_secs(5));
        assert!(
            Instant::now() > opening,
            "resume must not reopen the expired grant"
        );
        assert!(Instant::now() < deadline);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(connection.remote_id().to_string(), identity);
        assert_eq!(fetch(&connection, hash, 0, false).await, bytes);
        published(&mut control, hash).await;
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[test]
fn relay_requires_https_on_the_root_without_credentials() {
    assert!(relay::parse_relay("https://edge.example/").is_some());
    for bad in [
        "http://edge.example",
        "https://edge.example:8080/",
        "https://edge.example:443/",
        "https://edge.example/other/..",
        "https://:password@edge.example/",
        "https://user@edge.example/",
        "https://edge.example/path",
        "https://edge.example/?token=bad",
        "https://edge.example/#bad",
    ] {
        assert!(relay::parse_relay(bad).is_none());
    }
}

#[tokio::test]
async fn expiration_while_waiting_for_a_pull_preserves_the_transport_cause() {
    let receiver = receiver(wire::RESUME_ALPN).await;
    let (mut provider, hash, _) = fixture().await;
    let report = provider.observe_transport(None, String::new());
    let deadline = Instant::now() + Duration::from_secs(2);
    let task = tokio::spawn(provider.publish_resume_with_deadlines(
        target(&receiver, hash),
        "original-grant".into(),
        deadline,
        deadline,
    ));
    let (_conn, _ctrl) = tokio::time::timeout_at(deadline, accept(&receiver, false))
        .await
        .unwrap();
    assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Reconcile);
    let report = report.report().unwrap();
    assert_eq!(report["stage"], "transfer");
    assert_eq!(report["relayOffered"], false);
    assert_eq!(report["relayState"], "absent");
    assert!(report["elapsedMs"].as_u64().unwrap() >= 1000);
    assert_eq!(report["reason"], "deadline_elapsed");
    receiver.close().await;
}

fn relay_fixture() -> (
    iroh::RelayUrl,
    iroh_relay::tls::CaTlsConfig,
    iroh_relay::server::ServerConfig,
) {
    relay_listener("127.0.0.1:0")
}

fn relay_listener(
    bind: &str,
) -> (
    iroh::RelayUrl,
    iroh_relay::tls::CaTlsConfig,
    iroh_relay::server::ServerConfig,
) {
    use iroh_relay::{
        server::{self, CertConfig, RelayUrls, ServerConfig, TlsConfig},
        tls::CaTlsConfig,
    };
    let (certs, server_config) = server::testing::self_signed_tls_certs_and_config();
    let ca = CaTlsConfig::custom_roots(certs);
    let listener = std::net::TcpListener::bind(bind).unwrap();
    let url: iroh::RelayUrl = format!(
        "https://127.0.0.1:{}/",
        listener.local_addr().unwrap().port()
    )
    .parse()
    .unwrap();
    let mut cfg = ServerConfig::default();
    let mut relay = server::RelayConfig::new(([127, 0, 0, 1], 0));
    relay.tls = Some(
        TlsConfig::from_https_listener(listener, CertConfig::Manual { server_config }).unwrap(),
    );
    relay.relay_urls = Some(RelayUrls::new([url.clone()]).unwrap());
    cfg.relay = Some(relay);
    (url, ca, cfg)
}

#[tokio::test]
async fn lost_path_during_wss_setup_keeps_the_only_route() {
    use iroh_relay::server::Server;
    let (url, ca, cfg) = relay_fixture();
    let (mut provider, _, _) = fixture().await;
    let key = provider.key.public();
    provider.relay = Some(url.clone());
    provider.test_ca = Some(ca);
    provider.test_relay_only = true;
    let deadline = Instant::now() + Duration::from_secs(8);
    provider.bind_admitted(deadline).await.unwrap();
    // TCP accepts but the TLS server has not yet started.
    provider
        .wait_for_retry(
            Instant::now() + Duration::from_millis(100),
            true,
            provider.relay_counters(),
            true,
        )
        .await;
    assert_eq!(provider.relay, Some(url));
    let _guard = Server::spawn(cfg).await.unwrap();
    tokio::time::timeout_at(deadline, provider.endpoint.as_ref().unwrap().online())
        .await
        .unwrap();
    assert_eq!(provider.key.public(), key);
    assert!(
        provider
            .endpoint
            .as_ref()
            .unwrap()
            .addr()
            .ip_addrs()
            .next()
            .is_none()
    );
    provider.endpoint.unwrap().close().await;
}

#[tokio::test]
async fn relay_only_pulls_the_verified_suffix_with_one_admitted_identity() {
    verified_relay_transfer(false).await;
}

#[tokio::test]
#[ignore = "scripts/patchbay/run.sh sets up an isolated CONNECT proxy"]
async fn patchbay_connect() {
    assert_eq!(std::env::var("NRZ_TEST_CONNECT").as_deref(), Ok("1"));
    verified_relay_transfer(true).await;
}

async fn verified_relay_transfer(proxied: bool) {
    use iroh_relay::server::Server;
    let (url, ca, cfg) = if proxied {
        relay_listener("0.0.0.0:18443")
    } else {
        relay_fixture()
    };
    let map = iroh::RelayConfig::new(url.clone(), None).into();
    let _guard = Server::spawn(cfg).await.unwrap();
    let receiver = receiver_builder(wire::GROUP_ALPN)
        .clear_ip_transports()
        .ca_tls_config(ca.clone())
        .relay_mode(iroh::RelayMode::Custom(map))
        .bind()
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(8), receiver.online())
        .await
        .unwrap();
    let (mut provider, hash, bytes) = fixture().await;
    let key = provider.key.public();
    let observation =
        provider.observe_transport(Some("https://edge.example/"), "test-coordinate".into());
    provider.relay = Some(url);
    provider.test_ca = Some(ca);
    provider.test_relay_only = true;
    let mut dst = target(&receiver, hash);
    dst.direct_addresses = vec!["127.0.0.1:1".parse().unwrap()];
    let deadline = Instant::now() + Duration::from_secs(25);
    let task = tokio::spawn(provider.publish_resume_with_deadlines(
        dst,
        "original-grant".into(),
        deadline,
        deadline,
    ));
    // A timed-out connection may arrive after its caller moved on.
    // The production receiver keeps accepting independently of that handshake.
    let (conn, mut ctrl) = tokio::time::timeout_at(deadline, async {
        loop {
            match receiver.accept().await.unwrap().await {
                Ok(connection) => break accept_open(connection, false).await,
                Err(error) if proxied => eprintln!("Retired handshake {error}"),
                Err(error) => panic!("unexpected handshake failure {error}"),
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(conn.remote_id(), key);
    let mut received = fetch(&conn, hash, 0, true).await;
    let suffix = fetch(&conn, hash, received.len() as u64, false).await;
    received.extend(suffix);
    assert_eq!(received, bytes);
    published(&mut ctrl, hash).await;
    assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
    let report = observation.report().unwrap();
    assert_eq!(report["result"], "published");
    assert_eq!(report["firstPath"], "relay");
    assert!(report["wssConnected"].as_u64().unwrap() > 0);
    assert!(report["elapsedMs"].as_u64().unwrap() >= report["firstRequestMs"].as_u64().unwrap());
    assert_eq!(report["acceptedPath"], "relay");
    assert_eq!(report["firstRequestPath"], "relay");
    assert_eq!(report["paths"]["relaySelected"], true);
    assert_eq!(report["paths"]["directSelected"], false);
    assert_eq!(report["paths"]["switched"], 0);
    assert!(report["paths"]["relay"]["tx"].as_u64().unwrap() > 0);
    assert!(report["encodedBytes"].as_u64().unwrap() >= bytes.len() as u64);
    assert!(report["outboardReuses"].as_u64().unwrap() > 0);
    assert_eq!(report["lastPath"], "relay");
    assert_eq!(report["relayState"], "connected");
    assert!(report["firstRequestMs"].is_number());
    if proxied {
        assert_eq!(report["proxy"], true);
        assert_eq!(report["socketRebound"], false);
        eprintln!("Verified publication {report}");
    } else {
        assert_eq!(report["attempts"], 1);
    }
    assert!(!report.to_string().contains("test-coordinate"));
    receiver.close().await;
}

#[test]
fn https_proxy_preserves_connect_credentials_and_no_proxy_bypass() {
    let url = relay::parse_relay("https://node.example/").unwrap();
    let raw = "http://user:p%40ss@proxy.example:3128/";
    assert!(relay::proxy_for(&url, raw, ".example").is_none());
    assert_eq!(
        relay::proxy_for(&url, raw, "other.test").unwrap().as_str(),
        raw
    );
}

#[tokio::test]
async fn refused_resume_after_lost_open_replays_only_after_exact_active() {
    tokio::time::timeout(Duration::from_secs(12), async {
        let receiver = receiver(wire::RESUME_ALPN).await;
        let (provider, hash, bytes) = fixture().await;
        let key = provider.key.public();
        let deadline = Instant::now() + Duration::from_secs(10);
        let reconciled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = reconciled.clone();
        let task = tokio::spawn(provider.publish_resume_with_reconciliation(
            target(&receiver, hash),
            "original-grant".into(),
            deadline,
            deadline,
            move || {
                flag.store(true, std::sync::atomic::Ordering::Release);
                async { Ok(PublicationOutcome::Reconcile) }
            },
        ));
        let lost = receiver.accept().await.unwrap().await.unwrap();
        let _lost_stream = lost.accept_bi().await.unwrap();
        lost.close(0u32.into(), b"never admitted");
        let refused = receiver.accept().await.unwrap().await.unwrap();
        let (_send, mut recv) = refused.accept_bi().await.unwrap();
        let resume: Resume = read_frame(&mut recv, wire::MAX_OPEN_BYTES).await.unwrap();
        assert_eq!(resume.session_id, Uuid::from_u128(2));
        refused.close(NO_LIVE_OWNER_CLOSE_CODE, b"no live source owner");
        let (conn, mut ctrl) = accept(&receiver, false).await;
        assert!(reconciled.load(std::sync::atomic::Ordering::Acquire));
        assert_eq!(conn.remote_id(), key);
        assert_eq!(fetch(&conn, hash, 0, false).await, bytes);
        published(&mut ctrl, hash).await;
        assert_eq!(task.await.unwrap().unwrap(), PublicationOutcome::Published);
        receiver.close().await;
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn network_challenge_checks_identity_and_omits_target_coordinates() {
    let edge = receiver(network::ALPN).await;
    let key = iroh::SecretKey::generate();
    let target = network::Target {
        peer: edge.id(),
        direct: edge.addr().ip_addrs().copied().collect(),
        relay: None,
        proof: "probe.test-only".into(),
    };
    assert_eq!(
        target.check(key.clone(), network::Mode::Relay).await["status"],
        "not_offered"
    );
    let (observed, ()) = tokio::join!(target.check(key.clone(), network::Mode::Direct), async {
        let conn = edge.accept().await.unwrap().await.unwrap();
        assert_eq!(conn.remote_id(), key.public());
        let (mut send, mut recv) = conn.accept_bi().await.unwrap();
        assert_eq!(
            recv.read_to_end(192).await.unwrap(),
            target.proof.as_bytes()
        );
        send.write_all(b"ok").await.unwrap();
        send.finish().unwrap();
        let _ = send.stopped().await;
    });
    assert_eq!(observed["status"], "ok");
    assert_eq!(observed["path"], "direct");
    assert!(!observed.to_string().contains("127.0.0.1"));
    assert!(!observed.to_string().contains("test-only"));
    edge.close().await;
}

#[tokio::test]
async fn closed_connection_reports_each_path_once() {
    use futures_util::StreamExt;
    let edge = receiver(wire::GROUP_ALPN).await;
    let caller = receiver(wire::GROUP_ALPN).await;
    let (a, b) = tokio::join!(caller.connect(edge.addr(), wire::GROUP_ALPN), async {
        edge.accept().await.unwrap().await.unwrap()
    });
    let conn = a.unwrap();
    let observation = TransportObservation::default();
    let mut watch = observation.watch(&conn);
    let mut events = conn.path_events();
    b.close(0u32.into(), b"finished");
    let expected = tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(event) = events.next().await {
            if let iroh::endpoint::PathEvent::Closed { last_stats, .. } = event {
                return last_stats.udp_tx.bytes;
            }
        }
        panic!("no final path counters")
    })
    .await
    .unwrap();
    watch.finish(&conn);
    observation.finish(
        &OpeningProgress::new(MAX_FAST_GENERATIONS),
        &Ok(PublicationOutcome::Published),
        false,
    );
    assert!(expected > 0);
    assert_eq!(
        observation.report().unwrap()["paths"]["direct"]["tx"],
        expected
    );
    edge.close().await;
    caller.close().await;
}

#[tokio::test]
async fn invalid_peer_does_not_count_as_udp_bind_failure() {
    let (mut provider, hash, _) = fixture().await;
    let observation = provider.observe_transport(None, String::new());
    let edge = receiver(wire::GROUP_ALPN).await;
    let mut invalid = target(&edge, hash);
    invalid.endpoint_id = "bad".into();
    let deadline = Instant::now() + Duration::from_secs(5);
    assert!(
        provider
            .publish_resume_with_deadlines(invalid, "original-grant".into(), deadline, deadline)
            .await
            .is_err()
    );
    let report = observation.report().unwrap();
    assert_eq!(report["stage"], "target_validation");
    assert_eq!(report["reason"], "invalid_target");
    edge.close().await;
}

#[tokio::test]
async fn retry_without_path_loss_keeps_the_bound_socket() {
    let mut provider = TransferProvider::bind([]).await.unwrap();
    let observation =
        provider.observe_transport(Some("https://edge.example/invalid"), String::new());
    provider
        .bind_admitted(Instant::now() + Duration::from_secs(2))
        .await
        .unwrap();
    provider
        .wait_for_retry(
            Instant::now() + Duration::from_millis(100),
            false,
            provider.relay_counters(),
            true,
        )
        .await;
    let progress = OpeningProgress::new(4);
    observation.finish(&progress, &Ok(PublicationOutcome::Reconcile), false);
    let report = observation.report().unwrap();
    assert_eq!(report["relayOffered"], true);
    assert_eq!(report["relayState"], "invalid");
    assert_eq!(report["socketRebound"], false);
    assert!(report["elapsedMs"].as_u64().unwrap() >= 90);
    provider.endpoint.unwrap().close().await;
}

#[test]
fn proxy_environment_skips_empty_overrides_and_honors_bypass() {
    // Change the proxy environment only in a dedicated test process.
    if std::env::var_os("NRZ_PROXY_FIXTURE").is_some() {
        let target = relay::parse_relay("https://edge.example/").unwrap();
        let skipped = relay::parse_relay("https://skip.example/").unwrap();
        assert_eq!(
            relay::proxy(&target).unwrap().as_str(),
            "http://127.0.0.1:32109/"
        );
        assert!(relay::proxy(&skipped).is_none());
        eprintln!("checked relay proxy");
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "proxy_environment_skips_empty_overrides_and_honors_bypass",
            "--nocapture",
        ])
        .env("NRZ_PROXY_FIXTURE", "1")
        .env("HTTPS_PROXY", "")
        .env("https_proxy", "http://127.0.0.1:32109")
        .env("NO_PROXY", "skip.example")
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && errors.contains("checked relay proxy"),
        "{errors}"
    );
}

#[test]
fn opening_and_transfer_failures_share_eight_diagnostic_slots() {
    let observation = TransportObservation::default();
    let mut progress = OpeningProgress::new(4);
    for _ in 0..3 {
        progress.begin_attempt();
        progress.record(&anyhow::anyhow!("local diagnostics only"));
    }
    let lost = Ok(PublicationOutcome::Reconcile);
    for attempt in 1..=7 {
        observation.attempt(attempt == 2);
        observation.stage("transfer");
        observation.interrupted(&progress, &lost, attempt == 5);
    }
    observation.finish(&progress, &lost, false);
    let report = observation.report().unwrap();
    let failures = report["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 8);
    assert_eq!(failures[3]["reason"], "reply_lost");
    assert_eq!(failures[7]["reason"], "receiver_unavailable");
    assert_eq!(failures[7]["stage"], "transfer");
    assert_eq!(failures[7]["attempt"], 5);
    assert_eq!(report["resumed"], true);
    assert_eq!(report["attempts"], 7);
    assert!(!report.to_string().contains("local diagnostics"));
    assert!(observation.report().is_none());
}
