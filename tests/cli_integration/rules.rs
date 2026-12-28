use super::{stdout_json, support};
use axum::{
    Json, Router,
    body::Bytes,
    extract::Query,
    http::HeaderMap,
    routing::{any, get},
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

const PROJECT: &str = "00000000-0000-0000-0000-0000000000a1";
const ENVIRONMENT: &str = "00000000-0000-0000-0000-0000000000b2";
const SERVICE: &str = "00000000-0000-0000-0000-0000000000c4";
const USER: &str = "00000000-0000-0000-0000-000000000005";
const DEPLOYMENT: &str = "00000000-0000-0000-0000-000000000003";
const FILE: &str = "onreza.rules.toml";
const RULES: &str = r#"schemaVersion = "EDGE_RULE_SET_V1"
source = { origin = "build" }
[[rules]]
id = "allow-home"
enabled = true
condition = {}
action = { type = "allow" }
"#;

fn authoring() -> Value {
    json!({"schemaVersion":"EDGE_RULE_SET_V1", "source":{"origin":"build"},
        "rules":[{"id":"allow-home", "enabled":true, "condition":{}, "action":{"type":"allow"}}]})
}

fn rules_api(suffix: &str, response: Value) -> (String, Receiver<(String, Value)>) {
    rules_api_with_publish(suffix, response, USER, "live", false, "preview")
}

fn rules_api_with_publish(
    suffix: &str,
    response: Value,
    expected_user: &'static str,
    terminal: &'static str,
    fail_conflict: bool,
    selector: &'static str,
) -> (String, Receiver<(String, Value)>) {
    let (sender, receiver) = channel();
    let resolver = nrz_api::Resolve200Response {
        context: nrz_api::Resolve200ResponseContext {
            product_id: PROJECT.parse().unwrap(),
            product_environment_id: ENVIRONMENT.parse().unwrap(),
            service_id: SERVICE.parse().unwrap(),
            environment_name: "preview".into(),
            selection_source: nrz_api::ResolveRequestBodySelectionSource::Explicit,
            ..Default::default()
        },
        ..Default::default()
    };
    let app = Router::new()
        .route(
            &format!("/v1/projects/{PROJECT}/services"),
            get(|| async { Json(available_services(false)) }),
        )
        .route(&format!("/v1/projects/{PROJECT}/execution-context/resolve"), axum::routing::post(
            move |headers: HeaderMap, Json(body): Json<Value>| {
                let resolver = resolver.clone();
                async move {
                    assert_eq!(headers["X-API-Key"], "test-token");
                    assert_eq!(body, json!({"environment":selector, "serviceId":SERVICE, "sourceRef":null, "selectionSource":"EXPLICIT"}));
                    Json(resolver)
                }
            }
        ))
        .route(&format!("/v1/projects/{PROJECT}/function-activations/environments/{ENVIRONMENT}/{suffix}"), any(
            move |method: axum::http::Method, Query(query): Query<HashMap<String,String>>, headers: HeaderMap, body: Bytes| {
                let sender = sender.clone();
                let response = response.clone();
                async move {
                    assert_eq!(headers["X-API-Key"], "test-token");
                    let body = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() };
                    if response.get("activationStatus").is_some() {
                        assert!(query.is_empty());
                        assert_eq!(body["serviceId"], SERVICE);
                        assert_eq!(body["expectedUserId"], expected_user);
                    } else {
                        assert_eq!(query.get("serviceId").map(String::as_str), Some(SERVICE));
                    }
                    sender.send((method.to_string(), body)).unwrap();
                    if fail_conflict {
                        return (axum::http::StatusCode::CONFLICT,
                            Json(json!({"code":"CONFLICT","message":"Edge Rules changed"})));
                    }
                    (axum::http::StatusCode::OK, Json(response))
                }
            }
        ));
    let app = if suffix == "functions/publish" {
        app.route("/v1/access/approvals/{id}", get(|axum::extract::Path(id):axum::extract::Path<String>| async move {
            let path=format!("/v1/projects/{PROJECT}/function-activations/environments/{ENVIRONMENT}");
            let command=match id.as_str(){
                DEPLOYMENT=>format!("GET /v1/deployments/{DEPLOYMENT}/status"),
                PROJECT=>format!("GET /v1/projects/{PROJECT}/services"),
                ENVIRONMENT=>format!("POST /v1/projects/{PROJECT}/execution-context/resolve"),
                SERVICE=>format!("GET {path}/edge-rules"),
                _=>format!("POST {path}/functions/publish"),
            };
            Json(json!({"id":id,"command":command,"status":"approved"}))
        }))
        .route(&format!("/v1/projects/{PROJECT}/function-activations/environments/{ENVIRONMENT}/edge-rules"), get(
            |Query(query): Query<HashMap<String,String>>| async move {
                assert_eq!(query.get("serviceId").map(String::as_str), Some(SERVICE));
                Json(active_rules())
            }
        ))
        .route(&format!("/v1/deployments/{DEPLOYMENT}/status"), get(
            move || async move {
                Json(json!({"id":DEPLOYMENT,"status":terminal,"url":"https://example.test","production":false,
                    "error": if terminal == "failed" { Some("deployment validation failed") } else { None },
                    "errorCode":null,"errorDetails":null,"runtimeArtifactGraphDigest":null,"runtimeArtifactGraph":null,
                    "createdAt":"2026-09-12T00:00:00Z","readyAt":null}))
            }
        ))
    } else {
        app
    };
    (support::api_mock::spawn(app), receiver)
}

