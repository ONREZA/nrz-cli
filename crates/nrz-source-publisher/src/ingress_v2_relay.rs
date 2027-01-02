//! Relay is a second route to the same authenticated receiver.
use super::*;
use hyper_util::client::proxy::matcher::Matcher;
use iroh::{RelayConfig, RelayMode, RelayUrl, Watcher};
use std::sync::{Arc, Mutex};
use url::Url;
#[path = "ingress_v2_paths.rs"]
mod paths;
pub(super) use paths::PathObservation;

#[derive(Clone, Default)]
pub struct TransportObservation(Arc<Mutex<Observation>>);

#[derive(Default)]
struct Observation {
    started: Option<Instant>,
    relay_offered: bool,
    state: Option<&'static str>,
    proxy: bool,
    udp_bind_failed: bool,
    paths: paths::PathTotals,
    accepted_path: Option<&'static str>,
    request_path: Option<&'static str>,
    probe: Option<&'static str>,
    wss_connected: u64,
    wss_failed: u64,
    wss_closed: u64,
    queue_drops: u64,
    bytes_sent: u64,
    outboard_reuses: u32,
    attempts: u32,
    resumed: bool,
    socket_rebound: bool,
    connected_ms: Option<u128>,
    accepted_attempt: Option<u32>,
    first_path: Option<&'static str>,
    last_path: Option<&'static str>,
    accepted_ms: Option<u128>,
    request_ms: Option<u128>,
    stage: Option<&'static str>,
    report: Option<serde_json::Value>,
    interruptions: Vec<serde_json::Value>,
    stage_started: Option<Instant>,
}

impl Observation {
    fn elapsed(&self) -> u128 {
        self.started.map_or(0, |time| time.elapsed().as_millis())
    }
}

impl TransportObservation {
    fn update(&self, f: impl FnOnce(&mut Observation)) {
        if let Ok(mut observation) = self.0.lock() {
            f(&mut observation);
        }
    }

    pub fn report(&self) -> Option<serde_json::Value> {
        self.0.lock().ok()?.report.take()
    }

    /// Encoded source bytes written to QUIC, including retries and Bao data.
    pub fn progress(&self) -> Option<(u32, &'static str, u64)> {
        let o = self.0.lock().ok()?;
        Some((o.attempts, o.last_path.unwrap_or("unknown"), o.bytes_sent))
    }

    pub(super) fn sent(&self, bytes: usize) {
        self.update(|o| o.bytes_sent = o.bytes_sent.saturating_add(bytes as u64));
    }

    pub(super) fn reused(&self) {
        self.update(|o| o.outboard_reuses += 1);
    }

    pub(super) fn attempt(&self, resumed: bool) {
        self.update(|o| {
            o.attempts += 1;
            o.stage_started = None;
            o.resumed |= resumed;
            o.stage = None;
        });
    }
    pub(super) fn stage(&self, stage: &'static str) {
        self.update(|o| {
            o.stage = Some(stage);
            o.stage_started = Some(Instant::now());
        });
    }
    pub(super) fn rebound(&self) {
        self.update(|o| {
            o.socket_rebound = true;
            if o.relay_offered && o.state != Some("invalid") && o.state != Some("bind_failed") {
                o.state = Some("configured");
                o.probe = None;
            }
        });
    }
    pub(super) fn connected(&self, conn: &Connection) {
        let path = conn
            .paths()
            .iter()
            .find(|p| p.is_selected())
            .map(|p| if p.is_relay() { "relay" } else { "direct" });
        self.update(|o| {
            let time = o.elapsed();
            o.connected_ms.get_or_insert(time);
            // An on-demand WSS connection can carry QUIC before Iroh
            // reports a home relay, especially on short publications.
            if path == Some("relay") {
                o.state = Some("connected");
            }
            o.first_path = o.first_path.or(path);
            o.last_path = path.or(o.last_path);
        });
    }
    pub(super) fn path(&self, conn: &Connection, request: bool) {
        self.connected(conn);
        self.update(|o| {
            let time = o.elapsed();
            let path =
                conn.paths()
                    .iter()
                    .find(|path| path.is_selected())
                    .map_or(
                        "unknown",
                        |path| if path.is_relay() { "relay" } else { "direct" },
                    );
            o.accepted_path.get_or_insert(path);
            o.accepted_ms.get_or_insert(time);
            o.accepted_attempt.get_or_insert(o.attempts);
            if request {
                o.request_path.get_or_insert(path);
                o.request_ms.get_or_insert(time);
            }
            if o.stage != Some("transfer") {
                o.stage = Some("transfer");
                o.stage_started = Some(Instant::now());
            }
        });
    }
    pub(super) fn interrupted(
        &self,
        progress: &OpeningProgress,
        result: &anyhow::Result<PublicationOutcome>,
        unavailable: bool,
    ) {
        self.update(|o| {
            if o.interruptions.len() + progress.failures.len() >= 8 {
                return;
            }
            let reason = match result {
                Ok(PublicationOutcome::Published) => return,
                Ok(PublicationOutcome::Reconcile) if unavailable => "receiver_unavailable",
                Ok(PublicationOutcome::Reconcile) => "reply_lost",
                Err(error) => diagnostics::failure_reason(progress.stage, error),
            };
            o.interruptions.push(serde_json::json!({
                "attempt":o.attempts, "reason":reason,
                "stage":o.stage.map_or_else(||serde_json::json!(progress.stage),serde_json::Value::from),
                "elapsedMs":o.elapsed(),
                "stageElapsedMs":o.stage_started.unwrap_or(progress.stage_started).elapsed().as_millis(),
            }));
        });
    }

