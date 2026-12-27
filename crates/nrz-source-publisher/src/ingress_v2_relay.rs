//! Relay is a second route to the same authenticated receiver.
use super::*;
use hyper_util::client::proxy::matcher::Matcher;
use iroh::{RelayConfig, RelayMode, RelayUrl, Watcher};
use std::sync::{Arc, Mutex};
use url::Url;

#[derive(Clone, Default)]
pub struct TransportObservation(Arc<Mutex<Observation>>);

#[derive(Default)]
struct Observation {
    started: Option<Instant>,
    relay_offered: bool,
    state: Option<&'static str>,
    proxy: bool,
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
        self.update(|o| o.socket_rebound = true);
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
            o.accepted_ms.get_or_insert(time);
            o.accepted_attempt.get_or_insert(o.attempts);
            if request {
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

fn proxy(url: &RelayUrl) -> Option<Url> {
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

    pub(super) async fn activate_relay(&mut self, deadline: Instant) {
        self.observation
            .update(|o| o.started = Some(Instant::now()));
        let Some(url) = self.relay.clone() else {
            return;
        };
        let builder = self.relay_builder(&url);
        // Never wait for relay connectivity before dialing direct.
        let until = deadline.min(Instant::now() + Duration::from_secs(1));
        if let Ok(Ok(endpoint)) = tokio::time::timeout_at(until, builder.bind()).await {
            self.replace_endpoint(endpoint);
            self.observation.update(|o| o.state = Some("configured"));
        } else {
            self.relay = None;
            self.observation.update(|o| o.state = Some("bind_failed"));
        }
    }

    pub(super) fn relay_builder(&self, url: &RelayUrl) -> iroh::endpoint::Builder {
        let map = RelayConfig::new(url.clone(), None)
            .with_auth_token(self.relay_token.clone())
            .into();
        let mut probes = iroh::NetReportConfig::default();
        probes.captive_portal_check = false;
        let mut builder = Self::endpoint_builder(self.endpoint.secret_key().clone())
            .net_report_config(probes)
            .min_relay_protocol_version(iroh::RelayProtocolVersion::V3)
            .relay_mode(RelayMode::Custom(map));
        if let Some(proxy) = proxy(url) {
            builder = builder.proxy_url(proxy);
            self.observation.update(|o| o.proxy = true);
        }
        #[cfg(test)]
        if let Some(ca) = self.test_ca.clone() {
            builder = builder.ca_tls_config(ca).clear_ip_transports();
        }
        builder
    }

    pub(super) fn relay_failed(&self) -> bool {
        matches!(
            self.relay_status(),
            Some("connection_failed" | "denied" | "incompatible")
        )
    }

    fn relay_status(&self) -> Option<&'static str> {
        self.relay.as_ref()?;
        let status = self.endpoint.home_relay_status();
        let Some(home) = status.peek().first() else {
            // If all probes fail, Iroh never nominates a home relay.
            let reports = self.endpoint.net_report();
            let report = reports.peek().as_ref()?;
            return report
                .preferred_relay
                .is_none()
                .then_some("connection_failed");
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
        if let Some(state) = self.relay_status() {
            self.observation.update(|o| o.state = Some(state));
        }
    }
}
