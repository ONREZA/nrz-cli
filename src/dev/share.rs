//! A single invited peer, one dev process and one bounded, revocable HTTP session.
mod http;
mod ownership;
pub(crate) mod private;

#[cfg(test)]
mod share_tests;

use std::{
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey, Watcher,
    endpoint::{RecvStream, SendStream, presets},
};
use nrz_api::{DevAccessRequestBody, DevAccessRequestBodyPhase as Phase};
use serde::{Deserialize, Serialize};
use tokio::{
    net::TcpListener,
    time::{Instant, timeout},
};
use uuid::Uuid;

use crate::{api::ApiClient, execution_context::ExecutionContext, output};

const ALPN: &[u8] = b"onreza/dev-http/1";
const SESSION: Duration = Duration::from_secs(15 * 60);
const CHECK: Duration = Duration::from_secs(10);
const MAX_ADDRS: usize = 8;
pub(crate) const MAX_INVITATION_BYTES: u64 = 2048;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Invitation {
    project: Uuid,
    service: Uuid,
    environment: Uuid,
    generation: String,
    host: EndpointId,
    addresses: Vec<SocketAddr>,
    nonce: [u8; 32],
}

pub(crate) struct Share {
    endpoint: Endpoint,
    invite: Invitation,
    client: ApiClient,
    port: u16,
}

async fn endpoint(host: bool) -> Result<Endpoint> {
    let mut builder = Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Disabled);
    if host {
        builder = builder.alpns(vec![ALPN.to_vec()]);
    }
    Ok(builder.bind().await?)
}

async fn direct_addresses(endpoint: &Endpoint) -> Result<Vec<SocketAddr>> {
    let mut watcher = endpoint.watch_addr();
    timeout(CHECK, async {
        loop {
            let addresses = watcher
                .get()
                .ip_addrs()
                .copied()
                .take(MAX_ADDRS)
                .collect::<Vec<_>>();
            if !addresses.is_empty() {
                return Ok(addresses);
            }
            watcher
                .updated()
                .await
                .context("dev addresses unavailable")?;
        }
    })
    .await
    .context("no direct dev addresses")?
}

pub(crate) fn announce(url: String, json: bool, kind: &str) {
    if json {
        output::log_info_structured(
            "dev",
            kind,
            &serde_json::json!({"url":url,"maxLifetimeSeconds":SESSION.as_secs(),"readOnly":true}),
        );
    } else {
        output::status(
            false,
            ">",
            format!(
                "{kind} {url} (keep this URL private, read-only, up to 15 minutes, Ctrl+C closes access)"
            ),
            output::Phase::Dev,
        );
    }
}

impl Invitation {
    pub(crate) fn parse(line: &str) -> Result<Self> {
        ensure!(
            line.len() <= MAX_INVITATION_BYTES as usize,
            "invitation exceeds limit"
        );
        let value = line
            .trim()
            .strip_prefix("nrz-dev1.")
            .context("invalid dev invitation")?;
        let invite: Self = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(value)?)
            .map_err(|_| anyhow::anyhow!("invalid dev invitation"))?;
        ensure!(
            (1..=MAX_ADDRS).contains(&invite.addresses.len())
                && invite.addresses.iter().all(|addr| addr.port() != 0
                    && !addr.ip().is_unspecified()
                    && !addr.ip().is_multicast()
                    && !matches!(addr.ip(),std::net::IpAddr::V4(ip) if ip.is_broadcast())),
            "invalid dev endpoint addresses"
        );
        Ok(invite)
    }

    async fn proof(
        &self,
        client: &ApiClient,
        viewer: EndpointId,
        phase: Phase,
        proof: Option<Uuid>,
    ) -> Result<Option<Uuid>> {
        client
            .dev_access(
                self.project,
                DevAccessRequestBody {
                    service_id: self.service,
                    environment_id: self.environment,
                    workspace_binding_generation: self.generation.clone(),
                    host_id: self.host.to_string(),
                    viewer_id: viewer.to_string(),
                    phase,
                    proof,
                },
            )
            .await
    }

    pub(crate) async fn view(
        &self,
        client: &ApiClient,
        port: u16,
        ready: impl FnOnce(String),
    ) -> Result<&'static str> {
        let endpoint = endpoint(false).await?;
        let viewer = endpoint.id();
        timeout(CHECK, self.proof(client, viewer, Phase::Check, None)).await??;
        let addr = self
            .addresses
            .iter()
            .fold(EndpointAddr::new(self.host), |addr, ip| {
                addr.with_ip_addr(*ip)
            });
        let conn = timeout(CHECK, endpoint.connect(addr, ALPN))
            .await
            .context(
                "direct dev connection timed out; check UDP reachability between the peers",
            )??;
        let (mut send, recv) = conn.open_bi().await?;
        send.write_all(&self.nonce).await?;
        let mut access = Access {
            invite: self,
            client,
            viewer,
            send,
            recv,
        };
        timeout(CHECK, access.authorize(false)).await??;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
        let result = tokio::select! {
            result=access.renew(false)=>result,
            result=http::view(listener,http::Source::Peer(conn.clone()),ready)=>result.map(|()|"closed"),
            _=tokio::signal::ctrl_c()=>Ok("interrupted"),
            _=conn.closed()=>Ok("closed"),
            _=tokio::time::sleep(SESSION)=>Ok("expired"),
        };
        conn.close(0u32.into(), b"viewer stopped");
        result
    }
}

