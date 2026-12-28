use super::*;
use axum::{
    body::{Body, Bytes, to_bytes},
    extract::Request,
    middleware::{Next, from_fn},
    response::Response,
};

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
#[derive(Default)]
struct Approvals {
    pending: Option<(String, String, Bytes)>,
    completed: Vec<String>,
    polls: u32,
}

async fn gate(log: Arc<Mutex<Approvals>>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    if let Some(id) = path.strip_prefix("/v1/access/approvals/") {
        let mut state = log.lock().unwrap();
        assert_eq!(id, state.pending.as_ref().unwrap().0);
        state.polls += 1;
        return Json(json!({"id":id,"digest":DIGEST,"expiresAt":(chrono::Utc::now()+chrono::Duration::minutes(20)).to_rfc3339(),
            "status":if state.polls==1{"pending"}else{"approved"}})).into_response();
    }
    if ![
        "/execution-context/resolve",
        "/runner-context",
        "/status",
        "/deployments/admit",
        "/execution-context/materialize",
        "/source-v2/metadata",
        "/static-source-v2/admit",
    ]
    .iter()
    .any(|tail| path.ends_with(tail))
    {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, 1 << 22).await.unwrap();
    {
        let mut state = log.lock().unwrap();
        if let Some((id, original, input)) = state.pending.take() {
            assert_eq!(original, path);
            assert_eq!(input, bytes);
            assert_eq!(parts.headers["x-access-request-id"], id);
            state.completed.push(path);
        } else {
            assert!(parts.headers.get("x-access-request-id").is_none());
            let id = uuid::Uuid::now_v7().to_string();
            state.pending = Some((id.clone(), path, bytes));
            return (StatusCode::CONFLICT,Json(json!({"code":"CONFLICT","message":"Approval","details":{"reason":"APPROVAL_REQUIRED","digest":DIGEST,"requestId":id}}))).into_response();
        }
    }
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

#[test]
fn deployment_waits_for_each_approval_without_rebuilding_or_admitting_again() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let approvals = Arc::new(Mutex::new(Approvals::default()));
    let gate_log = approvals.clone();
    let project = tempfile::tempdir().unwrap();
    fs::write(project.path().join("index.html"), "approved deployment").unwrap();
    support::git(project.path(), &["init", "--initial-branch=main"]);
    support::git(project.path(), &["add", "index.html"]);
    support::git(project.path(), &["commit", "-m", "approved revision"]);
    let app = edge_build_router(EdgeBuildApiState {
        revision: main_revision(support::git(project.path(), &["rev-parse", "HEAD"])),
        deployment_id: uuid::Uuid::now_v7().to_string(),
        retry_count: 0,
        requests: requests.clone(),
        application_runtime: serde_json::Value::Null,
        build_command: None,
        install_command: None,
        build_toolchain: Some(json!({"family":"NODE"})),
        framework_preset: None,
        package_manager: "NPM",
        commands_are_presets: false,
        output_directory: None,
        ignored_build_behavior: "AUTOMATIC",
    })
    .layer(from_fn(move |request, next| {
        gate(gate_log.clone(), request, next)
    }));
    let context = edge_build_execution_context();
    let output = nrz()
        .current_dir(project.path())
        .env("NRZ_API_URL", support::api_mock::spawn(app))
        .env("NRZ_LOG_UPLOAD", "0")
        .args([
            "--json",
            "--token",
            "fixture-token",
            "deploy",
            ".",
            "--project-id",
            context["projectId"].as_str().unwrap(),
            "--service-id",
            context["serviceId"].as_str().unwrap(),
            "--environment",
            "preview",
            "--skip-build",
            "--skip-install",
        ])
        .output()
        .unwrap();
    let logs = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{logs} {} {:?}",
        String::from_utf8_lossy(&output.stdout),
        requests.lock().unwrap()
    );
    assert_eq!(stdout_json(&output)["status"], "live");
    assert_eq!(logs.matches("APPROVAL_REQUIRED").count(), 7);
    assert_eq!(logs.matches("Build deadline").count(), 4);
    let list = requests.lock().unwrap();
    assert!(!list.iter().any(|path| path.contains("fail-before-source")));
    let approvals = approvals.lock().unwrap();
    assert_eq!(approvals.completed.len(), 7);
    assert_eq!(approvals.polls, 8);
    for path in &approvals.completed {
        assert_eq!(list.iter().filter(|r| r.ends_with(path)).count(), 1);
    }
}
