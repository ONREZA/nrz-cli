use super::{nrz, stdout_json, support};
use axum::{
    Json, Router,
    extract::Path as RoutePath,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

const PROJECT: &str = "019f38da-5555-7000-8000-000000000033";
const SERVICE: &str = "019f38da-5555-7000-8000-000000000034";
const ENVIRONMENT: &str = "019f38da-5555-7000-8000-000000000035";
const RELEASE: &str = "019f38da-5555-7000-8000-000000000036";
const REQUEST: &str = "019f38da-5555-7000-8000-000000000037";

fn command(root: &Path, api: &str, action: &str) -> assert_cmd::Command {
    let mut cmd = nrz();
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("NRZ_") {
            cmd.env_remove(name);
        }
    }
    cmd.current_dir(root)
        .env("NRZ_API_URL", api)
        .env_remove("ONREZA_OUTPUT_DIR")
        .args(["--json", "--token", "fixture", action]);
    if action == "deploy" {
        cmd.arg("checkout");
    } else if action == "rollback" {
        cmd.args(["--release-id", RELEASE]);
    }
    cmd.args(["--project-id", PROJECT, "--environment", "preview"])
        .timeout(std::time::Duration::from_secs(12));
    cmd
}

fn invoke(root: &Path, api: &str, action: &str, id: Option<&str>) -> std::process::Output {
    let mut cmd = command(root, api, action);
    cmd.args(["--service-id", SERVICE]);
    if let Some(id) = id {
        cmd.args(["--access-request-id", id]);
    }
    cmd.output().unwrap()
}

fn directory() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let checkout = root.path().join("checkout");
    std::fs::create_dir(&checkout).unwrap();
    std::fs::write(checkout.join("index.html"), "first").unwrap();
    root
}

fn resolution() -> Router {
    track_resolution(Arc::default())
}

