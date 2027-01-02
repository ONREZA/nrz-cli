use super::*;
use std::ffi::OsStr;

#[test]
fn the_installed_v2_profile_is_selected_without_environment_overrides() {
    validate_values(None, None).unwrap();
    validate_values(
        Some(OsStr::new("V2")),
        Some(OsStr::new(APPLICATION_EROFS_PROFILE_V1)),
    )
    .unwrap();
}

#[test]
fn legacy_and_misconfigured_transfers_fail_without_a_fallback() {
    for (transfer, profile, code) in [
        (Some("V1"), None, "CLI_UPDATE_REQUIRED"),
        (Some(""), None, "INVALID_ARGUMENT"),
        (Some("unknown"), None, "INVALID_ARGUMENT"),
        (None, Some(""), "INVALID_ARGUMENT"),
        (None, Some("uninstalled-profile"), "INVALID_ARGUMENT"),
    ] {
        let error = validate_values(transfer.map(OsStr::new), profile.map(OsStr::new)).unwrap_err();
        assert_eq!(
            error.downcast_ref::<output::CodedError>().unwrap().code,
            code
        );
    }
}

fn admission_body() -> nrz_api::AdmitRequestBody {
    serde_json::from_value(serde_json::json!({
        "deploymentId":"00000000-0000-4000-8000-000000000001",
        "operationId":"00000000-0000-4000-8000-000000000002",
        "cliIdempotencyKey":"00000000-0000-4000-8000-000000000003",
        "cliAttemptId":"00000000-0000-4000-8000-000000000004",
        "protocolVersion":2,"packageProfile":APPLICATION_EROFS_PROFILE_V1,
        "manifest":{"algorithm":"BLAKE3","value":"ab".repeat(32)},
        "manifestSizeBytes":100,"fileCount":2,"logicalStaticBytes":18,
        "artifactBytes":0,"maxFileSize":11,"cliEndpointId":"cd".repeat(32)
    }))
    .unwrap()
}

#[tokio::test]
async fn only_an_initial_owner_quota_refusal_releases_pre_source_custody() {
    use axum::{Json, Router, http::StatusCode, routing::post};
    use std::sync::{Arc, Mutex};
    for (statuses, code, protected) in [
        (vec![StatusCode::FORBIDDEN], "LIMIT_EXCEEDED", false),
        (
            vec![StatusCode::SERVICE_UNAVAILABLE, StatusCode::FORBIDDEN],
            "LIMIT_EXCEEDED",
            true,
        ),
        (vec![StatusCode::CONFLICT], "CONFLICT", true),
        (vec![StatusCode::BAD_REQUEST], "VALIDATION_ERROR", true),
        (vec![StatusCode::FORBIDDEN], "UNRECOGNIZED_REFUSAL", true),
    ] {
        let expected_requests = statuses.len();
        let statuses = Arc::new(Mutex::new(statuses.into_iter()));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new().route("/v1/deployments/{id}/static-source-v2/admit", post({
            let requests = requests.clone();
            move |Json(body):Json<serde_json::Value>| {
                requests.lock().unwrap().push(body);
                let status = statuses.lock().unwrap().next().expect("unexpected admission retry");
                async move { (status, Json(serde_json::json!({"code":code,"message":"owner refusal","retryAfterSeconds":0}))) }
            }
        }));
        let (client, server) = crate::test_support::serve_api(app).await;
        let mut protected_custody = false;
        let request = admission_body();
        admit(
            &client,
            &request.deployment_id.to_string(),
            &request,
            &mut protected_custody,
        )
        .await
        .unwrap_err();
        assert_eq!(protected_custody, protected, "{code}");
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), expected_requests);
        assert!(requests.iter().all(|body| body == &requests[0]));
        server.abort();
    }
}

// A premature return (including a panic) must fail the test instead of
// leaving it parked on a server notification that can never arrive.
async fn wait_for_admission_request<T>(
    entered: &tokio::sync::Notify,
    task: &mut tokio::task::JoinHandle<T>,
) {
    tokio::select! {
        () = entered.notified() => {}
        _ = task => panic!("admission ended before the receiver saw a request"),
        () = tokio::time::sleep(Duration::from_secs(5)) => panic!("no admission request"),
    }
}

#[tokio::test]
async fn timeout_before_a_quota_refusal_keeps_unknown_custody() {
    use axum::{Json, Router, http::StatusCode, routing::post};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let requests = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(tokio::sync::Notify::new());
    let app = Router::new().route(
        "/v1/deployments/{id}/static-source-v2/admit",
        post({
            let requests = requests.clone();
            let entered = entered.clone();
            move || {
                let first = requests.fetch_add(1, Ordering::SeqCst) == 0;
                let entered = entered.clone();
                async move {
                    if first {
                        entered.notify_one();
                        std::future::pending::<()>().await;
                    }
                    (
                        StatusCode::FORBIDDEN,
                        Json(serde_json::json!({"code":"LIMIT_EXCEEDED","message":"quota"})),
                    )
                }
            }
        }),
    );
    let (client, server) = crate::test_support::serve_api(app).await;
    let mut task = tokio::spawn(async move {
        let request = admission_body();
        let mut protected = false;
        admit(
            &client,
            &request.deployment_id.to_string(),
            &request,
            &mut protected,
        )
        .await
        .unwrap_err();
        protected
    });
    wait_for_admission_request(&entered, &mut task).await;
    tokio::time::pause();
    tokio::time::advance(SOURCE_REGISTRATION_REQUEST_TIMEOUT).await;
    // Resume real network scheduling after the request deadline has fired.
    tokio::time::resume();
    assert!(task.await.unwrap());
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    server.abort();
}

