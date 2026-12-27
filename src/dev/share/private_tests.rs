use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn cli_requires_a_declared_target_and_separates_peer_invitations() {
    use clap::Parser;
    let id = Uuid::now_v7().to_string();
    let args = [
        "nrz",
        "connect",
        "private",
        "--project-id",
        &id,
        "--environment-id",
        &id,
        "--service-id",
        &id,
        "--layer",
        "backend",
        "--endpoint",
        "http",
        "--adapter-deployment-id",
        &id,
        "--adapter-layer",
        "adapter",
        "--preview-secret-file",
        "preview.secret",
        "--local-port",
        "5050",
        "--json",
    ];
    assert!(crate::cli::Cli::try_parse_from(args).is_ok());
    assert!(crate::cli::Cli::try_parse_from(&args[..13]).is_err());
    assert!(
        crate::cli::Cli::try_parse_from(["nrz", "connect", "--invitation-file", "x", "private"])
            .is_err()
    );
}

#[tokio::test]
async fn each_private_request_needs_fresh_authorization_for_the_same_target() {
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    let scope = DevConnectRequestBody {
        environment_id: Uuid::now_v7(),
        adapter_deployment_id: Uuid::now_v7(),
        service_id: Uuid::now_v7(),
        layer_name: "backend".into(),
        adapter_layer_name: "adapter".into(),
        port_name: "http".into(),
        path: None,
        binding: Some("a".repeat(64)),
    };
    let mut request = scope.clone();
    request.path = Some("/state".into());
    let proof = Uuid::now_v7();
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let expected = origin.clone();
    let authorize = move |headers: HeaderMap, Json(body): Json<Value>| {
        assert!(!headers.contains_key("x-onreza-protection-bypass"));
        assert_eq!(body, serde_json::to_value(&request).unwrap());
        let origin = expected.clone();
        let n = calls.fetch_add(1, Ordering::SeqCst);
        async move {
            if n == 2 {
                return Err(StatusCode::FORBIDDEN);
            }
            let binding = if n == 0 { "a" } else { "b" }.repeat(64);
            Ok(Json(
                json!({"origin":origin, "binding":binding, "proof":proof}),
            ))
        }
    };
    let adapter = move |headers: HeaderMap, Json(body): Json<Value>| async move {
        assert_eq!(headers["x-onreza-protection-bypass"], "test");
        assert_eq!(body, json!({"proof":proof,"path":"/state"}));
        (
            [
                ("x-dev-read", "1"),
                ("set-cookie", "s=private"),
                ("content-type", "text/html"),
            ],
            "private",
        )
    };
    let app = Router::new()
        .route("/v1/projects/{id}/dev-connect", post(authorize))
        .route("/_nrz/read", post(adapter));
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let preview = reqwest::Client::builder().no_proxy().build().unwrap();
    let client = ApiClient::with_http_client(origin.clone(), preview.clone()).unwrap();
    let endpoint = Endpoint {
        client,
        project: Uuid::now_v7(),
        scope,
        origin,
        preview,
        credential: header::HeaderValue::from_static("test"),
    };
    let endpoint = Arc::new(endpoint);
    let browser = reqwest::Client::builder().no_proxy().build().unwrap();
    let mut previous = None;
    for _ in 0..2 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(http::view(
            listener,
            Source::Private(endpoint.clone()),
            move |url| tx.send(url).unwrap(),
        ));
        let base = reqwest::Url::parse(&rx.await.unwrap()).unwrap();
        let old = previous.replace(base.path().to_string());
        for path in ["/state", old.as_deref().unwrap_or("/invalid/")] {
            assert_eq!(
                browser
                    .get(base.join(path).unwrap())
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
        }
        assert_eq!(count.load(Ordering::SeqCst), 0);
        if old.is_some() {
            let read = base.join("state").unwrap();
            let reply = browser.get(read.clone()).send().await.unwrap();
            super::super::share_tests::assert_passive_preview(reply.headers());
            assert_eq!(reply.text().await.unwrap(), "private");
            for _ in 0..2 {
                assert_eq!(
                    browser.get(read.clone()).send().await.unwrap().status(),
                    502
                );
            }
        }
        task.abort();
    }
    assert_eq!(count.load(Ordering::SeqCst), 3);
}