fn track_resolution(resolutions: Arc<Mutex<Vec<(HeaderMap, Value)>>>) -> Router {
    Router::new()
        .route(
            &format!("/v1/projects/{PROJECT}/execution-context/resolve"),
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    resolutions.lock().unwrap().push((headers, body.clone()));
                    Json(nrz_api::Resolve200Response {
                        context: nrz_api::Resolve200ResponseContext {
                            workspace_id: PROJECT.parse().unwrap(),
                            product_id: PROJECT.parse().unwrap(),
                            service_id: body["serviceId"]
                                .as_str()
                                .unwrap_or(SERVICE)
                                .parse()
                                .unwrap(),
                            product_environment_id: ENVIRONMENT.parse().unwrap(),
                            workspace_environment_id: ENVIRONMENT.parse().unwrap(),
                            workspace_binding_generation: "8".into(),
                            selection_source: nrz_api::ResolveRequestBodySelectionSource::Explicit,
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                },
            ),
        )
        .route(
            &format!("/v1/environments/{ENVIRONMENT}/serving"),
            get(|| async {
                let mut serving = nrz_api::Serving200Response {
                    environment_id: ENVIRONMENT.parse().unwrap(),
                    ..Default::default()
                };
                serving.desired.generation = "9".to_string();
                Json(serving)
            }),
        )
}

fn observed() -> (StatusCode, Json<Value>) {
    (
        StatusCode::FORBIDDEN,
        Json(json!({"code":"FORBIDDEN","message":"observed request"})),
    )
}

#[test]
fn post_admission_and_unrelated_approvals_never_start_a_local_deployment() {
    for command in [
        format!("GET /v1/deployments/{RELEASE}/status"),
        format!("POST /v1/deployments/{RELEASE}/source-v2/metadata"),
        format!("POST /v1/projects/{SERVICE}/deployments/admit"),
        format!("POST /v1/projects/{PROJECT}/deployments/admit-set"),
        format!("POST /v1/projects/{SERVICE}/execution-context/resolve"),
        format!("GET /v1/projects/{PROJECT}"), // Explicit Service selections skip this read.
    ] {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let requests = calls.clone();
        let app = Router::new()
            .route(
                &format!("/v1/access/approvals/{REQUEST}"),
                get(move || async move {
                    Json(json!({"id":REQUEST, "command":command, "status":"approved"}))
                }),
            )
            .fallback(move |uri: axum::http::Uri| {
                requests.lock().unwrap().push(uri);
                async { observed() }
            });
        let result = invoke(
            directory().path(),
            &support::api_mock::spawn(app),
            "deploy",
            Some(REQUEST),
        );
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert!(
            stdout_json(&result)["error"]
                .as_str()
                .unwrap()
                .contains("cannot start a local deployment"),
            "{result:?}"
        );
        assert!(calls.lock().unwrap().is_empty());
    }
}

#[test]
fn synthetic_revision_and_activation_key_survive_reentry_only_for_the_original_step() {
    for action in ["deploy", "rollback"] {
        let root = directory();
        let path = if action == "deploy" {
            format!("/v1/projects/{PROJECT}/deployments/admit")
        } else {
            format!("/v1/environments/{ENVIRONMENT}/actions/activate-release")
        };
        let approved = format!("POST {path}");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let observed_requests = requests.clone();
        let app = resolution()
            .route(
                &path,
                post(move |headers: HeaderMap, Json(body): Json<Value>| {
                    let id = headers["x-access-request-id"]
                        .to_str()
                        .unwrap()
                        .parse::<Uuid>()
                        .unwrap();
                    let key = headers
                        .get("idempotency-key")
                        .map(|v| v.to_str().unwrap().to_string());
                    observed_requests.lock().unwrap().push((id, key, body));
                    async { observed() }
                }),
            )
            .route(
                "/v1/access/approvals/{id}",
                get(move |RoutePath(id): RoutePath<String>| {
                    let command = match id.as_str() {
                        REQUEST => format!("POST /v1/projects/{PROJECT}/execution-context/resolve"),
                        ENVIRONMENT => format!("GET /v1/environments/{ENVIRONMENT}/serving"),
                        SERVICE => {
                            format!("POST /v1/environments/{SERVICE}/actions/activate-release")
                        }
                        _ => approved.clone(),
                    };
                    async move { Json(json!({"id":id, "command":command, "status":"approved"})) }
                }),
            );
        let api = support::api_mock::spawn(app);
        let run = |id: Option<&str>| {
            let result = invoke(root.path(), &api, action, id);
            assert_eq!(result.status.code(), Some(1), "{result:?}");
            if action == "rollback" {
                assert_eq!(
                    stdout_json(&result)["error"],
                    "failed to request environment release activation: API error (403 FORBIDDEN): observed request",
                    "{result:?}"
                );
            } else {
                assert_eq!(stdout_json(&result)["code"], "FORBIDDEN", "{result:?}");
            }
        };
        run(None);
        let id = requests.lock().unwrap()[0].0;
        assert_eq!(id.get_version_num(), 7);
        run(Some(&id.to_string()));
        run(Some(REQUEST));
        if action == "rollback" {
            run(Some(ENVIRONMENT));
            let wrong = invoke(root.path(), &api, action, Some(SERVICE));
            assert_eq!(wrong.status.code(), Some(1));
            assert!(
                stdout_json(&wrong)["error"]
                    .as_str()
                    .unwrap()
                    .contains("cannot activate")
            );
        }
        let calls = requests.lock().unwrap();
        assert_eq!(calls.len(), if action == "rollback" { 4 } else { 3 });
        assert_eq!(calls[0], calls[1]);
        assert_ne!(calls[2].0, id);
        assert_ne!(calls[2].0.to_string(), REQUEST);
        let identity = |index: usize| {
            let (request, key, body) = &calls[index];
            let value = if action == "deploy" {
                assert!(key.is_none());
                body["commitSha"].as_str().unwrap()
            } else {
                assert_eq!(body["expectedGeneration"], "9");
                key.as_deref().unwrap()
            };
            let key = Uuid::parse_str(value).unwrap();
            assert_eq!(key.get_version_num(), 7);
            assert_ne!(key, *request);
            key
        };
        assert_ne!(identity(0), identity(2));
        if action == "rollback" {
            assert_ne!(identity(0), identity(3));
            assert_ne!(calls[3].0.to_string(), ENVIRONMENT);
        }
    }
}

#[test]
fn deployment_rechecks_the_selected_checkout_after_waiting() {
    for change in ["none", "revision", "branch"] {
        let root = directory();
        let checkout = root.path().join("checkout");
        support::git(&checkout, &["init", "--initial-branch=before"]);
        support::git(&checkout, &["add", "index.html"]);
        support::git(&checkout, &["commit", "-m", "original"]);
        let commit = support::git(&checkout, &["rev-parse", "HEAD"]);
        let admissions = Arc::new(Mutex::new(Vec::new()));
        let calls = admissions.clone();
        let app = resolution()
            .route(&format!("/v1/projects/{PROJECT}/deployments/admit"),post(move |headers:HeaderMap,Json(body):Json<Value>| {
                let mut requests = calls.lock().unwrap();
                requests.push((headers,body));
                let first = requests.len()==1;
                async move {
                    if first {
                        review_needed(REQUEST)
                    } else { observed() }
                }
            }))
            .route(&format!("/v1/access/approvals/{REQUEST}"), get(move || {
                match change {
                    "revision" => {
                        std::fs::write(checkout.join("index.html"),"new source").unwrap();
                        support::git(&checkout,&["commit","-am","other source"]);
                    }
                    "branch" => { support::git(&checkout,&["switch","-c","after"]); }
                    _ => {}
                }
                async { Json(json!({"id":REQUEST,"status":"approved","digest":"a".repeat(64),"expiresAt":"2099-01-01T00:00:00Z"})) }
            }));
        let result = invoke(root.path(), &support::api_mock::spawn(app), "deploy", None);
        let calls = admissions.lock().unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        assert_eq!(
            calls.len(),
            if change == "none" { 2 } else { 1 },
            "{result:?}"
        );
        assert_eq!(calls[0].1["branch"], "before");
        assert_eq!(calls[0].1["commitSha"], commit);
        if change == "none" {
            assert_eq!(calls[1].0["x-access-request-id"], REQUEST);
            assert_eq!(calls[1].1, calls[0].1);
        } else {
            assert!(
                stdout_json(&result)["error"]
                    .as_str()
                    .unwrap()
                    .contains("Git revision"),
                "{result:?}"
            );
        }
    }
}

#[test]
fn deployment_set_can_resume_selection_before_the_receipt_exists() {
    for (command, valid) in [
        (format!("GET /v1/projects/{PROJECT}/services"), true),
        (
            format!("POST /v1/projects/{PROJECT}/execution-context/resolve"),
            true,
        ),
        (format!("GET /v1/environments/{ENVIRONMENT}/serving"), true),
        (format!("GET /v1/environments/{PROJECT}/serving"), false),
    ] {
        let admitted = Arc::new(Mutex::new(Vec::new()));
        let requests = admitted.clone();
        let app = resolution()
            .route(
                &format!("/v1/access/approvals/{REQUEST}"),
                get(move || async move {
                    Json(json!({"id":REQUEST, "command":command, "status":"approved"}))
                }),
            )
            .route(
                &format!("/v1/projects/{PROJECT}/services"),
                get(|| async {
                    Json(json!({"permissions":[],"sources":[],"services":[{
                        "serviceId":SERVICE,"name":"site","sourceId":PROJECT,"sourceRef":"main",
                        "rootDirectory":".","sourceType":"GIT","gitUrl":null,"sourceUrl":null,
                        "deletionRequestedAt":null,"isDefault":true
                    }]}))
                }),
            )
            .route(
                "/v1/deployments/set",
                post(move |headers: HeaderMap| {
                    requests.lock().unwrap().push(headers);
                    async { observed() }
                }),
            );
        let result = invoke(
            directory().path(),
            &support::api_mock::spawn(app),
            "deploy-set",
            Some(REQUEST),
        );
        let calls = admitted.lock().unwrap();
        assert_eq!(calls.len(), usize::from(valid), "{result:?}");
        if valid {
            assert_ne!(calls[0]["x-access-request-id"], REQUEST);
            assert!(!calls[0].contains_key("x-access-command"));
        } else {
            assert!(
                stdout_json(&result)["error"]
                    .as_str()
                    .unwrap()
                    .contains("deployment-set environment"),
                "{result:?}"
            );
        }
    }
}

fn review_needed(id: &str) -> (StatusCode, Json<Value>) {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "code":"CONFLICT","message":"approval",
            "details":{"reason":"APPROVAL_REQUIRED","requestId":id,"digest":"a".repeat(64)}
        })),
    )
}