#[tokio::test]
async fn lost_transport_reply_before_a_quota_refusal_keeps_unknown_custody() {
    use axum::{Json, Router, http::StatusCode, routing::post};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    for truncated in [false, true] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = ApiClient::with_http_client(
            format!("http://{}", listener.local_addr().unwrap()),
            reqwest::Client::new(),
        )
        .unwrap();
        let server = tokio::spawn(async move {
            let (mut connection, _) = listener.accept().await.unwrap();
            assert!(connection.read(&mut [0; 4096]).await.unwrap() > 0);
            // A sent request loses its reply before the caller can learn custody.
            if truncated {
                connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n{").await.unwrap();
                connection.shutdown().await.unwrap();
            }
            drop(connection);
            let app = Router::new().route(
                "/v1/deployments/{id}/static-source-v2/admit",
                post(|| async {
                    (
                        StatusCode::FORBIDDEN,
                        Json(serde_json::json!({"code":"LIMIT_EXCEEDED","message":"quota"})),
                    )
                }),
            );
            axum::serve(listener, app).await.unwrap();
        });
        let request = admission_body();
        let mut protected = false;
        let error = tokio::time::timeout(
            Duration::from_secs(5),
            admit(
                &client,
                &request.deployment_id.to_string(),
                &request,
                &mut protected,
            ),
        )
        .await
        .unwrap()
        .unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<crate::api::StructuredApiError>()
                .unwrap()
                .code,
            "LIMIT_EXCEEDED"
        );
        assert!(protected);
        server.abort();
    }
}

#[test]
fn reconciliation_accepts_only_closed_published_without_replacing_input() {
    let mut response = nrz_api::Admit200Response::default();
    for (state, reason, published) in [
        (nrz_api::Admit200ResponseState::Active, None, false),
        (
            nrz_api::Admit200ResponseState::Active,
            Some("PUBLISHED"),
            false,
        ),
        (
            nrz_api::Admit200ResponseState::Active,
            Some("PACKAGING_FAILED"),
            false,
        ),
        (
            nrz_api::Admit200ResponseState::Closed,
            Some("EXPIRED"),
            false,
        ),
        (
            nrz_api::Admit200ResponseState::Closed,
            Some("PUBLISHED"),
            true,
        ),
    ] {
        response.state = state;
        response.terminal_reason = reason.map(str::to_owned);
        let result = require_published(&response);
        assert_eq!(result.is_ok(), published);
        if let Err(error) = result {
            let cli = crate::errors::find_cli_error(&error);
            assert_eq!(
                cli.is_some(),
                response.state == nrz_api::Admit200ResponseState::Closed
            );
        }
    }
}

#[tokio::test]
async fn only_an_unopened_transfer_for_the_same_operation_releases_pre_source_custody() {
    let operation_id = Uuid::from_u128(1);
    let provider = TransferProvider::bind([]).await.unwrap();
    let endpoint_id = provider.endpoint_id();
    let now = tokio::time::Instant::now();
    let result = provider
        .publish_resume_with_deadlines(
            TransferTarget {
                endpoint_id,
                direct_addresses: vec!["127.0.0.1:1".parse().unwrap()],
                operation_id,
                session_id: Uuid::from_u128(2),
                manifest_blake3: "ab".repeat(32),
            },
            "original-grant".into(),
            now,
            now + Duration::from_secs(5),
        )
        .await;
    let mut protected = true;
    let error = complete_transfer(result, Uuid::from_u128(3), &mut protected).unwrap_err();
    assert!(protected);
    let error = complete_transfer(Err(error), operation_id, &mut protected).unwrap_err();
    assert!(!protected);
    let diagnostic = super::super::pre_source::pre_source_failure_diagnostic(&error, None).unwrap();
    assert_eq!(diagnostic.code, "INTERNAL_ERROR");
    let details = diagnostic.details.unwrap();
    assert_eq!(super::super::error_details(&error).as_ref(), Some(&details));
    let pre_open = &details["sourcePublication"]["preOpen"];
    assert_eq!(pre_open["operationId"], operation_id.to_string());
    assert_eq!(pre_open["openingAttempts"], 0);
    assert_eq!(pre_open["failures"][0]["stage"], "opening_deadline");
    assert_eq!(pre_open["failures"][0]["reason"], "admission_expired");
    assert!(!format!("{error:#}").contains("original-grant"));
}

#[tokio::test]
async fn source_deadlines_follow_the_response_date_even_with_skewed_client_time() {
    use axum::{Json, Router, http::header::DATE, routing::post};
    let body = admission_body();
    for date in [
        "Sat, 01 Jan 2000 00:00:00 GMT",
        "Sun, 01 Jan 2040 00:00:00 GMT",
    ] {
        let when = chrono::DateTime::parse_from_rfc2822(date).unwrap().to_utc();
        let response = nrz_api::Admit200Response {
            state: nrz_api::Admit200ResponseState::Active,
            observed_at: when - chrono::TimeDelta::seconds(25),
            observation_valid_until: when + chrono::TimeDelta::seconds(35),
            expires_at: when + chrono::TimeDelta::minutes(20),
            receiver_direct_addresses: Some(vec!["127.0.0.1:18571".into()]),
            transfer_grant: Some("grant".into()),
            ..Default::default()
        };
        let (client, server) =
            crate::test_support::serve_api(Router::new().fallback(post(move || async move {
                ([(DATE, date)], Json(response))
            })))
            .await;
        let mut protected = false;
        let (receipt, mut clock) = admit(
            &client,
            &body.deployment_id.to_string(),
            &body,
            &mut protected,
        )
        .await
        .unwrap();
        assert_eq!(clock.date, Some(when));
        let transfer = prepare_admitted_transfer(&receipt, clock, &mut protected).unwrap();
        assert_eq!(
            transfer.opening_deadline,
            clock.sent_at + Duration::from_secs(34)
        );
        assert_eq!(transfer.deadline, clock.sent_at + Duration::from_secs(1199));
        assert!(protected);
        let missing = AdmissionClock {
            date: None,
            ..clock
        };
        let failure = prepare_admitted_transfer(&receipt, missing, &mut protected)
            .err()
            .unwrap();
        assert_eq!(parameter_failure(&failure, true)["reason"], "invalid_grant");
        assert!(
            transfer_parameter_error(&failure, missing)
                .to_string()
                .contains("HTTP Date")
        );
        protected = true;
        clock.sent_at -= Duration::from_secs(35);
        assert!(prepare_admitted_transfer(&receipt, clock, &mut protected).is_err());
        assert!(!protected);
        server.abort();
    }
}

