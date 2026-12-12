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
            "role": "MEMBER",
            "customRoleId": null,
            "permissions": [],
            "createdAt": "2026-12-01T10:00:00Z",
            "lifecycleCapabilities": {
                "deleteWorkspace": denied,
                "transferOwnership": denied,
                "transferResources": denied,
                "requestEnterprise": { "allowed": false, "reason": null }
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
