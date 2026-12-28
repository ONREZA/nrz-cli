use super::*;
use crate::{cli::db::DbArgs, test_support::serve_api};
use axum::{Json, Router, http::StatusCode, routing::post};
use clap::Parser;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const DB: &str = "11111111-1111-4111-8111-111111111111";
const PATH: &str = "/v1/kaiki/databases/{id}/query";
const SAMPLE: &str = "SELECT 1::int4 AS id, true AS ok, NULL::text AS missing";

fn target(branch: Option<&str>, id: Option<&str>) -> SqlBranch {
    SqlBranch {
        branch: branch.map(str::to_owned),
        branch_id: id.map(str::to_owned),
    }
}

#[test]
fn branch_selectors_are_unambiguous_without_a_list_permission() {
    for (branch, id, expected) in [
        (None, None, json!({"sql":SAMPLE})),
        (
            Some("feature"),
            None,
            json!({"sql":SAMPLE,"branchName":"feature"}),
        ),
        (Some(DB), None, json!({"sql":SAMPLE,"branchId":DB})),
        (
            None,
            Some("provider-id"),
            json!({"sql":SAMPLE,"branchId":"provider-id"}),
        ),
    ] {
        let body = request(target(branch, id), SAMPLE.into());
        assert_eq!(serde_json::to_value(body).unwrap(), expected);
    }
    for command in ["query", "schema"] {
        assert!(
            DbArgs::try_parse_from(["db", command, "--branch", "a", "--branch-id", "b"]).is_err()
        );
        assert!(DbArgs::try_parse_from(["db", command, "--branch-id", ""]).is_err());
        assert!(DbArgs::try_parse_from(["db", command, "--branch-id", "provider-id"]).is_ok());
    }
}

#[tokio::test]
async fn ambiguous_sql_result_is_never_replayed() {
    for (status, code) in [
        (StatusCode::SERVICE_UNAVAILABLE, "POSTGRES_ROUTE_PENDING"),
        (StatusCode::GATEWAY_TIMEOUT, "SQL_TIMEOUT"),
        (StatusCode::BAD_REQUEST, "VALIDATION_ERROR"),
        (StatusCode::FORBIDDEN, "FORBIDDEN"),
    ] {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let calls = seen.clone();
        let app = Router::new().route(
            PATH,
            post(move |Json(body): Json<Value>| {
                calls.lock().unwrap().push(body);
                async move {
                    (
                        status,
                        Json(json!({"code":code,"message":"query rejected"})),
                    )
                }
            }),
        );
        let (client, server) = serve_api(app).await;
        let script = "CREATE TEMP TABLE events(id int); INSERT INTO events VALUES(1)";
        let result = execute(
            &client,
            DB,
            target(None, Some("provider-id")),
            script.to_owned(),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(
            *seen.lock().unwrap(),
            [json!({"sql":script,"branchId":"provider-id"})]
        );
        server.abort();
    }
}

#[tokio::test]
async fn schema_uses_one_command_and_never_treats_a_truncated_result_as_empty() {
    let tables = json!([{"name":"a","columns":[{"name":"id","type":"integer","nullable":false,"default":"1"},{"name":"x","type":"text","nullable":true}]},{"name":"b","columns":[]}]);
    for value in [Some(tables), Some(json!([])), None] {
        let rows = value
            .as_ref()
            .map(|tables| json!([[tables.to_string()]]))
            .unwrap_or_else(|| json!([]));
        let app = Router::new().route(
            PATH,
            post(move |Json(body): Json<Value>| {
                let rows = rows.clone();
                async move {
                    assert_eq!(body, json!({"sql":PUBLIC_SCHEMA,"branchId":DB}));
                    Json(json!({"columns":["tables"],"rowCount":1,"rows":rows,"durationMs":1}))
                }
            }),
        );
        let (client, server) = serve_api(app).await;
        let schema = read_schema(&client, DB, target(None, Some(DB))).await;
        match value {
            Some(tables) => assert_eq!(
                serde_json::to_value(schema.unwrap()).unwrap(),
                json!({"tables":tables})
            ),
            None => assert!(
                schema
                    .unwrap_err()
                    .to_string()
                    .contains("Incomplete schema")
            ),
        }
        server.abort();
    }
}
