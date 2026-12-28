use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::get,
};

const TOKEN: &str = "scoped-token";
const WORKSPACE: &str = "engineering";

fn token_api(
    token: &'static str,
    workspace_status: StatusCode,
    workspace_result: serde_json::Value,
) -> String {
    let app = Router::new()
        .route(
            "/v1/user",
            get(move |headers: HeaderMap| async move {
                assert_eq!(headers["x-api-key"], token);
                Json(json!({
                    "id": "00000000-0000-0000-0000-000000000001",
                    "email": "user@example.test",
                    "name": "User",
                    "username": null
                }))
            }),
        )
        .route(
            "/v1/workspaces/",
            get(move |headers: HeaderMap| {
                let result = workspace_result.clone();
                async move {
                    assert_eq!(headers["x-api-key"], token);
                    (workspace_status, Json(result))
                }
            }),
        );
    support::api_mock::spawn(app)
}

fn token_login(home: &std::path::Path, api: &str, token: &str) -> std::process::Output {
    nrz()
        .current_dir(home)
        .env("XDG_CONFIG_HOME", home)
        .env("APPDATA", home)
        .env("NRZ_API_URL", api)
        .args(["--json", "--token", token, "login"])
        .output()
        .unwrap()
}

fn write_legacy_context(home: &std::path::Path) -> std::path::PathBuf {
    let config_file = home.join("nrz/config.json");
    fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    fs::write(
        &config_file,
        json!({
            "workspaces": {
                "personal": { "token": "old-token", "name": "Legacy token" }
            },
            "default_workspace": "personal"
        })
        .to_string(),
    )
    .unwrap();
    config_file
}

pub(super) fn workspace_page(slug: &str) -> serde_json::Value {
    let denied = json!({ "allowed": false, "reason": "NOT_OWNER" });
    json!({
        "workspaces": [{
            "id": "00000000-0000-0000-0000-000000000002",
            "slug": slug,
            "name": "Engineering",
            "image": "",
            "isStarter": false,
            "require2Fa": false,
            "owner": false,
            "navigationPermissions": [],
            "permissions": [],
            "createdAt": "2026-12-01T10:00:00Z",
            "lifecycleCapabilities": {
                "deleteWorkspace": denied,
                "transferOwnership": denied,
                "transferResources": denied
            }
        }],
        "hasMore": false,
        "nextCursor": null
    })
}

#[test]
fn import_token_uses_workspace_slug_and_preserves_a_legacy_context() {
    let home = tempfile::tempdir().unwrap();
    let config_file = write_legacy_context(home.path());
    let api = token_api(TOKEN, StatusCode::OK, workspace_page(WORKSPACE));
    let output = token_login(home.path(), &api, TOKEN);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        stdout_json(&output),
        json!({ "email": "user@example.test", "name": "User" })
    );
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(config_file).unwrap()).unwrap();
    assert_eq!(
        config["workspaces"][WORKSPACE],
        json!({ "token": TOKEN, "name": "Engineering" })
    );
    assert_eq!(config["workspaces"]["personal"]["token"], "old-token");
    assert_eq!(config["default_workspace"], "personal");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nrz workspace switch engineering"),
        "{stderr}"
    );
}

#[test]
fn import_token_repoints_legacy_default_and_logout_clears_the_shared_credential() {
    let home = tempfile::tempdir().unwrap();
    let config_file = write_legacy_context(home.path());
    let api = token_api("old-token", StatusCode::OK, workspace_page(WORKSPACE));
    let output = token_login(home.path(), &api, "old-token");
    assert!(output.status.success(), "{output:?}");
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(&config_file).unwrap()).unwrap();
    assert_eq!(config["workspaces"][WORKSPACE]["token"], "old-token");
    assert_eq!(config["workspaces"]["personal"]["token"], "old-token");
    assert_eq!(config["default_workspace"], WORKSPACE);
    assert!(!String::from_utf8_lossy(&output.stderr).contains("nrz workspace switch"));

    let command = |name| {
        nrz()
            .current_dir(home.path())
            .env("XDG_CONFIG_HOME", home.path())
            .env("APPDATA", home.path())
            .env("NRZ_API_URL", &api)
            .args(["--json", name])
            .output()
            .unwrap()
    };
    let logout = command("logout");
    assert!(logout.status.success(), "{logout:?}");
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(config_file).unwrap()).unwrap();
    assert_eq!(config["workspaces"], json!({}));
    assert!(!command("whoami").status.success());
}