#[test]
fn transfer_grant_has_a_nonempty_bounded_wire_representation() {
    let now = chrono::Utc::now();
    for size in [0, 1, 8192, 8193] {
        let admitted = nrz_api::Admit200Response {
            operation_id: Uuid::from_u128(42),
            transfer_grant: Some("g".repeat(size)),
            receiver_direct_addresses: Some(vec!["127.0.0.1:18571".into()]),
            expires_at: now + chrono::TimeDelta::minutes(5),
            observation_valid_until: now + chrono::TimeDelta::minutes(1),
            ..Default::default()
        };
        let mut protected = true;
        let result = prepare_admitted_transfer(
            &admitted,
            AdmissionClock {
                sent_at: tokio::time::Instant::now(),
                date: Some(now),
            },
            &mut protected,
        );
        if matches!(size, 1 | 8192) {
            let parameters = result.expect("valid grant");
            assert!(protected);
            assert_eq!(parameters.grant.len(), size);
            assert_eq!(parameters.addresses[0].port(), 18571);
            assert!(parameters.opening_deadline < parameters.deadline);
        } else {
            let failure = result.err().expect("invalid grant");
            assert!(!protected);
            assert_eq!(parameter_failure(&failure, true)["reason"], "invalid_grant");
        }
    }
}

#[test]
fn an_expired_validated_active_admission_releases_pre_source_custody() {
    let request = admission_body();
    let scope = Uuid::from_u128(5).to_string();
    let mut input = serde_json::to_value(&request).unwrap();
    let fields = input.as_object_mut().unwrap();
    fields.remove("operationId");
    fields.remove("cliIdempotencyKey");
    for key in ["workspaceId", "projectId", "environmentId"] {
        input[key] = serde_json::json!(scope);
    }
    input["deploymentAttempt"] = serde_json::json!(1);

    let now = chrono::Utc::now();
    let admitted = nrz_api::Admit200Response {
        operation_id: request.operation_id,
        cli_idempotency_key: request.cli_idempotency_key,
        input: serde_json::from_value(input).unwrap(),
        receiver_session_id: Uuid::from_u128(6),
        receiver_instance_id: Uuid::from_u128(7),
        receiver_endpoint_id: "ab".repeat(32),
        state: nrz_api::Admit200ResponseState::Active,
        transfer_grant: Some("original-grant".into()),
        receiver_direct_addresses: Some(vec!["127.0.0.1:1".into()]),
        expires_at: now + chrono::TimeDelta::minutes(5),
        observation_valid_until: now - chrono::TimeDelta::seconds(1),
        ..Default::default()
    };
    validate_admission(&admitted, &request, &scope, &scope, &scope, 0).unwrap();
    let mut protected = true;
    let error = prepare_admitted_transfer(
        &admitted,
        AdmissionClock {
            sent_at: tokio::time::Instant::now(),
            date: Some(now),
        },
        &mut protected,
    )
    .err()
    .expect("expired observation must prevent sending Open");
    let report = parameter_failure(&error, true);
    assert_eq!(report["attempts"], 0);
    assert_eq!(report["reason"], "admission_expired");
    assert_eq!(report["stage"], "transfer_parameters");
    let error = pre_open_cli_error(&error);
    assert!(!protected);
    let error = crate::errors::find_cli_error(&error).unwrap();
    let json = serde_json::to_value(error.json()).unwrap();
    let diagnostic = &json["details"]["sourcePublication"]["preOpen"];
    assert_eq!(diagnostic["failures"][0]["stage"], "transfer_parameters");
    assert_eq!(diagnostic["failures"][0]["reason"], "admission_expired");
    assert!(json.get("hint").is_none());
}

#[test]
fn a_quic_handshake_timeout_explains_the_udp_transfer_in_cli_and_build_logs() {
    let operation = Uuid::from_u128(2);
    let diagnostic = PreOpenDiagnostic::before_connect(
        Some(operation),
        PreOpenStage::QuicHandshake,
        "deadline_elapsed",
        Duration::from_secs(5),
    );
    let error = pre_open_cli_error(&diagnostic);
    let cli = crate::errors::find_cli_error(&error).unwrap().json();
    let hint = cli.hint.unwrap();
    assert!(hint.contains("outbound UDP"));
    assert!(hint.contains("source operation ID"));
    assert!(cli.error.contains(&operation.to_string()));

    let reported = super::super::pre_source::pre_source_failure_diagnostic(&error, None).unwrap();
    assert_eq!(reported.code, "UPLOAD_FAILED");
    assert!(reported.message.contains(hint));
    assert!(reported.message.contains(&operation.to_string()));
    assert_eq!(reported.details.as_ref(), cli.details);
}

#[test]
fn a_lost_open_reply_keeps_pre_source_custody_protected() {
    let mut protected = true;
    let error = complete_transfer(
        Ok(PublicationOutcome::Reconcile),
        Uuid::from_u128(1),
        &mut protected,
    )
    .unwrap_err();
    assert!(protected);
    assert!(
        error
            .to_string()
            .contains("original operation may remain pending")
    );
}

