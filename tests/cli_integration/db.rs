use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    body::Bytes,
    http::{HeaderMap, Method, StatusCode, Uri},
};
use serde_json::{Value, json};

use super::{nrz, stdout_json, support};

const DB: &str = "11111111-1111-4111-8111-111111111111";
const BRANCH: &str = "22222222-2222-4222-8222-222222222222";
const OP: &str = "019f38da-5555-7000-8000-000000000003";
const KEY: &str = "019f38da-5555-7000-8000-000000000004";
const SECRET: &str = "create-only-secret-must-never-be-printed";

type Calls = Arc<Mutex<Vec<(String, String, Option<String>)>>>;

fn receipt(kind: &str, status: &str) -> Value {
    json!({"operationId": OP, "operationType": kind, "status": status,
        "result": {"databaseId": DB, "branchId": BRANCH},
        "pendingReason": "assignment_limit", "password": SECRET})
}

fn fixture(status: u16, response: Value) -> (String, Calls) {
    fixture_with_observation(
        status,
        response,
        (StatusCode::OK, receipt("database.create", "succeeded")),
    )
}

fn fixture_with_observation(
    status: u16,
    response: Value,
    observation: (StatusCode, Value),
) -> (String, Calls) {
    let calls: Calls = Default::default();
    let observed = calls.clone();
    let app = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, _: Bytes| {
            let calls = observed.clone();
            let response = response.clone();
            let (observation_status, observation_body) = observation.clone();
            async move {
                assert_eq!(headers["X-API-Key"], "db-fixture-token");
                calls.lock().unwrap().push((
                    method.to_string(),
                    uri.to_string(),
                    headers
                        .get("idempotency-key")
                        .map(|key| key.to_str().unwrap().to_owned()),
                ));
                // A pending Create is followed only through its durable receipt.
                if method == Method::GET && status == 202 {
                    (observation_status, Json(observation_body))
                } else {
                    (StatusCode::from_u16(status).unwrap(), Json(response))
                }
            }
        },
    );
    (support::api_mock::spawn(app), calls)
}

fn run(api: &str, args: &[&str], mode: &str) -> std::process::Output {
    let directory = tempfile::tempdir().unwrap();
    let output = nrz()
        .current_dir(directory.path())
        .env("NRZ_API_URL", api)
        .env("XDG_CONFIG_HOME", directory.path())
        .env_remove("NRZ_TOKEN_FILE")
        .env_remove("NRZ_TOKEN")
        .env_remove("NRZ_WORKSPACE")
        .env("NRZ_HUMAN", "false")
        .args([mode, "--token", "db-fixture-token", "db"])
        .args(args)
        .output()
        .unwrap();
    for bytes in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(bytes).contains(SECRET));
        assert!(!String::from_utf8_lossy(bytes).contains("\"password\""));
    }
    output
}

#[test]
fn query_from_file_returns_typed_rows_in_one_request_without_reading_credentials() {
    const SQL: &str = "-- verify whitespace and Unicode: тест\nSELECT 1::int4 AS id, true AS ok, NULL::text AS missing;\n";
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), SQL).unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let captured = calls.clone();
    let app = Router::new().fallback(move |method: Method, uri: Uri, body: Bytes| {
        let captured = captured.clone();
        async move {
            let request: Value = serde_json::from_slice(&body).unwrap();
            captured
                .lock()
                .unwrap()
                .push((method, uri.to_string(), request));
            Json(json!({
                "columns": ["id", "ok", "missing"], "rows": [[1, true, null]],
                "rowCount": 1, "durationMs": 2, "unexpected": SECRET
            }))
        }
    });
    let api = support::api_mock::spawn(app);
    let output = run(
        &api,
        &[
            "query",
            "--database",
            DB,
            "--branch",
            "feature",
            "--file",
            file.path().to_str().unwrap(),
        ],
        "--json",
    );
    assert!(output.status.success());
    assert_eq!(
        *calls.lock().unwrap(),
        vec![(
            Method::POST,
            format!("/v1/kaiki/databases/{DB}/query"),
            json!({"sql": SQL, "branchName": "feature"})
        )]
    );
    assert_eq!(
        stdout_json(&output),
        json!({"columns":["id","ok","missing"],"rows":[[1,true,null]],"rowCount":1,"durationMs":2})
    );
}

#[test]
fn create_sends_the_selected_postgres_major_and_keeps_the_retry_key() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let app = Router::new().fallback(move |headers: HeaderMap, body: Bytes| {
        let captured = captured.clone();
        async move {
            let request: Value = serde_json::from_slice(&body).unwrap();
            captured.lock().unwrap().push((
                headers["idempotency-key"].to_str().unwrap().to_owned(),
                request.get("pgVersion").cloned(),
            ));
            (
                StatusCode::ACCEPTED,
                Json(receipt("database.create", "pending")),
            )
        }
    });
    let api = support::api_mock::spawn(app);
    for version in [None, Some("17"), Some("18")] {
        let mut args = vec!["create", "--name", "primary", "--idempotency-key", KEY];
        if let Some(version) = version {
            args.extend(["--pg-version", version]);
        }
        let output = run(&api, &args, "--json");
        assert!(output.status.success(), "{:?}", output.stderr);
    }
    let invalid = run(&api, &["create", "--pg-version", "0"], "--json");
    assert!(!invalid.status.success());
    assert_eq!(
        *seen.lock().unwrap(),
        [None, Some(json!(17)), Some(json!(18))].map(|major| (KEY.to_owned(), major))
    );
}

