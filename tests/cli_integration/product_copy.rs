use super::{nrz, stdout_json, support};
use axum::{Json, Router, extract::Request, http::Method, routing::any};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

const PRODUCT: &str = "00000000-0000-4000-8000-000000000001";
const ENVIRONMENT: &str = "00000000-0000-4000-8000-000000000002";
const SOURCE: &str = "00000000-0000-4000-8000-000000000003";
const SERVICE: &str = "00000000-0000-4000-8000-000000000004";
const FORK: &str = "00000000-0000-4000-8000-000000000005";
const TARGET: &str = "00000000-0000-4000-8000-000000000006";
const COMPOSITION: &str = "00000000-0000-4000-8000-000000000007";
const PREPARATION: &str = "00000000-0000-4000-8000-000000000008";
const RELEASE: &str = "00000000-0000-4000-8000-000000000009";
const KEY: &str = "019b8952-ca22-76f0-b134-88becec7c62a";

struct RequestRecord {
    method: Method,
    idempotency_key: Option<String>,
    body: Value,
}

fn mock_api(path: &str, response: Value) -> (String, Receiver<RequestRecord>) {
    let (sender, received) = channel();
    let app = Router::new().route(
        path,
        any(move |request: Request| {
            let response = response.clone();
            let sender = sender.clone();
            async move {
                assert_eq!(request.headers()["X-API-Key"], "test-token");
                let method = request.method().clone();
                let idempotency_key = request
                    .headers()
                    .get("Idempotency-Key")
                    .map(|value| value.to_str().unwrap().to_owned());
                let bytes = axum::body::to_bytes(request.into_body(), 64 * 1024)
                    .await
                    .unwrap();
                let body = if bytes.is_empty() {
                    Value::Null
                } else {
                    serde_json::from_slice(&bytes).unwrap()
                };
                sender
                    .send(RequestRecord {
                        method,
                        idempotency_key,
                        body,
                    })
                    .unwrap();
                Json(response)
            }
        }),
    );
    (support::api_mock::spawn(app), received)
}

fn invoke(api: &str, directory: &Path, args: &[&str]) -> std::process::Output {
    nrz()
        .current_dir(directory)
        .env("NRZ_API_URL", api)
        .args(["--json", "--token", "test-token"])
        .args(args)
        .output()
        .unwrap()
}

fn plan_spec() -> Value {
    json!({"parentEnvironmentId": ENVIRONMENT, "expiresAt": "2026-11-20T00:00:00Z",
        "idempotencyKey": "copy-intent-1", "approvedSecretIds": [],
        "databases": [{"sourceDatabaseEnvironmentId": SOURCE, "mode": "fork"}]})
}

fn plan_response() -> Value {
    json!({"hidden":true,"targetAvailable": true, "parent": {"environmentId": ENVIRONMENT, "productId": PRODUCT,
        "workspaceId": PRODUCT, "sourceReleaseId": RELEASE, "permanent": true, "working": true},
        "services": [], "bindings": [{"sourceDatabaseEnvironmentId": SOURCE, "serviceId": SERVICE,
            "envVarName": "DATABASE_URL", "autoInjectDbUrl": true, "isFunctionsDefault": false,
            "managedUserId": KEY}],
        "resources": [{"sourceDatabaseEnvironmentId": SOURCE, "databaseId": PREPARATION,
            "providerDatabaseId": "db-parent", "sourceProviderBranchId": "br-parent",
            "ownerProductId": PRODUCT, "configuredCu": "0.5", "mode": "fork"}],
        "secrets": [], "blockers": [], "access": "restricted",
        "expiresAt": "2026-11-20T00:00:00Z", "estimate": {"currency": "RUB", "knownCostCents": "123.456789",
            "coverage": "PARTIAL", "components": [], "assumptions": ["Usage is not final"]}})
}