fn available_services(include_default: bool) -> nrz_api::Service200Response {
    let mut services = vec![nrz_api::Service200ResponseService {
        service_id: SERVICE.parse().unwrap(),
        ..Default::default()
    }];
    if include_default {
        services.push(nrz_api::Service200ResponseService {
            service_id: uuid::Uuid::from_u128(42),
            is_default: true,
            ..Default::default()
        });
    }
    nrz_api::Service200Response {
        services,
        ..Default::default()
    }
}

fn command(
    project: &Path,
    api: &str,
    mode: &str,
    subcommand: &str,
    flags: &[&str],
) -> std::process::Command {
    command_in_scope(
        project,
        api,
        mode,
        subcommand,
        "preview",
        Some(&SERVICE.to_ascii_uppercase()),
        flags,
    )
}

fn command_in_scope(
    project: &Path,
    api: &str,
    mode: &str,
    subcommand: &str,
    environment: &str,
    service_id: Option<&str>,
    flags: &[&str],
) -> std::process::Command {
    let mut command = std::process::Command::new(assert_cmd::cargo::cargo_bin!("nrz"));
    command
        .current_dir(project)
        .env("NRZ_API_URL", api)
        .env("NRZ_HUMAN", "false")
        .env("NRZ_TOKEN", "test-token")
        .args([mode, "rules", subcommand]);
    if subcommand == "explain" {
        command.arg("https://example.test/guide?draft=1");
    }
    command.arg(project).args(flags);
    if subcommand != "check" {
        command.args([
            "--project-id",
            &PROJECT.to_ascii_uppercase(),
            "--environment",
            environment,
        ]);
        if let Some(service_id) = service_id {
            command.args(["--service-id", service_id]);
        }
    }
    command
}

fn active_rules() -> Value {
    serde_json::to_value(nrz_api::ActiveEdgeRulesResponse {
        service_id: Some(SERVICE.parse().unwrap()),
        active_known: Some(true),
        rule_set: Some(nrz_api::ActiveEdgeRulesResponseRuleSet {
            id: USER.parse().unwrap(),
            environment_id: ENVIRONMENT.parse().unwrap(),
            version: 7,
            rules: json!([{"id":"allow-home", "position":0, "enabled":true, "condition":{}, "action":{"type":"allow"}}]),
            image_sources: json!([]),
            checksum: "a".repeat(64),
            ..Default::default()
        }),
        ..Default::default()
    }).unwrap()
}

fn received(requests: &Receiver<(String, Value)>, method: &str) -> Value {
    let (actual, body) = requests
        .recv_timeout(std::time::Duration::from_secs(1))
        .expect("rules request missing");
    assert_eq!(actual, method);
    body
}

#[test]
fn check_validates_the_selected_directory_without_authentication() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(FILE), RULES).unwrap();
    for mode in ["--json", "--human"] {
        let output = command(project.path(), "http://127.0.0.1:1", mode, "check", &[])
            .env_remove("NRZ_TOKEN")
            .env_remove("NRZ_TOKEN_FILE")
            .env_remove("NRZ_WORKSPACE")
            .env("XDG_CONFIG_HOME", project.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        if mode == "--json" {
            assert_eq!(
                stdout_json(&output),
                json!({"path":project.path().join(FILE), "ruleCount":1,
                "imageSourceCount":0, "rules":[{"id":"allow-home", "position":0,"action":"allow","enabled":true}],"warnings":[]})
            );
        } else {
            assert!(output.stdout.is_empty());
            let text = String::from_utf8_lossy(&output.stderr);
            assert!(
                text.contains("allow-home")
                    && text.contains("enabled")
                    && text.contains("rules check passed"),
                "{text}"
            );
        }
    }
}