#[tokio::test]
async fn reconciliation_admit_keeps_exact_body_and_original_deadline() {
    use axum::{Json, Router, http::StatusCode, routing::post};
    use std::sync::{Arc, Mutex};
    let received = Arc::new(Mutex::new(Vec::new()));
    let entered = Arc::new(tokio::sync::Notify::new());
    let app = Router::new().route(
        "/v1/deployments/{id}/static-source-v2/admit",
        post({
            let received = received.clone();
            let entered = entered.clone();
            move |Json(body): Json<serde_json::Value>| {
                received.lock().unwrap().push(body);
                let entered = entered.clone();
                async move {
                    entered.notify_one();
                    std::future::pending::<(StatusCode, Json<serde_json::Value>)>().await
                }
            }
        }),
    );
    let (client, server) = crate::test_support::serve_api(app).await;
    let request = admission_body();
    let expected = serde_json::to_value(&request).unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    let mut task = tokio::spawn(async move {
        let mut protected = true;
        let error = admit_before(
            &client,
            &request.deployment_id.to_string(),
            &request,
            &mut protected,
            Some(deadline),
            &mut None,
        )
        .await
        .unwrap_err();
        (protected, error)
    });
    wait_for_admission_request(&entered, &mut task).await;
    tokio::time::pause();
    let remaining = deadline - tokio::time::Instant::now();
    tokio::time::advance(remaining + Duration::from_millis(1)).await;
    let past_deadline = tokio::time::Instant::now();
    let (protected, error) = task.await.unwrap();
    assert_eq!(
        tokio::time::Instant::now(),
        past_deadline,
        "no backoff after the absolute deadline"
    );
    assert!(protected);
    assert!(error.to_string().contains("admission deadline"));
    let received = received.lock().unwrap();
    assert_eq!(received.as_slice(), &[expected]);
    server.abort();
}

#[test]
fn historical_publication_must_preserve_original_receiver_custody() {
    let original = nrz_api::Admit200Response {
        receiver_session_id: Uuid::from_u128(1),
        receiver_instance_id: Uuid::from_u128(2),
        receiver_endpoint_id: "ab".repeat(32),
        ..Default::default()
    };
    let mut published = original.clone();
    published.state = nrz_api::Admit200ResponseState::Closed;
    published.terminal_reason = Some("PUBLISHED".into());
    validate_receiver_custody(&published, &original).unwrap();
    require_published(&published).unwrap();
    for field in 0..3 {
        let mut changed = published.clone();
        match field {
            0 => changed.receiver_session_id = Uuid::from_u128(3),
            1 => changed.receiver_instance_id = Uuid::from_u128(3),
            _ => changed.receiver_endpoint_id = "cd".repeat(32),
        }
        assert!(validate_receiver_custody(&changed, &original).is_err());
    }
}

#[tokio::test]
async fn authenticated_active_retries_transient_observation_before_same_operation_publishes() {
    use axum::{Json, Router, http::StatusCode, routing::post};
    use std::sync::{Arc, Mutex};
    let body = admission_body();
    let original = nrz_api::Admit200Response {
        operation_id: body.operation_id,
        cli_idempotency_key: body.cli_idempotency_key,
        receiver_session_id: Uuid::from_u128(1),
        receiver_instance_id: Uuid::from_u128(2),
        receiver_endpoint_id: "ab".repeat(32),
        state: nrz_api::Admit200ResponseState::Active,
        ..Default::default()
    };
    let mut published = original.clone();
    published.state = nrz_api::Admit200ResponseState::Closed;
    published.terminal_reason = Some("PUBLISHED".into());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let replies = Arc::new(Mutex::new(
        vec![
            (StatusCode::OK, serde_json::to_value(&original).unwrap()),
            (StatusCode::SERVICE_UNAVAILABLE, serde_json::json!({"code":"SERVICE_UNAVAILABLE","message":"observation unavailable","retryAfterSeconds":0})),
            (StatusCode::OK, serde_json::to_value(&published).unwrap()),
        ].into_iter(),
    ));
    let app = Router::new().route(
        "/v1/deployments/{id}/static-source-v2/admit",
        post({
            let requests = requests.clone();
            move |Json(body): Json<serde_json::Value>| {
                requests.lock().unwrap().push(body);
                let response = replies.lock().unwrap().next().unwrap();
                async move { (response.0, Json(response.1)) }
            }
        }),
    );
    let (client, server) = crate::test_support::serve_api(app).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    assert_eq!(
        reconcile_before(&client, &body, &original, deadline, &mut None)
            .await
            .unwrap(),
        PublicationOutcome::Reconcile
    );
    assert_eq!(
        reconcile_before(&client, &body, &original, deadline, &mut None)
            .await
            .unwrap(),
        PublicationOutcome::Published
    );
    let expected = serde_json::to_value(&body).unwrap();
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests.iter().all(|request| request == &expected));
    server.abort();
}