fn fork_response() -> Value {
    json!({"operation": {"id": FORK, "workspaceId": PRODUCT, "productId": PRODUCT,
        "workspaceBindingGeneration": "1", "sourceEnvironmentId": ENVIRONMENT,
        "targetEnvironmentId": TARGET, "targetWorkspaceEnvironmentId": TARGET,
        "sourceReleaseId": RELEASE, "sourceServices": [], "sourceBindings": [], "state": "CLEANING",
        "expiresAt": "2026-11-20T10:00:00Z", "retained": false, "lifecycleGeneration": "3", "serviceGeneration": "2",
        "failureStage": "CLEANUP", "cleanupReason": "MANUAL", "createdAt": "2026-11-20T08:00:00Z", "deletedAt": null},
        "services": [], "resources": [{"id": TARGET, "forkId": FORK, "sourceDatabaseEnvironmentId": SOURCE,
            "databaseId": PREPARATION, "providerDatabaseId": "db-parent", "sourceProviderBranchId": "br-parent",
            "mode": "fork", "targetDatabaseEnvironmentId": TARGET, "providerBranchId": "br-copy",
            "providerEndpointId": "ep-copy", "ancestorLsn": "0/215CD38", "state": "CLEANED",
            "cleanupEvidence": {"providerDeleted": true, "providerBranchId": "br-copy", "residualCost": "Parent data remains billable"}}],
        "access": "restricted", "externalEffects": "External effects remain possible", "residualCost": "Metering may lag"})
}

fn fork_hint(path: &str, action: &[&str], response: Value) -> String {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(directory.path().join("input.json"), plan_spec().to_string()).unwrap();
    let (api, requests) = mock_api(path, response.clone());
    let mut args = vec!["fork", "--product-id", PRODUCT];
    args.extend_from_slice(action);
    let output = invoke(&api, directory.path(), &args);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), response);
    assert!(output.stderr.is_empty(), "{output:?}");
    let human = nrz()
        .current_dir(directory.path())
        .env("NRZ_API_URL", api)
        .args(["--human", "--token", "test-token"])
        .args(args)
        .output()
        .unwrap();
    assert!(human.status.success(), "{human:?}");
    assert!(human.stdout.is_empty());
    let text = String::from_utf8(human.stderr).unwrap();
    let (hint, body) = text.split_at(text.find('{').unwrap());
    assert_eq!(serde_json::from_str::<Value>(body).unwrap(), response);
    assert_eq!(
        hint.contains("Do not use partial output"),
        response["hidden"] == true
    );
    for _ in 0..2 {
        let request = requests.recv_timeout(Duration::from_secs(1)).unwrap();
        if action.contains(&"--spec") {
            assert_eq!(request.method, Method::POST);
            assert_eq!(request.body, plan_spec());
        } else {
            assert_eq!(request.method, Method::GET);
        }
    }
    hint.to_owned()
}

#[test]
fn fork_plan_warns_only_for_selected_or_undecided_bound_resources() {
    for (mode, source, warn) in [
        ("fork", SOURCE, true),
        ("undecided", SOURCE, true),
        ("omit", SOURCE, false),
        ("fork", TARGET, false),
    ] {
        let mut plan = plan_response();
        plan["resources"][0]["mode"] = json!(mode);
        plan["bindings"][0]["sourceDatabaseEnvironmentId"] = json!(source);
        plan["bindings"][0]["autoInjectDbUrl"] = json!(false);
        let hint = fork_hint(
            &format!("/v1/product-forks/{PRODUCT}/plan"),
            &["plan", "--spec", "input.json"],
            plan,
        );
        assert_eq!(hint.contains("kaiki.roles.use"), warn);
        assert_eq!(hint.contains("SERVICE_ACCESS"), warn);
        assert_eq!(hint.contains("pendingServiceAccess"), warn);
        assert!(!hint.contains("grant each service"));
        assert_eq!(
            hint.contains(&format!("nrz fork --product-id {PRODUCT} show")),
            warn
        );
    }
}

fn service_wait() -> Value {
    let mut response = fork_response();
    let op = &mut response["operation"];
    op["state"] = json!("PREPARING");
    op["failureStage"] = json!("SERVICE_ACCESS");
    op["targetWorkspaceEnvironmentId"] = json!(ENVIRONMENT);
    op["cleanupReason"] = Value::Null;
    op["sourceBindings"] = plan_response()["bindings"].take();
    op["pendingServiceAccess"] = json!([{
        "serviceId": RELEASE,
        "targetDatabaseEnvironmentId": PREPARATION,
        "roleId": format!("{PREPARATION}/{FORK}")
    }]);
    let db = &mut response["resources"][0];
    db["targetDatabaseEnvironmentId"] = json!(COMPOSITION);
    db["state"] = json!("READY");
    db["cleanupEvidence"] = Value::Null;
    response
}