impl Share {
    pub(crate) async fn prepare(
        client: ApiClient,
        context: &ExecutionContext,
        port: u16,
    ) -> Result<Self> {
        ensure!(
            cfg!(target_os = "linux"),
            "dev sharing requires Linux to verify ownership of the local HTTP connection"
        );
        ensure!(port != 0, "dev sharing requires an explicit HTTP port");
        ensure!(
            matches!(
                context.environment_type.as_str(),
                "PREVIEW" | "CUSTOM" | "DEVELOPMENT"
            ),
            "select a non-production environment to share development"
        );
        let endpoint = endpoint(true).await?;
        let addresses = direct_addresses(&endpoint).await?;
        let invite = Invitation {
            project: context.product_id.parse()?,
            service: context.service_id.parse()?,
            environment: context.product_environment_id.parse()?,
            generation: context.workspace_binding_generation.clone(),
            host: endpoint.id(),
            addresses,
            nonce: SecretKey::generate().to_bytes(),
        };
        timeout(
            CHECK,
            invite.proof(&client, invite.host, Phase::Check, None),
        )
        .await??;
        Ok(Self {
            endpoint,
            invite,
            client,
            port,
        })
    }

    pub(super) async fn run(self, pid: u32, json: bool) -> Result<()> {
        let invitation = format!(
            "nrz-dev1.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&self.invite)?)
        );
        if json {
            output::log_info_structured(
                "dev",
                "private development invitation",
                &serde_json::json!({"invitation":invitation,"lifetimeSeconds":SESSION.as_secs()}),
            );
        } else {
            eprintln!(
                "Private invitation for one authorized collaborator. Contains local IPs. Expires in 15 minutes.\nRun nrz connect and paste this line:\n{invitation}"
            );
        }
        let expires = Instant::now() + SESSION;
        tokio::time::timeout_at(expires, self.serve(pid, json))
            .await
            .unwrap_or(Ok(()))
    }

    async fn serve(self, pid: u32, json: bool) -> Result<()> {
        loop {
            let incoming = self
                .endpoint
                .accept()
                .await
                .context("dev endpoint closed")?;
            let admission = async {
                let conn = incoming.await?;
                let (send, mut recv) = conn.accept_bi().await?;
                let mut nonce = [0u8; 32];
                recv.read_exact(&mut nonce).await?;
                ensure!(nonce == self.invite.nonce, "invitation mismatch");
                Ok::<_, anyhow::Error>((conn, send, recv))
            };
            let Ok(Ok((conn, send, recv))) = timeout(CHECK, admission).await else {
                continue;
            };
            let mut access = Access {
                invite: &self.invite,
                client: &self.client,
                viewer: conn.remote_id(),
                send,
                recv,
            };
            timeout(CHECK, access.authorize(true)).await??;
            output::status(
                json,
                ">",
                "collaborator connected to the local development preview",
                output::Phase::Dev,
            );
            let result = tokio::select! {
                result=access.renew(true)=>result.map(|_|()),
                result=http::host(&conn,pid,self.port)=>result,
                _=conn.closed()=>Ok(()),
            };
            conn.close(0u32.into(), b"dev session stopped");
            return result;
        }
    }
}

struct Access<'a> {
    invite: &'a Invitation,
    client: &'a ApiClient,
    viewer: EndpointId,
    send: SendStream,
    recv: RecvStream,
}
impl Access<'_> {
    async fn authorize(&mut self, host: bool) -> Result<()> {
        if host {
            self.send_proof(Phase::Offer, None).await?;
            let proof = self.read_proof().await?;
            self.invite
                .proof(self.client, self.viewer, Phase::Confirm, Some(proof))
                .await?;
            self.send.write_all(&[1]).await?;
        } else {
            let proof = self.read_proof().await?;
            self.send_proof(Phase::Join, Some(proof)).await?;
            let mut ack = [0u8];
            self.recv.read_exact(&mut ack).await?;
            ensure!(ack == [1], "dev session authorization failed");
        }
        Ok(())
    }
    async fn send_proof(&mut self, phase: Phase, proof: Option<Uuid>) -> Result<()> {
        let reply = self
            .invite
            .proof(self.client, self.viewer, phase, proof)
            .await?
            .context("missing dev access proof")?;
        self.send.write_all(reply.as_bytes()).await?;
        Ok(())
    }
    async fn read_proof(&mut self) -> Result<Uuid> {
        let mut proof = [0; 16];
        self.recv.read_exact(&mut proof).await?;
        Ok(Uuid::from_bytes(proof))
    }
    async fn renew(&mut self, host: bool) -> Result<&'static str> {
        loop {
            tokio::time::sleep(CHECK).await;
            timeout(CHECK, self.authorize(host)).await??;
        }
    }
}