#[test]
fn invalid_rules_parameters_report_json_without_reflecting_input() {
    let project = tempfile::tempdir().unwrap();
    let input = "sensitive-fixture-value";
    for (flag, args) in [
        (
            "--expected-user-id",
            &["publish", "--expected-user-id", input][..],
        ),
        (
            "--wait-timeout",
            &["publish", "--wait", "--wait-timeout", "-1"][..],
        ),
        ("--wait-timeout", &["publish", "--wait-timeout", "10"][..]),
        (
            "--asn",
            &["explain", "https://example.test/", "--asn", "0"][..],
        ),
        (
            "--client-ip",
            &["explain", "https://example.test/", "--client-ip", input][..],
        ),
        ("--service-id", &["status", "--service-id", input][..]),
    ] {
        for explicit_json in [true, false] {
            let mut command = super::nrz();
            command
                .current_dir(project.path())
                .env("NRZ_API_URL", "http://127.0.0.1:1")
                .env("NRZ_HUMAN", "false")
                .env("NRZ_JSON", if explicit_json { "false" } else { "1" })
                .args(["--token", input, "rules"])
                .args(args);
            if explicit_json {
                command.arg("--json");
            }
            let output = command.output().unwrap();
            assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
            let error = stdout_json(&output);
            assert_eq!(error["code"], "INVALID_ARGUMENT");
            assert!(
                error["error"].as_str().unwrap().starts_with(flag),
                "{error}"
            );
            for stream in [&output.stdout, &output.stderr] {
                assert!(!String::from_utf8_lossy(stream).contains(input));
            }
        }
    }
}

#[test]
fn pull_creates_missing_files_and_requires_force_to_replace_existing_files() {
    let (api, requests) = rules_api("edge-rules", active_rules());
    let project = tempfile::tempdir().unwrap();
    let path = project.path().join(FILE);
    let output = command(project.path(), &api, "--json", "pull", &[])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(received(&requests, "GET").is_null());
    assert_eq!(
        stdout_json(&output),
        json!({"path":path,"projectId":PROJECT,"environmentId":ENVIRONMENT,"serviceId":SERVICE,"userId":USER,
        "ruleCount":1,"imageSourceCount":0,"version":7,"source":"BUILD","checksum":"a".repeat(64)})
    );
    let content = std::fs::read_to_string(&path).unwrap();
    let loaded: Value = toml::from_str(&content).unwrap();
    assert_eq!(loaded["rules"][0]["id"], "allow-home");
    assert!(loaded["rules"][0].get("position").is_none());
    for mode in ["--json", "--human"] {
        std::fs::write(&path, "previous").unwrap();
        let rejected = command(project.path(), &api, mode, "pull", &[])
            .output()
            .unwrap();
        assert_eq!(rejected.status.code(), Some(1));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "previous");
        if mode == "--json" {
            assert_eq!(stdout_json(&rejected)["code"], "FILE_EXISTS");
        } else {
            assert!(String::from_utf8_lossy(&rejected.stderr).contains("pass --force"));
        }
        received(&requests, "GET");
        let forced = command(project.path(), &api, mode, "pull", &["--force"])
            .output()
            .unwrap();
        assert!(forced.status.success(), "{forced:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), content);
        received(&requests, "GET");
    }
}