#[test]
fn native_db_commands_emit_safe_receipts_in_both_modes_for_accepted_and_terminal_responses() {
    for (http, status) in [(202, "pending"), (200, "succeeded")] {
        for mode in ["--json", "--human"] {
            for (args, kind, method, path, key) in [
                (
                    vec!["create", "--name", "primary", "--idempotency-key", KEY],
                    "database.create",
                    "POST",
                    "/v1/kaiki/databases/".to_owned(),
                    Some(KEY.to_owned()),
                ),
                (
                    vec!["start", DB],
                    "endpoint.start",
                    "POST",
                    format!("/v1/kaiki/databases/{DB}/start"),
                    None,
                ),
                (
                    vec!["stop", DB],
                    "endpoint.stop",
                    "POST",
                    format!("/v1/kaiki/databases/{DB}/stop"),
                    None,
                ),
                (
                    vec!["delete", DB, "--force"],
                    "database.delete",
                    "DELETE",
                    format!("/v1/kaiki/databases/{DB}"),
                    None,
                ),
                (
                    vec![
                        "branches",
                        "create",
                        "preview",
                        "--database",
                        DB,
                        "--idempotency-key",
                        KEY,
                    ],
                    "branch.create",
                    "POST",
                    format!("/v1/kaiki/databases/{DB}/branches"),
                    Some(KEY.to_owned()),
                ),
                (
                    vec!["branches", "delete", BRANCH, "--database", DB],
                    "branch.delete",
                    "DELETE",
                    format!("/v1/kaiki/databases/{DB}/branches/{BRANCH}"),
                    None,
                ),
            ] {
                let (api, calls) = fixture(http, receipt(kind, status));
                let output = run(&api, &args, mode);
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(*calls.lock().unwrap(), vec![(method.to_owned(), path, key)]);
                if mode == "--json" {
                    let value = stdout_json(&output);
                    assert_eq!(value["operationId"], OP);
                    assert_eq!(value["status"], status);
                    assert_eq!(value["result"]["databaseId"], DB);
                } else {
                    assert!(output.stdout.is_empty());
                    let human = String::from_utf8_lossy(&output.stderr);
                    assert!(human.contains(OP) && human.contains(status));
                }
            }
        }
    }
}

#[test]
fn native_create_wait_and_deleted_database_observation_use_only_receipt_get() {
    let (api, calls) = fixture(202, receipt("database.create", "pending"));
    let output = run(&api, &["create", "--name", "primary", "--wait"], "--json");
    assert!(output.status.success());
    assert_eq!(stdout_json(&output)["status"], "succeeded");
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0]
            .2
            .as_ref()
            .unwrap()
            .parse::<uuid::Uuid>()
            .unwrap()
            .get_version_num(),
        7
    );
    assert_eq!(
        calls[1],
        (
            "GET".to_owned(),
            format!("/v1/kaiki/databases/{DB}/operations/{OP}"),
            None
        )
    );
    drop(calls);

    let (api, calls) = fixture(200, receipt("database.delete", "succeeded"));
    let output = run(
        &api,
        &["operation", OP, "--database", DB, "--wait"],
        "--json",
    );
    assert!(output.status.success());
    assert_eq!(stdout_json(&output)["operationId"], OP);
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[test]
fn operation_wait_and_route_retry_present_the_initial_decision_once() {
    for (connection, reusable) in [(false, true), (false, false), (true, false)] {
        let path = if connection {
            format!("/v1/kaiki/databases/{DB}/branches/br-live/connection")
        } else {
            format!("/v1/kaiki/databases/{DB}/operations/{OP}")
        };
        let approved = format!("GET {path}");
        let reads = Arc::new(Mutex::new(Vec::new()));
        let requests = reads.clone();
        let app = Router::new()
            .route("/v1/access/approvals/{id}", axum::routing::get(move |axum::extract::Path(id): axum::extract::Path<String>, headers:HeaderMap| {
                assert!(!headers.contains_key("x-access-request-id"));
                let command = approved.clone();
                async move {
                    Json(json!({"id":id,"command":command,"status":"approved","digest":"f".repeat(64),"expiresAt":"2099-01-01T00:00:00Z"}))
                }
            }))
            .route(&path, axum::routing::get(move |headers:HeaderMap, uri:Uri| {
                let mut requests = requests.lock().unwrap();
                requests.push((headers,uri));
                let count = requests.len();
                async move {
                    match count {
                        1 if connection => (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":"POSTGRES_ROUTE_PENDING","message":"pending"}))),
                        1 => (StatusCode::OK, Json(receipt("database.create","pending"))),
                        2 if !reusable => (StatusCode::CONFLICT,Json(json!({"code":"CONFLICT","message":"approval",
                            "details":{"reason":"APPROVAL_REQUIRED","requestId":BRANCH,"digest":"f".repeat(64)}}))),
                        _ if connection => (StatusCode::OK, Json(json!(nrz_api::Connection200Response{
                            family_credential:None,
                            connection_uri:"postgres://reader@example.test/reports".into(),
                            ..Default::default()
                        }))),
                        _ => (StatusCode::OK, Json(receipt("database.create","succeeded")))
                    }
                }
            }));
        let api = support::api_mock::spawn(app);
        let mut args = if connection {
            vec!["connection", DB, "--branch-id", "br-live", "--user-id", OP]
        } else {
            vec!["operation", OP, "--database", DB, "--wait"]
        };
        args.extend(["--access-request-id", KEY]);
        let result = run(&api, &args, "--json");
        assert!(result.status.success(), "{result:?}");
        if connection {
            assert_eq!(
                stdout_json(&result)["connectionUri"],
                "postgres://reader@example.test/reports"
            );
        } else {
            assert_eq!(stdout_json(&result)["status"], "succeeded");
        }
        let reads = reads.lock().unwrap();
        assert_eq!(reads.len(), if reusable { 2 } else { 3 });
        assert_eq!(reads[0].0["x-access-request-id"], KEY);
        assert_eq!(reads[0].0["x-access-command"], format!("GET {path}"));
        assert!(!reads[1].0.contains_key("x-access-request-id"));
        assert!(!reads[1].0.contains_key("x-access-command"));
        for (headers, uri) in reads.iter() {
            assert_eq!(headers["x-api-key"], "db-fixture-token");
            assert_eq!(uri, &reads[0].1);
        }
        if !reusable {
            assert_eq!(reads[2].0["x-access-request-id"], BRANCH);
        }
    }
}

#[test]
fn operation_approval_does_not_authorize_another_database_creation_attempt() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let recorded = calls.clone();
    let app = Router::new()
        .route(&format!("/v1/access/approvals/{KEY}"), axum::routing::get(|| async {
            Json(json!({"id":KEY,"command":format!("GET /v1/kaiki/databases/{DB}/operations/{OP}"),"status":"approved"}))
        }))
        .fallback(move |method:Method| {
            recorded.lock().unwrap().push(method);
            async {StatusCode::FORBIDDEN}
        });
    let api = support::api_mock::spawn(app);
    for explicit in [false, true] {
        let mut args = vec!["create", "--wait", "--access-request-id", KEY];
        if explicit {
            args.extend(["--idempotency-key", OP]);
        }
        let result = run(&api, &args, "--json");
        assert_eq!(result.status.code(), Some(1));
        assert!(
            stdout_json(&result)["error"]
                .as_str()
                .unwrap()
                .contains("db operation")
        );
    }
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn native_create_wait_reports_accepted_receipt_before_failed_observation() {
    for mode in ["--json", "--human"] {
        let (api, calls) = fixture_with_observation(
            202,
            receipt("database.create", "pending"),
            (
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"code": "SERVICE_UNAVAILABLE", "message": "temporarily unavailable"}),
            ),
        );
        let args = ["create", "--wait", "--idempotency-key", KEY];
        let output = run(&api, &args, mode);
        assert_eq!(output.status.code(), Some(1));
        let stderr = String::from_utf8_lossy(&output.stderr);
        if mode == "--json" {
            assert!(stdout_json(&output)["error"].is_string());
            assert!(
                stderr
                    .lines()
                    .filter_map(|line| line.strip_prefix('\u{1e}'))
                    .any(|line| {
                        serde_json::from_str::<Value>(line).is_ok_and(|frame| {
                            frame["p"] == "db"
                                && frame["details"] == json!({"operationId": OP, "databaseId": DB})
                        })
                    }),
                "{stderr}"
            );
        } else {
            assert!(output.stdout.is_empty());
            assert!(stderr.contains(&format!("nrz db operation {OP} --database {DB} --wait")));
        }
        assert_eq!(
            *calls.lock().unwrap(),
            vec![
                (
                    "POST".into(),
                    "/v1/kaiki/databases/".into(),
                    Some(KEY.into())
                ),
                (
                    "GET".into(),
                    format!("/v1/kaiki/databases/{DB}/operations/{OP}"),
                    None,
                ),
            ]
        );
    }
}