#[test]
fn import_token_preserves_an_implicit_unverified_personal_default() {
    let home = tempfile::tempdir().unwrap();
    let config_file = write_legacy_context(home.path());
    let mut config: serde_json::Value =
        serde_json::from_slice(&fs::read(&config_file).unwrap()).unwrap();
    config.as_object_mut().unwrap().remove("default_workspace");
    fs::write(&config_file, config.to_string()).unwrap();
    let api = token_api(TOKEN, StatusCode::OK, workspace_page(WORKSPACE));

    let output = token_login(home.path(), &api, TOKEN);
    assert!(output.status.success(), "{output:?}");
    let config: serde_json::Value =
        serde_json::from_slice(&fs::read(config_file).unwrap()).unwrap();
    assert_eq!(config["default_workspace"], "personal");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("nrz workspace switch engineering"),
        "{stderr}"
    );
}

#[test]
fn import_token_does_not_replace_a_legacy_personal_alias() {
    let home = tempfile::tempdir().unwrap();
    let config_file = write_legacy_context(home.path());
    let original = fs::read(&config_file).unwrap();
    let api = token_api(TOKEN, StatusCode::OK, workspace_page("personal"));

    let output = token_login(home.path(), &api, TOKEN);
    assert_eq!(output.status.code(), Some(1));
    let failure = stdout_json(&output);
    let message = failure["error"].as_str().unwrap();
    assert!(
        message.contains("nrz logout --workspace personal"),
        "{message}"
    );
    assert!(
        message.contains("Use `--token` on individual commands"),
        "{message}"
    );
    assert_eq!(fs::read(config_file).unwrap(), original);
}

#[test]
fn import_token_rotates_credentials_for_a_known_personal_workspace() {
    let home = tempfile::tempdir().unwrap();
    for token in [TOKEN, "rotated-token"] {
        let api = token_api(token, StatusCode::OK, workspace_page("personal"));
        let output = token_login(home.path(), &api, token);
        assert!(output.status.success(), "{output:?}");
        let config: serde_json::Value =
            serde_json::from_slice(&fs::read(home.path().join("nrz/config.json")).unwrap())
                .unwrap();
        assert_eq!(config["workspaces"]["personal"]["token"], token);
        assert_eq!(
            config["workspaces"]["personal"]["verified_personal_slug"],
            true
        );
        assert_eq!(config["default_workspace"], "personal");
    }
}

#[test]
fn import_token_without_workspace_access_explains_the_next_step() {
    let home = tempfile::tempdir().unwrap();
    let api = token_api(
        TOKEN,
        StatusCode::FORBIDDEN,
        json!({ "code": "FORBIDDEN", "message": "No workspace access" }),
    );

    let output = token_login(home.path(), &api, TOKEN);
    assert_eq!(output.status.code(), Some(1));
    let failure = stdout_json(&output);
    let message = failure["error"].as_str().unwrap();
    assert!(message.contains("Create or join a workspace"), "{message}");
    assert!(!home.path().join("nrz/config.json").exists());
}

#[test]
fn import_token_preserves_workspace_two_factor_setup_error() {
    let home = tempfile::tempdir().unwrap();
    let api = token_api(
        TOKEN,
        StatusCode::FORBIDDEN,
        json!({
            "code": "TWO_FACTOR_SETUP_REQUIRED",
            "message": "Workspace requires 2FA — please enable it in account settings"
        }),
    );

    let output = token_login(home.path(), &api, TOKEN);
    assert_eq!(output.status.code(), Some(1));
    let failure = stdout_json(&output);
    let message = failure["error"].as_str().unwrap();
    assert!(
        message.contains("please enable it in account settings"),
        "{message}"
    );
    assert!(!message.contains("Create or join a workspace"), "{message}");
    assert!(!home.path().join("nrz/config.json").exists());
}

#[test]
fn device_login_distinguishes_the_default_choice_from_explicit_key_limits() {
    for (flags, policy) in [
        (vec![], json!({})),
        (vec!["--full"], json!({"preset": "full"})),
        (
            vec!["--preset", "read-only"],
            json!({"preset": "read-only"}),
        ),
        (vec!["--preset", "deploy"], json!({"preset": "deploy"})),
    ] {
        let home = tempfile::tempdir().unwrap();
        let output = nrz()
            .current_dir(home.path())
            .env("XDG_CONFIG_HOME", home.path())
            .env("APPDATA", home.path())
            .env_remove("NRZ_TOKEN")
            .env_remove("NRZ_TOKEN_FILE")
            .env("NRZ_API_URL", fixtures::spawn_device_flow_mock(policy))
            .args(["--json", "login"])
            .args(&flags)
            .output()
            .unwrap();
        assert!(output.status.success(), "{flags:?} {output:?}");
        let result = stdout_json(&output);
        assert_eq!(result["workspace_slug"], "test-workspace");
        assert!(result["expires_in"].is_null());
        for stream in [&output.stdout, &output.stderr] {
            assert!(!String::from_utf8_lossy(stream).contains("access-token"));
        }
    }
}