#[cfg(unix)]
#[test]
fn pull_refuses_symbolic_links_even_with_force() {
    let (api, requests) = rules_api("edge-rules", active_rules());
    let project = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("protected.toml");
    std::fs::write(&target, "outside").unwrap();
    let path = project.path().join(FILE);
    std::os::unix::fs::symlink(&target, &path).unwrap();
    for flags in [&[][..], &["--force"][..]] {
        let output = command(project.path(), &api, "--json", "pull", flags)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(stdout_json(&output)["code"], "UNSAFE_FILE_TARGET");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "outside");
        assert!(
            std::fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        received(&requests, "GET");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn pull_interactive_confirmation_accepts_yes_and_preserves_files_on_no_or_eof() {
    let (api, requests) = rules_api("edge-rules", active_rules());
    let project = tempfile::tempdir().unwrap();
    let path = project.path().join(FILE);
    for answer in ["yes\n", "n\n", "\u{4}"] {
        std::fs::write(&path, "previous").unwrap();
        let mut cmd = command(project.path(), &api, "--human", "pull", &[]);
        let output = super::terminal::output(&mut cmd, answer);
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains("Overwrite"), "{text}");
        assert_eq!(output.status.success(), answer == "yes\n", "{output:?}");
        if answer == "yes\n" {
            assert!(text.contains("pulled 1 edge rule(s)"), "{text}");
            assert_ne!(std::fs::read_to_string(&path).unwrap(), "previous");
        } else {
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "previous");
        }
        received(&requests, "GET");
    }
}

#[test]
fn publish_sends_authored_rules_and_force_without_other_function_mutations() {
    let response = serde_json::to_value(nrz_api::FunctionsPublishResponse {
        project_id: PROJECT.into(),
        environment_id: ENVIRONMENT.into(),
        deployment_id: uuid::Uuid::from_u128(3),
        edge_rule_set_published: true,
        ..Default::default()
    })
    .unwrap();
    for force in [false, true] {
        let (api, requests) = rules_api("functions/publish", response.clone());
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join(FILE), RULES).unwrap();
        let flags = if force {
            &["--force-rules"][..]
        } else {
            &[][..]
        };
        let output = command(project.path(), &api, "--json", "publish", flags)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            received(&requests, "POST"),
            json!({"origin":"CLI", "serviceId":SERVICE, "expectedUserId":USER, "edgeRules":authoring(), "edgeRulesForce":force})
        );
        assert_eq!(
            stdout_json(&output),
            json!({"environmentId":ENVIRONMENT,"serviceId":SERVICE,
            "ruleCount":1,"imageSourceCount":0,"result":response})
        );
    }
}

#[test]
fn publish_compares_scope_uuids_and_preserves_named_selectors() {
    const HEX_ENVIRONMENT_NAME: &str = "11111111111111111111111111111111";
    let response = json!({
        "projectId": PROJECT,
        "environmentId": ENVIRONMENT.to_ascii_uppercase(),
        "deploymentId": DEPLOYMENT,
        "activationStatus": "QUEUED",
        "functionCount": 0,
        "edgeRuleSetPublished": true,
        "warnings": [],
    });
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(FILE), RULES).unwrap();
    for (argument, selector) in [
        (ENVIRONMENT.to_ascii_uppercase(), ENVIRONMENT),
        (HEX_ENVIRONMENT_NAME.to_owned(), HEX_ENVIRONMENT_NAME),
    ] {
        let (api, requests) = rules_api_with_publish(
            "functions/publish",
            response.clone(),
            USER,
            "live",
            false,
            selector,
        );
        let output = command_in_scope(
            project.path(),
            &api,
            "--json",
            "publish",
            &argument,
            Some(&SERVICE.to_ascii_uppercase()),
            &[],
        )
        .output()
        .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(received(&requests, "POST")["edgeRules"], authoring());
        let result = stdout_json(&output);
        assert_eq!(result["environmentId"], ENVIRONMENT);
        assert_eq!(result["serviceId"], SERVICE);
        assert_eq!(result["result"]["activationStatus"], "QUEUED");
    }
}

#[test]
fn publish_without_a_service_selects_the_only_available_service() {
    let response = json!({"projectId":PROJECT,"environmentId":ENVIRONMENT,
        "deploymentId":DEPLOYMENT,"activationStatus":"QUEUED","functionCount":0,
        "edgeRuleSetPublished":true,"warnings":[]});
    let (api, requests) = rules_api("functions/publish", response);
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(FILE), RULES).unwrap();
    let output = command_in_scope(
        project.path(),
        &api,
        "--json",
        "publish",
        "preview",
        None,
        &[],
    )
    .output()
    .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(received(&requests, "POST")["edgeRules"], authoring());
    assert_eq!(stdout_json(&output)["serviceId"], SERVICE);
}