#[test]
fn upgrade_required_is_actionable_without_echoing_server_details() {
    for mode in ["--json", "--human"] {
        let (api, calls) = fixture(
            426,
            json!({
                "code": "CLI_UPDATE_REQUIRED", "message": "upgrade required",
                "details": {"requiredVersion": "0.61.6", "upgradeCommand": SECRET, "password": SECRET}
            }),
        );
        let output = run(&api, &["start", DB], mode);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(calls.lock().unwrap().len(), 1);
        if mode == "--json" {
            let response = stdout_json(&output);
            assert_eq!(response["code"], "CLI_UPDATE_REQUIRED");
            assert_eq!(
                response["details"],
                json!({
                    "requiredVersion":"0.61.6", "upgradeCommand":"nrz upgrade"
                })
            );
        } else {
            assert!(output.stdout.is_empty());
            let text = String::from_utf8_lossy(&output.stderr);
            assert!(
                text.contains("0.61.6") && text.contains("nrz upgrade"),
                "{text}"
            );
        }
    }
}

#[test]
fn native_db_denials_and_malformed_receipts_are_single_safe_json_errors() {
    for status in [400, 401, 403, 404, 409, 429] {
        let (api, calls) = fixture(
            status,
            json!({"code":"FORBIDDEN", "message":"command denied"}),
        );
        let output = run(&api, &["start", DB], "--json");
        assert_eq!(output.status.code(), Some(1));
        assert!(
            stdout_json(&output)["error"]
                .as_str()
                .unwrap()
                .contains("command denied")
        );
        assert_eq!(calls.lock().unwrap().len(), 1);
    }
    let (api, calls) = fixture(202, json!({"password": SECRET}));
    let output = run(&api, &["create"], "--json");
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stdout_json(&output)["error"]
            .as_str()
            .unwrap()
            .contains("contract")
    );
    assert_eq!(calls.lock().unwrap().len(), 1);
}

#[test]
fn mutation_rejects_an_unconfirmed_success_without_retrying_or_printing_credentials() {
    for mode in ["--json", "--human"] {
        for (args, response) in [
            (vec!["create"], json!({"id":DB, "password": SECRET})),
            (vec!["delete", DB, "--force"], json!({"status":"deleted"})),
            (vec!["start", DB], receipt("endpoint.stop", "succeeded")),
        ] {
            let (api, calls) = fixture(200, response);
            let output = run(&api, &args, mode);
            assert!(!output.status.success());
            if mode == "--json" {
                assert!(stdout_json(&output)["error"].is_string());
            } else {
                assert!(output.stdout.is_empty());
                assert!(!output.stderr.is_empty());
            }
            assert_eq!(calls.lock().unwrap().len(), 1);
        }
    }
}

#[test]
fn lost_create_and_fork_replies_preserve_the_generated_retry_key_in_structured_stderr() {
    use std::io::{Read, Write};

    for args in [
        vec!["create", "--name", "primary"],
        vec!["branches", "create", "preview", "--database", DB],
    ] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let (sent, received) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            loop {
                let mut chunk = [0; 4096];
                let read = socket.read(&mut chunk).unwrap();
                assert_ne!(read, 0);
                request.extend_from_slice(&chunk[..read]);
                if request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                    break;
                }
            }
            let request = String::from_utf8(request).unwrap();
            let key = request
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("idempotency-key")
                        .then(|| value.trim().to_owned())
                })
                .unwrap();
            sent.send(key).unwrap();
            // Admit the request, then lose the response midway through its secret-bearing body.
            let partial = format!("{{\"password\":\"{SECRET}\",");
            write!(socket, "HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\nContent-Length: 4096\r\nConnection: close\r\n\r\n{partial}").unwrap();
        });
        let output = run(&api, &args, "--json");
        assert_eq!(output.status.code(), Some(1));
        assert!(stdout_json(&output)["error"].is_string());
        let key = received
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert_eq!(key.parse::<uuid::Uuid>().unwrap().get_version_num(), 7);
        let progress = String::from_utf8_lossy(&output.stderr);
        assert!(progress.contains(&format!("--idempotency-key {key}")));
        assert!(progress.contains("\"p\":\"db\""));
        server.join().unwrap();
    }
}