#[tokio::test]
async fn source_votes_cover_one_send_across_lost_admission_and_reconciliation() {
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
    };
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    let body = admission_body();
    let expected = serde_json::to_value(&body).unwrap();
    let active = nrz_api::Admit200Response {
        operation_id: body.operation_id,
        cli_idempotency_key: body.cli_idempotency_key,
        receiver_session_id: Uuid::from_u128(1),
        receiver_instance_id: Uuid::from_u128(2),
        receiver_endpoint_id: "ab".repeat(32),
        state: nrz_api::Admit200ResponseState::Active,
        ..Default::default()
    };
    let mut published = active.clone();
    published.state = nrz_api::Admit200ResponseState::Closed;
    published.terminal_reason = Some("PUBLISHED".into());
    let sent = Arc::new(Mutex::new(Vec::new()));
    let ids = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
    let app = Router::new()
        .route("/v1/access/approvals/{id}", get(|axum::extract::Path(id): axum::extract::Path<String>| async move {
            ([("date", "Sat, 01 Jan 2000 00:00:00 GMT")], Json(json!({"id":id, "digest":"a".repeat(64), "status":"approved",
                "expiresAt":"2000-01-01T00:01:00Z"})))
        }))
        .route("/v1/deployments/{id}/static-source-v2/admit", post({
            let sent = sent.clone();
            move |headers:HeaderMap, Json(input):Json<Value>| {
                assert_eq!(input, expected);
                let mut calls = sent.lock().unwrap();
                let index = calls.len();
                calls.push(headers.get("x-access-request-id").map(|v| v.to_str().unwrap().parse::<Uuid>().unwrap()));
                let response = match index {
                    0 | 2 | 4 => (StatusCode::CONFLICT, json!({"code":"CONFLICT","message":"approval",
                        "details":{"reason":"APPROVAL_REQUIRED","requestId":ids[index/2],"digest":"a".repeat(64)}})),
                    1 => (StatusCode::SERVICE_UNAVAILABLE, json!({"code":"SERVICE_UNAVAILABLE","message":"response lost","retryAfterSeconds":0})),
                    3 => (StatusCode::OK, json!(active)),
                    5 => (StatusCode::OK, json!(published)),
                    _ => panic!("unexpected admission"),
                };
                // Both the vote and its challenge use the API clock.
                async move { (response.0, [("date", "Sat, 01 Jan 2000 00:00:00 GMT")], Json(response.1)) }
            }
        }));
    let (client, server) = crate::test_support::serve_api(app).await;
    let client = client.wait_for_approvals("test", true, output::Phase::Deploy);
    let mut protected = false;
    let (receipt, _) = admit(
        &client,
        &body.deployment_id.to_string(),
        &body,
        &mut protected,
    )
    .await
    .unwrap();
    assert!(protected);
    let client = client.with_build_deadline(Some("1999-12-31T23:59:00Z".parse().unwrap()));
    assert_eq!(
        observe_final(
            Ok(PublicationOutcome::Reconcile),
            &client,
            &body,
            &receipt,
            &mut None
        )
        .await
        .unwrap(),
        PublicationOutcome::Published,
    );
    assert_eq!(
        *sent.lock().unwrap(),
        [None, Some(ids[0]), None, Some(ids[1]), None, Some(ids[2])]
    );
    server.abort();
}

#[tokio::test]
async fn readback_resumes_one_pending_vote_after_either_transfer_timer_fires() {
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    for (provider_times_out, decision_status) in [
        (false, "approved"),
        (true, "approved"),
        (false, "expired"),
        (true, "cancelled"),
    ] {
        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let requests = Arc::new(AtomicUsize::new(0));
        let decision = Uuid::now_v7();
        let body = admission_body();
        let active = nrz_api::Admit200Response {
            operation_id: body.operation_id,
            cli_idempotency_key: body.cli_idempotency_key,
            state: nrz_api::Admit200ResponseState::Active,
            ..Default::default()
        };
        let published = nrz_api::Admit200Response {
            state: nrz_api::Admit200ResponseState::Closed,
            terminal_reason: Some("PUBLISHED".into()),
            ..active.clone()
        };
        let app=Router::new()
            .route("/v1/access/approvals/{id}", get({
                let entered=entered.clone();
                let release=release.clone();
                move || async move {
                    entered.notify_one();
                    release.notified().await;
                    Json(serde_json::json!({"id":decision,"digest":"b".repeat(64),"status":decision_status,
                        "expiresAt":chrono::Utc::now()+chrono::Duration::minutes(1)}))
                }
            }))
            .route("/v1/deployments/{id}/static-source-v2/admit", post({
                let requests=requests.clone();
                move |headers:HeaderMap| async move {
                    let index=requests.fetch_add(1,Ordering::SeqCst);
                    if index==0 {
                        assert!(!headers.contains_key("x-access-request-id"));
                        return (StatusCode::CONFLICT,Json(serde_json::json!({"code":"CONFLICT","message":"approval",
                            "details":{"reason":"APPROVAL_REQUIRED","requestId":decision,"digest":"b".repeat(64)}})));
                    }
                    assert_eq!(headers["x-access-request-id"],decision.to_string());
                    (StatusCode::OK, Json(serde_json::json!(published)))
                }
            }));
        let (client, server) = crate::test_support::serve_api(app).await;
        let client = client.wait_for_approvals("test", true, output::Phase::Deploy);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let mut task = tokio::spawn({
            let active = active.clone();
            let client = client.clone();
            async move {
                let mut vote = None;
                let body = admission_body();
                let read = reconcile_before(&client, &body, &active, deadline, &mut vote);
                let result = if provider_times_out {
                    tokio::time::timeout_at(deadline - Duration::from_secs(1), read)
                        .await
                        .unwrap_err();
                    Ok(PublicationOutcome::Reconcile)
                } else {
                    let result = read.await;
                    assert!(result.as_ref().is_err_and(|e| e.is::<AdmissionDeadline>()));
                    result
                };
                (result, vote)
            }
        });
        wait_for_admission_request(&entered, &mut task).await;
        tokio::time::pause();
        let first = if provider_times_out {
            deadline - Duration::from_secs(1)
        } else {
            deadline
        };
        tokio::time::advance(first - tokio::time::Instant::now() + Duration::from_millis(1)).await;
        let past = tokio::time::Instant::now();
        let (result, mut vote) = task.await.unwrap();
        assert_eq!(past, tokio::time::Instant::now());
        assert!(vote.is_some());
        tokio::time::resume();
        release.notify_one();
        let status = observe_final(result, &client, &body, &active, &mut vote).await;
        if decision_status == "approved" {
            assert_eq!(status.unwrap(), PublicationOutcome::Published);
            assert!(vote.is_none());
            assert_eq!(requests.load(Ordering::SeqCst), 2);
        } else {
            assert!(status.unwrap_err().to_string().contains(decision_status));
            assert_eq!(requests.load(Ordering::SeqCst), 1);
        }
        server.abort();
    }
}