#[test]
fn default_service_settings_wait_for_their_own_decision_when_resuming_admission() {
    let root = directory();
    let settings = Arc::new(Mutex::new(Vec::new()));
    let reads = settings.clone();
    let admissions = Arc::new(Mutex::new(Vec::new()));
    let writes = admissions.clone();
    let app = resolution()
        .route("/v1/access/approvals/{id}", get(|RoutePath(id):RoutePath<String>| async move {
            let command = if id == REQUEST {
                format!("POST /v1/projects/{PROJECT}/deployments/admit")
            } else {
                assert_eq!(id, RELEASE);
                format!("GET /v1/projects/{PROJECT}")
            };
            Json(json!({"id":id,"status":"approved","command":command,"digest":"a".repeat(64),"expiresAt":"2099-01-01T00:00:00Z"}))
        }))
        .route(&format!("/v1/projects/{PROJECT}"),get(move |headers:HeaderMap| {
            let mut observed = reads.lock().unwrap();
            observed.push(headers);
            let first = observed.len() == 1;
            async move {
                if first {
                    return review_needed(RELEASE);
                }
                (StatusCode::OK, Json(json!(nrz_api::Project200Response3 {
                    id:PROJECT.parse().unwrap(),
                    application:Some(nrz_api::Project200Response3Application {
                        service_id:SERVICE.parse().unwrap(),..Default::default()
                    }),
                    root_directory:Some(".".into()),
                    node_version:Some("NODE_22".into()),
                    package_manager:Some(nrz_api::ServiceRequestBodyPackageManager::Npm),
                    ..Default::default()
                })))
            }
        }))
        .route(&format!("/v1/projects/{PROJECT}/deployments/admit"),post(move |headers:HeaderMap| {
            writes.lock().unwrap().push(headers);
            async {observed()}
        }));
    let result = command(root.path(), &support::api_mock::spawn(app), "deploy")
        .args(["--access-request-id", REQUEST])
        .output()
        .unwrap();
    assert_eq!(stdout_json(&result)["code"], "FORBIDDEN", "{result:?}");
    let settings = settings.lock().unwrap();
    assert_eq!(settings.len(), 2);
    assert_eq!(
        settings[0]["x-access-command"],
        format!("POST /v1/projects/{PROJECT}/deployments/admit")
    );
    assert_eq!(settings[1]["x-access-request-id"], RELEASE);
    let admissions = admissions.lock().unwrap();
    assert_eq!(admissions.len(), 1);
    assert_eq!(admissions[0]["x-access-request-id"], REQUEST);
}

