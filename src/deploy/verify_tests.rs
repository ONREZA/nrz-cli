use super::verify::{response_needs_preview_bypass, verification_url};

#[test]
fn verification_url_replaces_path_and_query() {
    assert_eq!(
        verification_url("https://example.test/old?x=1", "/health").unwrap(),
        "https://example.test/health"
    );
}

#[test]
fn preview_auth_redirect_requests_temporary_bypass() {
    assert!(response_needs_preview_bypass(
        302,
        Some("https://app.onreza-stage.ru/preview-auth?projectId=1")
    ));
}

#[test]
fn successful_or_unrelated_responses_do_not_request_bypass() {
    assert!(!response_needs_preview_bypass(
        200,
        Some("https://app.onreza.ru/preview-auth?projectId=1")
    ));
    assert!(!response_needs_preview_bypass(
        302,
        Some("https://example.test/login")
    ));
}

#[test]
fn protected_preview_forbidden_response_requests_access() {
    assert!(response_needs_preview_bypass(403, None));
}

#[tokio::test]
async fn verification_waits_for_new_preview_access_to_reach_edge() {
    use super::verify::{PreviewAccessResponse, wait_for_preview_access};
    use std::time::Duration;

    let mut statuses = [401, 429, 503, 204].into_iter();
    let response = wait_for_preview_access(Duration::from_secs(1), Duration::ZERO, || {
        let status_code = statuses.next().unwrap();
        async move {
            Ok(PreviewAccessResponse {
                status_code,
                cookie: None,
                retry_after: None,
            })
        }
    })
    .await
    .unwrap();
    assert_eq!(response.status_code, 204);
}

