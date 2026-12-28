use super::fixtures::*;
use super::*;

#[test]
fn login_requests_scoped_key_without_expiration() {
    let api_url = spawn_device_flow_mock(
        json!({"permissions":["dns.read","dns.records.write","env.copy"], "name":"DNS"}),
    );
    let config_dir = tempfile::tempdir().unwrap();

    let output = nrz()
        .env("NRZ_API_URL", api_url)
        .env("XDG_CONFIG_HOME", config_dir.path())
        .args([
            "login",
            "--allow",
            "dns.read,dns.records.write,env.copy",
            "--name",
            "DNS",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let status = String::from_utf8_lossy(&output.stderr);
    assert!(status.contains("awaiting_authorization"));
    assert!(status.contains("ABCD-EFGH"));
    let result = stdout_json(&output);
    assert_eq!(result["workspace_slug"], "test-workspace");
    assert_eq!(result.get("expires_in"), Some(&serde_json::Value::Null));
    assert!(config_dir.path().join("nrz/config.json").is_file());
}

#[test]
fn projects_list_accepts_null_display_name() {
    let api_url = spawn_nullable_project_mock();
    let output = nrz()
        .env("NRZ_API_URL", api_url)
        .args(["--token", "test-token", "projects", "list"])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["projects"][0]["displayName"], serde_json::Value::Null);
}

#[test]
fn link_uses_project_name_when_display_name_is_null() {
    let api_url = spawn_nullable_project_mock();
    let temp = tempfile::tempdir().unwrap();

    let output = nrz()
        .current_dir(&temp)
        .env("NRZ_API_URL", api_url)
        .args([
            "--token",
            "test-token",
            "link",
            "--project-id",
            "00000000-0000-0000-0000-000000000001",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["project_name"], "internal-name");
    let config = fs::read_to_string(temp.path().join("onreza.toml")).unwrap();
    assert!(config.contains("name = \"internal-name\""), "{config}");
}

#[test]
fn preview_access_creates_bypass_secret_json() {
    let api_url = spawn_preview_access_mock();
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("onreza.toml"),
        "[project]\nid = \"00000000-0000-0000-0000-000000000001\"\n",
    )
    .unwrap();

    let output = nrz()
        .current_dir(&temp)
        .env("NRZ_API_URL", api_url)
        .args([
            "--token",
            "test-token",
            "preview",
            "access",
            "--url",
            "https://preview.onreza.app/docs",
            "--note",
            "agent smoke",
            "--ttl",
            "30m",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["projectId"], "00000000-0000-0000-0000-000000000001");
    assert_eq!(value["secretId"], "00000000-0000-0000-0000-000000000002");
    assert_eq!(value["headerName"], "X-ONREZA-Protection-Bypass");
    assert_eq!(value["headerValue"], "token-value");
    assert_eq!(value["queryName"], "_bypass");
    assert_eq!(value["queryValue"], "token-value");
    assert_eq!(value["expiresAt"], "2026-06-24T17:00:00Z");
    assert_eq!(value["ttlSeconds"], 1800);
    assert_eq!(value["ttlEnforced"], true);
    assert_eq!(
        value["browserUrl"],
        "https://preview.onreza.app/docs?_bypass=token-value"
    );
    assert_eq!(
        value["revokeCommand"],
        "nrz preview revoke --project-id 00000000-0000-0000-0000-000000000001 --secret-id 00000000-0000-0000-0000-000000000002"
    );
}

#[test]
fn preview_revoke_deletes_bypass_secret_json() {
    let api_url = spawn_preview_access_mock();
    let temp = tempfile::tempdir().unwrap();

    let output = nrz()
        .current_dir(&temp)
        .env("NRZ_API_URL", api_url)
        .args([
            "--token",
            "test-token",
            "preview",
            "revoke",
            "--project-id",
            "00000000-0000-0000-0000-000000000001",
            "--secret-id",
            "00000000-0000-0000-0000-000000000002",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["success"], true);
}

#[test]
fn deployment_detail_ignores_an_unrelated_invalid_project_config() {
    const ID: &str = "01234567-0000-0000-0000-000000000001";
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("onreza.toml"), "invalid = [").unwrap();
    let api = support::api_mock::spawn(axum::Router::new().route(
        &format!("/v1/deployments/{ID}/rollout"),
        axum::routing::get(|| async { axum::Json(json!({"rollout":null})) }),
    ));
    let result = nrz()
        .current_dir(&project)
        .env("NRZ_API_URL", api)
        .args(["--token", "test-token", "deployments", "--id", ID, "--json"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(stdout_json(&result)["deploymentId"], ID);
}

#[test]
fn deployments_preserve_platform_rows_in_json_and_render_human_table() {
    use axum::{Json, Router, extract, http::HeaderMap, routing::get};
    let response = json!({
        "deployments": [
            {
                "id": "89abcdef-0000-0000-0000-000000000001",
                "status": "LIVE",
                "isPreview": true,
                "isRollback": false,
                "isActive": true,
                "commitSha": "abc123",
                "branch": "main",
                "url": "https://preview.example.com",
                "createdAt": "2026-10-08T12:00:00Z",
                "deployedAt": "2026-10-08T12:01:00Z",
                "finishedAt": null
            },
            {
                "id": "01234567-0000-0000-0000-000000000002",
                "status": "SMOKE_TESTING",
                "isPreview": false,
                "isRollback": true,
                "isActive": false,
                "commitSha": "def456",
                "branch": "release",
                "url": null,
                "createdAt": "2026-10-08T12:02:00Z",
                "deployedAt": null,
                "finishedAt": "2026-10-08T12:03:00Z"
            }
        ],
        "total": 5
    });
    let mut expected = response.clone();
    expected["deployments"][0]["status"] = json!("live");
    expected["deployments"][1]["status"] = json!("smoke_testing");
    let app = Router::new().route(
        "/v1/deployments/project/{project_id}",
        get(
            move |extract::Path(project): extract::Path<String>,
                  extract::Query(query): extract::Query<
                std::collections::HashMap<String, String>,
            >,
                  headers: HeaderMap| {
                let response = response.clone();
                async move {
                    assert_eq!(project, "00000000-0000-0000-0000-000000000001");
                    assert_eq!(headers["X-API-Key"], "test-token");
                    assert_eq!(query["limit"], "3");
                    assert_eq!(query["offset"], "0");
                    Json(response)
                }
            },
        ),
    );
    let api_url = support::api_mock::spawn(app);
    let project_dir = tempfile::tempdir().unwrap();
    for mode in ["--json", "--human"] {
        let output = nrz()
            .current_dir(&project_dir)
            .env("NRZ_API_URL", &api_url)
            .args([
                mode,
                "--token",
                "test-token",
                "deployments",
                "--project-id",
                "00000000-0000-0000-0000-000000000001",
                "--limit",
                "3",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        if mode == "--json" {
            assert_eq!(stdout_json(&output), expected);
            assert!(output.stderr.is_empty(), "{output:?}");
        } else {
            assert!(output.stdout.is_empty(), "{output:?}");
            let table = String::from_utf8(output.stderr).unwrap();
            for text in [
                "89abcdef",
                "01234567",
                "live",
                "smoke_testing",
                "main",
                "release",
                "https://preview.example.com",
                "5 deployment(s)",
                "nrz preview access",
            ] {
                assert!(table.contains(text), "missing {text}: {table}");
            }
        }
    }
}

#[test]
fn deployments_reject_invalid_token_before_transport() {
    let project_dir = tempfile::tempdir().unwrap();
    let output = nrz()
        .current_dir(&project_dir)
        .env("NRZ_API_URL", "http://127.0.0.1:1")
        .args([
            "--json",
            "--token",
            "invalid\ntoken",
            "deployments",
            "--project-id",
            "00000000-0000-0000-0000-000000000001",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stdout_json(&output)["error"]
            .as_str()
            .unwrap()
            .contains("invalid token format")
    );
}

#[test]
fn logs_cli_preserves_filters_and_machine_and_human_output() {
    for (mode, empty) in [("--json", false), ("--human", false), ("--human", true)] {
        let project = "00000000-0000-0000-0000-000000000001";
        let deployment = "00000000-0000-0000-0000-000000000002";
        let response = serde_json::json!({
            "entries": if empty { serde_json::json!([]) } else { serde_json::json!([
                {"timestamp":"2026-09-12T00:00:00Z","level":"WARN","message":"slow path","deploymentId":deployment}
            ]) },
            "pagination":{"limit":73,"hasMore":false,"nextCursor":null},
            "filters":{"stream":"access","startTime":"2026-09-11T00:00:00Z","endTime":"2026-09-12T00:00:00Z"}
        });
        let server_response = response.clone();
        let app = axum::Router::new().route(
            "/v1/projects/{id}/runtime-logs",
            axum::routing::get(
                move |axum::extract::Path(id): axum::extract::Path<String>,
                      axum::extract::Query(query): axum::extract::Query<
                    std::collections::HashMap<String, String>,
                >| {
                    let response = server_response.clone();
                    async move {
                        assert_eq!(id, project);
                        assert_eq!(
                            query,
                            std::collections::HashMap::from([
                                ("limit".into(), "73".into()),
                                ("search".into(), "a&b + /שלום".into()),
                                ("deploymentId".into(), deployment.into()),
                            ])
                        );
                        axum::Json(response)
                    }
                },
            ),
        );
        let api_url = super::support::api_mock::spawn(app);
        let temp = tempfile::tempdir().unwrap();
        let output = nrz()
            .current_dir(&temp)
            .env("NRZ_API_URL", api_url)
            .env("NRZ_HUMAN", "false")
            .args([
                mode,
                "--token",
                "test-token",
                "logs",
                "--project-id",
                project,
                "--limit",
                "73",
                "--search",
                "a&b + /שלום",
                "--deployment-id",
                deployment,
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{mode}, empty={empty}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if mode == "--json" {
            assert_eq!(stdout_json(&output), response);
            assert!(output.stderr.is_empty());
        } else {
            assert!(output.stdout.is_empty());
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                if empty {
                    "  No logs found.\n"
                } else {
                    "[2026-09-12T00:00:00Z] [WARN] slow path\n"
                }
            );
        }
    }
}

#[test]
fn login_preserves_role_references_extra_permissions_and_requested_lifetime() {
    let api_url = spawn_device_flow_mock(json!({
        "roles": ["Zone reader", "Reviewer"],
        "permissions": [
            "env.copy",
            "deployments.hooks.read",
            "deployments.hooks.create",
            "deployments.hooks.reveal",
            "deployments.hooks.revoke"
        ],
        "expires_in": 1800
    }));
    let directory = tempfile::tempdir().unwrap();
    let output = nrz()
        .env("NRZ_API_URL", api_url)
        .env("XDG_CONFIG_HOME", directory.path())
        .args([
            "login",
            "--role",
            "Zone reader",
            "--role",
            "Reviewer",
            "--allow",
            "env.copy",
            "--allow",
            "deployments.hooks.read,deployments.hooks.create",
            "--allow",
            "deployments.hooks.reveal,deployments.hooks.revoke",
            "--expires-in",
            "1800",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(stdout_json(&output)["expires_in"], 1800);
}

#[test]
fn logs_follow_releases_the_initial_approval_before_polling_the_next_window() {
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::get,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    const ID: &str = "00000000-0000-0000-0000-000000000001";
    let count = Arc::new(AtomicUsize::new(0));
    let calls = Arc::clone(&count);
    let server = Router::new().route("/v1/projects/{id}/runtime-logs",get(move |headers:HeaderMap|{
        let first = calls.fetch_add(1,Ordering::Relaxed)==0;
        async move {
            assert_eq!(headers["x-api-key"],"test-token");
            if first {
                assert_eq!(headers["x-access-request-id"],ID);
                (StatusCode::OK,Json(json!({
                  "entries":[], "pagination":{"limit":50,"hasMore":false,"nextCursor":null},
                  "filters":{"stream":"access","startTime":"2026-09-11T00:00:00Z","endTime":"2026-09-12T00:00:00Z"}
                })))
            } else {
                assert!(!headers.contains_key("x-access-request-id"));
                (StatusCode::FORBIDDEN,Json(json!({"code":"FORBIDDEN","message":"access revoked"})))
            }
        }
    }));
    let output = nrz()
        .env("NRZ_API_URL", super::support::api_mock::spawn(server))
        .args([
            "--json",
            "--access-request-id",
            ID,
            "--token",
            "test-token",
            "logs",
            "--project-id",
            ID,
            "--follow",
        ])
        .output()
        .unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 2);
    assert!(!output.status.success());
    assert!(
        stdout_json(&output)["error"]
            .as_str()
            .unwrap()
            .contains("(403 FORBIDDEN)")
    );
}

#[test]
fn standalone_preview_requests_report_their_own_decision_without_polling() {
    use axum::{
        Json, Router,
        http::StatusCode,
        routing::{delete, post},
    };
    const PROJECT: &str = "00000000-0000-0000-0000-000000000001";
    const TOKEN: &str = "00000000-0000-0000-0000-000000000002";
    let required = |id: &'static str| async move {
        (
            StatusCode::CONFLICT,
            Json(json!({
                "code":"CONFLICT", "message":"Review this operation",
                "details":{"reason":"APPROVAL_REQUIRED","requestId":id,"digest":"d".repeat(64)}
            })),
        )
    };
    let url = support::api_mock::spawn(
        Router::new()
            .route(
                &format!("/v1/preview-access/{PROJECT}"),
                post(move || required(PROJECT)),
            )
            .route(
                &format!("/v1/preview-access/{PROJECT}/{TOKEN}"),
                delete(move || required(TOKEN)),
            ),
    );
    let root = tempfile::tempdir().unwrap();
    for (action, extra, id) in [
        ("access", Vec::new(), PROJECT),
        ("revoke", vec!["--secret-id", TOKEN], TOKEN),
    ] {
        let reply = nrz()
            .current_dir(&root)
            .env("NRZ_API_URL", &url)
            .args([
                "--token",
                "test-token",
                "preview",
                action,
                "--project-id",
                PROJECT,
            ])
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(reply.status.code(), Some(1), "{reply:?}");
        let error = stdout_json(&reply);
        assert_eq!(error["code"], "APPROVAL_REQUIRED", "{error}");
        assert_eq!(
            error["details"],
            json!({"requestId":id,"digest":"d".repeat(64)})
        );
    }
}
