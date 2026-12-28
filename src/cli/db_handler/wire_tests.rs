use super::*;
use crate::test_support::serve_api;
use axum::{
    Json, Router,
    extract::{Request, State},
};
use clap::Parser;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

const DB: &str = "11111111-1111-4111-8111-111111111111";
const PROJECT: &str = "22222222-2222-4222-8222-222222222222";

struct Exchange {
    status: u16,
    key: Option<&'static str>,
    method: &'static str,
    path: String,
    body: Option<Value>,
    response: Value,
}

async fn serve(
    exchanges: Vec<Exchange>,
) -> (
    ApiClient,
    Arc<Mutex<VecDeque<Exchange>>>,
    tokio::task::JoinHandle<()>,
) {
    let pending = Arc::new(Mutex::new(VecDeque::from(exchanges)));
    let app = Router::new()
        .fallback(
            |State(pending): State<Arc<Mutex<VecDeque<Exchange>>>>, request: Request| async move {
                let exchange = pending
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("unexpected API request");
                assert_eq!(request.method().as_str(), exchange.method);
                assert_eq!(request.uri().to_string(), exchange.path);
                if let Some(key) = exchange.key {
                    assert_eq!(request.headers().get("idempotency-key").unwrap(), key);
                } else if exchange.method == "POST"
                    && (exchange.path.ends_with("/databases/")
                        || exchange.path.ends_with("/branches"))
                {
                    let key: uuid::Uuid = request
                        .headers()
                        .get("idempotency-key")
                        .expect("Create and Fork need a key")
                        .to_str()
                        .unwrap()
                        .parse()
                        .unwrap();
                    assert_eq!(key.get_version_num(), 7);
                }
                let body = axum::body::to_bytes(request.into_body(), 1024 * 1024)
                    .await
                    .unwrap();
                match exchange.body {
                    Some(expected) => {
                        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected)
                    }
                    None => assert!(body.is_empty()),
                }
                (
                    axum::http::StatusCode::from_u16(exchange.status).unwrap(),
                    Json(exchange.response),
                )
            },
        )
        .with_state(Arc::clone(&pending));
    let (client, server) = serve_api(app).await;
    (client, pending, server)
}

fn branch_json() -> Value {
    json!({"id":"preview/../branch?scope=other","name":"preview","database_id":"provider-db",
        "created_at":"2026-09-12T00:00:00Z","updated_at":"2026-09-12T00:00:00Z",
        "permissions":["kaiki.sql.execute"],"desired_state":"active","external_generation":1,"fork_kind":"branch","integration_annotations":{},"labels":{},
        "lifecycle_phase":"active","protected":false,"resource_version":1,"status":"active"})
}
fn connection() -> Value {
    json!({"connection_uri":"postgres://user:password@db.example.com/app?sslmode=require", "db_name":"app", "role_name":"user",
        "password":"password","endpoint_id":"endpoint", "default_connection_mode":"direct",
        "connection_targets":{"direct":{"host":"db.example.com","port":5432,"mode":"direct","sslmode":"require",
            "connection_uri":"postgres://user:password@db.example.com/app?sslmode=require"},"pooled":null}})
}