#[test]
fn fork_create_and_show_report_target_service_roles_only_when_waiting() {
    let path = format!("/v1/product-forks/{PRODUCT}");
    let mut response = service_wait();
    let hint = fork_hint(&path, &["create", "--spec", "input.json"], response.clone());
    assert!(hint.contains(&format!("targetEnvironmentId {TARGET}")));
    assert!(hint.contains(&format!("serviceId {RELEASE}")));
    assert!(hint.contains(&format!("targetDatabaseEnvironmentId {PREPARATION}")));
    assert!(hint.contains(&format!("roleId {PREPARATION}/{FORK}")));
    assert!(!hint.contains(SERVICE));
    assert!(!hint.contains(COMPOSITION));
    assert!(!hint.contains(KEY));
    let show = |value| fork_hint(&format!("{path}/{FORK}"), &["show", FORK], value);
    response["operation"]["sourceBindings"][0]["autoInjectDbUrl"] = json!(false);
    response["operation"]["pendingServiceAccess"][0]["roleId"] = json!(PREPARATION);
    let hint = show(response.clone());
    assert!(hint.contains(&format!("roleId {PREPARATION}\n")));
    assert!(!hint.contains(KEY));
    for (state, stage) in [
        ("PREPARING", Value::Null),
        ("READY", json!("SERVICE_ACCESS")),
    ] {
        response["operation"]["state"] = json!(state);
        response["operation"]["failureStage"] = stage;
        let hint = show(response.clone());
        assert!(!hint.contains("kaiki.roles.use"));
        assert!(!hint.contains(RELEASE));
        assert!(!hint.contains(PREPARATION));
        assert!(!hint.contains("nrz access plan"));
    }
}

#[test]
fn fork_show_does_not_infer_hidden_roles_or_targets() {
    let show = |value| {
        fork_hint(
            &format!("/v1/product-forks/{PRODUCT}/{FORK}"),
            &["show", FORK],
            value,
        )
    };
    let mut response = service_wait();
    response["hidden"] = json!(true);
    response["operation"]["pendingServiceAccess"] = json!([{
        "serviceId": RELEASE, "targetDatabaseEnvironmentId": PREPARATION
    }]);
    let hint = show(response.clone());
    assert!(hint.contains("role hidden"));
    assert!(hint.contains(RELEASE));
    assert!(!hint.contains("roleId"));
    assert!(!hint.contains(KEY));
    response["operation"]["pendingServiceAccess"].as_array_mut().unwrap().push(json!({
        "serviceId": PRODUCT, "targetDatabaseEnvironmentId": TARGET, "roleId": format!("{TARGET}/{FORK}")
    }));
    let hint = show(response.clone());
    assert!(hint.contains("role hidden"));
    assert!(hint.contains(&format!("roleId {TARGET}/{FORK}")));
    assert!(!hint.contains(KEY));
    let check_empty = |response| {
        let hint = show(response);
        assert!(!hint.contains(COMPOSITION));
        assert!(!hint.contains(SERVICE));
        assert!(!hint.contains(RELEASE));
        assert!(hint.contains("No missing grants are visible"));
        assert!(hint.contains("outside your visibility"));
    };
    response["operation"]["pendingServiceAccess"] = json!([]);
    check_empty(response.clone());
    assert_eq!(
        response["operation"]
            .as_object_mut()
            .unwrap()
            .remove("pendingServiceAccess"),
        Some(json!([]))
    );
    check_empty(response);
}

#[test]
fn fork_policy_explains_reapproval_and_preserves_partial_json() {
    let path = format!("/v1/product-fork-policies/{PRODUCT}/{SOURCE}");
    let run = json!({"forkId":FORK, "incarnation":"1", "state":"READY",
        "retained":false, "policyGeneration":"5"});
    let mut response = json!({"hidden":true, "policy":null, "runs":[run]});
    let action = ["policy", SOURCE, "show"];
    let hint = fork_hint(&path, &action, response.clone());
    assert!(!hint.contains("needs approval again"));
    assert!(!hint.contains("temporary approval window"));
    response["approvalWindowRequired"] = json!(true);
    let hint = fork_hint(&path, &action, response.clone());
    assert!(hint.contains("temporary approval window for the Git fork actions"));
    assert!(!hint.contains("needs approval again"));
    response["reapprovalRequired"] = json!(true);
    let hint = fork_hint(&path, &action, response.clone());
    assert!(hint.contains("needs approval again"));
    assert!(hint.contains("temporary approval window"));
    assert_eq!(
        response
            .as_object_mut()
            .unwrap()
            .remove("approvalWindowRequired"),
        Some(json!(true))
    );
    let hint = fork_hint(&path, &action, response);
    assert!(hint.contains("SQL bindings"));
    assert!(!hint.contains("temporary approval window"));
    assert!(hint.contains(&format!(
        "nrz fork --product-id {PRODUCT} policy {SOURCE} set --spec"
    )));
    assert!(hint.contains("Do not use partial output"));
}