#[tokio::test]
async fn preview_readiness_exchange_uses_cookie_and_preserves_application_failure() {
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let attempts = Arc::new(AtomicUsize::new(0));
    let calls = attempts.clone();
    let app = Router::new().route("/.onreza/preview/credential", post(move |Json(body): Json<serde_json::Value>| {
        let calls = calls.clone();
        async move {
            assert_eq!(body, serde_json::json!({"kind":"BYPASS","credential":"credential"}));
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                (StatusCode::TOO_MANY_REQUESTS, [("retry-after", "0")], "RATE_LIMITED")
            } else {
                (StatusCode::NO_CONTENT, [("set-cookie", "__Host-onreza-preview-capability=P2.test; Path=/; Secure; HttpOnly")], "")
            }
        }
    })).route("/health", get(|headers: HeaderMap| async move {
        assert_eq!(headers["cookie"], "__Host-onreza-preview-capability=P2.test");
        assert!(!headers.contains_key("x-onreza-protection-bypass"));
        StatusCode::TOO_MANY_REQUESTS
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/health", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let response = super::verify::verify_with_preview_access(&url, "credential")
        .await
        .unwrap();
    assert_eq!(response.status_code, 429);
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test(start_paused = true)]
async fn preview_readiness_respects_retry_after_and_total_deadline() {
    use super::verify::{PreviewAccessResponse, wait_for_preview_access};
    use std::time::Duration;
    let mut calls = 0;
    let result = wait_for_preview_access(Duration::from_secs(5), Duration::from_secs(1), || {
        calls += 1;
        async {
            Ok(PreviewAccessResponse {
                status_code: 429,
                cookie: None,
                retry_after: Some(Duration::from_secs(30)),
            })
        }
    })
    .await;
    assert!(result.is_err());
    assert_eq!(calls, 1);
}

const ID: &str = "00000000-0000-0000-0000-000000000001";

fn published(url: &str) -> nrz_api::Deployment200Response {
    nrz_api::Deployment200Response {
        id: ID.parse().unwrap(),
        url: Some(url.to_owned()),
        is_active: true,
        status: nrz_api::Project200ResponseProjectLatestDeploymentStatus::Live,
        url_dns_published: Some(true),
        ..Default::default()
    }
}

fn deployment_api(
    responses: impl IntoIterator<Item = nrz_api::Deployment200Response>,
) -> axum::Router {
    let responses = std::sync::Arc::new(std::sync::Mutex::new(
        responses
            .into_iter()
            .collect::<std::collections::VecDeque<_>>(),
    ));
    axum::Router::new().route(
        "/v1/deployments/{id}",
        axum::routing::get(move || {
            let response = responses.lock().unwrap().pop_front();
            async move {
                response
                    .map(axum::Json)
                    .ok_or(axum::http::StatusCode::NOT_FOUND)
            }
        }),
    )
}

#[tokio::test]
async fn verify_distinguishes_hidden_disabled_and_enabled_preview_protection() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let app = deployment_api([None, Some(false), Some(true)].map(|protection| {
        let mut response = published(&url);
        response.is_preview = true;
        response.project.preview_protection_enabled = protection;
        response
    }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client =
        crate::api::ApiClient::with_http_client(url.clone(), reqwest::Client::new()).unwrap();
    let hidden = super::access::read(&client, ID, &url).await.unwrap_err();
    assert!(hidden.to_string().contains("projects.read"));
    assert!(!super::access::read(&client, ID, &url).await.unwrap());
    assert!(super::access::read(&client, ID, &url).await.unwrap());
    server.abort();
}

#[tokio::test]
async fn post_activation_verification_errors_preserve_observed_live_deployment() {
    use super::activation::{ActivationWait, wait_for_activation};
    use super::verify::{DeployVerificationRequest, verify_deployment};
    use axum::{http::StatusCode, routing::get};
    use serde_json::json;
    use std::time::Duration;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    // The second read of protection after the 403 must still fail explicitly.
    let app = deployment_api([published(&url), published(&url)])
        .route("/", get(|| async { StatusCode::SERVICE_UNAVAILABLE }))
        .route("/protected", get(|| async { StatusCode::FORBIDDEN }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client =
        crate::api::ApiClient::with_http_client(url.clone(), reqwest::Client::new()).unwrap();

    let protected = super::ResolvedHealthCheck {
        path: Some("/protected".to_string()),
        source: super::HealthCheckSource::Flag,
    };
    for (address, health_check, code, status_code, message) in [
        (
            Some(url.as_str()),
            None,
            "DEPLOY_VERIFY_FAILED",
            json!(503),
            "HTTP 503",
        ),
        (
            None,
            None,
            "DEPLOY_URL_UNAVAILABLE",
            json!(null),
            "address is unavailable",
        ),
        (
            Some("invalid URL"),
            None,
            "DEPLOY_VERIFY_FAILED",
            json!(null),
            "URL is not valid",
        ),
        (
            Some(url.as_str()),
            Some(&protected),
            "DEPLOY_VERIFY_FAILED",
            json!(403),
            "failed to resolve URL protection",
        ),
    ] {
        let status = wait_for_activation(
            ActivationWait {
                deployment_id: ID,
                timeout: Duration::from_secs(2),
            },
            |_| async {
                serde_json::from_value(json!({"id": ID, "status": "live", "url": address}))
                    .map_err(anyhow::Error::from)
            },
            |_| {},
        )
        .await
        .unwrap();
        let error = verify_deployment(DeployVerificationRequest {
            api_client: &client,
            activation: &status,
            project_id: ID,
            health_check,
            json: true,
        })
        .await
        .unwrap_err();
        let diagnostic = crate::errors::find_cli_error(&error).unwrap();
        let envelope = serde_json::to_value(diagnostic.json()).unwrap();
        assert_eq!(envelope["code"], code);
        assert_eq!(envelope["details"]["deploymentId"], ID);
        assert_eq!(envelope["details"]["lastKnownStatus"], "live");
        assert_eq!(envelope["details"]["statusCode"], status_code);
        assert!(envelope["error"].as_str().unwrap().contains(message));
        assert!(error.to_string().contains(ID));
    }
    server.abort();
}

#[tokio::test]
async fn verification_contacts_the_application_only_after_publication_of_the_same_live_address() {
    use super::verify::{DeployVerificationRequest, verify_deployment};
    use axum::{http::StatusCode, routing::get};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let hits = Arc::new(AtomicUsize::new(0));
    let requests = hits.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let mut pending = published(&url);
    pending.url_dns_published = Some(false);
    let mut inactive = published(&url);
    inactive.is_active = false;
    let mut missing = published(&url);
    missing.url_dns_published = None;
    let mut wrong_id = published(&url);
    wrong_id.id = uuid::Uuid::nil();
    let app = deployment_api([
        pending.clone(),
        inactive,
        published("https://other.invalid"),
        missing,
        wrong_id,
        pending,
        published(&url),
    ])
    .route(
        "/",
        get(move || {
            requests.fetch_add(1, Ordering::SeqCst);
            async { StatusCode::NO_CONTENT }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client =
        crate::api::ApiClient::with_http_client(url.clone(), reqwest::Client::new()).unwrap();
    let activation =
        serde_json::from_value(serde_json::json!({"id":ID,"url":url,"status":"live"})).unwrap();
    let verify = || {
        verify_deployment(DeployVerificationRequest {
            api_client: &client,
            activation: &activation,
            project_id: ID,
            health_check: None,
            json: true,
        })
    };
    for reason in [
        "no longer active",
        "returned URL",
        "DNS publication status is unavailable",
        "returned deployment ID",
    ] {
        let error = verify().await.unwrap_err();
        let envelope =
            serde_json::to_value(crate::errors::find_cli_error(&error).unwrap().json()).unwrap();
        assert_eq!(envelope["details"]["deploymentId"], ID);
        assert_eq!(envelope["details"]["lastKnownStatus"], "live");
        assert!(
            envelope["error"].as_str().unwrap().contains(reason),
            "{error}"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }
    verify().await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    server.abort();
}

#[tokio::test(start_paused = true)]
async fn dns_wait_bounds_even_an_unanswered_deployment_read() {
    use axum::{Router, routing::get};
    let api = Router::new().route("/v1/deployments/{id}", get(std::future::pending::<()>));
    let (client, server) = crate::test_support::serve_api(api).await;
    let error = super::access::wait_for_dns(&client, ID, "https://example.invalid")
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("DNS publication was not confirmed"),
        "{error:#}"
    );
    server.abort();
}

#[tokio::test]
async fn verification_reviews_each_preview_step_and_revokes_after_an_application_failure() {
    use super::verify::{DeployVerificationRequest, verify_deployment};
    use axum::{
        Json, Router,
        body::Bytes,
        http::{HeaderMap, Method, StatusCode, Uri},
        routing::{get, post},
    };
    use serde_json::{Value, json};
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    for app_status in [StatusCode::OK, StatusCode::SERVICE_UNAVAILABLE] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let mut deployment = published(&base);
        deployment.is_preview = true;
        deployment.project.preview_protection_enabled = Some(true);
        let token_id = uuid::Uuid::now_v7();
        let status = format!("/v1/deployments/{ID}");
        let issue = format!("/v1/preview-access/{ID}");
        let revoke = format!("{issue}/{token_id}");
        let mut expected = VecDeque::new();
        for (method, path, result) in [
            (Method::GET, status.clone(), json!(deployment)),
            (Method::GET, status, json!(deployment)),
            (
                Method::POST,
                issue,
                json!({"access":{
                    "projectId":ID, "secretId":token_id, "note":"nrz deploy --verify",
                    "expiresAt":"2099-01-01T00:00:00Z", "ttlSeconds":900,
                    "header":{"name":"X-ONREZA-Protection-Bypass","value":"fixture"},
                    "query":{"name":"_bypass","value":"fixture"}
                }}),
            ),
            (Method::DELETE, revoke, json!({"success":true})),
        ] {
            let id = uuid::Uuid::now_v7().to_string();
            let digest = "d".repeat(64);
            let approval = json!({"code":"CONFLICT","message":"review",
                "details":{"reason":"APPROVAL_REQUIRED","requestId":id,"digest":digest}});
            let vote = json!({"id":id,"status":"approved","digest":digest,"expiresAt":"2099-01-01T00:00:00Z"});
            expected.push_back((
                method.clone(),
                path.clone(),
                None,
                StatusCode::CONFLICT,
                approval,
            ));
            expected.push_back((
                Method::GET,
                format!("/v1/access/approvals/{id}"),
                None,
                StatusCode::OK,
                vote,
            ));
            expected.push_back((method, path, Some(id), StatusCode::OK, result));
        }
        let queue = Arc::new(Mutex::new(expected));
        let requests = queue.clone();
        let api = move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let (action, path, approved, status, result) =
                requests.lock().unwrap().pop_front().unwrap();
            async move {
                assert_eq!(uri.path(), path);
                assert_eq!(method, action);
                assert_eq!(
                    headers
                        .get("x-access-request-id")
                        .map(|v| v.to_str().unwrap()),
                    approved.as_deref()
                );
                if method == Method::POST {
                    assert_eq!(
                        serde_json::from_slice::<Value>(&body).unwrap(),
                        json!({"note":"nrz deploy --verify","ttlSeconds":900})
                    );
                }
                (status, Json(result))
            }
        };
        let app = Router::new()
            .route("/",get(move |headers:HeaderMap| async move {
                if headers.contains_key("cookie") { app_status } else { StatusCode::FORBIDDEN }
            }))
            .route("/.onreza/preview/credential",post(|| async {
                (StatusCode::NO_CONTENT, [("set-cookie", "__Host-onreza-preview-capability=P2.verified; Path=/; Secure; HttpOnly")])
            }))
            .fallback(api);
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = crate::api::ApiClient::with_http_client(base.clone(), reqwest::Client::new())
            .unwrap()
            .wait_for_approvals("fixture", true, crate::output::Phase::Deploy);
        let activation =
            serde_json::from_value(json!({"id":ID,"status":"live","url":base})).unwrap();
        let result = verify_deployment(DeployVerificationRequest {
            api_client: &client,
            activation: &activation,
            project_id: ID,
            health_check: None,
            json: true,
        })
        .await;
        server.abort();
        assert_eq!(queue.lock().unwrap().len(), 0, "{result:?}");
        if app_status.is_success() {
            let verified = result.unwrap();
            assert!(verified.used_preview_bypass);
            assert_eq!(verified.preview_access_revoked, Some(true));
        } else {
            let error = result.unwrap_err();
            let failure = crate::errors::find_cli_error(&error).unwrap();
            assert_eq!(
                serde_json::to_value(failure.json()).unwrap()["code"],
                "DEPLOY_VERIFY_FAILED"
            );
            assert!(error.to_string().contains("503"), "{error:#}");
        }
    }
}
