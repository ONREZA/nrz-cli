use super::*;

#[test]
fn functions_runtime_status_json_emits_single_object_without_downloading() {
    let temp = tempfile::tempdir().unwrap();

    let mut cmd = nrz();
    cmd.current_dir(&temp)
        .env("XDG_CACHE_HOME", temp.path())
        .args(["functions", "runtime", "status", "--json"]);
    let output = cmd.output().unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines = stdout.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 1, "expected one JSON object, got: {stdout}");
    let value: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    let pinned: serde_json::Value =
        serde_json::from_str(include_str!("../../assets/functions-runtime.lock.json")).unwrap();
    assert_eq!(value["runtimeReleaseId"], pinned["runtimeReleaseId"]);
    assert_eq!(value["installed"], false);
    assert!(
        value["target"]
            .as_str()
            .is_some_and(|target| !target.is_empty())
    );
}

#[test]
fn functions_runtime_help_exposes_cache_management_commands() {
    let mut cmd = nrz();
    cmd.args(["functions", "runtime", "--help"]);
    let output = cmd.output().unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    for command in ["install", "status", "path"] {
        assert!(
            stdout.contains(command),
            "missing runtime command {command}"
        );
    }
}

#[test]
fn functions_check_json_accepts_static_rules_only_project() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("onreza.rules.toml"),
        r#"
schemaVersion = "EDGE_RULE_SET_V1"
source = { origin = "build" }

[[rules]]
id = "redirect-old"
condition.path = { type = "prefix", value = "/old" }
action = { type = "redirect", target = "/new" }
"#,
    )
    .unwrap();

    let mut cmd = nrz();
    cmd.current_dir(&temp)
        .args(["functions", "check", "--json"]);
    let output = cmd.output().unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(value["functions"].as_array().unwrap().len(), 0);
    assert_eq!(value["edgeRules"]["ruleCount"], 1);
    assert_eq!(value["edgeRules"]["rules"][0]["id"], "redirect-old");
    assert_eq!(value["edgeRules"]["rules"][0]["position"], 0);
    assert_eq!(value["edgeRules"]["rules"][0]["action"], "redirect");
}

#[test]
fn functions_invoke_approves_listing_and_active_revision_separately() {
    use axum::{
        Json, Router,
        body::Bytes,
        http::{HeaderMap, Method, StatusCode, Uri},
        routing::any,
    };
    use serde_json::Value;

    let [project, env, service, function, revision] = std::array::from_fn(|_| uuid::Uuid::now_v7());
    let list_vote = uuid::Uuid::now_v7();
    let invoke_vote = uuid::Uuid::now_v7();
    let list = format!("/v1/projects/{project}/function-activations/environments/{env}/functions");
    let invoke = format!("{list}/{function}/revisions/{revision}/test-invoke");
    let mut resolved = nrz_api::Resolve200Response::default();
    resolved.context.product_id = project;
    resolved.context.product_environment_id = env;
    resolved.context.service_id = service;
    resolved.context.environment_name = "preview".into();
    let mut item = nrz_api::FunctionListResponseItem {
        id: function,
        name: "hello".into(),
        ..Default::default()
    };
    item.activation.active_revision_id = revision;
    item.activation.active_revision.id = revision;
    let challenge = |id, digest: &str| {
        json!({"code":"CONFLICT","message":"approval","details":{
            "reason":"APPROVAL_REQUIRED","requestId":id,"digest":digest.repeat(64)}})
    };
    let approved = |id, digest: &str| {
        json!({"id":id,"digest":digest.repeat(64),
            "expiresAt":"2099-01-01T00:00:00Z","status":"approved"})
    };
    let responses = [
        json!(resolved),
        challenge(list_vote, "a"),
        approved(list_vote, "a"),
        json!({"functions":[item],"publishAttempts":[]}),
        challenge(invoke_vote, "b"),
        approved(invoke_vote, "b"),
        json!({
            "invocation":{"invocationId":"run","ok":true,"response":{"status":201,"bodyBase64":"e30="}},
            "debugTrace":{},"revision":{"id":revision,"functionId":function,"sourceSnapshotId":revision}
        }),
    ];
    let responses = std::sync::Arc::new(std::sync::Mutex::new(responses.into_iter()));
    let (sender, calls) = std::sync::mpsc::channel();
    let app = Router::new().fallback(any(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let sender = sender.clone();
            let response = responses.lock().unwrap().next().unwrap();
            async move {
                assert_eq!(headers["X-API-Key"], "test-token");
                let vote = headers
                    .get("x-access-request-id")
                    .map(|v| v.to_str().unwrap().parse::<uuid::Uuid>().unwrap());
                let payload = if body.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_slice(&body).unwrap()
                };
                sender
                    .send((method, uri.to_string(), vote, payload))
                    .unwrap();
                let status = if response["code"] == "CONFLICT" {
                    StatusCode::CONFLICT
                } else {
                    StatusCode::OK
                };
                (status, Json(response))
            }
        },
    ));
    let temp = tempfile::tempdir().unwrap();
    let output = nrz()
        .current_dir(temp.path())
        .env("NRZ_API_URL", support::api_mock::spawn(app))
        .env_remove("NRZ_ACCESS_REQUEST_ID")
        .env_remove("NRZ_WORKSPACE")
        .args([
            "--json",
            "--token",
            "test-token",
            "functions",
            "invoke",
            "hello",
            "--project-id",
            &project.to_string(),
            "--service-id",
            &service.to_string(),
            "--environment",
            "preview",
            "--method",
            "POST",
            "--path",
            "/test",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let result = stdout_json(&output);
    assert_eq!(result["functionName"], "hello");
    assert_eq!(result["functionId"], json!(function));
    assert_eq!(result["environmentId"], json!(env));
    assert_eq!(result["revisionId"], json!(revision));
    assert_eq!(result["result"]["invocation"]["response"]["status"], 201);
    assert_eq!(
        result["result"]["invocation"]["response"]["bodyBase64"],
        "e30="
    );
    let listing = format!("{list}?serviceId={service}");
    let selection = json!({"serviceId":service,"environment":"preview","sourceRef":null,"selectionSource":"EXPLICIT"});
    let request =
        json!({"method":"POST","path":"/test","host":"test-invoke.onreza.internal","headers":[]});
    let resolve = format!("/v1/projects/{project}/execution-context/resolve");
    let vote = |id| format!("/v1/access/approvals/{id}");
    assert_eq!(
        calls.try_iter().collect::<Vec<_>>(),
        [
            (Method::POST, resolve, None, selection),
            (Method::GET, listing.clone(), None, Value::Null),
            (Method::GET, vote(list_vote), None, Value::Null),
            (Method::GET, listing, Some(list_vote), Value::Null),
            (Method::POST, invoke.clone(), None, request.clone()),
            (Method::GET, vote(invoke_vote), None, Value::Null),
            (Method::POST, invoke, Some(invoke_vote), request),
        ]
    );
}
