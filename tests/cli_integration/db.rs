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
                    return Json(json!({
                        "database":{"id":DB,"ownerProductId":OP,"mainBranchId":BRANCH},
                        "services":[{"serviceId":KEY,"serviceName":"api","productId":OP,"productName":"app"}],
                        "consumerEnvironments":[{"productId":OP,"productEnvironmentId":KEY,"workspaceEnvironmentId":OP,"name":"prod","type":"PRODUCTION"}],
                        "ownerEnvironments":[{"productEnvironmentId":KEY,"workspaceEnvironmentId":OP,"name":"prod","type":"PRODUCTION"}],
                        "nativeBranchChoices":[{"id":BRANCH,"name":"main","canAttach":true,"productEnvironmentId":KEY,"ownerProductEnvironmentId":KEY}]
                    }));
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