fn binding_catalog(shared: bool, list_users: bool) -> Value {
    let mut branch = json!({"id":BRANCH,"name":"main","canAttach":true,
        "productEnvironmentId":KEY,"ownerProductEnvironmentId":KEY});
    if shared {
        branch["familyCredential"] = json!(true);
    }
    if list_users {
        branch["canListUsers"] = json!(true);
    }
    json!({
        "database":{"id":DB,"ownerProductId":DB,"mainBranchId":BRANCH},
        "services":[{"serviceId":KEY,"serviceName":"api","productId":OP,"productName":"app"}],
        "consumerEnvironments":[{"productId":OP,"productEnvironmentId":KEY,"workspaceEnvironmentId":OP,"name":"prod","type":"PRODUCTION"}],
        "ownerEnvironments":[{"productEnvironmentId":KEY,"workspaceEnvironmentId":OP,"name":"prod","type":"PRODUCTION"}],
        "nativeBranchChoices":[branch]
    })
}

#[test]
fn binding_targets_distinguish_password_scope_from_role_visibility() {
    for (shared, list_users) in [(true, false), (false, true), (false, false)] {
        let (api, _) = fixture(200, binding_catalog(shared, list_users));
        let output = run(&api, &["targets", DB, "--project-id", OP], "--human");
        assert!(output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty());
        let hint = String::from_utf8(output.stderr).unwrap();
        assert!(hint.contains(&format!("--provider-branch-id {BRANCH}")));
        assert_eq!(hint.contains("Shared primary password"), shared);
        assert_eq!(hint.contains("(shared primary password)"), shared);
        assert_eq!(hint.contains("(list roles)"), list_users);
        assert_eq!(hint.contains("nrz db users"), list_users);
        assert_eq!(hint.contains("--user-id <role-id>"), list_users);
    }
}

#[test]
fn copied_binding_commands_keep_the_selected_profile() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("nrz")).unwrap();
    std::fs::write(
        dir.path().join("nrz/config.json"),
        json!({"default_workspace":"other","workspaces":{
            "other":{"name":"Other","token":"default-key"},
            "team-b":{"name":"Team","token":SECRET}
        }})
        .to_string(),
    )
    .unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = seen.clone();
    let api = support::api_mock::spawn(Router::new().fallback(
        move |method:Method, uri:Uri, headers:HeaderMap, body:Bytes| {
            let recorded = recorded.clone();
            async move {
                assert_eq!(headers["x-api-key"], SECRET);
                recorded.lock().unwrap().push(method.clone());
                if method == Method::GET {
                    assert_eq!(uri.path(), format!("/v1/kaiki/databases/{DB}/attachment-targets"));
                    assert_eq!(uri.query().unwrap(), format!("projectIds={OP}"));
                    return Json(binding_catalog(true, true));
                }
                assert_eq!(uri.path(), format!("/v1/kaiki/databases/{DB}/attachments/{OP}"));
                assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!({
                    "serviceId":KEY,"productEnvironmentId":KEY,"ownerProductEnvironmentId":KEY,"providerBranchId":BRANCH
                }));
                Json(serde_json::to_value(nrz_api::Database200ResponseDatumProjectAttachment {
                    managed_database_id: DB.parse().unwrap(),
                    project_id: OP.parse().unwrap(),
                    service_id: KEY.parse().unwrap(),
                    product_environment_id: KEY.parse().unwrap(),
                    owner_product_environment_id: KEY.parse().unwrap(),
                    provider_branch_id: BRANCH.to_string(),
                    ..Default::default()
                }).unwrap())
            }
        },
    ));
    let invoke = |args: &[&str]| {
        let output = nrz()
            .current_dir(dir.path())
            .env("NRZ_API_URL", &api)
            .env("XDG_CONFIG_HOME", dir.path())
            .env("APPDATA", dir.path())
            .env_remove("NRZ_TOKEN_FILE")
            .env_remove("NRZ_TOKEN")
            .env_remove("NRZ_WORKSPACE")
            .arg("--human")
            .args(args)
            .output()
            .unwrap();
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(output.stdout.is_empty());
        assert!(!text.contains(SECRET));
        assert!(output.status.success(), "{text}");
        text
    };
    let text = invoke(&[
        "db",
        "targets",
        DB,
        "--project-id",
        OP,
        "--workspace",
        "team-b",
    ]);
    let commands: Vec<_> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("nrz db config "))
        .collect();
    assert_eq!(commands.len(), 2);
    assert_eq!(
        commands[0],
        format!("{DB} --project-id {OP} --workspace=team-b")
    );
    assert!(text.contains("Create or update a binding"));
    assert!(text.contains(&format!("nrz db users {DB} --branch-id")));
    assert!(text.contains("Approval may be required"));
    assert!(text.contains("--user-id <role-id>"));
    assert!(
        text.contains("Shared primary password")
            && text.contains("main (main) (shared primary password)")
    );
    let args: Vec<_> = ["db", "config"]
        .into_iter()
        .chain(commands[1].split_ascii_whitespace())
        .collect();
    invoke(&args);
    let raw = invoke(&["db", "targets", DB, "--project-id", OP, "--token", SECRET]);
    assert!(raw.contains(&format!("--provider-branch-id {BRANCH}")));
    assert!(!raw.lines().any(|line| line.trim().starts_with("nrz ")));
    assert!(!raw.contains("--workspace"));
    assert_eq!(
        *seen.lock().unwrap(),
        [Method::GET, Method::PATCH, Method::GET]
    );
}

#[test]
fn targets_resume_the_same_project_read_and_accept_an_empty_catalog_without_owner() {
    review_catalog_read(
        format!("/v1/kaiki/databases/{DB}/attachment-targets"),
        &format!("?projectIds={OP}"),
        &["targets", DB, "--project-id", OP],
        json!({"database":{"id":DB}, "services":[], "consumerEnvironments":[],
            "ownerEnvironments":[], "nativeBranchChoices":[]}),
        json!({"databaseId":DB,"projectId":OP,"targets":[]}),
    );
}

