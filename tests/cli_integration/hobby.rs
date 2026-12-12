use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use axum::extract::Path;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};

use super::{nrz, stdout_json, support};

type HobbyRequest = (String, String, String, Value);

fn hobby_api(activity_status: StatusCode) -> (String, Receiver<HobbyRequest>) {
    mock_hobby_api(activity_status, None)
}

fn mock_hobby_api(
    activity_status: StatusCode,
    stale_status: Option<StatusCode>,
) -> (String, Receiver<HobbyRequest>) {
    let (send, receive) = mpsc::channel();
    let lookups = send.clone();
    let current_slug = move |token: &str| match token {
        "alpha-key" => Some("alpha"),
        "beta-key" if stale_status.is_some() => Some("renamed-beta"),
        "beta-key" => Some("beta"),
        _ => None,
    };
    let app = Router::new()
        .route(
            "/v1/workspaces/",
            get(move |headers: HeaderMap| {
                let lookups = lookups.clone();
                async move {
                    let token = headers["x-api-key"].to_str().unwrap();
                    lookups
                        .send(("".into(), "lookup".into(), token.into(), Value::Null))
                        .unwrap();
                    match current_slug(token) {
                        Some(slug) => (StatusCode::OK, Json(super::auth::workspace_page(slug))),
                        None => (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({ "message": "Token expired" })),
                        ),
                    }
                }
            }),
        )
        .route(
            "/v1/workspaces/{slug}/hobby/{action}",
            post(
                move |Path((slug, action)): Path<(String, String)>,
                      headers: HeaderMap,
                      Json(body): Json<Value>| {
                    let send = send.clone();
                    async move {
                        let authorization = headers["x-api-key"].to_str().unwrap().to_owned();
                        let (status, reply) = if current_slug(&authorization) != Some(slug.as_str())
                        {
                            let status = if current_slug(&authorization).is_none() {
                                StatusCode::UNAUTHORIZED
                            } else {
                                stale_status.unwrap_or(StatusCode::NOT_FOUND)
                            };
                            (
                                status,
                                json!({ "message": "Workspace unavailable for this token" }),
                            )
                        } else if action == "resume" {
                            (
                                StatusCode::OK,
                                json!({"state": "resuming", "deleteAt": null}),
                            )
                        } else {
                            (
                                activity_status,
                                json!({"state": "suspended", "deleteAt": "2027-01-26T15:00:00Z"}),
                            )
                        };
                        send.send((slug, action, authorization, body)).unwrap();
                        (status, Json(reply))
                    }
                },
            ),
        )
        .route(
            "/v1/projects/",
            get(|| async { Json(json!({"projects": [], "total": 0})) }),
        );
    (support::api_mock::spawn(app), receive)
}

fn configured_cli(config_dir: &std::path::Path, api: &str) -> Command {
    std::fs::create_dir_all(config_dir.join("nrz")).unwrap();
    std::fs::write(
        config_dir.join("nrz/config.json"),
        r#"{"workspaces":{"alpha":{"name":"Alpha","token":"alpha-key"},"beta":{"name":"Beta","token":"beta-key"}},"default_workspace":"alpha"}"#,
    )
    .unwrap();
    let mut command = Command::new(nrz().get_program());
    command
        .current_dir(config_dir)
        .env("XDG_CONFIG_HOME", config_dir)
        .env("APPDATA", config_dir)
        .env("NRZ_API_URL", api)
        .env_remove("NRZ_TOKEN_FILE")
        .env_remove("NRZ_TOKEN")
        .env_remove("NRZ_JSON")
        .env_remove("NRZ_WORKSPACE")
        .env_remove("NRZ_RUNNER");
    for key in [
        "CI",
        "CONTINUOUS_INTEGRATION",
        "GITHUB_ACTIONS",
        "GITLAB_CI",
        "JENKINS_URL",
        "BUILDKITE",
        "CIRCLECI",
        "TF_BUILD",
    ] {
        command.env_remove(key);
    }
    command
}

