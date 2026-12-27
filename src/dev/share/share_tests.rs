use super::*;
#[cfg(target_os = "linux")]
use axum::{
    Json, Router,
    routing::{get, post},
};
#[cfg(target_os = "linux")]
use serde_json::{Value, json};
#[cfg(target_os = "linux")]
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) fn assert_passive_preview(headers: &axum::http::HeaderMap) {
    let policy = headers["content-security-policy"].to_str().unwrap();
    let rules: Vec<_> = policy.split(';').map(str::trim).collect();
    assert!(rules.contains(&"sandbox"));
    assert!(rules.contains(&"default-src 'none'"));
    assert!(rules.contains(&"form-action 'none'"));
    assert!(
        !policy.contains("allow-same-origin")
            && !policy.contains("allow-scripts")
            && !policy.contains("script-src")
    );
    assert!(!headers.contains_key("set-cookie"));
}

fn invitation(host: EndpointId, addr: SocketAddr) -> Invitation {
    Invitation {
        project: Uuid::now_v7(),
        service: Uuid::now_v7(),
        environment: Uuid::now_v7(),
        generation: "1".to_string(),
        host,
        addresses: vec![addr],
        nonce: SecretKey::generate().to_bytes(),
    }
}

#[test]
fn rejects_empty_or_unbounded_invitation_addresses() {
    let host = SecretKey::generate().public();
    let mut invite = invitation(host, "127.0.0.1:8080".parse().unwrap());
    let encode = |invite: &Invitation| {
        format!(
            "nrz-dev1.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(invite).unwrap())
        )
    };
    assert_eq!(Invitation::parse(&encode(&invite)).unwrap().host, host);
    invite.addresses.clear();
    assert!(Invitation::parse(&encode(&invite)).is_err());
    invite.addresses.push("255.255.255.255:1".parse().unwrap());
    assert!(Invitation::parse(&encode(&invite)).is_err());
    invite.addresses = vec!["127.0.0.1:1".parse().unwrap(); MAX_ADDRS + 1];
    assert!(Invitation::parse(&encode(&invite)).is_err());
    assert!(Invitation::parse("https://example.test/").is_err());
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn refuses_the_correct_port_owned_by_an_unrelated_process() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (checked, _socket) = tokio::join!(ownership::connect(u32::MAX, port), listener.accept());
    assert!(checked.is_err());
}

#[cfg(target_os = "linux")]
async fn listener() -> (TcpListener, SocketAddr) {
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let addr = socket.local_addr().unwrap();
    (socket, addr)
}

#[cfg(target_os = "linux")]
async fn authorities(revoked: Arc<AtomicBool>) -> ApiClient {
    let (socket, addr) = listener().await;
    let app = Router::new().route(
        "/v1/projects/{project}/dev-access",
        post(move |Json(body): Json<Value>| {
            let revoked = revoked.clone();
            async move {
                if revoked.load(Ordering::Acquire) {
                    return Err(axum::http::StatusCode::FORBIDDEN);
                }
                let proof = match body["phase"].as_str().unwrap() {
                    "check" | "confirm" => None,
                    "join" | "offer" => Some(Uuid::now_v7()),
                    _ => unreachable!(),
                };
                Ok(Json(json!({"proof":proof})))
            }
        }),
    );
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    ApiClient::with_http_client(
        format!("http://{addr}"),
        reqwest::Client::builder().no_proxy().build().unwrap(),
    )
    .unwrap()
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn shared_preview_uses_only_the_approved_process_and_closes_on_revocation() {
    timeout(Duration::from_secs(30), async {
        let (origin, origin_addr) = listener().await;
        let revoked = Arc::new(AtomicBool::new(false));
        let client = authorities(revoked.clone()).await;
        let app = Router::new().route(
            "/preview",
            get(|headers: axum::http::HeaderMap| async move {
                assert!(headers.get("authorization").is_none());
                assert!(headers.get("cookie").is_none());
                (
                    [
                        ("set-cookie", "s=not-for-guests"),
                        ("content-type", "text/html"),
                    ],
                    "verified",
                )
            }),
        );
        tokio::spawn(async move { axum::serve(origin, app).await.unwrap() });
        let host = endpoint(true).await.unwrap();
        assert!(host.addr().relay_urls().next().is_none());
        assert!(!direct_addresses(&host).await.unwrap().is_empty());
        let addr = host
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4())
            .unwrap();
        let invite = invitation(host.id(), (Ipv4Addr::LOCALHOST, addr.port()).into());
        let copy = Invitation::parse(&format!(
            "nrz-dev1.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&invite).unwrap())
        ))
        .unwrap();
        let owner = Share {
            endpoint: host,
            invite,
            client: client.clone(),
            port: origin_addr.port(),
        };
        let task = tokio::spawn(owner.serve(std::process::id(), false));
        let (url_tx, url_rx) = tokio::sync::oneshot::channel();
        let viewer =
            tokio::spawn(
                async move { copy.view(&client, 0, |url| url_tx.send(url).unwrap()).await },
            );
        let browser = reqwest::Client::builder().no_proxy().build().unwrap();
        let base = reqwest::Url::parse(&url_rx.await.unwrap()).unwrap();
        assert_eq!(
            browser
                .get(base.join("/preview").unwrap())
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        let url = base.join("preview").unwrap().to_string();
        let response = browser
            .get(&url)
            .header("authorization", "Bearer private")
            .header("cookie", "demo=private")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_passive_preview(response.headers());
        assert_eq!(response.text().await.unwrap(), "verified");
        assert_eq!(browser.post(&url).send().await.unwrap().status(), 403);
        assert_eq!(
            browser
                .get(&url)
                .header("origin", "http://hostile.invalid")
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        assert_eq!(
            browser
                .get(&url)
                .header("host", "hostile.invalid")
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
        revoked.store(true, Ordering::Release);
        assert!(task.await.unwrap().is_err());
        let _ = viewer.await.unwrap();
        assert!(browser.get(&url).send().await.is_err());
    })
    .await
    .unwrap()
}