#[test]
fn users_resume_the_exact_branch_read_and_project_only_role_metadata() {
    let user = json!({"id":KEY,"login":"reader","profile":"READ_ONLY","connection_limit":null,
        "settings":{},"generation":"1","disabled":false,"can_rotate":true,"password_available":true});
    let mut response = json!({"users":[user],"pending":false,"password":SECRET});
    response["users"][0]["password"] = json!(SECRET);
    review_catalog_read(
        format!("/v1/kaiki/databases/{DB}/branches/branch-123/users"),
        "",
        &["users", DB, "--branch-id", "branch-123"],
        response,
        json!({"users":[user],"pending":false}),
    );
}

#[test]
fn branch_users_show_separate_role_commands_only_for_usable_logins() {
    let path = format!("/v1/kaiki/databases/{DB}/branches/{BRANCH}/users");
    let app=Router::new().route(&path, axum::routing::get(|| async {
        let role=|id:&str,profile:&str,disabled:bool,available:bool|json!({
            "id":id,"login":"reader","profile":profile,"connection_limit":null,
            "settings":{},"generation":"1","disabled":disabled,"can_rotate":true,
            "password_available":available,"password":SECRET
        });
        Json(json!({"pending":true,"users":[role(DB,"PRIMARY",false,true),
            role(BRANCH,"READ_ONLY",true,true),role(OP,"READ_WRITE",false,false),role(KEY,"CUSTOM",false,true)]}))
    }));
    let api = support::api_mock::spawn(app);
    let output = run(&api, &["users", DB, "--branch-id", BRANCH], "--human");
    assert!(output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("Role changes are pending"));
    assert!(text.contains("PRIMARY · --primary-role"));
    assert!(text.contains("READ_ONLY · disabled"));
    assert!(text.contains("READ_WRITE · password unavailable"));
    assert!(text.contains(&format!("CUSTOM · --user-id {KEY}")));
    assert_eq!(text.matches("--user-id").count(), 1);
}

fn review_catalog_read(
    path: String,
    query: &str,
    command: &[&str],
    response: Value,
    expected: Value,
) {
    for mode in ["resume", "wait", "changed"] {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let recorded = calls.clone();
        let path = path.clone();
        let uri_with_query = format!("{path}{query}");
        let reply = response.clone();
        let app = Router::new().fallback(move |method: Method, uri: Uri, headers: HeaderMap| {
            let recorded = recorded.clone();
            let path=path.clone();
            let uri_with_query=uri_with_query.clone();
            let reply=reply.clone();
            async move {
                assert_eq!(method, Method::GET);
                let mut observed = recorded.lock().unwrap();
                observed.push(uri.clone());
                if uri.path() == format!("/v1/access/approvals/{KEY}") {
                    assert!(!headers.contains_key("x-access-request-id"));
                    if mode == "resume" && observed.len() == 2 {
                        return (StatusCode::FORBIDDEN, Json(json!({"error":"polling unavailable"})));
                    }
                    let digest = if mode == "changed" { "b" } else { "a" }.repeat(64);
                    return (StatusCode::OK, Json(json!({
                        "id":KEY,"command":format!("GET {path}"),"status":"approved",
                        "digest":digest,"expiresAt":"2099-01-01T00:00:00Z"
                    })));
                }
                assert_eq!(uri.to_string(), uri_with_query);
                if observed.len() == 1 {
                    return (StatusCode::CONFLICT, Json(json!({
                        "code":"CONFLICT","message":"approval",
                        "details":{"reason":"APPROVAL_REQUIRED","requestId":KEY,"digest":"a".repeat(64)}
                    })));
                }
                assert_eq!(headers["x-access-request-id"], KEY);
                (StatusCode::OK, Json(reply))
            }
        });
        let api = support::api_mock::spawn(app);
        let mut args = command.to_vec();
        let first = run(&api, &args, "--json");
        let messages = std::str::from_utf8(&first.stderr).unwrap();
        let notice: Value = messages
            .lines()
            .filter_map(|line| line.strip_prefix('\x1e'))
            .map(|record| serde_json::from_str::<Value>(record).unwrap())
            .find(|event| event["details"]["reason"] == "APPROVAL_REQUIRED")
            .expect("the waiting status must include a resumable request");
        assert_eq!(notice["details"]["requestId"], KEY);
        assert_eq!(notice["details"]["digest"], "a".repeat(64));
        let output = match mode {
            "changed" => {
                assert_eq!(first.status.code(), Some(1));
                assert!(
                    stdout_json(&first)["error"]
                        .as_str()
                        .unwrap()
                        .contains("Approval identity changed")
                );
                assert_eq!(calls.lock().unwrap().len(), 2);
                continue;
            }
            "resume" => {
                assert_eq!(first.status.code(), Some(1));
                let error = stdout_json(&first);
                assert!(error["error"].as_str().unwrap().contains("403 HTTP_403"));
                assert!(
                    error["error"]
                        .as_str()
                        .unwrap()
                        .contains("polling unavailable")
                );
                assert_eq!(calls.lock().unwrap().len(), 2);
                args.extend([
                    "--access-request-id",
                    notice["details"]["requestId"].as_str().unwrap(),
                ]);
                run(&api, &args, "--json")
            }
            _ => first,
        };
        assert!(output.status.success(), "{output:?}");
        assert_eq!(stdout_json(&output), expected);
        let observed = calls.lock().unwrap();
        assert_eq!(observed.len(), if mode == "resume" { 4 } else { 3 });
        assert_eq!(observed.first(), observed.last());
    }
}