#[test]
fn hobby_resume_requires_confirmation_and_preserves_wire_state() {
    let (api, requests) = hobby_api(StatusCode::OK);
    let temp = tempfile::tempdir().unwrap();
    let denied = configured_cli(temp.path(), &api)
        .args(["workspace", "resume", "--workspace", "beta", "--json"])
        .output()
        .unwrap();
    assert!(!denied.status.success());
    assert!(
        stdout_json(&denied)["error"]
            .as_str()
            .unwrap()
            .contains("--force")
    );
    assert!(requests.try_recv().is_err());

    let accepted = configured_cli(temp.path(), &api)
        .args([
            "workspace",
            "resume",
            "--workspace",
            "beta",
            "--json",
            "--force",
        ])
        .output()
        .unwrap();
    assert!(accepted.status.success(), "{accepted:?}");
    assert_eq!(
        stdout_json(&accepted),
        json!({"state": "resuming", "deleteAt": null})
    );
    assert_eq!(requests.try_recv().unwrap().1, "lookup");
    assert_eq!(
        requests.try_recv().unwrap(),
        ("beta".into(), "resume".into(), "beta-key".into(), json!({}))
    );
    assert!(requests.try_recv().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn hobby_resume_in_terminal_requires_an_affirmative_answer() {
    let (api, requests) = hobby_api(StatusCode::OK);
    let temp = tempfile::tempdir().unwrap();
    for (answer, accepted) in [("\n", false), ("y\n", true)] {
        let mut command = configured_cli(temp.path(), &api);
        command.args(["--human", "--workspace", "beta", "workspace", "resume"]);
        let output = super::terminal::output(&mut command, answer);
        assert_eq!(output.status.success(), accepted, "{output:?}");
        assert_eq!(requests.try_recv().unwrap().1, "lookup");
        if accepted {
            assert_eq!(requests.try_recv().unwrap().1, "resume");
        }
        assert!(requests.try_recv().is_err());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn hobby_activity_is_scoped_to_interactive_authenticated_use() {
    let (api, requests) = hobby_api(StatusCode::OK);
    let temp = tempfile::tempdir().unwrap();
    let mut command = configured_cli(temp.path(), &api);
    command.args(["--human", "--workspace", "beta", "projects", "list"]);

    let interactive = super::terminal::output(&mut command, "");
    assert!(interactive.status.success(), "{interactive:?}");
    assert_eq!(
        requests.try_recv().unwrap(),
        (
            "beta".into(),
            "activity".into(),
            "beta-key".into(),
            json!({})
        )
    );
    let human_output = String::from_utf8_lossy(&interactive.stderr);
    assert!(human_output.contains("nrz workspace resume --workspace beta"));
    assert!(human_output.contains("2027-01-26T15:00:00Z"));

    let piped = command.output().unwrap();
    assert!(piped.status.success(), "{piped:?}");
    assert!(requests.try_recv().is_err());

    command.env("GITHUB_ACTIONS", "true");
    let ci = super::terminal::output(&mut command, "");
    assert!(ci.status.success(), "{ci:?}");
    assert!(requests.try_recv().is_err());

    command
        .env_remove("GITHUB_ACTIONS")
        .env("NRZ_TOKEN", "programmatic-key");
    let scripted_token = super::terminal::output(&mut command, "");
    assert!(scripted_token.status.success(), "{scripted_token:?}");
    assert!(requests.try_recv().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn hobby_activity_failure_leaves_the_command_available() {
    let (api, requests) = hobby_api(StatusCode::SERVICE_UNAVAILABLE);
    let temp = tempfile::tempdir().unwrap();
    let mut command = configured_cli(temp.path(), &api);
    command.args(["--human", "projects", "list"]);
    let interactive = super::terminal::output(&mut command, "");
    assert!(interactive.status.success(), "{interactive:?}");
    assert!(
        String::from_utf8_lossy(&interactive.stderr)
            .contains("Could not record this workspace visit")
    );
    assert_eq!(requests.try_recv().unwrap().1, "activity");
    assert!(requests.try_recv().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn hobby_activity_follows_the_token_when_a_saved_slug_is_renamed_or_reused() {
    for (profile, status) in [
        ("beta", StatusCode::NOT_FOUND),
        ("beta", StatusCode::FORBIDDEN),
        ("personal", StatusCode::NOT_FOUND),
    ] {
        let (api, requests) = mock_hobby_api(StatusCode::OK, Some(status));
        let temp = tempfile::tempdir().unwrap();
        let mut command = configured_cli(temp.path(), &api);
        if profile == "personal" {
            std::fs::write(temp.path().join("nrz/config.json"),
                r#"{"workspaces":{"personal":{"name":"Legacy login","token":"beta-key"}},"default_workspace":"personal"}"#,
            ).unwrap();
        }
        command.args(["--human", "--workspace", profile, "projects", "list"]);
        let output = super::terminal::output(&mut command, "");
        assert!(output.status.success(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("Workspace renamed-beta was suspended"),
            "{stderr}"
        );
        assert!(
            stderr.contains(&format!("nrz workspace resume --workspace {profile}")),
            "{stderr}"
        );
        let calls: Vec<_> = requests
            .try_iter()
            .map(|(slug, action, key, _)| {
                assert_eq!(key, "beta-key");
                (slug, action)
            })
            .collect();
        assert_eq!(
            calls,
            [
                (profile.into(), "activity".into()),
                ("".into(), "lookup".into()),
                ("renamed-beta".into(), "activity".into()),
            ]
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn hobby_resume_confirms_the_actual_workspace_selected_by_a_saved_key() {
    let (api, requests) = mock_hobby_api(StatusCode::OK, Some(StatusCode::FORBIDDEN));
    let temp = tempfile::tempdir().unwrap();
    let mut command = configured_cli(temp.path(), &api);
    command.args(["--human", "workspace", "resume", "--workspace", "beta"]);
    let output = super::terminal::output(&mut command, "y\n");
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Resume workspace renamed-beta?"),
        "{stderr}"
    );
    assert_eq!(requests.try_recv().unwrap().1, "lookup");
    assert_eq!(
        requests.try_recv().unwrap(),
        (
            "renamed-beta".into(),
            "resume".into(),
            "beta-key".into(),
            json!({})
        )
    );
    assert!(requests.try_recv().is_err());
}

#[test]
fn hobby_resume_with_an_explicit_token_keeps_the_requested_workspace() {
    let (api, requests) = mock_hobby_api(StatusCode::OK, Some(StatusCode::NOT_FOUND));
    let temp = tempfile::tempdir().unwrap();
    let output = configured_cli(temp.path(), &api)
        .args([
            "--token",
            "beta-key",
            "workspace",
            "resume",
            "--workspace",
            "beta",
            "--force",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    assert!(
        stdout_json(&output)["error"]
            .as_str()
            .unwrap()
            .contains("404")
    );
    assert_eq!(
        requests.try_recv().unwrap(),
        ("beta".into(), "resume".into(), "beta-key".into(), json!({}))
    );
    assert!(requests.try_recv().is_err());
}

#[test]
fn hobby_resume_with_an_expired_saved_key_never_submits_a_mutation() {
    let (api, requests) = hobby_api(StatusCode::OK);
    let temp = tempfile::tempdir().unwrap();
    let mut command = configured_cli(temp.path(), &api);
    std::fs::write(temp.path().join("nrz/config.json"),
        r#"{"workspaces":{"beta":{"name":"Beta","token":"expired-key"}},"default_workspace":"beta"}"#,
    ).unwrap();
    let output = command
        .args(["workspace", "resume", "--force", "--json"])
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    assert_eq!(requests.try_recv().unwrap().1, "lookup");
    assert!(requests.try_recv().is_err());
}