#[tokio::test]
async fn create_database_keeps_standalone_ownership_without_implicit_attachment() {
    let mut created = operation("database.create", "succeeded");
    created["password"] = json!("private-password");
    let (client, pending, server) = serve(vec![Exchange {
        status: 200,
        key: None,
        method: "POST",
        path: "/v1/kaiki/databases/".into(),
        body: Some(json!({"dbName":"primary","cuSize":0.5})),
        response: created,
    }])
    .await;
    cmd_create(
        &client,
        true,
        Some("primary".into()),
        Some(0.5),
        None,
        false,
        None,
    )
    .await
    .unwrap();
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn branch_requests_encode_identifiers_and_preserve_list_metadata() {
    let mut listed = branch_json();
    listed.as_object_mut().unwrap().extend(json!({"localId":null,"parentKaikiBranchId":null,"ancestorLsn":null,"isPreviewBranch":true}).as_object().unwrap().clone());
    let (client, pending, server) = serve(vec![
        Exchange {
            status: 200,
            key: None,
            method: "GET",
            path: format!("/v1/kaiki/databases/{DB}/branches"),
            body: None,
            response: json!([listed]),
        },
        Exchange {
            status: 200,
            key: None,
            method: "GET",
            path: format!(
                "/v1/kaiki/databases/{DB}/branches/preview%2F..%2Fbranch%3Fscope=other/connection"
            ),
            body: None,
            response: connection(),
        },
        Exchange {
            status: 200,
            key: None,
            method: "POST",
            path: format!("/v1/kaiki/databases/{DB}/branches"),
            body: Some(json!({"name":"preview"})),
            response: operation("branch.create", "succeeded"),
        },
        Exchange {
            status: 200,
            key: None,
            method: "DELETE",
            path: format!("/v1/kaiki/databases/{DB}/branches/preview%2F..%2Fbranch%3Fscope=other"),
            body: None,
            response: operation("branch.delete", "succeeded"),
        },
    ])
    .await;
    let branches = client.database_branches(DB).await.unwrap();
    let branch: Branch = branches.into_iter().next().unwrap().into();
    assert_eq!(branch.permissions, ["kaiki.sql.execute"]);
    assert_eq!(branch.is_preview_branch, Some(true));
    assert_eq!(branch.status.as_deref(), Some("active"));
    let uri = client
        .database_branch_connection(DB, &branch.id, false, None)
        .await
        .unwrap()
        .connection_uri;
    assert!(uri.ends_with("sslmode=require"));
    let created = client
        .create_database_branch(
            DB,
            nrz_api::BranchRequestBody2 {
                name: "preview".into(),
                ..Default::default()
            },
            uuid::Uuid::now_v7(),
        )
        .await
        .unwrap();
    assert_eq!(created.result.branch_id.as_deref(), Some(CHILD));
    client.delete_database_branch(DB, &branch.id).await.unwrap();
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn database_controls_send_no_body_and_keep_operation_acknowledgements() {
    let (client, pending, server) = serve(vec![
        Exchange {
            status: 200,
            key: None,
            method: "POST",
            path: format!("/v1/kaiki/databases/{DB}/start"),
            body: None,
            response: operation("endpoint.start", "pending"),
        },
        Exchange {
            status: 200,
            key: None,
            method: "POST",
            path: format!("/v1/kaiki/databases/{DB}/stop"),
            body: None,
            response: operation("endpoint.stop", "succeeded"),
        },
        Exchange {
            status: 200,
            key: None,
            method: "GET",
            path: format!("/v1/kaiki/databases/{DB}/connection?mode=direct"),
            body: None,
            response: connection(),
        },
        Exchange {
            status: 200,
            key: None,
            method: "DELETE",
            path: format!("/v1/kaiki/databases/{DB}"),
            body: None,
            response: operation("database.delete", "succeeded"),
        },
    ])
    .await;
    let started = client.start_database(DB).await.unwrap();
    assert_eq!(
        started.status,
        nrz_api::Database200ResponseDatumRuntimeOperationStatus::Pending
    );
    let stopped = client.stop_database(DB).await.unwrap();
    assert_eq!(
        stopped.operation_id,
        OPERATION.parse::<uuid::Uuid>().unwrap()
    );
    assert!(
        fetch_selected_uri(&client, DB, true, None, Some(ConnectionMode::Direct), None)
            .await
            .unwrap()
            .connection_uri
            .ends_with("sslmode=require")
    );
    cmd_delete(&client, DB, true, true).await.unwrap();
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn database_detail_and_attachment_reject_another_resource() {
    let detail = nrz_api::Database200Response3 {
        id: PROJECT.parse().unwrap(),
        ..Default::default()
    };
    let attachment = nrz_api::Database200ResponseDatumProjectAttachment {
        managed_database_id: PROJECT.parse().unwrap(),
        project_id: PROJECT.parse().unwrap(),
        ..Default::default()
    };
    let (client, pending, server) = serve(vec![
        Exchange {
            status: 200,
        key: None,
        method: "GET",
            path: format!("/v1/kaiki/databases/{DB}"),
            body: None,
            response: serde_json::to_value(detail).unwrap(),
        },
        Exchange {
            status: 200,
        key: None,
        method: "PATCH",
            path: format!("/v1/kaiki/databases/{DB}/attachments/{PROJECT}"),
            body: Some(json!({"serviceId":PROJECT,"productEnvironmentId":PROJECT,"ownerProductEnvironmentId":PROJECT,"providerBranchId":"exact-provider-branch","autoInjectDbUrl":false})),
            response: serde_json::to_value(attachment).unwrap(),
        },
    ])
    .await;
    assert!(
        wire::database(&client, DB)
            .await
            .unwrap_err()
            .to_string()
            .contains("another database")
    );
    assert!(
        wire::attach(
            &client,
            DB,
            PROJECT,
            nrz_api::AttachmentRequestBody2 {
                service_id: PROJECT.parse().unwrap(),
                product_environment_id: PROJECT.parse().unwrap(),
                owner_product_environment_id: PROJECT.parse().unwrap(),
                provider_branch_id: "exact-provider-branch".into(),
                auto_inject_db_url: Some(false),
                ..Default::default()
            }
        )
        .await
        .unwrap_err()
        .to_string()
        .contains("another database or project")
    );
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn attachment_preserves_explicit_targets_and_rejects_another_binding() {
    let body = nrz_api::AttachmentRequestBody2 {
        service_id: DB.parse().unwrap(),
        product_environment_id: PROJECT.parse().unwrap(),
        owner_product_environment_id: DB.parse().unwrap(),
        provider_branch_id: "provider/exact".into(),
        auto_inject_db_url: Some(true),
        use_pooler: Some(true),
        ..Default::default()
    };
    let named = Some(Some(uuid::Uuid::now_v7()));
    let primary = Some(None);
    for (changed, confirmed, requested_role, observed_role) in [
        (false, Some(true), None, None),
        (false, None, None, None),
        (false, Some(false), None, None),
        (true, Some(true), None, None),
        (false, Some(true), None, named),
        (false, Some(true), None, primary),
        (false, Some(true), named, None),
        (false, Some(true), named, named),
        (false, Some(true), primary, primary),
        (false, Some(true), primary, None),
        (false, Some(true), primary, named),
        (false, Some(true), named, primary),
        (false, Some(true), named, Some(Some(uuid::Uuid::now_v7()))),
    ] {
        let body = nrz_api::AttachmentRequestBody2 {
            managed_user_id: requested_role,
            ..body.clone()
        };
        let response = nrz_api::Database200ResponseDatumProjectAttachment {
            managed_database_id: DB.parse().unwrap(),
            project_id: PROJECT.parse().unwrap(),
            service_id: body.service_id,
            use_pooler: confirmed,
            managed_user_id: observed_role,
            product_environment_id: body.product_environment_id,
            owner_product_environment_id: body.owner_product_environment_id,
            provider_branch_id: if changed {
                "other-branch".into()
            } else {
                body.provider_branch_id.clone()
            },
            ..Default::default()
        };
        let (client, pending, server) = serve(vec![Exchange {
            status: 200,
            key: None,
            method: "PATCH",
            path: format!("/v1/kaiki/databases/{DB}/attachments/{PROJECT}"),
            body: Some(serde_json::to_value(&body).unwrap()),
            response: serde_json::to_value(response).unwrap(),
        }])
        .await;
        let result = wire::attach(&client, DB, PROJECT, body.clone()).await;
        if changed {
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("another Service, ProductEnvironment or provider branch")
            );
        } else if confirmed != body.use_pooler {
            assert!(result.unwrap_err().to_string().contains("connection mode"));
        } else if requested_role != observed_role {
            assert!(result.unwrap_err().to_string().contains("database role"));
        } else {
            assert_eq!(result.unwrap().provider_branch_id, body.provider_branch_id);
        }
        assert!(pending.lock().unwrap().is_empty());
        server.abort();
    }
}

#[tokio::test]
async fn exact_database_selection_needs_no_application_attachment() {
    let (client, pending, server) = serve(vec![]).await;
    assert_eq!(
        resolve_db_by_id_or_name(&client, Some(PROJECT), DB)
            .await
            .unwrap(),
        DB
    );
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn native_branch_deletion_resolves_names_before_admission_without_connection_reads() {
    let databases = nrz_api::Database200Response {
        data: vec![nrz_api::Database200ResponseDatum {
            id: DB.parse().unwrap(),
            db_name: "primary".to_owned(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut branch = branch_json();
    branch["id"] = json!(CHILD);
    branch.as_object_mut().unwrap().extend(
        json!({"localId":null,"parentKaikiBranchId":null,"ancestorLsn":null,"isPreviewBranch":true})
            .as_object()
            .unwrap()
            .clone(),
    );
    let (client, pending, server) = serve(vec![
        Exchange {
            status: 200,
            key: None,
            method: "GET",
            path: "/v1/kaiki/databases/?search=primary&limit=200".into(),
            body: None,
            response: serde_json::to_value(nrz_api::Database200Response {
                data: vec![nrz_api::Database200ResponseDatum {
                    id: CHILD.parse().unwrap(),
                    db_name: "primary-backup".into(),
                    ..Default::default()
                }],
                next: Some(Some(format!("1780000000000000:{CHILD}"))),
                ..Default::default()
            })
            .unwrap(),
        },
        Exchange {
            status: 200,
            key: None,
            method: "GET",
            path: format!(
                "/v1/kaiki/databases/?cursor=1780000000000000%3A{CHILD}&search=primary&limit=200"
            ),
            body: None,
            response: serde_json::to_value(databases).unwrap(),
        },
        Exchange {
            status: 200,
            key: None,
            method: "GET",
            path: format!("/v1/kaiki/databases/{DB}/branches"),
            body: None,
            response: json!([branch]),
        },
        Exchange {
            status: 202,
            key: None,
            method: "DELETE",
            path: format!("/v1/kaiki/databases/{DB}/branches/{CHILD}"),
            body: None,
            response: operation("branch.delete", "pending"),
        },
    ])
    .await;
    execute(
        arguments(&["branches", "delete", "preview", "--database", "primary"]),
        true,
        &client,
        &ProjectConfig::default(),
        "",
    )
    .await
    .unwrap();
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

const OPERATION: &str = "019f38da-5555-7000-8000-000000000003";
const ATTEMPT: &str = "019f38da-5555-7000-8000-000000000004";
const CHILD: &str = "33333333-3333-4333-8333-333333333333";

fn operation(kind: &str, status: &str) -> Value {
    json!({"operationId":OPERATION,"operationType":kind,"status":status,
        "result":{"databaseId":DB,"branchId":CHILD,"endpointId":"endpoint"}})
}

fn arguments(args: &[&str]) -> DbArgs {
    DbArgs::try_parse_from(std::iter::once("db").chain(args.iter().copied())).unwrap()
}

#[tokio::test]
async fn create_and_wait_use_the_receipt_without_reading_connection_or_live_database() {
    let mut accepted = operation("database.create", "pending");
    accepted["password"] = json!("private-post-password");
    for wait in [false, true] {
        let mut exchanges = vec![Exchange {
            status: 202,
            key: Some(ATTEMPT),
            method: "POST",
            path: "/v1/kaiki/databases/".into(),
            body: Some(json!({"dbName":"primary"})),
            response: accepted.clone(),
        }];
        if wait {
            exchanges.push(Exchange {
                status: 200,
                key: None,
                method: "GET",
                path: format!("/v1/kaiki/databases/{DB}/operations/{OPERATION}"),
                body: None,
                response: operation("database.create", "succeeded"),
            });
        }
        let (client, pending, server) = serve(exchanges).await;
        let mut args = vec!["create", "--name", "primary", "--idempotency-key", ATTEMPT];
        if wait {
            args.push("--wait");
        }
        execute(
            arguments(&args),
            true,
            &client,
            &ProjectConfig::default(),
            "",
        )
        .await
        .unwrap();
        assert!(pending.lock().unwrap().is_empty());
        server.abort();
    }
    let projected = DatabaseOperation::from(
        serde_json::from_value::<nrz_api::Database200Response2>(accepted).unwrap(),
    )
    .with_key(ATTEMPT.parse().unwrap());
    let serialized = serde_json::to_string(&projected).unwrap();
    assert!(!serialized.contains("password"));
    assert!(!serialized.contains("private-post-password"));
    assert_eq!(
        serde_json::from_str::<Value>(&serialized).unwrap()["idempotencyKey"],
        ATTEMPT
    );
}

#[tokio::test]
async fn native_mutation_commands_handle_accepted_and_completed_receipts_without_resource_list_reads()
 {
    for status in ["pending", "succeeded"] {
        for (method, path, args, kind, body) in [
            (
                "POST",
                format!("/v1/kaiki/databases/{DB}/start"),
                vec!["start", DB],
                "endpoint.start",
                None,
            ),
            (
                "POST",
                format!("/v1/kaiki/databases/{DB}/stop"),
                vec!["stop", DB],
                "endpoint.stop",
                None,
            ),
            (
                "DELETE",
                format!("/v1/kaiki/databases/{DB}"),
                vec!["delete", DB, "--force"],
                "database.delete",
                None,
            ),
            (
                "POST",
                format!("/v1/kaiki/databases/{DB}/branches"),
                vec![
                    "branches",
                    "--database",
                    DB,
                    "create",
                    "dev",
                    "--idempotency-key",
                    ATTEMPT,
                ],
                "branch.create",
                Some(json!({"name":"dev"})),
            ),
            (
                "DELETE",
                format!("/v1/kaiki/databases/{DB}/branches/{CHILD}"),
                vec!["branches", "--database", DB, "delete", CHILD],
                "branch.delete",
                None,
            ),
        ] {
            let (client, pending, server) = serve(vec![Exchange {
                status: if status == "pending" { 202 } else { 200 },
                key: body.as_ref().map(|_| ATTEMPT),
                method,
                path,
                body,
                response: operation(kind, status),
            }])
            .await;
            execute(
                arguments(&args),
                true,
                &client,
                &ProjectConfig::default(),
                "",
            )
            .await
            .unwrap();
            assert!(pending.lock().unwrap().is_empty());
            server.abort();
        }
    }
}

#[tokio::test]
async fn completed_native_create_and_explicit_retry_preserve_one_key_and_never_output_the_password()
{
    let mut response = operation("database.create", "succeeded");
    response["password"] = json!("private-replay-password");
    let exchanges = (0..2)
        .map(|_| Exchange {
            status: 200,
            key: Some(ATTEMPT),
            method: "POST",
            path: "/v1/kaiki/databases/".into(),
            body: Some(json!({})),
            response: response.clone(),
        })
        .collect();
    let (client, pending, server) = serve(exchanges).await;
    for _ in 0..2 {
        execute(
            arguments(&["create", "--idempotency-key", ATTEMPT]),
            false,
            &client,
            &ProjectConfig::default(),
            "",
        )
        .await
        .unwrap();
    }
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn operation_status_works_with_a_configured_database_id_after_deletion() {
    let (client, pending, server) = serve(vec![Exchange {
        status: 200,
        key: None,
        method: "GET",
        path: format!("/v1/kaiki/databases/{DB}/operations/{OPERATION}"),
        body: None,
        response: operation("database.delete", "succeeded"),
    }])
    .await;
    let config: ProjectConfig = toml::from_str(&format!("[db]\ndatabase = '{DB}'\n")).unwrap();
    execute(
        arguments(&["operation", OPERATION]),
        false,
        &client,
        &config,
        "",
    )
    .await
    .unwrap();
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn operation_wait_rejects_foreign_receipts_and_reports_durable_failure() {
    for changed in ["database", "operation", "type", "failure"] {
        let mut receipt = operation("database.create", "succeeded");
        match changed {
            "database" => receipt["result"]["databaseId"] = json!(PROJECT),
            "operation" => receipt["operationId"] = json!(ATTEMPT),
            "type" => receipt["operationType"] = json!("branch.delete"),
            _ => {
                receipt["status"] = json!("failed");
                receipt["errorCode"] = json!("history_expired");
            }
        }
        let (client, pending, server) = serve(vec![Exchange {
            status: 200,
            key: None,
            method: "GET",
            path: format!("/v1/kaiki/databases/{DB}/operations/{OPERATION}"),
            body: None,
            response: receipt,
        }])
        .await;
        let initial = DatabaseOperation::from(
            serde_json::from_value::<nrz_api::Database200Response2>(operation(
                "database.create",
                "pending",
            ))
            .unwrap(),
        );
        let error = wait_operation(&client, initial).await.unwrap_err();
        assert!(
            format!("{error:#}").contains(if changed == "failure" {
                "history_expired"
            } else if changed == "database" {
                "another database"
            } else {
                "identity"
            }) || changed == "type" && error.to_string().contains("type changed")
        );
        assert!(pending.lock().unwrap().is_empty());
        server.abort();
    }
}

#[tokio::test]
async fn native_commands_preserve_http_denials_without_falling_back_or_retrying() {
    for status in [400, 401, 403, 404, 409, 426, 429] {
        let code = if status == 426 {
            "CLI_UPDATE_REQUIRED"
        } else {
            "FORBIDDEN"
        };
        let (client, pending, server) = serve(vec![Exchange {
            status,
            key: None,
            method: "POST",
            path: format!("/v1/kaiki/databases/{DB}/start"),
            body: None,
            response: json!({"code":code,"message":"command denied"}),
        }])
        .await;
        let error = execute(
            arguments(&["start", DB]),
            true,
            &client,
            &ProjectConfig::default(),
            "",
        )
        .await
        .unwrap_err();
        let api_error = error
            .downcast_ref::<crate::api::StructuredApiError>()
            .unwrap();
        assert_eq!(api_error.status.as_u16(), status);
        assert_eq!(api_error.code, code);
        assert!(pending.lock().unwrap().is_empty());
        server.abort();
    }
    assert!(DbArgs::try_parse_from(["db", "create", "--idempotency-key", DB]).is_err());
}

#[tokio::test]
async fn explicit_mode_preserves_passwordless_main_and_branch_addresses() {
    for branch in [None, Some(PROJECT)] {
        let path = match branch {
            Some(id) => format!("/v1/kaiki/databases/{DB}/branches/{id}/connection"),
            None => format!("/v1/kaiki/databases/{DB}/connection"),
        };
        let mut payload = connection();
        payload.as_object_mut().unwrap().remove("password");
        let direct = "postgres://user@db.example.com/app?sslmode=require";
        payload["connection_targets"]["direct"]["connection_uri"] = json!(direct);
        let pooled = "postgres://user@db-pooler.example.com/app?sslmode=verify-full";
        payload["connection_targets"]["pooled"] = json!({
            "host":"db-pooler.example.com", "port":5432, "mode":"pooled",
            "sslmode":"verify-full", "connection_uri":pooled
        });
        payload["default_connection_mode"] = json!("pooled");
        payload["connection_uri"] = json!(pooled);
        // A selected target takes precedence over the default, with no stored password.
        let exchanges = ["?mode=direct", "", ""]
            .into_iter()
            .map(|suffix| Exchange {
                status: 200,
                key: None,
                method: "GET",
                path: format!("{path}{suffix}"),
                body: None,
                response: payload.clone(),
            })
            .collect();
        let (client, pending, server) = serve(exchanges).await;
        assert_eq!(
            fetch_selected_uri(
                &client,
                DB,
                true,
                branch,
                Some(ConnectionMode::Direct),
                None
            )
            .await
            .unwrap()
            .connection_uri,
            direct
        );
        assert_eq!(
            fetch_selected_uri(&client, DB, true, branch, None, None)
                .await
                .unwrap()
                .connection_uri,
            pooled
        );
        assert_eq!(
            fetch_selected_uri(
                &client,
                DB,
                true,
                branch,
                Some(ConnectionMode::Pooled),
                None
            )
            .await
            .unwrap()
            .connection_uri,
            pooled
        );
        assert!(pending.lock().unwrap().is_empty());
        server.abort();
    }
}

#[test]
fn explicit_mode_selects_the_canonical_target_and_never_falls_back() {
    let mut payload = connection();
    let direct = payload["connection_uri"].clone();
    let parse = |v: &Value| serde_json::from_value(v.clone()).unwrap();
    let err = selected_uri(parse(&payload), Some(ConnectionMode::Pooled)).unwrap_err();
    assert_eq!(
        err.downcast_ref::<output::CodedError>().unwrap().code,
        "POOLER_UNAVAILABLE"
    );
    let pooled = "postgres://user:password@db-pooler.example.com/app?sslmode=verify-full";
    payload["connection_targets"]["pooled"] = json!({
        "host":"db-pooler.example.com", "port":5432, "mode":"pooled",
        "sslmode":"verify-full", "connection_uri":pooled
    });
    assert_eq!(
        selected_uri(parse(&payload), Some(ConnectionMode::Pooled)).unwrap(),
        pooled
    );
    payload["default_connection_mode"] = json!("pooled");
    payload["connection_uri"] = json!(pooled);
    assert_eq!(selected_uri(parse(&payload), None).unwrap(), pooled);
    assert_eq!(
        selected_uri(parse(&payload), Some(ConnectionMode::Direct)).unwrap(),
        direct
    );
    payload["connection_targets"]["pooled"]["mode"] = json!("direct");
    assert!(selected_uri(parse(&payload), Some(ConnectionMode::Pooled)).is_err());
}

fn credential_read(path: &str, status: u16, response: Value) -> Exchange {
    Exchange {
        status,
        key: None,
        method: "GET",
        path: path.into(),
        body: None,
        response,
    }
}

#[tokio::test(start_paused = true)]
async fn credential_retries_preserve_additional_role_without_releasing_a_family_password() {
    let user = uuid::Uuid::now_v7();
    for branch in [None, Some(PROJECT)] {
        let endpoint = branch.map(|b| format!("/branches/{b}")).unwrap_or_default();
        let path =
            format!("/v1/kaiki/databases/{DB}{endpoint}/connection?user_id={user}&mode=direct");
        let mut shared = connection();
        shared["familyCredential"] = json!(true);
        let (client, pending, server) = serve(vec![
            credential_read(&path, 503, json!({"code":"POSTGRES_ROUTE_PENDING"})),
            credential_read(&path, 200, connection()),
            credential_read(&path, 200, shared),
        ])
        .await;
        let fetch = || {
            fetch_selected_uri(
                &client,
                DB,
                true,
                branch,
                Some(ConnectionMode::Direct),
                Some(user),
            )
        };
        let result = fetch().await.unwrap();
        assert_eq!(result.connection_uri, connection()["connection_uri"]);
        assert!(result.family_credential.is_none());
        let error = fetch().await.err().unwrap().to_string();
        assert!(error.contains("shared primary password"));
        assert!(!error.contains("postgres://"));
        assert!(pending.lock().unwrap().is_empty());
        server.abort();
    }
}

#[tokio::test]
async fn retries_only_pending_credentials_for_the_selected_branch() {
    let path = format!("/v1/kaiki/databases/{DB}/branches/{PROJECT}/connection?mode=direct");
    let (client, pending, server) = serve(vec![
        credential_read(&path, 503, json!({"code":"POSTGRES_ROUTE_PENDING"})),
        credential_read(&path, 200, connection()),
    ])
    .await;
    let uri = fetch_selected_uri(
        &client,
        DB,
        true,
        Some(PROJECT),
        Some(ConnectionMode::Direct),
        None,
    )
    .await
    .unwrap();
    assert_eq!(uri.connection_uri, connection()["connection_uri"]);
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test(start_paused = true)]
async fn credentials_wait_for_the_route_across_long_repeated_retry_delays() {
    let path = format!("/v1/kaiki/databases/{DB}/connection");
    let retry = || {
        credential_read(
            &path,
            503,
            json!({
                "code":"POSTGRES_ROUTE_PENDING", "retryAfterSeconds":60
            }),
        )
    };
    let (client, pending, server) = serve(vec![
        retry(),
        retry(),
        retry(),
        credential_read(&path, 200, connection()),
    ])
    .await;
    let start = tokio::time::Instant::now();
    let uri = fetch_selected_uri(&client, DB, true, None, None, None)
        .await
        .unwrap()
        .connection_uri;
    assert_eq!(uri, connection()["connection_uri"]);
    assert!(start.elapsed() >= std::time::Duration::from_secs(180));
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn conflicts_and_other_unavailability_are_not_retried() {
    let path = format!("/v1/kaiki/databases/{DB}/connection");
    for (status, code) in [(409, "OPERATION_IN_PROGRESS"), (503, "SERVICE_UNAVAILABLE")] {
        let (client, _, server) =
            serve(vec![credential_read(&path, status, json!({"code":code}))]).await;
        let error = fetch_selected_uri(&client, DB, true, None, None, None)
            .await
            .err()
            .unwrap();
        assert_eq!(
            error
                .downcast_ref::<crate::api::StructuredApiError>()
                .unwrap()
                .code,
            code
        );
        server.abort();
    }
}

#[tokio::test]
async fn targets_use_only_visible_branches_for_the_selected_product_and_workspace_environment() {
    let service = uuid::Uuid::now_v7();
    let owner = uuid::Uuid::now_v7();
    let consumer = uuid::Uuid::now_v7();
    let workspace_env = uuid::Uuid::now_v7();
    let main = uuid::Uuid::now_v7();
    let branch = uuid::Uuid::now_v7();
    let other = uuid::Uuid::now_v7();
    let catalog = json!({
        "database": {"id":DB, "ownerProductId":other, "mainBranchId":main},
        "services": [
            {"serviceId":service, "serviceName":"api", "productId":PROJECT,"productName":"app"},
            {"serviceId":other, "serviceName":"other", "productId":other, "productName":"other"}
        ],
        "consumerEnvironments": [
            {"productId":PROJECT, "productEnvironmentId":consumer,"workspaceEnvironmentId":workspace_env,"name":"prod","type":"PRODUCTION"},
            {"productId":other, "productEnvironmentId":other,"workspaceEnvironmentId":workspace_env,"name":"prod","type":"PRODUCTION"}
        ],
        "ownerEnvironments":[
            {"productEnvironmentId":owner,"workspaceEnvironmentId":workspace_env,"name":"prod","type":"PRODUCTION"},
            {"productEnvironmentId":other,"workspaceEnvironmentId":other,"name":"dev","type":"DEVELOPMENT"}
        ],
        "nativeBranchChoices":[
            {"id":main,"name":"main","familyCredential":true,"canListUsers":true,"canAttach":true,"productEnvironmentId":consumer,"ownerProductEnvironmentId":owner,"poolerAvailable":false},
            {"id":branch,"name":"staging","canAttach":true,"productEnvironmentId":consumer,"ownerProductEnvironmentId":owner,"poolerAvailable":true},
            {"id":other,"name":"unauthorized","canAttach":true,"productEnvironmentId":other,"ownerProductEnvironmentId":owner},
            {"id":other,"name":"existing-only","canAttach":false,"productEnvironmentId":consumer,"ownerProductEnvironmentId":owner},
            {"id":other,"name":"incompatible","canAttach":true,"productEnvironmentId":consumer,"ownerProductEnvironmentId":other}
        ]
    });
    let target_read = |response| Exchange {
        method: "GET",
        path: format!("/v1/kaiki/databases/{DB}/attachment-targets?projectIds={PROJECT}"),
        status: 200,
        key: None,
        body: None,
        response,
    };
    let mut wrong = catalog.clone();
    wrong["database"]["id"] = json!(PROJECT);
    let (client, pending, server) = serve(vec![
        target_read(catalog.clone()),
        target_read(catalog),
        target_read(wrong),
    ])
    .await;
    let db = DB.parse().unwrap();
    let project = PROJECT.parse().unwrap();
    let data = client
        .database_attachment_targets(db, project)
        .await
        .unwrap();
    let rows = targets::binding_targets(&data, project);
    assert_eq!(
        serde_json::to_value(rows).unwrap(),
        json!([{
            "serviceId":service,"serviceName":"api","productEnvironmentId":consumer,
            "ownerProductEnvironmentId":owner,"environmentName":"prod","providerBranchId":main,
            "branchName":"main","main":true,"poolerAvailable":false,"familyCredential":true,"canListUsers":true
        }, {
            "serviceId":service,"serviceName":"api","productEnvironmentId":consumer,
            "ownerProductEnvironmentId":owner,"environmentName":"prod","providerBranchId":branch,
            "branchName":"staging","main":false,"poolerAvailable":true
        }])
    );
    assert!(targets::binding_targets(&data, uuid::Uuid::now_v7()).is_empty());
    let args = DbArgs::parse_from(["db", "targets", DB, "--project-id", PROJECT]);
    execute(args, true, &client, &ProjectConfig::default(), "")
        .await
        .unwrap();
    assert!(
        cmd_targets(&client, project, db, false, "team")
            .await
            .unwrap_err()
            .to_string()
            .contains("another database")
    );
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn config_uses_the_selected_ids_for_functions_without_enabling_auto_injection() {
    let [service, consumer, owner, branch] = std::array::from_fn(|_| uuid::Uuid::now_v7());
    let binding = nrz_api::Database200ResponseDatumProjectAttachment {
        managed_database_id: DB.parse().unwrap(),
        project_id: PROJECT.parse().unwrap(),
        service_id: service,
        product_environment_id: consumer,
        owner_product_environment_id: owner,
        provider_branch_id: branch.to_string(),
        is_functions_default: true,
        ..Default::default()
    };
    let (client, pending, server) = serve(vec![Exchange {
        method: "PATCH",
        path: format!("/v1/kaiki/databases/{DB}/attachments/{PROJECT}"),
        status: 200,
        key: None,
        body: Some(json!({
            "serviceId": service, "productEnvironmentId": consumer,
            "ownerProductEnvironmentId": owner, "providerBranchId": branch,
            "isFunctionsDefault": true
        })),
        response: serde_json::to_value(binding).unwrap(),
    }])
    .await;
    let args = DbArgs::parse_from([
        "db",
        "config",
        DB,
        "--project-id",
        PROJECT,
        "--service-id",
        &service.to_string(),
        "--product-environment-id",
        &consumer.to_string(),
        "--owner-product-environment-id",
        &owner.to_string(),
        "--provider-branch-id",
        &branch.to_string(),
        "--functions-default",
        "true",
    ]);
    execute(args, true, &client, &ProjectConfig::default(), "")
        .await
        .unwrap();
    assert!(pending.lock().unwrap().is_empty());
    server.abort();
}