#[test]
fn fork_plan_and_usage_preserve_explicit_parent_and_precise_costs() {
    let directory = tempfile::tempdir().unwrap();
    let spec = plan_spec();
    let spec_path = directory.path().join("plan.json");
    std::fs::write(&spec_path, spec.to_string()).unwrap();
    let plan = plan_response();
    let (api, requests) = mock_api(&format!("/v1/product-forks/{PRODUCT}/plan"), plan.clone());
    let output = invoke(
        &api,
        directory.path(),
        &[
            "fork",
            "--product-id",
            PRODUCT,
            "plan",
            "--spec",
            spec_path.to_str().unwrap(),
        ],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), plan);
    let request = requests.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(request.method, Method::POST);
    assert_eq!(request.body, spec);

    let usage = json!({"hidden":true,"coverage": "PARTIAL", "currency": "RUB", "knownGrossCostCents": "9007199254740993.25",
        "period": null, "freshness": "PROVISIONAL", "lastReconciledAt": null, "limitations": ["Unrated meter"],
        "items": [{"resourceType": "database", "resourceId": FORK, "moduleKey": "postgres", "meterKey": "storage",
            "quantity": "9007199254740993", "unit": "byte", "grossAmountCents": null}]});
    let (api, requests) = mock_api(
        &format!("/v1/product-forks/{PRODUCT}/{FORK}/usage"),
        usage.clone(),
    );
    let output = invoke(
        &api,
        directory.path(),
        &["fork", "--product-id", PRODUCT, "usage", FORK],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), usage);
    assert_eq!(
        requests
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .method,
        Method::GET
    );
}

#[test]
fn fork_show_preserves_each_service_url_without_output_flags() {
    let directory = tempfile::tempdir().unwrap();
    let expires_at = "2026-11-20T00:00:00Z";
    let response = json!({"operation": {"id": FORK, "workspaceId": PRODUCT, "productId": PRODUCT,
        "workspaceBindingGeneration": "1", "sourceEnvironmentId": ENVIRONMENT,
        "targetEnvironmentId": TARGET, "targetWorkspaceEnvironmentId": TARGET,
        "sourceReleaseId": RELEASE, "sourceServices": [], "sourceBindings": [], "state": "READY",
        "expiresAt": expires_at, "retained": false, "lifecycleGeneration": "1", "serviceGeneration": "1",
        "failureStage": null, "cleanupReason": null, "createdAt": "2026-11-19T00:00:00Z", "deletedAt": null},
        "services": [
            {"operationId": FORK, "serviceId": SERVICE, "sourceDeploymentId": RELEASE,
             "gitCommitSha": null, "targetDeploymentId": RELEASE, "targetDeploymentStatus": "ACTIVE",
             "targetCommitSha": null, "url": "https://web-fork.preview.onreza.ru"},
            {"operationId": FORK, "serviceId": SOURCE, "sourceDeploymentId": RELEASE,
             "gitCommitSha": null, "targetDeploymentId": RELEASE, "targetDeploymentStatus": "ACTIVE",
             "targetCommitSha": null, "url": "https://api-fork.preview.onreza.ru"},
            {"operationId": FORK, "serviceId": PREPARATION, "sourceDeploymentId": RELEASE,
             "gitCommitSha": null, "targetDeploymentId": null, "targetDeploymentStatus": null,
             "targetCommitSha": null, "url": null}],
        "resources": [], "access": "restricted", "externalEffects": "External effects remain possible",
        "residualCost": "Metered until cleanup completes"});

    let (api, requests) = mock_api(
        &format!("/v1/product-forks/{PRODUCT}/{FORK}"),
        response.clone(),
    );
    let output = nrz()
        .current_dir(directory.path())
        .env("NRZ_API_URL", api)
        .env_remove("NRZ_JSON")
        .args([
            "--token",
            "test-token",
            "fork",
            "--product-id",
            PRODUCT,
            "show",
            FORK,
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), response);
    let request = requests.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(request.method, Method::GET);
    assert_eq!(request.body, Value::Null);
}

#[test]
fn fork_show_preserves_cleaned_resource_evidence() {
    let directory = tempfile::tempdir().unwrap();
    let response = fork_response();
    let (api, requests) = mock_api(
        &format!("/v1/product-forks/{PRODUCT}/{FORK}"),
        response.clone(),
    );
    let output = invoke(
        &api,
        directory.path(),
        &["fork", "--product-id", PRODUCT, "show", FORK],
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), response);
    assert_eq!(
        requests
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .method,
        Method::GET
    );
}