const REQUEST: &str = "0199a5b8-3333-7fae-9c5f-59d6e85df703";
const DATABASE: &str = "0199a5b8-3333-7fae-9c5f-59d6e85df704";

fn check_read(vote: serde_json::Value, resume: bool, expected_reads: usize, error: &str) {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let reads = Arc::new(AtomicUsize::new(0));
    let calls = reads.clone();
    let path = format!("/v1/kaiki/databases/{DATABASE}");
    let command = format!("GET {path}");
    let decision = get(move |headers: HeaderMap| async move {
        assert_eq!(headers["x-api-key"], TOKEN);
        assert!(!headers.contains_key("x-access-request-id"));
        assert!(!headers.contains_key("x-access-command"));
        Json(vote)
    });
    let database = get(move |headers: HeaderMap| async move {
        let first = calls.fetch_add(1, Ordering::SeqCst) == 0;
        assert_eq!(headers["x-api-key"], TOKEN);
        if !resume && first {
            assert!(!headers.contains_key("x-access-request-id"));
            assert!(!headers.contains_key("x-access-command"));
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "code": "CONFLICT", "message": "Approval",
                    "details": {
                        "reason": "APPROVAL_REQUIRED", "requestId": REQUEST, "digest": "a".repeat(64)
                    }
                })),
            );
        }
        assert_eq!(headers["x-access-request-id"], REQUEST);
        if resume {
            assert_eq!(headers["x-access-command"], command);
        } else {
            assert!(!headers.contains_key("x-access-command"));
        }
        // An approved operation still needs current resource access.
        (
            StatusCode::FORBIDDEN,
            Json(json!({"code": "FORBIDDEN", "message": "Database access revoked"})),
        )
    });
    let server = Router::new()
        .route(&format!("/v1/access/approvals/{REQUEST}"), decision)
        .route(&path, database);
    let home = tempfile::tempdir().unwrap();
    let mut cli = nrz();
    cli.current_dir(home.path())
        .env("XDG_CONFIG_HOME", home.path())
        .env("NRZ_API_URL", support::api_mock::spawn(server))
        .env_remove("NRZ_TOKEN_FILE")
        .timeout(std::time::Duration::from_secs(15))
        .args(["--json", "--token", TOKEN]);
    if resume {
        cli.args(["--access-request-id", REQUEST]);
    }
    let output = cli.args(["db", "info", DATABASE]).output().unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(reads.load(Ordering::SeqCst), expected_reads, "{output:?}");
    let result = stdout_json(&output);
    assert!(
        result["error"].as_str().unwrap().contains(error),
        "{output:?}"
    );
    let logs = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        logs.matches("APPROVAL_REQUIRED").count(),
        usize::from(!resume)
    );
    assert!(!logs.contains("Build deadline"));
    assert!(!logs.contains(TOKEN));
}

fn read_vote(status: &str) -> serde_json::Value {
    json!({
        "id": REQUEST, "digest": "a".repeat(64),
        "status": status, "command": format!("GET /v1/kaiki/databases/{DATABASE}"),
        "expiresAt": (chrono::Utc::now() + chrono::Duration::minutes(5)).to_rfc3339(),
    })
}

#[test]
fn resumed_commands_bind_only_to_the_live_requested_operation() {
    for (field, value) in [
        ("id", DATABASE),
        ("status", "cancelled"),
        ("status", "executed"),
        ("command", "GET relative"),
        ("command", "OPTIONS /v1/kaiki/databases"),
    ] {
        let mut vote = read_vote("approved");
        vote[field] = json!(value);
        check_read(vote, true, 0, "Approval request is not available");
    }
    for status in ["approved", "pending"] {
        check_read(read_vote(status), true, 1, "Database access revoked");
    }
}

#[test]
fn approval_polling_honors_the_server_deadline_and_rechecks_live_access_once() {
    for status in ["approved", "pending"] {
        let mut vote = read_vote(status);
        vote["expiresAt"] = json!("2000-01-01T00:00:00Z");
        check_read(vote, false, 1, "deadline passed");
    }
    check_read(read_vote("cancelled"), false, 1, "no longer available");
    check_read(read_vote("approved"), false, 2, "Database access revoked");
}