    pub(super) fn finish(
        &self,
        progress: &OpeningProgress,
        result: &anyhow::Result<PublicationOutcome>,
        deadline_elapsed: bool,
    ) {
        self.update(|o| {
            let current = || o.stage.map_or_else(
                || serde_json::json!(progress.stage), serde_json::Value::from
            );
            let (outcome, stage, reason) = match result {
                Ok(PublicationOutcome::Published) => ("published", serde_json::json!("complete"), "none"),
                Ok(PublicationOutcome::Reconcile) if deadline_elapsed =>
                    ("reconcile", current(), "deadline_elapsed"),
                Ok(PublicationOutcome::Reconcile) =>
                    ("reconcile", serde_json::json!("reconcile"), "reply_lost"),
                Err(error) => ("failed", current(), diagnostics::failure_reason(progress.stage, error)),
            };
            let mut failures = progress.failures.iter().take(8).map(|failure| serde_json::json!(failure)).collect::<Vec<_>>();
            failures.append(&mut o.interruptions);
            failures.truncate(8);
            o.report = Some(serde_json::json!({
                "socketRebound":o.socket_rebound,"firstAcceptedAttempt":o.accepted_attempt,
                "connectedMs":o.connected_ms,
                "attempts":o.attempts,"proxy":o.proxy,"relayOffered":o.relay_offered,
                "relayState":o.state.unwrap_or("absent"),"resumed":o.resumed,
                "firstPath":o.first_path.unwrap_or("unknown"),"lastPath":o.last_path.unwrap_or("unknown"),
                "acceptedMs":o.accepted_ms,"firstRequestMs":o.request_ms,"elapsedMs":o.elapsed(),
                "result":outcome,"stage":stage,"reason":reason,
                "acceptedPath":o.accepted_path.unwrap_or("unknown"),
                "firstRequestPath":o.request_path.unwrap_or("unknown"),
                "paths":o.paths,"relayProbe":o.probe.unwrap_or("unknown"),
                "udpBindFailed":o.udp_bind_failed,"encodedBytes":o.bytes_sent,
                "outboardReuses":o.outboard_reuses,
                "wssConnected":o.wss_connected,"wssFailed":o.wss_failed,
                "wssClosed":o.wss_closed,"queueDrops":o.queue_drops,
                "failures":failures
            }));
        });
    }
}

pub(super) fn parse_relay(raw: &str) -> Option<RelayUrl> {
    let url = Url::parse(raw).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.port().is_none()
        && raw.strip_prefix("https://")?.trim_end_matches('/') == url.host_str()?)
    .then(|| url.into())
}

pub(super) fn proxy(url: &RelayUrl) -> Option<Url> {
    let get = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| std::env::var(name).ok().filter(|raw| !raw.is_empty()))
    };
    let value = get(&["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"])?;
    let bypass = get(&["NO_PROXY", "no_proxy"]).unwrap_or_default();
    proxy_for(url, &value, &bypass)
}

pub(super) fn proxy_for(url: &RelayUrl, value: &str, bypass: &str) -> Option<Url> {
    let dst = url.as_str().parse().ok()?;
    // Matcher handles NO_PROXY including domain suffixes and CIDR. Keep the
    // original credentials for Iroh's CONNECT, never in the observation.
    Matcher::builder()
        .https(value)
        .no(bypass)
        .build()
        .intercept(&dst)?;
    let proxy = Url::parse(value).ok()?;
    matches!(proxy.scheme(), "http" | "https").then_some(proxy)
}

#[derive(Clone, Copy, Default)]
pub(super) struct RelayCounters {
    failures: u64,
    connections: u64,
}

impl TransferProvider {
    pub fn observe_transport(
        &mut self,
        relay: Option<&str>,
        token: String,
    ) -> TransportObservation {
        self.relay_token = token;
        self.relay = relay.and_then(parse_relay);
        self.observation.update(|o| {
            o.relay_offered = relay.is_some();
            if relay.is_some() && self.relay.is_none() {
                o.state = Some("invalid");
            }
        });
        self.observation.clone()
    }