#[tokio::test]
async fn source_votes_pause_but_never_refill_the_remaining_retry_budget() {
    use crate::deploy::publication_wire_tests::source_config_json;
    use crate::test_support::serve_api;
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        response::IntoResponse,
        routing::{get, post},
    };
    use serde_json::json;
    use std::sync::Arc;
    const DEPLOYMENT: &str = "00000000-0000-4000-8000-000000000001";
    use std::sync::atomic::{AtomicUsize, Ordering};

    async fn spend(seconds: u64) {
        tokio::time::pause();
        tokio::time::advance(Duration::from_secs(seconds)).await;
        tokio::time::resume();
    }
    for (path, seconds) in [
        ("execution-context/skip-before-source", 4),
        ("source-v2/metadata", 240),
        ("static-source-v2/admit", 240),
    ] {
        let count = Arc::new(AtomicUsize::new(0));
        let decision = Uuid::now_v7();
        let app=Router::new()
            .route("/v1/access/approvals/{id}", get(move || async move {
                // In the skip case this wait would exhaust the budget
                // unless the client pauses it for a human decision.
                spend(4).await;
                Json(json!({"id":decision,"digest":"d".repeat(64),"status":"approved",
                    "expiresAt":chrono::Utc::now()+chrono::Duration::minutes(1)}))
            }))
            .route(&format!("/v1/deployments/{{id}}/{path}"),post({
                let count=count.clone();
                move |headers:HeaderMap| async move {
                    let index=count.fetch_add(1,Ordering::SeqCst);
                    if index>2 {
                        return StatusCode::BAD_REQUEST.into_response();
                    }
                    spend(seconds).await;
                    if index==1 {
                        return (StatusCode::CONFLICT,Json(json!({"code":"CONFLICT","message":"approval",
                            "details":{"reason":"APPROVAL_REQUIRED","requestId":decision,"digest":"d".repeat(64)}}))).into_response();
                    }
                    assert_eq!(headers.contains_key("x-access-request-id"),index==2);
                    (StatusCode::SERVICE_UNAVAILABLE,Json(json!({"code":"SERVICE_UNAVAILABLE","message":"busy","retryAfterSeconds":0}))).into_response()
                }
            }));
        let (client, server) = serve_api(app).await;
        let client = client.wait_for_approvals("test", true, output::Phase::Deploy);
        match path {
            "execution-context/skip-before-source" => {
                mark_pre_source_skipped(&client, DEPLOYMENT, 2, "unchanged")
                    .await
                    .unwrap_err();
            }
            "source-v2/metadata" => {
                register_deployment_source_v2_metadata(
                    &client,
                    DEPLOYMENT,
                    2,
                    source_config_json(),
                    None,
                    true,
                )
                .await
                .unwrap_err();
            }
            _ => {
                let body = admission_body();
                let error = admit(&client, &body.deployment_id.to_string(), &body, &mut false)
                    .await
                    .unwrap_err();
                assert!(error.is::<AdmissionDeadline>(), "{error:?}");
            }
        }
        assert_eq!(count.load(Ordering::SeqCst), 3, "{path}");
        server.abort();
    }
}