#[test]
fn product_and_binding_filters_use_the_same_uuid_as_the_api() {
    let product = OP.parse::<uuid::Uuid>().unwrap();
    let binding = nrz_api::Database200ResponseDatumProjectAttachment {
        project_id: product,
        managed_database_id: DB.parse().unwrap(),
        service_id: KEY.parse().unwrap(),
        ..Default::default()
    };
    let list = nrz_api::Database200Response {
        data: vec![
            nrz_api::Database200ResponseDatum {
                product_id: Some(product),
                id: BRANCH.parse().unwrap(),
                db_name: "owner".into(),
                ..Default::default()
            },
            nrz_api::Database200ResponseDatum {
                id: DB.parse().unwrap(),
                db_name: "attached".into(),
                project_attachments: vec![binding.clone()],
                ..Default::default()
            },
            nrz_api::Database200ResponseDatum {
                product_id: Some(KEY.parse().unwrap()),
                id: KEY.parse().unwrap(),
                db_name: "other".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let detail = nrz_api::Database200Response3 {
        id: DB.parse().unwrap(),
        db_name: "attached".into(),
        project_attachments: vec![binding.clone()],
        ..Default::default()
    };
    let app = Router::new()
        .route(
            "/v1/kaiki/databases/",
            axum::routing::get(
                move |axum::extract::Query(query): axum::extract::Query<
                    std::collections::BTreeMap<String, String>,
                >| {
                    let list = list.clone();
                    async move {
                        assert_eq!(query["projectId"], OP);
                        Json(list)
                    }
                },
            ),
        )
        .route(
            &format!("/v1/kaiki/databases/{DB}"),
            axum::routing::get(move || async move { Json(detail) }),
        );
    let api = support::api_mock::spawn(app);
    for id in [OP.to_uppercase(), product.simple().to_string()] {
        let invoke = |args: &[&str]| {
            let mut args = args.to_vec();
            args.extend(["--project-id", id.as_str()]);
            let output = run(&api, &args, "--json");
            assert!(output.status.success(), "{args:?} {output:?}");
            stdout_json(&output)
        };
        let page = invoke(&["list"]);
        assert_eq!(page["data"].as_array().unwrap().len(), 2);
        assert_eq!(page["data"][0]["id"], BRANCH);
        assert_eq!(page["data"][1]["id"], DB);
        assert_eq!(invoke(&["info", "attached"])["id"], DB);
        assert_eq!(invoke(&["config", DB]), json!({"bindings":[binding]}));
    }
    let hidden = run(&api, &["config", DB, "--project-id", KEY], "--human");
    assert!(hidden.status.success(), "{hidden:?}");
    assert!(String::from_utf8_lossy(&hidden.stderr).contains("No visible Service bindings"));
}

#[test]
fn database_list_preserves_continuation_and_filters() {
    let cursor = format!("1780000000000000:{DB}");
    let (api, calls) = fixture(
        200,
        json!({"data":[],"next":cursor,"computeMaxCu":null,"autoscaleLimitCu":0.0,"allowedCuSizes":[],"autoscaleCuSizes":[],"autoscaleMaxCu":null,"computeShapes":[],"defaultPgVersion":null,"plan":null,"supportedPgVersions":[],"capabilitiesUnavailable":true,"suspendTimeoutCapability":null,"capacityClasses":[],"capacityGeneratedAt":null,"capacityStatusUnavailable":true}),
    );
    let output = run(
        &api,
        &[
            "list",
            "--limit",
            "7",
            "--search",
            "test",
            "--project-id",
            OP,
            "--cursor",
            &cursor,
        ],
        "--json",
    );
    assert!(output.status.success(), "{output:?}");
    let body: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(body["next"], cursor);
    let request = calls.lock().unwrap()[0].1.clone();
    let url = url::Url::parse(&format!("https://example.test{request}")).unwrap();
    let query = url
        .query_pairs()
        .collect::<std::collections::HashMap<_, _>>();
    assert_eq!(query["projectId"], OP);
    assert_eq!(query["search"], "test");
    assert_eq!(query["cursor"], cursor);
    assert_eq!(query["limit"], "7");
}

#[test]
fn shared_login_identifies_the_exact_branch_and_warns_before_printing_the_uri() {
    let details = nrz_api::Database200Response3 {
        id: DB.parse().unwrap(),
        main_branch_family_credential: Some(true),
        ..Default::default()
    };
    let branch = nrz_api::ManagedDatabaseBranchListItem {
        id: BRANCH.into(),
        name: "preview".into(),
        family_credential: Some(true),
        ..Default::default()
    };
    let address = "postgres://dev@db.example/app?sslmode=require";
    let connection = nrz_api::Connection200Response {
        family_credential: Some(true),
        connection_uri: address.to_string(),
        ..Default::default()
    };
    for (args, mut payload, pointer) in [
        (
            vec!["info", DB],
            json!(details),
            "/mainBranchFamilyCredential",
        ),
        (
            vec!["branches", "--database", DB],
            json!([branch]),
            "/data/0/familyCredential",
        ),
        (
            vec!["connection", DB],
            json!(connection),
            "/familyCredential",
        ),
    ] {
        let (api, calls) = fixture(200, payload.clone());
        let output = run(&api, &args, "--json");
        assert!(output.status.success(), "{output:?}");
        let result = stdout_json(&output);
        assert_eq!(result.pointer(pointer), Some(&Value::Bool(true)));
        let human = run(&api, &args, "--human");
        assert!(human.status.success(), "{human:?}");
        let message = String::from_utf8_lossy(&human.stderr);
        assert!(message.contains("Shared primary password") && message.contains("--user-id"));
        assert!(!message.contains(address));
        if args[0] == "connection" {
            assert_eq!(
                result,
                json!({"connectionUri":address,"familyCredential":true})
            );
            assert_eq!(
                String::from_utf8(human.stdout).unwrap(),
                format!("{address}\n")
            );
        }
        assert_eq!(calls.lock().unwrap().len(), 2);

        let item = if payload.is_array() {
            &mut payload[0]
        } else {
            &mut payload
        };
        let flag = pointer.rsplit('/').next().unwrap();
        assert_eq!(
            item.as_object_mut().unwrap().remove(flag),
            Some(json!(true))
        );
        let (api, _) = fixture(200, payload);
        let output = run(&api, &args, "--json");
        assert!(output.status.success(), "{output:?}");
        assert!(stdout_json(&output).pointer(pointer).is_none());
        let human = run(&api, &args, "--human");
        assert!(human.status.success(), "{human:?}");
        let message = String::from_utf8_lossy(&human.stderr).to_lowercase();
        assert!(!message.contains("shared primary password"));
        assert!(!message.contains(address));
    }
}

#[test]
fn additional_login_selects_the_same_user_on_main_and_both_branch_commands() {
    let address = "postgres://report@db.example/app?sslmode=require";
    let response = nrz_api::Connection200Response {
        family_credential: None,
        connection_uri: address.into(),
        ..Default::default()
    };
    let (api, calls) = fixture(200, json!(response));
    for args in [
        vec!["connection", DB, "--user-id", OP],
        vec!["connection", DB, "--branch", BRANCH, "--user-id", OP],
        vec![
            "branches",
            "--database",
            DB,
            "connection",
            BRANCH,
            "--user-id",
            OP,
        ],
        vec!["connection", DB, "--branch-id", "br-live", "--user-id", OP],
        vec![
            "branches",
            "connection",
            "--database",
            DB,
            "--branch-id",
            "br-live",
            "--user-id",
            OP,
        ],
    ] {
        let output = run(&api, &args, "--json");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(stdout_json(&output), json!({"connectionUri":address}));
    }
    let base = format!("/v1/kaiki/databases/{DB}");
    let branch = format!("{base}/branches/{BRANCH}/connection?user_id={OP}");
    let provider = format!("{base}/branches/br-live/connection?user_id={OP}");
    assert_eq!(
        *calls.lock().unwrap(),
        vec![
            (
                "GET".to_owned(),
                format!("{base}/connection?user_id={OP}"),
                None
            ),
            ("GET".to_owned(), branch.clone(), None),
            ("GET".to_owned(), branch, None),
            ("GET".to_owned(), provider.clone(), None),
            ("GET".to_owned(), provider, None)
        ]
    );
}

#[test]
fn explicit_provider_branch_deletion_needs_no_list_and_checks_the_receipt() {
    for returned in ["br-live", "br-other"] {
        let mut operation = receipt("branch.delete", "pending");
        operation["result"]["branchId"] = json!(returned);
        let (api, calls) = fixture(202, operation);
        let output = run(
            &api,
            &[
                "branches",
                "delete",
                "--database",
                DB,
                "--branch-id",
                "br-live",
            ],
            "--json",
        );
        assert_eq!(output.status.success(), returned == "br-live", "{output:?}");
        if returned == "br-live" {
            assert_eq!(stdout_json(&output)["result"]["branchId"], "br-live");
        } else {
            assert!(
                stdout_json(&output)["error"]
                    .as_str()
                    .unwrap()
                    .contains("another branch")
            );
        }
        assert_eq!(
            *calls.lock().unwrap(),
            vec![(
                "DELETE".to_owned(),
                format!("/v1/kaiki/databases/{DB}/branches/br-live"),
                None
            )]
        );
    }
}

#[test]
fn conflicting_or_missing_branch_identifiers_are_rejected_before_io() {
    let (api, calls) = fixture(200, json!({}));
    for args in [
        vec![
            "connection",
            DB,
            "--branch",
            "foo",
            "--branch-id",
            "br-live",
        ],
        vec!["connection", DB, "--branch-id", ""],
        vec!["branches", "delete", "foo", "--branch-id", "br-live"],
        vec!["branches", "connection", "foo", "--branch-id", "br-live"],
        vec!["branches", "connection"],
        vec!["branches", "delete"],
    ] {
        let output = run(&api, &args, "--json");
        assert_eq!(output.status.code(), Some(2), "{args:?} {output:?}");
    }
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn branch_only_visibility_preserves_redacted_main_compute_in_lists_and_details() {
    let list = nrz_api::Database200Response {
        data: vec![nrz_api::Database200ResponseDatum {
            id: DB.parse().unwrap(),
            db_name: "branch-only".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let detail = nrz_api::Database200Response3 {
        id: DB.parse().unwrap(),
        db_name: "branch-only".into(),
        ..Default::default()
    };
    for (args, response, pointer) in [
        (vec!["list"], json!(list), "/data/0/cuSize"),
        (vec!["info", DB], json!(detail), "/cuSize"),
    ] {
        let (api, _) = fixture(200, response);
        let output = run(&api, &args, "--json");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(stdout_json(&output).pointer(pointer), Some(&Value::Null));
        let output = run(&api, &args, "--human");
        assert!(output.status.success(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        let line = stderr
            .lines()
            .find(|line| line.contains("branch-only"))
            .unwrap();
        assert!(!line.contains("CU,"));
        assert!(!stderr.contains("CU size:"));
    }
}

#[test]
fn interrupted_creation_recovers_the_original_uuidv7_without_local_state() {
    for (args, kind) in [
        (
            vec!["create", "--name", "primary", "--wait"],
            "database.create",
        ),
        (
            vec!["branches", "create", "preview", "--database", DB],
            "branch.create",
        ),
    ] {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let observed = calls.clone();
        let app = Router::new().fallback(
            move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
                let observed = observed.clone();
                async move {
                    assert_eq!(headers["X-API-Key"], "db-fixture-token");
                    let mut posts = observed.lock().unwrap();
                    if method == Method::GET {
                        let (id, command, _, _) = &posts[0];
                        if uri.path() == format!("/v1/access/approvals/{id}") {
                            return (
                                StatusCode::OK,
                                Json(json!({"id":id,"command":command,"status":"approved"})),
                            );
                        }
                        assert_eq!(
                            uri.path(),
                            format!("/v1/kaiki/databases/{DB}/operations/{OP}")
                        );
                        assert!(!headers.contains_key("Idempotency-Key"));
                        assert!(!headers.contains_key("x-access-request-id"));
                        assert!(!headers.contains_key("x-access-command"));
                        return (StatusCode::OK, Json(receipt(kind, "succeeded")));
                    }
                    assert_eq!(method, Method::POST);
                    let uuid = |name: &str| {
                        headers[name]
                            .to_str()
                            .unwrap()
                            .parse::<uuid::Uuid>()
                            .unwrap()
                    };
                    posts.push((
                        uuid("X-Access-Request-Id"),
                        format!("POST {}", uri.path()),
                        uuid("Idempotency-Key"),
                        body,
                    ));
                    if posts.len() == 1 {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(json!({"error":"interrupted"})),
                        );
                    }
                    if kind == "database.create" {
                        (StatusCode::ACCEPTED, Json(receipt(kind, "pending")))
                    } else {
                        (StatusCode::OK, Json(receipt(kind, "succeeded")))
                    }
                }
            },
        );
        let api = support::api_mock::spawn(app);
        assert!(!run(&api, &args, "--json").status.success());
        let (id, _, key, _) = calls.lock().unwrap()[0].clone();
        assert_ne!(id, key);
        assert_eq!(id.get_version_num(), 7);
        assert_eq!(key.get_version_num(), 7);
        let id = id.to_string();
        let mut retry = args.clone();
        retry.extend(["--access-request-id", &id]);
        let output = run(&api, &retry, "--json");
        assert!(output.status.success(), "{output:?}");
        assert_eq!(stdout_json(&output)["status"], "succeeded");
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], calls[1]);
    }
}

#[test]
fn human_sql_warns_only_when_rows_were_truncated() {
    for (sql, columns, rows, count, truncated) in [
        ("SELECT 1 AS id", json!(["id"]), json!([[1]]), 1, false),
        ("SELECT id FROM items", json!(["id"]), json!([[1]]), 2, true),
        (
            "UPDATE items SET active = true",
            json!([]),
            json!([]),
            2,
            false,
        ),
    ] {
        let (api, calls) = fixture(
            200,
            json!({
                "columns":columns, "rows":rows, "rowCount":count, "durationMs":1
            }),
        );
        let output = run(
            &api,
            &["query", "--database", DB, "--branch-id", BRANCH, sql],
            "--human",
        );
        assert!(output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty());
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains(&format!("({count} row(s))")));
        assert_eq!(text.contains("Showing "), truncated, "{text}");
        if truncated {
            assert!(text.contains("Showing 1 of 2 rows (Kaiki result limit)."));
        }
        assert_eq!(calls.lock().unwrap().len(), 1);
    }
}

#[test]
fn schema_returns_tables_through_a_single_sql_request() {
    let tables = json!([{"name":"items","columns":[{"name":"id","type":"integer","nullable":false,"default":"1"}]}]);
    let (api, calls) = fixture(
        200,
        json!({
            "columns":["tables"], "rows":[[tables.to_string()]], "rowCount":1, "durationMs":1
        }),
    );
    let output = run(&api, &["schema", DB, "--branch-id", BRANCH], "--json");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), json!({"tables":tables}));
    assert_eq!(
        *calls.lock().unwrap(),
        vec![(
            "POST".into(),
            format!("/v1/kaiki/databases/{DB}/query"),
            None
        )]
    );
}

#[test]
fn database_lookup_reads_until_selection_or_ambiguity_is_certain() {
    let database = |id, name: &str, injected: bool| nrz_api::Database200ResponseDatum {
        id,
        db_name: name.into(),
        project_attachments: vec![nrz_api::Database200ResponseDatumProjectAttachment {
            managed_database_id: id,
            project_id: OP.parse().unwrap(),
            service_id: uuid::Uuid::now_v7(),
            auto_inject_db_url: injected,
            ..Default::default()
        }],
        ..Default::default()
    };
    let project = &["info", "--project-id", OP][..];
    let named = &["info", "primary", "--project-id", OP][..];
    let passive = &[("primary-backup", false), ("primary-dev", false)][..];
    // Two passive matches may still yield to a binding on a later page.
    for (args, rows, pages, success) in [
        (project, passive, 2, true),
        (named, passive, 2, true),
        (
            &["info"],
            &[("a", false), ("b", false), ("c", false)],
            1,
            false,
        ),
        (named, &[("primary", true), ("primary", false)], 1, false),
        (project, &[("a", true), ("b", true)], 1, false),
        (project, &[("a", true), ("b", false)], 2, false),
    ] {
        let first: Vec<_> = rows
            .iter()
            .map(|&(name, injected)| database(uuid::Uuid::now_v7(), name, injected))
            .collect();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let observed = calls.clone();
        let cursor = format!("1780000000000000:{}", first.last().unwrap().id);
        let responses = [
            json!(nrz_api::Database200Response {
                data: first,
                next: Some(Some(cursor.clone())),
                ..Default::default()
            }),
            json!(nrz_api::Database200Response {
                data: vec![database(DB.parse().unwrap(), "primary", true)],
                ..Default::default()
            }),
            json!(nrz_api::Database200Response3 {
                id: DB.parse().unwrap(),
                db_name: "primary".into(),
                ..Default::default()
            }),
        ];
        let app = Router::new().fallback(move |method: Method, uri: Uri| {
            let mut observed = observed.lock().unwrap();
            let response = responses[observed.len()].clone();
            observed.push((method, uri));
            async move { Json(response) }
        });
        let api = support::api_mock::spawn(app);
        let output = run(&api, args, "--json");
        assert_eq!(output.status.success(), success, "{args:?} {output:?}");
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), pages + usize::from(success), "{calls:?}");
        for (index, (method, uri)) in calls.iter().take(pages).enumerate() {
            assert_eq!(method, Method::GET);
            assert_eq!(uri.path(), "/v1/kaiki/databases/");
            let url = url::Url::parse(&format!("https://example.test{uri}")).unwrap();
            let query = url
                .query_pairs()
                .collect::<std::collections::HashMap<_, _>>();
            assert_eq!(
                query.get("cursor").map(|v| v.as_ref()),
                (index == 1).then_some(cursor.as_str())
            );
            assert_eq!(
                query.get("projectId").map(|v| v.as_ref()),
                args.contains(&OP).then_some(OP)
            );
            assert_eq!(
                query.get("search").map(|v| v.as_ref()),
                args.contains(&"primary").then_some("primary")
            );
        }
        if success {
            assert_eq!(calls[pages].0, Method::GET);
            assert_eq!(calls[pages].1.path(), format!("/v1/kaiki/databases/{DB}"));
            assert_eq!(stdout_json(&output)["id"], DB);
        } else {
            assert!(
                stdout_json(&output)["error"]
                    .as_str()
                    .unwrap()
                    .contains("multiple databases match"),
                "{output:?}"
            );
        }
    }
}