#[test]
fn changed_local_member_blocks_the_whole_set_before_first_admission() {
    let root = directory();
    let first = root.path().join("checkout");
    let second = root.path().join("second");
    std::fs::create_dir(&second).unwrap();
    for path in [&first, &second] {
        support::git(path, &["init", "--initial-branch=main"]);
        support::git(path, &["commit", "--allow-empty", "-m", "original"]);
    }
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let admissions = attempts.clone();
    let path = format!("/v1/projects/{PROJECT}/deployments/admit-set");
    let resolved = Arc::new(Mutex::new(Vec::new()));
    let app=track_resolution(resolved.clone())
        .route(&format!("/v1/projects/{PROJECT}/services"),get(|| async {
            Json(json!({"services":([SERVICE,RELEASE].map(|id|json!({
                "serviceId":id,"name":id,"sourceId":PROJECT,"sourceRef":"main","rootDirectory":".","sourceType":"CLI",
                "gitUrl":null,"sourceUrl":null,"deletionRequestedAt":null,"isDefault":id==SERVICE
            }))),"permissions":[],"sources":[]}))
        }))
        .route(&path,post(move |Json(body):Json<Value>| {
            admissions.lock().unwrap().push(body);
            async { review_needed(REQUEST) }
        }))
        .route("/v1/access/approvals/{id}",get(move |RoutePath(id):RoutePath<String>| async move {
            if id == SERVICE {
                return Json(json!({"id":id,"command":format!("POST /v1/projects/{PROJECT}/execution-context/resolve"), "status":"approved",
                    "consequences":[format!("body.serviceId {}",json!(RELEASE))]}));
            }
            let status = if id == REQUEST {"approved"} else {"pending"};
            Json(json!({"id":id,"command":format!("POST {path}"),"status":status}))
        }));
    let api = support::api_mock::spawn(app);
    let key = Uuid::now_v7().to_string();
    let run = |review: Option<&str>| {
        let mut cmd = command(root.path(), &api, "deploy-set");
        cmd.args([
            "--all",
            "--idempotency-key",
            &key,
            "--local",
            &format!("{SERVICE}={}", first.display()),
            "--local",
            &format!("{RELEASE}={}", second.display()),
        ]);
        if let Some(id) = review {
            cmd.args(["--access-request-id", id]);
        }
        let result = cmd.output().unwrap();
        assert_eq!(result.status.code(), Some(1), "{result:?}");
        stdout_json(&result)
    };
    let pending = run(Some(SERVICE));
    assert_eq!(pending["code"], "APPROVAL_REQUIRED", "{pending}");
    {
        let calls = resolved.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0["x-access-request-id"], SERVICE);
        assert_eq!(calls[0].1["serviceId"], RELEASE);
        assert!(!calls[1].0.contains_key("x-access-request-id"));
        assert_eq!(calls[1].1["serviceId"], SERVICE);
    }
    assert_eq!(
        attempts.lock().unwrap()[0]["services"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    support::git(&second, &["switch", "-c", "different"]);
    for review in [None, Some(ENVIRONMENT), Some(REQUEST)] {
        let result = run(review);
        assert!(
            result["error"].as_str().unwrap().contains(RELEASE),
            "{result}"
        );
        assert_eq!(result["details"]["idempotencyKey"], key);
        assert_eq!(attempts.lock().unwrap().len(), 1);
    }
    support::git(&second, &["switch", "main"]);
    support::git(&first, &["commit", "--allow-empty", "-m", "new source"]);
    let result = run(Some(REQUEST));
    assert!(
        result["error"].as_str().unwrap().contains(SERVICE),
        "{result}"
    );
    assert_eq!(attempts.lock().unwrap().len(), 1);
}