#[test]
fn publish_without_a_service_does_not_fall_back_to_the_default_of_several_services() {
    let unexpected = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = unexpected.clone();
    let api = support::api_mock::spawn(
        Router::new()
            .route(
                &format!("/v1/projects/{PROJECT}/services"),
                get(|| async { Json(available_services(true)) }),
            )
            .fallback(move || {
                observed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                async { axum::http::StatusCode::INTERNAL_SERVER_ERROR }
            }),
    );
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(FILE), RULES).unwrap();
    let output = command_in_scope(
        project.path(),
        &api,
        "--json",
        "publish",
        "preview",
        None,
        &[],
    )
    .output()
    .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let result = stdout_json(&output);
    assert_eq!(result["code"], "SERVICE_SELECTION_REQUIRED");
    assert!(
        result["error"]
            .as_str()
            .unwrap()
            .contains("nrz context use")
    );
    assert_eq!(unexpected.load(std::sync::atomic::Ordering::Relaxed), 0);
}

#[test]
fn publish_reports_local_validation_before_rejecting_authentication() {
    let project = tempfile::tempdir().unwrap();
    for (content, expected) in [
        (None, "not found"),
        (Some("invalid = ["), "failed to parse"),
    ] {
        if let Some(content) = content {
            std::fs::write(project.path().join(FILE), content).unwrap();
        }
        let output = command(
            project.path(),
            "http://127.0.0.1:1",
            "--json",
            "publish",
            &[],
        )
        .env("NRZ_TOKEN", "invalid\ntoken")
        .output()
        .unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(
            stdout_json(&output)["error"]
                .as_str()
                .unwrap()
                .contains(expected),
            "{output:?}"
        );
    }
}

#[test]
fn status_sends_valid_missing_and_invalid_local_rules_and_preserves_both_outputs() {
    for state in ["valid", "missing", "invalid"] {
        let response = json!({"environmentId":ENVIRONMENT,"serviceId":SERVICE,"activeKnown":true,"status":"diverged",
            "active":{"present":true,"ruleCount":2,"imageSourceCount":0,"version":7,"source":"UI",
                "checksum":"a".repeat(64),"publishedAt":"2026-10-08T00:00:00Z"},
            "local":if state=="valid" {json!({"present":true,"invalid":false,"ruleCount":1,"imageSourceCount":0,"checksum":"b".repeat(64)})}
                else {json!({"present":false,"invalid":state=="invalid"})}});
        let (api, requests) = rules_api("edge-rules/status", response.clone());
        let project = tempfile::tempdir().unwrap();
        let path = project.path().join(FILE);
        match state {
            "valid" => std::fs::write(&path, RULES).unwrap(),
            "invalid" => std::fs::write(&path, "invalid = [").unwrap(),
            _ => {}
        }
        for mode in ["--json", "--human"] {
            let output = command(project.path(), &api, mode, "status", &[])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let body = received(&requests, "POST");
            assert_eq!(
                body,
                match state {
                    "valid" => json!({"edgeRules":authoring()}),
                    "invalid" => json!({"localInvalid":true}),
                    _ => json!({}),
                }
            );
            if mode == "--json" {
                let result = stdout_json(&output);
                assert_eq!(result["projectId"], PROJECT);
                for key in ["environmentId", "serviceId", "status", "active", "local"] {
                    assert_eq!(result[key], response[key]);
                }
                assert_eq!(result["localFile"]["path"], json!(path));
                assert_eq!(result["localFile"]["valid"], state == "valid");
                assert_eq!(
                    result["localFile"]["ruleCount"],
                    if state == "valid" {
                        json!(1)
                    } else {
                        Value::Null
                    }
                );
                let error = &result["localFile"]["error"];
                match state {
                    "valid" => assert!(error.is_null()),
                    "missing" => assert_eq!(error, "not found"),
                    _ => assert!(error.as_str().unwrap().contains("failed to parse")),
                }
            } else {
                assert!(output.stdout.is_empty());
                let text = String::from_utf8_lossy(&output.stderr);
                assert!(
                    text.contains("Status: diverged")
                        && text.contains("UI")
                        && text.contains("Local file:"),
                    "{text}"
                );
                for detail in [
                    "Active: 2 rule(s)",
                    "0 image source(s)",
                    "v7",
                    "published 2026-10-08T00:00:00Z",
                    &format!("sha256 {}", "a".repeat(64)),
                ] {
                    assert!(text.contains(detail), "missing {detail}: {text}");
                }
                match state {
                    "valid" => {
                        assert!(text.contains("1 rule(s), valid"), "{text}");
                        assert!(text.contains("Local: 1 rule(s)"), "{text}");
                        assert!(
                            text.contains(&format!("sha256 {}", "b".repeat(64))),
                            "{text}"
                        );
                        assert!(text.contains(&path.display().to_string()), "{text}");
                    }
                    "missing" => assert!(
                        text.contains("not found") && text.contains("Local: absent"),
                        "{text}"
                    ),
                    _ => assert!(
                        text.contains("failed to parse") && text.contains("Local: invalid"),
                        "{text}"
                    ),
                }
            }
        }
    }
}

