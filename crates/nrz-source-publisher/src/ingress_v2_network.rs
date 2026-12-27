//! One short challenge on an authenticated receiver. No source streams are opened.
use super::*;

pub const ALPN: &[u8] = b"onreza/source-network/1";

pub struct Target {
    pub peer: EndpointId,
    pub direct: Vec<SocketAddr>,
    pub relay: Option<iroh::RelayUrl>,
    pub proof: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Direct,
    Relay,
    Auto,
}

impl Target {
    pub async fn check(&self, key: iroh::SecretKey, mode: Mode) -> serde_json::Value {
        let started = Instant::now();
        let mut address = EndpointAddr::new(self.peer);
        if mode != Mode::Relay {
            for direct in &self.direct {
                address = address.with_ip_addr(*direct);
            }
        }
        let url = self.relay.as_ref().filter(|_| mode != Mode::Direct);
        if mode == Mode::Relay && url.is_none() {
            return serde_json::json!({"status":"not_offered"});
        }
        let mut stage = "bind";
        let mut path = "unknown";
        let mut proxy = false;
        let mut udp_bind_failed = false;
        let check = async {
            let direct = || TransferProvider::endpoint_builder(key.clone()).alpns(vec![]);
            let endpoint = if let Some(url) = url {
                let builder = || {
                    relay::builder_for_relay(key.clone(), url, self.proof.clone())
                        .0
                        .alpns(vec![])
                };
                proxy = relay::proxy(url).is_some();
                address = address.with_relay_url(url.clone());
                if mode == Mode::Relay {
                    builder().clear_ip_transports().bind().await.ok()?
                } else if let Some((endpoint, failed)) = relay::bind_with_relay(builder).await {
                    udp_bind_failed = failed;
                    endpoint
                } else {
                    direct().bind().await.ok()?
                }
            } else {
                direct().bind().await.ok()?
            };
            stage = "connect";
            let connection = endpoint.connect(address, ALPN).await.ok()?;
            stage = "challenge";
            let (mut send, mut recv) = connection.open_bi().await.ok()?;
            send.write_all(self.proof.as_bytes()).await.ok()?;
            send.finish().ok()?;
            if recv.read_to_end(2).await.ok()? != b"ok" {
                return None;
            }
            if let Some(active) = connection.paths().iter().find(|p| p.is_selected()) {
                path = if active.is_relay() { "relay" } else { "direct" };
            }
            connection.close(0u32.into(), b"probe complete");
            Some(())
        };
        let status = match tokio::time::timeout(Duration::from_secs(8), check).await {
            Ok(Some(())) => "ok",
            Ok(None) => "failed",
            Err(_) => "timeout",
        };
        serde_json::json!({"status":status,"elapsedMs":started.elapsed().as_millis(),"stage":stage,"path":path,"proxy":proxy,"udpBindFailed":udp_bind_failed})
    }
}