#[tokio::test]
async fn a_vote_ready_at_the_deadline_remains_unused_for_the_final_read() {
    use axum::{Json, Router, http::HeaderMap, routing::post};
    let body = admission_body();
    let original = nrz_api::Admit200Response {
        operation_id: body.operation_id,
        cli_idempotency_key: body.cli_idempotency_key,
        ..Default::default()
    };
    let approved = nrz_api::Admit200Response {
        state: nrz_api::Admit200ResponseState::Closed,
        terminal_reason: Some("PUBLISHED".into()),
        ..original.clone()
    };
    let id = Uuid::now_v7();
    let app = Router::new().route(
        "/v1/deployments/{id}/static-source-v2/admit",
        post(move |headers: HeaderMap| async move {
            assert_eq!(headers["x-access-request-id"], id.to_string());
            Json(approved)
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let client = ApiClient::with_http_client(base.clone(), reqwest::Client::new()).unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    for inside in [false, true] {
        let until = tokio::time::Instant::now()
            + if inside {
                Duration::from_secs(3)
            } else {
                Duration::ZERO
            };
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-access-request-id", id.to_string().parse().unwrap());
        let approved = ApiClient::with_http_client(
            base.clone(),
            reqwest::Client::builder()
                .default_headers(headers)
                .build()
                .unwrap(),
        )
        .unwrap();
        use std::sync::atomic::{AtomicBool, Ordering};
        let granted = std::sync::Arc::new(AtomicBool::new(false));
        let sent = granted.clone();
        let mut pending: SourceVote = Some(Box::pin(async move {
            tokio::time::sleep_until(until).await;
            sent.store(true, Ordering::SeqCst);
            Ok(approved)
        }));
        tokio::time::pause();
        let expired = reconcile_before(&client, &body, &original, until, &mut pending).await;
        tokio::time::resume();
        assert!(expired.as_ref().is_err_and(|e| e.is::<AdmissionDeadline>()));
        assert!(pending.is_some());
        assert_eq!(granted.load(Ordering::SeqCst), inside);
        assert_eq!(
            observe_final(expired, &client, &body, &original, &mut pending)
                .await
                .unwrap(),
            PublicationOutcome::Published
        );
        assert!(pending.is_none());
    }
    server.abort();
}

#[tokio::test]
async fn a_vote_preserves_previous_unknown_custody_on_quota_refusal() {
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    for lost_response in [false, true] {
        let decision = Uuid::now_v7();
        let app=Router::new()
            .route("/v1/access/approvals/{id}", get(move || async move {
                Json(serde_json::json!({"id":decision,"digest":"c".repeat(64),"status":"approved",
                    "expiresAt":chrono::Utc::now()+chrono::Duration::minutes(1)}))
            }))
            .route("/v1/deployments/{id}/static-source-v2/admit", post({
                let first=std::sync::Arc::new(AtomicBool::new(true));
                move |headers:HeaderMap| async move {
                    if lost_response && first.swap(false,Ordering::SeqCst) {
                        (StatusCode::SERVICE_UNAVAILABLE,Json(serde_json::json!({"code":"SERVICE_UNAVAILABLE","message":"lost","retryAfterSeconds":0})))
                    } else if !headers.contains_key("x-access-request-id"){
                        (StatusCode::CONFLICT,Json(serde_json::json!({"code":"CONFLICT","message":"approval",
                            "details":{"reason":"APPROVAL_REQUIRED","requestId":decision,"digest":"c".repeat(64)}})))
                    } else {
                        assert_eq!(headers["x-access-request-id"],decision.to_string());
                        (StatusCode::FORBIDDEN,Json(serde_json::json!({"code":"LIMIT_EXCEEDED","message":"quota"})))
                    }
                }
            }));
        let (client, server) = crate::test_support::serve_api(app).await;
        let client = client.wait_for_approvals("test", true, output::Phase::Deploy);
        let body = admission_body();
        let mut protected = false;
        let error = admit(
            &client,
            &body.deployment_id.to_string(),
            &body,
            &mut protected,
        )
        .await
        .unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<crate::api::StructuredApiError>()
                .unwrap()
                .code,
            "LIMIT_EXCEEDED"
        );
        assert_eq!(protected, lost_response);
        server.abort();
    }
}

#[tokio::test]
async fn terminal_results_are_read_only_for_the_original_receiver() {
    use axum::{Json, Router, routing::post};
    let body = admission_body();
    let original = nrz_api::Admit200Response {
        operation_id: body.operation_id,
        cli_idempotency_key: body.cli_idempotency_key,
        input: nrz_api::Admit200ResponseInput {
            deployment_id: body.deployment_id,
            ..Default::default()
        },
        receiver_session_id: Uuid::from_u128(1),
        receiver_instance_id: Uuid::from_u128(2),
        receiver_endpoint_id: "ab".repeat(32),
        ..Default::default()
    };
    let mut failed = original.clone();
    failed.state = nrz_api::Admit200ResponseState::Closed;
    failed.terminal_reason = Some("PACKAGING_FAILED".into());
    let mut foreign = failed.clone();
    foreign.receiver_session_id = Uuid::from_u128(3);

    const DENIED: &str = "COMPUTE_EXPOSURE_CHANGE_REQUIRES_AUTHORIZATION";
    let terminal = |reason: &str| nrz_api::Admit200Response {
        terminal_reason: Some(reason.to_string()),
        ..failed.clone()
    };
    for (response, code, advice) in [
        (foreign, None, ""),
        (terminal(DENIED), Some(DENIED), "Keep the endpoint private"),
        (
            terminal("EXPIRED"),
            Some("ARTIFACT_PUBLICATION_EXPIRED"),
            "Start a new deployment",
        ),
        (
            terminal("CANCELLED"),
            Some("ARTIFACT_PUBLICATION_CLOSED"),
            "Check the deployment",
        ),
        (terminal("PUBLISHED"), None, ""),
        (
            failed,
            Some("ARTIFACT_PACKAGING_FAILED"),
            "Check the build output. If it includes native dependencies",
        ),
    ] {
        let reason = response.terminal_reason.clone().unwrap();
        let stall_first = matches!(reason.as_str(), "PUBLISHED" | DENIED);
        let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let received = requests.clone();
        let app = Router::new().route(
            "/v1/deployments/{id}/static-source-v2/admit",
            post(move |Json(input): Json<serde_json::Value>| async move {
                let first = {
                    let mut received = received.lock().unwrap();
                    received.push(input);
                    received.len() == 1
                };
                if stall_first && first {
                    std::future::pending::<()>().await;
                }
                Json(response)
            }),
        );
        let (client, server) = crate::test_support::serve_api(app).await;
        let transfer = if stall_first {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
            let result = reconcile_before(&client, &body, &original, deadline, &mut None).await;
            assert!(
                result
                    .as_ref()
                    .is_err_and(|error| error.is::<AdmissionDeadline>())
            );
            result
        } else {
            Ok(PublicationOutcome::Reconcile)
        };
        let result = observe_final(transfer, &client, &body, &original, &mut None).await;
        assert_eq!(
            *requests.lock().unwrap(),
            vec![serde_json::to_value(&body).unwrap(); if stall_first { 2 } else { 1 }]
        );
        let mut protected = true;
        let outcome = complete_transfer(result, body.operation_id, &mut protected);
        server.abort();
        if reason == "PUBLISHED" {
            outcome.unwrap();
            continue;
        }
        let error = outcome.unwrap_err();
        assert!(protected);
        let cli = crate::errors::find_cli_error(&error);
        assert_eq!(cli.is_some(), code.is_some());
        if let Some(cli) = cli {
            let json = serde_json::to_value(cli.json()).unwrap();
            assert_eq!(json["code"], code.unwrap());
            assert_eq!(json["phase"], "deploy");
            assert_eq!(
                json["details"]["deploymentId"],
                body.deployment_id.to_string()
            );
            assert_eq!(
                json["details"]["sourcePublication"]["operationId"],
                body.operation_id.to_string()
            );
            assert_eq!(
                json["details"]["sourcePublication"]["terminalReason"],
                reason
            );
            assert!(json.get("retryable").is_none());
            let hint = json["hint"].as_str().unwrap();
            assert!(hint.starts_with(advice));
            assert!(error.to_string().contains(hint));
            assert!(!error.to_string().contains("pending"));
        }
    }
}

#[tokio::test]
async fn publication_timing_reports_retry_and_failure_without_polluting_stdout() {
    use axum::{Json, Router, http::StatusCode, routing::post};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    const CHILD: &str = "NRZ_TEST_PUBLICATION_TIMING";
    if let Ok(mode) = std::env::var(CHILD) {
        let requests = Arc::new(AtomicUsize::new(0));
        let attempts = requests.clone();
        let retry = mode == "retry";
        let failure = mode == "failure";
        let app = Router::new().route("/v1/deployments/{id}/static-source-v2/admit", post(move || {
            let request = attempts.fetch_add(1, Ordering::SeqCst);
            async move {
                tokio::time::sleep(Duration::from_millis(25)).await;
                if retry && request == 0 {
                    (StatusCode::SERVICE_UNAVAILABLE, Json(serde_json::json!({"code":"SERVICE_UNAVAILABLE","message":"retry fixture-secret","retryAfterSeconds":0})))
                } else if failure {
                    (StatusCode::BAD_REQUEST, Json(serde_json::json!({"code":"VALIDATION_ERROR","message":"failure fixture-secret"})))
                } else {
                    (StatusCode::OK, Json(serde_json::to_value(nrz_api::Admit200Response::default()).unwrap()))
                }
            }
        }));
        let (client, server) = crate::test_support::serve_api(app).await;
        let body = admission_body();
        let mut protected = false;
        let result = timed_stage(
            "admission",
            mode != "human",
            None,
            admit(
                &client,
                &body.deployment_id.to_string(),
                &body,
                &mut protected,
            ),
        )
        .await;
        output::json_output(
            &serde_json::json!({"ok":result.is_ok(),"requests":requests.load(Ordering::SeqCst)}),
        );
        server.abort();
        return;
    }
    for mode in ["success", "retry", "failure", "human"] {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "deploy::ingress_v2::tests::publication_timing_reports_retry_and_failure_without_polluting_stdout", "--nocapture", "--quiet"])
            .env(CHILD, mode)
            .output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let stdout = String::from_utf8(result.stdout).unwrap();
        let terminal: Vec<serde_json::Value> = stdout
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        assert_eq!(terminal.len(), 1, "{stdout}");
        assert_eq!(
            terminal[0],
            serde_json::json!({"ok":mode != "failure","requests":if mode == "retry" {2} else {1}})
        );
        let stderr = String::from_utf8(result.stderr).unwrap();
        assert!(!stderr.contains("fixture-secret"));
        if mode == "human" {
            assert!(stderr.contains("Source V2 admission started"));
            assert!(stderr.contains("Source V2 admission completed"));
            assert!(!stderr.contains(output::FRAME_SENTINEL));
            continue;
        }
        let events: Vec<serde_json::Value> = stderr
            .lines()
            .filter_map(|line| line.strip_prefix(output::FRAME_SENTINEL))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(events.len(), 2, "{stderr}");
        assert_eq!(
            events[0]["details"]["sourcePublication"],
            serde_json::json!({"stage":"admission","event":"started","elapsedMs":0})
        );
        let finished = &events[1]["details"]["sourcePublication"];
        assert_eq!(finished["stage"], "admission");
        assert_eq!(
            finished["event"],
            if mode == "failure" {
                "failed"
            } else {
                "completed"
            }
        );
        assert!(finished["elapsedMs"].as_u64().unwrap() >= 25);
    }
}