#[test]
fn publication_resumes_the_original_step_but_never_republishes_to_observe_status() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(FILE), RULES).unwrap();
    for step in [DEPLOYMENT, PROJECT, ENVIRONMENT, SERVICE, USER] {
        let response = json!({"projectId":PROJECT,"environmentId":ENVIRONMENT,
            "deploymentId":DEPLOYMENT,"activationStatus":"QUEUED","functionCount":0,
            "edgeRuleSetPublished":true,"warnings":[]});
        let (api, requests) = rules_api("functions/publish", response);
        let output = command_in_scope(
            project.path(),
            &api,
            "--json",
            "publish",
            "preview",
            (step != PROJECT).then_some(SERVICE),
            &["--wait", "--access-request-id", step],
        )
        .output()
        .unwrap();
        if step == DEPLOYMENT {
            assert_eq!(output.status.code(), Some(1), "{output:?}");
            assert!(
                stdout_json(&output)["error"]
                    .as_str()
                    .unwrap()
                    .contains("cannot publish Edge Rules")
            );
            assert!(requests.try_recv().is_err());
        } else {
            assert!(output.status.success(), "{step}: {output:?}");
            assert_eq!(received(&requests, "POST")["edgeRules"], authoring());
        }
    }
}

#[test]
fn an_explicit_or_saved_service_cannot_consume_a_selection_approval() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(FILE), RULES).unwrap();
    for explicit in [true, false] {
        if !explicit {
            std::fs::create_dir_all(root.path().join(".onreza")).unwrap();
            std::fs::write(
                root.path().join(".onreza/environment.json"),
                json!({"version":1,"environmentId":ENVIRONMENT,"serviceId":SERVICE}).to_string(),
            )
            .unwrap();
        }
        let (api, calls) = rules_api("functions/publish", json!({}));
        let result = command_in_scope(
            root.path(),
            &api,
            "--json",
            "publish",
            "preview",
            explicit.then_some(SERVICE),
            &["--access-request-id", PROJECT],
        )
        .output()
        .unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(
            stdout_json(&result)["error"]
                .as_str()
                .unwrap()
                .contains("skips the approved"),
            "{result:?}"
        );
        assert!(calls.try_recv().is_err());
    }
}

#[test]
fn publish_waits_for_the_queued_deployment_and_reports_the_terminal_result() {
    let response = json!({"projectId":PROJECT,"environmentId":ENVIRONMENT,
        "deploymentId":DEPLOYMENT,"activationStatus":"QUEUED","functionCount":0,
        "edgeRuleSetPublished":true,"warnings":[]});
    for terminal in ["live", "failed"] {
        let (api, requests) = rules_api_with_publish(
            "functions/publish",
            response.clone(),
            USER,
            terminal,
            false,
            "preview",
        );
        let project = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join(FILE), RULES).unwrap();
        let output = command(
            project.path(),
            &api,
            "--json",
            "publish",
            &["--wait", "--wait-timeout", "2"],
        )
        .output()
        .unwrap();
        assert_eq!(output.status.success(), terminal == "live", "{output:?}");
        assert_eq!(received(&requests, "POST")["edgeRules"], authoring());
        let result = stdout_json(&output);
        if terminal == "live" {
            assert_eq!(result["result"]["activationStatus"], "QUEUED");
            assert_eq!(
                result["activation"],
                json!({"deploymentId":DEPLOYMENT,"status":"LIVE","url":"https://example.test"})
            );
        } else {
            assert_eq!(result["code"], "DEPLOY_FAILED");
            assert_eq!(result["details"]["deploymentId"], DEPLOYMENT);
        }
    }
}

