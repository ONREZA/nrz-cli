use super::{nrz, stdout_json, support};
use axum::{
    Json, Router,
    http::StatusCode,
    routing::{get, post},
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use uuid::Uuid;

#[test]
fn deployment_sets_report_one_json_error_with_recovery_details() {
    for (local, denied) in [(false, true), (true, true), (false, false), (true, false)] {
        let root = tempfile::tempdir().unwrap();
        let project = Uuid::now_v7();
        let environment = Uuid::now_v7();
        let service = Uuid::now_v7();
        let deployment = Uuid::now_v7();
        let operation = Uuid::now_v7();
        let key = Uuid::now_v7();
        let checkout = root.path().canonicalize().unwrap();
        // The rejected first admission must reach the server with a current checkout.
        // An executed admission can retrieve its receipt after that checkout changed.
        let revision = if denied {
            Uuid::now_v7().simple().to_string()
        } else {
            "a".repeat(40)
        };
        let context = json!({"workspaceId": project, "productId": project, "productEnvironmentId": environment,
            "workspaceEnvironmentId": environment, "workspaceBindingGeneration": "1", "serviceId": service, "sourceId": project});
        let request = if local {
            json!({"protocolVersion": "execution-context-v3", "environmentId": environment, "expectedGeneration": "7",
                "idempotencyKey": key, "selection": {"kind": "SERVICES"}, "services": [{"mode": "LOCAL", "serviceId": service,
                "branch": "main", "commitSha": revision, "expectedContext": context}]})
        } else {
            json!({"projectId": project, "environmentId": environment, "expectedGeneration": "7", "idempotencyKey": key,
                "selection": {"kind": "SERVICES", "services": [{"serviceId": service}]}, "envVars": {}})
        };
        let receipt = root
            .path()
            .join(format!(".onreza/deployment-sets/{key}.json"));
        std::fs::create_dir_all(receipt.parent().unwrap()).unwrap();
        let mappings = if local {
            json!({service.to_string(): checkout})
        } else {
            json!({})
        };
        std::fs::write(&receipt, json!({"projectId": project, "environmentId": environment, "environmentSelector": "production",
            "local": mappings, "all": false, "selectedServices": [service], "request": request}).to_string()).unwrap();
        let observed = Arc::new(AtomicUsize::new(0));
        let calls = observed.clone();
        let admission = json!({"operationId": operation, "generation": "8", "status": "PENDING", "replayed": true,
            "deployments": [{"id": deployment, "serviceId": service, "status": "BUILDING"}]});
        let restriction = json!({"source": "HOBBY_LIMIT", "action": "upgrade_plan"});
        let denial = json!({"code": "OPERATION_NOT_ALLOWED", "message": "HOBBY limit reached",
            "details": {"restriction": restriction}});
        let approval = Uuid::now_v7();
        let operation_path = if local {
            format!("POST /v1/projects/{project}/deployments/admit-set")
        } else {
            "POST /v1/deployments/set".to_string()
        };
        let app = Router::new()
            .route("/v1/access/approvals/{id}", get(move || async move {
                Json(json!({"id":approval, "command":operation_path, "status":"executed"}))
            }))
            .route(if local { "/v1/projects/{id}/deployments/admit-set" } else { "/v1/deployments/set" }, post(move || {
                let admission = admission.clone();
                let denial = denial.clone();
                async move {
                    if denied { (StatusCode::FORBIDDEN, Json(denial)) } else { (StatusCode::OK, Json(admission)) }
                }
            }))
            .route("/v1/deployments/{id}/runner-context", get(move || {
                calls.fetch_add(1, Ordering::SeqCst);
                async { (StatusCode::FORBIDDEN, Json(json!({"code": "FORBIDDEN", "message": "runner snapshot unavailable", "details": {"permission": "deployments.read"}}))) }
            }))
            .route("/v1/deployments/{id}/status", get(move || async move {
                Json(json!({"id": deployment, "status": "building", "url": null, "production": false, "error": null,
                    "errorCode": null, "errorDetails": null, "runtimeArtifactGraphDigest": null, "runtimeArtifactGraph": null,
                    "createdAt": "2026-10-14T00:00:00Z", "readyAt": null}))
            }));
        let api = support::api_mock::spawn(app);
        let mut command = nrz();
        command
            .current_dir(root.path())
            .env("NRZ_API_URL", api)
            .env_remove("NRZ_RUNNER")
            .env_remove("NRZ_EDGE_BUILD_HANDOFF")
            .env_remove("ONREZA_OUTPUT_DIR")
            .args([
                "--json",
                "--token",
                "test-token",
                "deploy-set",
                "--project-id",
                &project.to_string(),
                "--environment",
                "production",
                "--service-id",
                &service.to_string(),
                "--idempotency-key",
                &key.to_string(),
                "--wait-timeout",
                "1",
            ]);
        if local {
            command.args(["--local", &format!("{service}={}", checkout.display())]);
        }
        if !denied {
            command.args(["--access-request-id", &approval.to_string()]);
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let terminal = stdout_json(&output);
        assert_eq!(
            terminal["code"],
            if denied {
                "OPERATION_NOT_ALLOWED"
            } else if local {
                "FORBIDDEN"
            } else {
                "DEPLOY_WAIT_TIMEOUT"
            }
        );
        assert_eq!(terminal["details"]["idempotencyKey"], key.to_string());
        assert_eq!(
            terminal["details"]["receipt"],
            receipt.to_string_lossy().as_ref()
        );
        if denied {
            assert_eq!(terminal["details"]["restriction"], restriction);
            assert!(terminal["details"].get("operationId").is_none());
            assert!(!terminal["error"].as_str().unwrap().contains("was admitted"));
            assert_eq!(observed.load(Ordering::SeqCst), 0);
        } else {
            assert_eq!(terminal["details"]["operationId"], operation.to_string());
            if local {
                assert_eq!(observed.load(Ordering::SeqCst), 1);
                assert_eq!(terminal["details"]["permission"], "deployments.read");
            } else {
                assert_eq!(terminal["details"]["deploymentId"], deployment.to_string());
            }
        }
        assert!(receipt.exists());
    }
}

#[test]
fn an_executed_admission_is_not_an_approval_for_a_fresh_deployment_set() {
    for local in [false, true] {
        let project = Uuid::now_v7();
        let service = Uuid::now_v7();
        let approval = Uuid::now_v7();
        let operation = if local {
            format!("POST /v1/projects/{project}/deployments/admit-set")
        } else {
            "POST /v1/deployments/set".to_string()
        };
        let app = Router::new().route(
            "/v1/access/approvals/{id}",
            get(move || async move {
                Json(json!({"id":approval, "command":operation, "status":"executed"}))
            }),
        );
        let api = support::api_mock::spawn(app);
        let root = tempfile::tempdir().unwrap();
        let mut command = nrz();
        command
            .current_dir(root.path())
            .env("NRZ_API_URL", api)
            .args([
                "--json",
                "--token",
                "test-token",
                "deploy-set",
                "--project-id",
                &project.to_string(),
                "--environment",
                "production",
                "--service-id",
                &service.to_string(),
                "--access-request-id",
                &approval.to_string(),
            ]);
        if local {
            command.args(["--local", &format!("{service}={}", root.path().display())]);
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(
            stdout_json(&output)["error"],
            "Approval request is not available for this command"
        );
        assert!(!root.path().join(".onreza/deployment-sets").exists());
    }
}

#[test]
fn deployment_set_status_resumes_a_saved_operation_and_polls_without_the_previous_vote() {
    for mode in ["initial", "waiting", "lost", "foreign", "unavailable"] {
        let lost = matches!(mode, "lost" | "foreign" | "unavailable");
        let wait = mode == "waiting";
        use axum::http::HeaderMap;
        let [
            project,
            environment,
            service,
            deployment,
            key,
            approval,
            operation,
        ] = std::array::from_fn(|_| Uuid::now_v7());
        let root = tempfile::tempdir().unwrap();
        let receipt = root
            .path()
            .join(format!(".onreza/deployment-sets/{key}.json"));
        let request = json!({"projectId":project,"environmentId":environment,"idempotencyKey":key,"expectedGeneration":"6",
        "selection":{"kind":"SERVICES","services":[{"serviceId":service}]},"envVars":{}});
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let writes = bodies.clone();
        let reads = Arc::new(Mutex::new(Vec::new()));
        let polls = reads.clone();
        let path = format!("/v1/deployments/{deployment}/status");
        let target = if mode == "foreign" {
            Uuid::now_v7()
        } else {
            deployment
        };
        let app=Router::new()
        .route(&format!("/v1/access/approvals/{approval}"),get(move || async move {
            let consequences=if wait {vec![r#"query.wait "1""#]} else {vec![]};
            Json(json!({"id":approval, "status":"approved","command":format!("GET /v1/deployments/{target}/status"),"consequences":consequences}))
        }))
        .route("/v1/deployments/set",post(move |headers:HeaderMap,Json(body):Json<Value>| {
            assert_eq!(headers["x-nrz-replay-only"],"1");
            writes.lock().unwrap().push(body);
            async move {
                if mode=="unavailable" {
                    return (StatusCode::CONFLICT,Json(json!({"code":"CONFLICT","message":"No admission",
                        "details":{"reason":"DEPLOYMENT_RECEIPT_NOT_FOUND"}})));
                }
                (StatusCode::CONFLICT,Json(json!({"code":"CONFLICT","message":"Already admitted",
                    "details":{"reason":"DEPLOYMENT_ALREADY_ADMITTED","operationId":operation,"deploymentIds":[deployment],
                    "deployments":[{"id":deployment,"serviceId":service}]}})))
            }
        }))
        .route(&path,get(move |headers:HeaderMap, uri:axum::http::Uri| {
            let mut observed=polls.lock().unwrap();
            observed.push((headers,uri));
            let first=observed.len()==1;
            async move {([("x-nrz-deployment-status-wait","1")],
                Json(json!({"id":deployment,"status":if first {"smoke_testing"} else {"live"},
                "url":null,"production":false,"error":null,"errorCode":null,"errorDetails":null,
                "runtimeArtifactGraphDigest":null,"runtimeArtifactGraph":null,"createdAt":"2026-10-14T00:00:00Z","readyAt":null})))}
        }));
        let api = support::api_mock::spawn(app);
        let invoke = || {
            nrz()
                .current_dir(root.path())
                .env("NRZ_API_URL", &api)
                .args([
                    "--token",
                    "token",
                    "--json",
                    "--access-request-id",
                    &approval.to_string(),
                    "deploy-set",
                    "--environment",
                    "production",
                    "--service-id",
                    &service.to_string(),
                    "--project-id",
                    &project.to_string(),
                    "--wait-timeout",
                    "2",
                    "--idempotency-key",
                    &key.to_string(),
                ])
                .output()
                .unwrap()
        };
        let missing = invoke();
        assert_eq!(missing.status.code(), Some(1));
        assert!(
            stdout_json(&missing)["error"]
                .as_str()
                .unwrap()
                .contains("original command receipt")
        );
        assert!(!receipt.exists());
        assert!(bodies.lock().unwrap().is_empty());
        std::fs::create_dir_all(receipt.parent().unwrap()).unwrap();
        std::fs::write(
        &receipt,
        json!({"projectId":project,"environmentId":environment,"environmentSelector":"production",
        "local":{},"all":false,"selectedServices":[service],"request":request,
        "operationId":(!lost).then_some(operation),"jobs":if lost {json!([])} else {json!([{"id":deployment,"serviceId":service}])}})
        .to_string(),
    )
    .unwrap();
        let result = invoke();
        assert_eq!(*bodies.lock().unwrap(), [request]);
        if matches!(mode, "foreign" | "unavailable") {
            assert_eq!(result.status.code(), Some(1), "{result:?}");
            assert!(reads.lock().unwrap().is_empty());
            if mode == "unavailable" {
                assert_eq!(
                    stdout_json(&result)["details"]["reason"],
                    "DEPLOYMENT_RECEIPT_NOT_FOUND"
                );
            } else {
                assert!(
                    stdout_json(&result)["error"]
                        .as_str()
                        .unwrap()
                        .contains("must match a job")
                );
            }
            continue;
        }
        assert!(result.status.success(), "{result:?}");
        assert_eq!(
            stdout_json(&result)["operation"]["operationId"],
            operation.to_string()
        );
        let saved: Value = serde_json::from_slice(&std::fs::read(&receipt).unwrap()).unwrap();
        assert_eq!(saved["operationId"], operation.to_string());
        assert_eq!(
            saved["jobs"],
            json!([{"id":deployment,"serviceId":service}])
        );
        let reads = reads.lock().unwrap();
        assert_eq!(reads.len(), 2);
        assert_eq!(reads[0].0["x-access-request-id"], approval.to_string());
        assert_eq!(reads[0].0["x-access-command"], format!("GET {path}"));
        assert_eq!(reads[0].1.query(), wait.then_some("wait=1"));
        assert!(!reads[0].0.contains_key("x-nrz-replay-only"));
        assert_eq!(reads[1].1.query(), Some("wait=1"));
        assert!(!reads[1].0.contains_key("x-access-request-id"));
        assert!(!reads[1].0.contains_key("x-access-command"));
    }
}

#[test]
fn fresh_sets_publish_exact_selection_and_git_identity_then_replay_the_saved_request() {
    for local in [false, true] {
        for (all, generated) in [(false, false), (true, false), (false, true)] {
            let root = tempfile::tempdir().unwrap();
            let checkout = root.path().join("checkout");
            std::fs::create_dir(&checkout).unwrap();
            let git = |args: &[&str]| support::git(&checkout, args);
            if local {
                git(&["init", "--initial-branch=feature/private"]);
                git(&["commit", "--allow-empty", "-m", "initial source"]);
            }
            let commit = local.then(|| git(&["log", "-1", "--format=%H"]));
            let project = Uuid::now_v7();
            let environment = Uuid::now_v7();
            let first = Uuid::now_v7();
            let second = Uuid::now_v7();
            let retired = Uuid::now_v7();
            let first_job = Uuid::now_v7();
            let second_job = Uuid::now_v7();
            let operation = Uuid::now_v7();
            let key = Uuid::now_v7();
            let mut membership = if all {
                vec![first, second]
            } else {
                vec![second]
            };
            membership.sort();
            let listing_calls = Arc::new(AtomicUsize::new(0));
            let listing = listing_calls.clone();
            let services = json!({"permissions":[],"sources":[],"services": ([first, second, retired].map(|id| json!({
                "serviceId":id,"name":id.to_string(),"sourceId":project,"sourceRef":"server-branch","rootDirectory":".",
                "sourceType":if local && id == second {"CLI"} else {"GIT"},"gitUrl":null,"sourceUrl":null,
                "deletionRequestedAt":if id == retired {Some("2026-10-14T00:00:00Z")} else {None},"isDefault":id == first})))});
            let resolver_calls = Arc::new(AtomicUsize::new(0));
            let resolver = resolver_calls.clone();
            let bodies = Arc::new(Mutex::new(Vec::<Value>::new()));
            let admissions = bodies.clone();
            let runner_calls = Arc::new(Mutex::new(Vec::new()));
            let runner_approvals =
                [first_job, Uuid::now_v7(), second_job].map(|job| (Uuid::now_v7(), job));
            let runner = runner_calls.clone();
            let admission = json!({"operationId":operation,"generation":"42","status":"PENDING","replayed":false,
                "deployments": membership.iter().map(|id| json!({"serviceId":id,"id":if *id==first {first_job} else {second_job},
                    "status":"BUILDING"})).collect::<Vec<_>>()});
            let submitted = admission.clone();
            let pending = Arc::new(std::sync::OnceLock::<(Uuid, Value)>::new());
            let saved = pending.clone();
            let app = Router::new()
                .route("/v1/projects/{id}/services", get(move || {
                    let services=services.clone();
                    let call=listing.fetch_add(1,Ordering::SeqCst);
                    async move {
                        let headers = [("date", "Wed, 01 Jan 2025 00:00:00 GMT")];
                        if call==0 {(StatusCode::OK,headers,Json(services))} else {
                            (StatusCode::NOT_FOUND,headers,Json(json!({"code":"NOT_FOUND","message":"membership changed"})))
                        }
                    }
                }))
                .route("/v1/projects/{id}/execution-context/resolve", post(move |Json(body):Json<Value>| {
                    resolver.fetch_add(1,Ordering::SeqCst);
                    async move {
                        assert_eq!(body["environment"],"production");
                        assert_eq!(body["selectionSource"],"EXPLICIT");
                        Json(json!({"protocolVersion":"execution-context-v3","context":{
                            "workspaceId":project,"productId":project,"productEnvironmentId":environment,
                            "workspaceEnvironmentId":environment,"workspaceBindingGeneration":"9","serviceId":body["serviceId"],"sourceId":project,
                            "workspaceSlug":"workspace","projectId":project,"projectName":"project","environmentId":environment,
                            "environmentName":"Production","environmentType":"PRODUCTION","sourceRef":"server-branch","selectionSource":"EXPLICIT"}}))
                    }
                }))
                .route("/v1/environments/{id}/serving", get(move |axum::extract::Path(id):axum::extract::Path<Uuid>| async move {
                    assert_eq!(id,environment);
                    Json(json!({"environmentId":environment,"address":null,"desired":{"generation":"41","operationId":null,"releaseId":null,
                        "phase":"IDLE","result":null,"activeEverywhere":false},"observed":{"known":false,"releaseId":null,"deploymentId":null,"members":null}}))
                }))
                .route("/v1/access/approvals/{id}", get(move |axum::extract::Path(id):axum::extract::Path<Uuid>| async move {
                    let command=if let Some((_,job))=runner_approvals.iter().find(|(approval,_)| *approval==id) {
                        format!("GET /v1/deployments/{job}/runner-context")
                    } else if local { format!("POST /v1/projects/{project}/deployments/admit-set") } else { "POST /v1/deployments/set".to_string() };
                    Json(json!({"id":id,"command":command,"status":"approved"}))
                }))
                .route(if local {"/v1/projects/{id}/deployments/admit-set"} else {"/v1/deployments/set"}, post(move |headers:axum::http::HeaderMap,Json(body):Json<Value>| {
                    let saved=saved.clone();
                    let admissions=admissions.clone();
                    let admission=admission.clone();
                    async move {
                    if generated {
                        let id = headers["X-Access-Request-Id"].to_str().unwrap().parse::<Uuid>().unwrap();
                        let attempt=(id,body.clone());
                        if saved.set(attempt.clone()).is_ok() {
                            return (StatusCode::CONFLICT,Json(json!({"code":"CONFLICT","message":"approval","details":{"reason":"APPROVAL_REQUIRED","requestId":id,"digest":"a".repeat(64)}})));
                        }
                        assert_eq!(saved.get(),Some(&attempt));
                    }
                    let mut admission=admission.clone();
                    let mut received=admissions.lock().unwrap();
                    if !received.is_empty() {
                        assert_eq!(headers["x-nrz-replay-only"],"1");
                    }
                    admission["replayed"]=json!(!received.is_empty());
                    received.push(body);
                    (StatusCode::OK, Json(admission)) }
                }))
                .route("/v1/deployments/{id}/runner-context", get(move |axum::extract::Path(id):axum::extract::Path<Uuid>,headers:axum::http::HeaderMap| {
                    runner.lock().unwrap().push((id,headers));
                    async {(StatusCode::FORBIDDEN,Json(json!({"code":"FORBIDDEN","message":"runner snapshot unavailable"})))}
                }))
                .route("/v1/deployments/{id}/status", get(move |axum::extract::Path(id):axum::extract::Path<Uuid>| async move {
                    Json(json!({"id":id,"status":"live","url":null,"production":false,"error":null,"errorCode":null,"errorDetails":null,
                        "runtimeArtifactGraphDigest":null,"runtimeArtifactGraph":null,"createdAt":"2026-10-14T00:00:00Z","readyAt":null}))
                }));
            let api = support::api_mock::spawn(app);
            let invoke = |select_all: bool, selected: &[Uuid], approval: Option<Uuid>| {
                let mut command = nrz();
                command
                    .current_dir(root.path())
                    .env("NRZ_API_URL", &api)
                    .env("GIT_DIR", root.path().join("foreign.git"))
                    .env("GIT_WORK_TREE", root.path().join("foreign-worktree"))
                    .env_remove("NRZ_RUNNER")
                    .env_remove("NRZ_EDGE_BUILD_HANDOFF")
                    .env_remove("ONREZA_OUTPUT_DIR")
                    .args([
                        "--json",
                        "--token",
                        "test-token",
                        "deploy-set",
                        "--project-id",
                        &project.to_string(),
                        "--environment",
                        "production",
                        "--wait-timeout",
                        "1",
                    ]);
                if !generated {
                    command.args(["--idempotency-key", &key.to_string()]);
                } else if let Some((id, _)) = pending.get() {
                    command.args(["--access-request-id", &id.to_string()]);
                }
                if let Some(id) = approval {
                    command.args(["--access-request-id", &id.to_string()]);
                }
                if select_all {
                    command.arg("--all");
                } else {
                    for id in selected {
                        command.args(["--service-id", &id.to_string()]);
                    }
                }
                if local {
                    command.args(["--local", &format!("{second}={}", checkout.display())]);
                }
                command.output().unwrap()
            };
            let run = |all, selected: &[Uuid]| invoke(all, selected, None);
            let key = if generated {
                let output = run(all, &membership);
                let error = stdout_json(&output);
                assert_eq!(error["code"], "APPROVAL_REQUIRED", "{output:?}");
                let (id, body) = pending.get().unwrap();
                assert_eq!(error["details"]["requestId"], id.to_string());
                let key = body["idempotencyKey"]
                    .as_str()
                    .unwrap()
                    .parse::<Uuid>()
                    .unwrap();
                assert_eq!(key.get_version_num(), 7);
                assert_eq!(key.get_timestamp().unwrap().to_unix(), (1_735_689_600, 0));
                assert_eq!(&key.as_bytes()[..6], &id.as_bytes()[..6]);
                assert_ne!(key, *id);
                assert_eq!(error["details"]["idempotencyKey"], key.to_string());
                key
            } else {
                key
            };
            let assert_success = |result: &std::process::Output, replayed| {
                assert!(result.status.success(), "{result:?}");
                let terminal = stdout_json(result);
                let mut expected_operation = submitted.clone();
                expected_operation["replayed"] = json!(replayed);
                assert_eq!(
                    terminal,
                    json!({
                        "operation": expected_operation,
                        "environmentId": environment,
                        "status": "live",
                        "activationConfirmed": true,
                        "deploymentId": submitted["deployments"][0]["id"],
                        "receipt": root.path().join(format!(".onreza/deployment-sets/{key}.json")),
                    }),
                );
            };
            let original = run(all, &membership);
            if local {
                assert_eq!(stdout_json(&original)["code"], "FORBIDDEN", "{original:?}");
            } else {
                assert_success(&original, false);
            }
            let expected = if local {
                json!({"protocolVersion":"execution-context-v3","environmentId":environment,"expectedGeneration":"41","idempotencyKey":key,
                    "selection":{"kind":if all {"ALL"} else {"SERVICES"}},"services":membership.iter().map(|id| {
                        if *id==second {json!({"mode":"LOCAL","serviceId":second,"branch":"feature/private","commitSha":commit,
                            "expectedContext":{"workspaceId":project,"productId":project,"productEnvironmentId":environment,
                            "workspaceEnvironmentId":environment,"workspaceBindingGeneration":"9","serviceId":second,"sourceId":project}})}
                        else {json!({"mode":"REMOTE","serviceId":id})}
                    }).collect::<Vec<_>>()})
            } else {
                json!({"projectId":project,"environmentId":environment,"expectedGeneration":"41","idempotencyKey":key,"envVars":{},
                "selection":if all {json!({"kind":"ALL"})} else {json!({"kind":"SERVICES","services":[{"serviceId":second}]})}})
            };
            assert_eq!(
                bodies.lock().unwrap().as_slice(),
                std::slice::from_ref(&expected)
            );
            if local {
                git(&["commit", "--allow-empty", "-m", "changed after admission"]);
            }
            let retry = run(all, &membership);
            if local {
                assert_eq!(stdout_json(&retry)["code"], "FORBIDDEN");
            } else {
                assert_success(&retry, true);
            }
            assert_eq!(
                bodies.lock().unwrap().as_slice(),
                [expected.clone(), expected]
            );
            assert_eq!(listing_calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                resolver_calls.load(Ordering::SeqCst),
                if local && membership[0] != second {
                    2
                } else {
                    1
                }
            );
            assert_eq!(
                runner_calls.lock().unwrap().len(),
                if local { 2 } else { 0 }
            );
            for (select_all, selected) in [(!all, membership.as_slice()), (false, &[first][..])] {
                let rejected = run(select_all, selected);
                assert_eq!(rejected.status.code(), Some(1), "{rejected:?}");
                assert!(
                    stdout_json(&rejected)["error"]
                        .as_str()
                        .unwrap()
                        .contains("stored admission selects a different Service set")
                );
            }
            assert_eq!(
                bodies.lock().unwrap().len(),
                2,
                "changed selection must not submit another admission"
            );
            if local && all {
                // A saved mixed set contains both remote and local jobs. A runner
                // decision must name a job in this set AND map to a checkout.
                for (approval, job) in runner_approvals {
                    let result = invoke(true, &membership, Some(approval));
                    assert_eq!(result.status.code(), Some(1), "{result:?}");
                    let response = stdout_json(&result);
                    let requests = bodies.lock().unwrap();
                    let calls = runner_calls.lock().unwrap();
                    if job != second_job {
                        assert!(
                            response["error"]
                                .as_str()
                                .unwrap()
                                .contains("must match a job")
                        );
                        assert_eq!(requests.len(), 2);
                        assert_eq!(calls.len(), 2);
                        continue;
                    }
                    assert_eq!(response["code"], "FORBIDDEN");
                    assert_eq!(requests.len(), 3);
                    assert_eq!(requests[2], requests[0]);
                    assert_eq!(calls.len(), 3);
                    let (target, headers) = &calls[2];
                    assert_eq!(*target, second_job);
                    assert_eq!(headers["x-access-request-id"], approval.to_string());
                    assert_eq!(
                        headers["x-access-command"],
                        format!("GET /v1/deployments/{job}/runner-context")
                    );
                    assert!(!headers.contains_key("x-nrz-replay-only"));
                }
            }
        }
    }
}

#[test]
fn fresh_sets_reject_deleted_and_unknown_services_before_admission() {
    let project = Uuid::now_v7();
    let active = Uuid::now_v7();
    let retired = Uuid::now_v7();
    let unexpected = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&unexpected);
    let app = Router::new()
        .route("/v1/projects/{id}/services", get(move || async move {
            Json(json!({"permissions":[],"sources":[],"services":([active,retired].map(|id|json!({
                "serviceId":id,"sourceId":project,"name":id.to_string(),"sourceRef":"main","rootDirectory":".",
                "sourceType":"GIT","gitUrl":null,"sourceUrl":null,"isDefault":id==active,
                "deletionRequestedAt":if id==retired {Some("2026-10-14T00:00:00Z")} else {None}
            })))}))
        }))
        .fallback(move || {
            observed.fetch_add(1,Ordering::SeqCst);
            async {(StatusCode::BAD_REQUEST,Json(json!({"code":"INVALID_INPUT","message":"unexpected admission work"})))}
        });
    let api = support::api_mock::spawn(app);
    for selected in [retired, Uuid::now_v7()] {
        let directory = tempfile::tempdir().unwrap();
        let output = nrz()
            .current_dir(directory.path())
            .env("NRZ_API_URL", &api)
            .args([
                "--json",
                "--token",
                "test-token",
                "deploy-set",
                "--project-id",
                &project.to_string(),
                "--environment",
                "production",
                "--service-id",
                &selected.to_string(),
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(
            stdout_json(&output)["error"]
                .as_str()
                .unwrap()
                .contains("selected Service is unavailable")
        );
    }
    assert_eq!(
        unexpected.load(Ordering::SeqCst),
        0,
        "unavailable Services must not resolve or admit a deployment"
    );
}