#[test]
fn fork_policy_uses_exact_source_and_expected_generation_for_changes() {
    let directory = tempfile::tempdir().unwrap();
    let spec = json!({"expectedGeneration": "17", "parentEnvironmentId": ENVIRONMENT,
        "serviceIds": [SERVICE], "lifetimeSeconds": 3600, "databases": [], "approvedSecretIds": [],
        "executePullRequestCode": true});
    let spec_path = directory.path().join("policy.json");
    std::fs::write(&spec_path, spec.to_string()).unwrap();
    let response = json!({"hidden": true, "policy": null, "runs": []});
    let (api, requests) = mock_api(
        &format!("/v1/product-fork-policies/{PRODUCT}/{SOURCE}"),
        response.clone(),
    );
    for (arguments, method, body) in [
        (vec!["show"], Method::GET, Value::Null),
        (
            vec!["set", "--spec", spec_path.to_str().unwrap()],
            Method::PUT,
            spec,
        ),
        (
            vec!["disable", "--expected-generation", "17"],
            Method::DELETE,
            json!({"expectedGeneration": "17"}),
        ),
    ] {
        let mut args = vec!["fork", "--product-id", PRODUCT, "policy", SOURCE];
        args.extend(arguments);
        let output = invoke(&api, directory.path(), &args);
        assert!(output.status.success(), "{output:?}");
        assert_eq!(stdout_json(&output), response);
        let request = requests.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(request.method, method);
        assert_eq!(request.body, body);
    }
}

#[test]
fn publish_previews_selected_versions_and_sends_exact_replacement_confirmation() {
    let directory = tempfile::tempdir().unwrap();
    let selection = json!({"sourceEnvironmentId": ENVIRONMENT, "sourceCompositionId": COMPOSITION, "serviceIds": [SERVICE]});
    let preview = json!({"requiresTargetPreparation": true, "environmentId": TARGET, "generation": "23", "sourceEnvironmentId": ENVIRONMENT,
        "sourceCompositionId": COMPOSITION, "services": [{"serviceId": SERVICE, "sourceRuntimeReleaseId": RELEASE,
            "candidatePreparationId": PREPARATION, "baseRuntimeReleaseId": null, "replacedRuntimeReleaseId": RELEASE,
            "confirmationRequired": true}], "accepted": [], "pending": [], "observed": null});
    let base = [
        "publish",
        "--target-environment",
        TARGET,
        "--source-environment",
        ENVIRONMENT,
        "--source-composition",
        COMPOSITION,
        "--service",
        SERVICE,
    ];
    let (api, requests) = mock_api(
        &format!("/v1/environments/{TARGET}/actions/preview-publication"),
        preview.clone(),
    );
    let mut args = base.to_vec();
    args.push("--preview");
    let output = invoke(&api, directory.path(), &args);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), preview);
    let request = requests.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(request.method, Method::POST);
    assert_eq!(request.body, selection);
    assert_eq!(request.idempotency_key, None);

    let confirmations = json!([{"serviceId": SERVICE, "candidatePreparationId": PREPARATION, "replacedRuntimeReleaseId": RELEASE}]);
    let confirmation_path = directory.path().join("confirmations.json");
    std::fs::write(&confirmation_path, confirmations.to_string()).unwrap();
    let mut response = preview.clone();
    response["status"] = json!("ACCEPTED");
    response["requiresTargetPreparation"] = json!(false);
    response["activation"] = Value::Null;
    response["requestId"] = json!(KEY);
    response["preparations"] = json!([]);
    let (api, requests) = mock_api(
        &format!("/v1/environments/{TARGET}/actions/publish-services"),
        response.clone(),
    );
    let mut args = base.to_vec();
    args.extend([
        "--idempotency-key",
        KEY,
        "--confirmations",
        confirmation_path.to_str().unwrap(),
    ]);
    let output = invoke(&api, directory.path(), &args);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(stdout_json(&output), response);
    let request = requests.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(request.method, Method::POST);
    assert_eq!(request.idempotency_key.as_deref(), Some(KEY));
    let mut expected = selection;
    expected["confirmations"] = confirmations;
    assert_eq!(request.body, expected);

    let output = invoke(&api, directory.path(), &base);
    assert!(
        !output.status.success(),
        "publication without a key must be refused"
    );
    let mut args = base.to_vec();
    args.extend(["--preview", "--idempotency-key", KEY]);
    assert!(
        !invoke(&api, directory.path(), &args).status.success(),
        "preview cannot publish"
    );
    assert!(requests.try_recv().is_err());
}