    pub(super) async fn bind_admitted(&mut self, deadline: Instant) -> anyhow::Result<()> {
        self.observation
            .update(|o| o.started = Some(Instant::now()));
        // Only the key is needed for admission. Resolve NO_PROXY for the assigned
        // origin before creating the first socket. Do not wait for WSS to connect.
        let endpoint = tokio::time::timeout_at(deadline, async {
            if let Some(url) = self.relay.clone() {
                if let Some((endpoint, udp_bind_failed)) =
                    bind_with_relay(|| self.relay_builder(&url)).await
                {
                    self.observation.update(|o| {
                        o.state = Some("configured");
                        o.udp_bind_failed = udp_bind_failed;
                    });
                    return Ok(endpoint);
                }
                self.relay = None;
                self.observation.update(|o| o.state = Some("bind_failed"));
            }
            Self::endpoint_builder(self.key.clone()).bind().await
        })
        .await??;
        self.endpoint = Some(endpoint);
        Ok(())
    }

    pub(super) fn relay_builder(&self, url: &RelayUrl) -> iroh::endpoint::Builder {
        let (builder, proxied) = builder_for_relay(self.key.clone(), url, self.relay_token.clone());
        self.observation.update(|o| o.proxy = proxied);
        #[cfg(test)]
        let mut builder = builder;
        #[cfg(test)]
        if let Some(ca) = self.test_ca.clone() {
            builder = builder.ca_tls_config(ca);
            if self.test_relay_only {
                builder = builder.clear_ip_transports();
            }
        }
        builder
    }

    pub(super) fn relay_counters(&self) -> RelayCounters {
        self.endpoint
            .as_ref()
            .map_or_else(RelayCounters::default, |e| {
                let socket = &e.metrics().socket;
                RelayCounters {
                    failures: socket.relay_conns_failed.get(),
                    connections: socket.relay_conns_success.get(),
                }
            })
    }

    pub(super) fn retry_needs_rebind(&self, before: RelayCounters, pre_open: bool) -> bool {
        if self.relay.is_none() {
            return true;
        }
        let now = self.relay_counters();
        match self.relay_status() {
            Some("connection_failed" | "denied" | "incompatible") => now.failures > before.failures,
            // WSS only proves reachability of the relay. Give a new connection
            // a full QUIC attempt before renewing the UDP mapping.
            Some("connected") if pre_open => {
                before.connections > 0
                    && now.connections == before.connections
                    && self
                        .endpoint
                        .as_ref()
                        .is_some_and(|e| !e.bound_sockets().is_empty())
            }
            _ => false,
        }
    }

    fn relay_status(&self) -> Option<&'static str> {
        self.relay.as_ref()?;
        let endpoint = self.endpoint.as_ref()?;
        let status = endpoint.home_relay_status();
        let socket = &endpoint.metrics().socket;
        if socket.relay_conns_success.get() > socket.relay_conns_closed.get() {
            return Some("connected");
        }
        let Some(home) = status.peek().first() else {
            return (socket.relay_conns_failed.get() > 0).then_some("connection_failed");
        };
        if home.is_connected() {
            Some("connected")
        } else if home.auth_denied_reason().is_some() {
            Some("denied")
        } else if home.is_protocol_incompatible() {
            Some("incompatible")
        } else if home.last_error().is_some() {
            Some("connection_failed")
        } else {
            None
        }
    }

    pub(super) fn observe_relay(&self) {
        let Some(endpoint) = self.endpoint.as_ref().filter(|_| self.relay.is_some()) else {
            return;
        };
        let socket = &endpoint.metrics().socket;
        let reports = endpoint.net_report();
        let state = self.relay_status();
        self.observation.update(|o| {
            if let Some(report) = reports.peek().as_ref() {
                o.probe = Some(if report.preferred_relay.is_some() {
                    "selected"
                } else {
                    "no_selection"
                });
            }
            o.wss_connected += socket.relay_conns_success.get();
            o.wss_failed += socket.relay_conns_failed.get();
            o.wss_closed += socket.relay_conns_closed.get();
            o.queue_drops += socket.send_relay_queue_full.get();
            if let Some(state) = state {
                o.state = Some(state);
            }
        });
    }
}

pub(super) fn builder_for_relay(
    key: iroh::SecretKey,
    url: &RelayUrl,
    token: String,
) -> (iroh::endpoint::Builder, bool) {
    let map = RelayConfig::new(url.clone(), None)
        .with_auth_token(token)
        .into();
    let mut probes = iroh::NetReportConfig::default();
    probes.captive_portal_check = false;
    let mut builder = TransferProvider::endpoint_builder(key)
        .net_report_config(probes)
        .min_relay_protocol_version(iroh::RelayProtocolVersion::V3)
        .relay_mode(RelayMode::Custom(map));
    let selected = proxy(url);
    let proxied = selected.is_some();
    if let Some(proxy) = selected {
        builder = builder.proxy_url(proxy);
    }
    (builder, proxied)
}

// A sandbox can forbid binding any UDP socket. The same choice must be
// exercised by doctor and the actual publisher.
pub(super) async fn bind_with_relay(
    builder: impl Fn() -> iroh::endpoint::Builder,
) -> Option<(Endpoint, bool)> {
    if let Ok(endpoint) = builder().bind().await {
        return Some((endpoint, false));
    }
    builder()
        .clear_ip_transports()
        .bind()
        .await
        .ok()
        .map(|endpoint| (endpoint, true))
}