#[test]
fn force_does_not_replace_the_explicit_user_baseline() {
    const STALE_USER: &str = "00000000-0000-0000-0000-000000000033";
    let response = json!({"projectId":PROJECT,"environmentId":ENVIRONMENT,
        "deploymentId":DEPLOYMENT,"activationStatus":"QUEUED","functionCount":0,
        "edgeRuleSetPublished":true,"warnings":[]});
    let (api, requests) = rules_api_with_publish(
        "functions/publish",
        response,
        STALE_USER,
        "live",
        true,
        "preview",
    );
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(FILE), RULES).unwrap();
    let output = command(
        project.path(),
        &api,
        "--json",
        "publish",
        &["--force-rules", "--expected-user-id", STALE_USER],
    )
    .output()
    .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(received(&requests, "POST")["edgeRulesForce"], true);
    let result = stdout_json(&output);
    assert_eq!(result["code"], "CONFLICT");
    assert!(
        result["hint"]
            .as_str()
            .unwrap()
            .contains("nrz rules status")
    );
    assert!(
        requests.try_recv().is_err(),
        "publish repeated after conflict"
    );
}

#[test]
fn effective_and_explain_expose_the_selected_service_snapshot() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join(FILE), RULES).unwrap();
    let mut snapshot = active_rules();
    snapshot["runtimeReleaseId"] = json!(DEPLOYMENT);
    snapshot["effectiveRuleSet"] = json!({"id":DEPLOYMENT,"version":7,"checksum":"effective",
        "rules":[{"producer":"nextjs","rule":{"id":"adapter-rule","action":{"type":"log"}}}]});
    let (api, requests) = rules_api("edge-rules", snapshot.clone());
    let output = command(project.path(), &api, "--json", "status", &["--effective"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(received(&requests, "GET").is_null());
    let result = stdout_json(&output);
    assert_eq!(result["projectId"], PROJECT);
    assert_eq!(result["environmentId"], ENVIRONMENT);
    assert_eq!(result["serviceId"], SERVICE);
    assert_eq!(result["runtimeReleaseId"], DEPLOYMENT);
    assert_eq!(result["effectiveRuleSet"], snapshot["effectiveRuleSet"]);

    let explanation = json!({"serviceId":SERVICE,"runtimeReleaseId":DEPLOYMENT,"deploymentId":DEPLOYMENT,
        "explanation":{"steps":[{"id":"adapter-rule","producer":"nextjs","action":"redirect","outcome":"stop"}],
        "unresolved":["domain","static_file"],"status":301,"location":"/docs"}});
    let (api, requests) = rules_api("edge-rules/explain", explanation.clone());
    for flags in [
        &[][..],
        &[
            "--local",
            "--method",
            "head",
            "--header",
            "Accept: text/html",
            "--country",
            "ru",
            "--asn",
            "64512",
            "--client-ip",
            "192.0.2.1",
        ][..],
    ] {
        let output = command(project.path(), &api, "--json", "explain", flags)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let mut scoped_explanation = explanation.clone();
        scoped_explanation["projectId"] = json!(PROJECT);
        scoped_explanation["environmentId"] = json!(ENVIRONMENT);
        assert_eq!(stdout_json(&output), scoped_explanation);
        let body = received(&requests, "POST");
        if flags.is_empty() {
            assert_eq!(body, json!({"url":"https://example.test/guide?draft=1"}));
        } else {
            assert_eq!(
                body,
                json!({"url":"https://example.test/guide?draft=1",
                "method":"HEAD","edgeRules":authoring(),"headers":{"accept":"text/html"},
                "country":"RU","asn":64512,"clientIp":"192.0.2.1"})
            );
        }
    }
}

#[test]
fn pull_requires_a_confirmed_service_and_serving_snapshot_before_writing() {
    for (service, known, code) in [
        (Value::Null, true, "EDGE_RULES_SCOPE_UNCONFIRMED"),
        (json!(PROJECT), true, "EDGE_RULES_SCOPE_UNCONFIRMED"),
        (json!(SERVICE), false, "EDGE_RULES_SNAPSHOT_UNAVAILABLE"),
    ] {
        let project = tempfile::tempdir().unwrap();
        let mut snapshot = active_rules();
        snapshot["serviceId"] = service;
        snapshot["activeKnown"] = json!(known);
        let (api, requests) = rules_api("edge-rules", snapshot);
        let output = command(project.path(), &api, "--json", "pull", &[])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(stdout_json(&output)["code"], code);
        assert!(received(&requests, "GET").is_null());
        assert!(!project.path().join(FILE).exists());
    }
}