#[tokio::test]
async fn transport_report_sends_the_admitted_operation_and_nullable_timings() {
    use axum::{Json, Router, routing::post};
    let body = admission_body();
    let mut provider = TransferProvider::bind([]).await.unwrap();
    let observation = provider.observe_transport(None, String::new());
    let endpoint_id = provider.endpoint_id();
    let now = tokio::time::Instant::now();
    provider
        .publish_resume_with_deadlines(
            TransferTarget {
                endpoint_id,
                direct_addresses: vec!["127.0.0.1:1".parse().unwrap()],
                operation_id: body.operation_id,
                session_id: Uuid::from_u128(2),
                manifest_blake3: "ab".repeat(32),
            },
            "original-grant".into(),
            now,
            now + Duration::from_secs(5),
        )
        .await
        .unwrap_err();
    let mut report = observation.report().unwrap();
    assert_eq!(report["result"], "failed");
    assert_eq!(report["stage"], "opening_deadline");
    report["deploymentId"] = body.deployment_id.to_string().into();
    report["operationId"] = body.operation_id.to_string().into();
    report["cliIdempotencyKey"] = body.cli_idempotency_key.to_string().into();
    let (observed, mut requests) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/v1/deployments/{id}/static-source-v2/transport",
        post(
            move |axum::extract::Path(id): axum::extract::Path<String>,
                  Json(actual): Json<serde_json::Value>| async move {
                observed.send((id, actual)).unwrap();
                Json(serde_json::json!({"received":true}))
            },
        ),
    );
    let (client, server) = crate::test_support::serve_api(app).await;
    client
        .report_source_transport(report.clone())
        .await
        .unwrap();
    let (id, actual) = requests.try_recv().expect("server received the report");
    assert_eq!(id, body.deployment_id.to_string());
    assert_eq!(actual, report);
    assert!(requests.try_recv().is_err());
    server.abort();
}
