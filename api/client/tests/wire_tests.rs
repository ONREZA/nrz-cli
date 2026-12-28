use nrz_api::{ProjectRequestBody2, Token200Response, User200Response2};
use serde_json::json;

#[test]
fn service_request_omits_unspecified_ref_and_root_without_defaults() {
    let base = json!({
        "name": "web",
        "sourceId": "00000000-0000-0000-0000-000000000003"
    });
    for extra in [
        json!({}),
        json!({ "sourceRef": "trunk" }),
        json!({ "rootDirectory": "apps/web" }),
        json!({ "sourceRef": "trunk", "rootDirectory": "apps/web" }),
    ] {
        let mut request = base.clone();
        request
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let parsed: nrz_api::ServiceRequestBody = serde_json::from_value(request.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), request);
    }
}

#[test]
fn serving_pending_reason_codes_preserve_the_wire_contract() {
    let mut response = json!({
        "generation": "1", "operationId": null, "releaseId": null,
        "phase": "PENDING", "result": null, "activeEverywhere": false
    });
    let parsed: nrz_api::Serving200ResponseDesired =
        serde_json::from_value(response.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), response);

    response["pendingReason"] = json!(null);
    let parsed: nrz_api::Serving200ResponseDesired =
        serde_json::from_value(response.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), response);

    response["pendingReason"] = json!({
        "operationId": "00000000-0000-0000-0000-000000000001",
        "requestedAt": "2026-10-11T00:00:00Z", "layers": []
    });
    for code in [
        "RELEASE_MATERIALIZATION_PENDING",
        "RUNTIME_APPLICATION_UNQUALIFIED",
        "RUNTIME_POLICY_UNINITIALIZED",
    ] {
        response["pendingReason"]["code"] = json!(code);
        let parsed: nrz_api::Serving200ResponseDesired =
            serde_json::from_value(response.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), response);
    }
    for code in [json!("UNSUPPORTED_PENDING_REASON"), json!(null)] {
        response["pendingReason"]["code"] = code;
        assert!(
            serde_json::from_value::<nrz_api::Serving200ResponseDesired>(response.clone()).is_err()
        );
    }
}

#[test]
fn project_include_files_literals_preserve_string_wire_values() {
    for value in [json!(true), json!(false), json!("true"), json!("false")] {
        let parsed: nrz_api::ProjectRequestBody2IncludeFilesOutsideRoot =
            serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), value);
    }
    for value in [json!("unknown"), json!(null)] {
        assert!(
            serde_json::from_value::<nrz_api::ProjectRequestBody2IncludeFilesOutsideRoot>(value)
                .is_err()
        );
    }
}

#[test]
fn compute_config_response_matches_current_server_fields() {
    for health_check_path in [json!(null), json!("/health")] {
        let response = json!({
            "enabled": true,
            "config": {
                "computeMode": "RUNTIME", "processCpuLimitMillis": 1000,
                "idleTimeoutSeconds": 15, "healthCheckPath": health_check_path,
                "allowConcurrentInstances": false, "concurrencyPolicyApplied": true
            },
            "cpuHardCapMillis": 9000, "effectiveCpuLimitMillis": 1000
        });
        let parsed: nrz_api::ComputeConfig200Response2 =
            serde_json::from_value(response.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), response);
        for field in [
            "healthCheckPath",
            "allowConcurrentInstances",
            "concurrencyPolicyApplied",
        ] {
            let mut missing = response.clone();
            missing["config"].as_object_mut().unwrap().remove(field);
            assert!(serde_json::from_value::<nrz_api::ComputeConfig200Response2>(missing).is_err());
        }
    }
}

#[test]
fn historical_runtime_graph_readback_preserves_node_launch_profiles() {
    let digest = "a".repeat(64);
    for major in [22, 24, 26] {
        let graph = json!({
                "schemaVersion": "RUNTIME_ARTIFACT_GRAPH_V2.0",
                "application": {
                    "artifactId": digest, "manifestDigest": digest,
                    "blobDescriptor": {
                        "mediaType": "application/vnd.onreza.source-bundle.tar+zstd.v1",
                        "digest": format!("sha256:{digest}"), "size": 1024
                    }
                },
                "dependencies": [],
                "runtimeLayers": [{
                    "layerName": "server", "applicationRoot": "server",
                    "dependencyMaterializationIds": [], "entrypoint": "server.js",
                    "launch": {"profile": format!("NODE_{major}"), "args": [], "cwd": "."},
                    "runtimeConfig": {"runtimeFamily": "JAVASCRIPT"}
                }],
                "graphDigest": digest
        });
        let parsed: nrz_api::Status200ResponseRuntimeArtifactGraph =
            serde_json::from_value(graph.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), graph);
    }
}

#[test]
fn project_patch_preserves_omission_null_and_value() {
    let mut body: ProjectRequestBody2 = serde_json::from_value(json!({})).unwrap();
    assert_eq!(serde_json::to_value(&body).unwrap(), json!({}));
    body.git_url = Some(None);
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        json!({"gitUrl": null})
    );
    body.git_url = Some(Some("https://github.com/example/project".to_string()));
    assert_eq!(
        serde_json::to_value(&body).unwrap(),
        json!({"gitUrl": "https://github.com/example/project"})
    );
}

#[test]
fn token_defaults_do_not_hide_missing_required_fields() {
    for body in [json!({}), json!({"access_token": "secret"})] {
        assert!(serde_json::from_value::<Token200Response>(body).is_err());
    }
}

#[test]
fn product_fork_service_url_is_required_and_preserves_value_or_null() {
    let mut response = json!({
        "operationId": "00000000-0000-4000-8000-000000000001",
        "serviceId": "00000000-0000-4000-8000-000000000002",
        "sourceDeploymentId": "00000000-0000-4000-8000-000000000003",
        "gitCommitSha": null, "targetDeploymentId": null,
        "targetDeploymentStatus": null, "targetCommitSha": null
    });
    assert!(
        serde_json::from_value::<nrz_api::ProductFork200ResponseService>(response.clone()).is_err()
    );
    for url in [json!("https://web-fork.preview.onreza.ru"), json!(null)] {
        response["url"] = url;
        let service: nrz_api::ProductFork200ResponseService =
            serde_json::from_value(response.clone()).unwrap();
        assert_eq!(serde_json::to_value(service).unwrap(), response);
    }
}

#[test]
fn product_fork_database_decisions_preserve_fork_or_omit_only() {
    let mut decision =
        json!({"sourceDatabaseEnvironmentId": "00000000-0000-4000-8000-000000000003"});
    for mode in ["fork", "omit"] {
        decision["mode"] = json!(mode);
        let parsed: nrz_api::DatabaseKind = serde_json::from_value(decision.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), decision);
    }
    decision["mode"] = json!("existing");
    decision["targetDatabaseEnvironmentId"] = json!("00000000-0000-4000-8000-000000000004");
    assert!(serde_json::from_value::<nrz_api::DatabaseKind>(decision).is_err());
}

#[test]
fn product_fork_cleanup_evidence_preserves_its_scalar_union() {
    let mut resource = json!({
        "id": "00000000-0000-4000-8000-000000000001",
        "forkId": "00000000-0000-4000-8000-000000000002",
        "sourceDatabaseEnvironmentId": "00000000-0000-4000-8000-000000000003",
        "databaseId": "00000000-0000-4000-8000-000000000004",
        "providerDatabaseId": "db-parent", "sourceProviderBranchId": "br-parent",
        "mode": "fork", "targetDatabaseEnvironmentId": null,
        "providerBranchId": "br-copy", "providerEndpointId": null,
        "ancestorLsn": null, "state": "CLEANED", "cleanupEvidence": null
    });
    for evidence in [
        json!(null),
        json!({}),
        json!({ "providerDeleted": true, "retained": false, "providerBranchId": "br-copy", "pending": null }),
    ] {
        resource["cleanupEvidence"] = evidence;
        let parsed: nrz_api::ProductFork200ResponseResource =
            serde_json::from_value(resource.clone()).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), resource);
    }
    for invalid in [json!(1), json!({}), json!([])] {
        resource["cleanupEvidence"] = json!({ "providerDeleted": invalid });
        assert!(
            serde_json::from_value::<nrz_api::ProductFork200ResponseResource>(resource.clone())
                .is_err()
        );
    }
}

#[test]
fn fail_before_source_diagnostic_details_preserve_arbitrary_json_values() {
    let mut nested = json!(null);
    for _ in 0..16 {
        nested = json!({ "nested": [nested] });
    }
    let diagnostic = json!({
        "code": "BUILD_FAILED", "message": "build failed",
        "details": { "null": null, "text": "text", "true": true, "false": false,
            "integer": 9_007_199_254_740_993_u64, "decimal": 0.5, "array": [null, "text", true, 2], "nested": nested }
    });
    let parsed: nrz_api::FailBeforeSourceRequestBodyDiagnostic =
        serde_json::from_value(diagnostic.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), diagnostic);
}

#[test]
fn user_response_nullability_matches_the_server_schema() {
    let valid = json!({
        "id": "00000000-0000-0000-0000-000000000001", "email": "test@example.com",
        "name": "Test", "username": null
    });
    let user: User200Response2 = serde_json::from_value(valid.clone()).unwrap();
    let _: nrz_api::GetV1userResponse = nrz_api::GetV1userResponse::Ok(user.clone());
    assert_eq!(serde_json::to_value(user).unwrap(), valid);
    assert!(serde_json::from_value::<nrz_api::User200Response>(valid.clone()).is_err());
    let mut missing = valid;
    missing.as_object_mut().unwrap().remove("username");
    assert!(serde_json::from_value::<User200Response2>(missing).is_err());
}

#[test]
fn database_user_list_preserves_nullable_limits_and_availability() {
    let list = json!({"pending":true, "users":[{
        "id":"00000000-0000-0000-0000-000000000001","login":"reader","profile":"READ_ONLY",
        "connection_limit":null,"settings":{},"generation":"1","disabled":false,
        "can_rotate":false,"password_available":false
    }]});
    let roles: nrz_api::User200Response = serde_json::from_value(list.clone()).unwrap();
    let _ = nrz_api::GetV1kaikiDatabasesByIdBranchesByBranchIdUsersResponse::Ok(roles.clone());
    assert_eq!(serde_json::to_value(roles).unwrap(), list);
    assert!(serde_json::from_value::<User200Response2>(list.clone()).is_err());
    let mut missing = list;
    missing["users"][0]
        .as_object_mut()
        .unwrap()
        .remove("connection_limit");
    assert!(serde_json::from_value::<nrz_api::User200Response>(missing).is_err());
}

#[test]
fn deployment_diagnostics_preserve_recursive_json_nulls() {
    let response = json!({
        "id":"00000000-0000-0000-0000-000000000001", "status":"failed", "url":null,
        "production":false, "error":"failed", "errorCode":"BUILD_FAILED",
        "errorDetails":{"runtimeStartupFailure":{"lastError":null}, "values":[null, "text"]},
        "runtimeArtifactGraphDigest":null, "runtimeArtifactGraph":null,
        "createdAt":"2026-09-12T00:00:00Z", "readyAt":null
    });
    let parsed: nrz_api::Status200Response = serde_json::from_value(response.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), response);
}

#[test]
fn function_invocation_preserves_runtime_extensions_and_recursive_json_values() {
    let response = json!({
        "invocation": { "invocationId": "request-1", "ok": false,
            "protocolVersion": "onreza-functions-poc/v2",
            "timings": { "totalMs": 1.0, "runtimeExtra": null },
            "response": { "status": 500, "setCookie": ["session=value"] },
            "error": { "cause": null }, "logs": [{ "message": "failed", "properties": { "value": null } }] },
        "debugTrace": { "stages": [], "serverTiming": null },
        "revision": { "id": "revision-1", "functionId": "function-1", "sourceSnapshotId": "snapshot-1" }
    });
    let parsed: nrz_api::FunctionTestInvokeResponse =
        serde_json::from_value(response.clone()).unwrap();
    assert_eq!(serde_json::to_value(parsed).unwrap(), response);
    assert!(
        serde_json::from_value::<nrz_api::FunctionTestInvokeResponse>(json!({
            "invocation": { "ok":true }, "debugTrace":null, "revision":{}
        }))
        .is_err()
    );
}

#[test]
fn invocation_headers_are_fixed_pairs_of_strings() {
    let request: nrz_api::TestInvokeRequestBody = serde_json::from_value(json!({
        "headers":[["accept","application/json"]]
    }))
    .unwrap();
    assert_eq!(
        request.headers.unwrap(),
        vec![("accept".to_owned(), "application/json".to_owned())]
    );
    for pair in [
        json!([]),
        json!(["name"]),
        json!(["name", "value", "extra"]),
        json!(["name", 2]),
    ] {
        assert!(
            serde_json::from_value::<nrz_api::TestInvokeRequestBody>(json!({"headers":[pair]}))
                .is_err()
        );
    }
}

#[test]
fn access_changes_accept_deployment_wildcards_but_access_probes_require_uuids() {
    const ID: &str = "01947940-392d-7f6a-9c70-8b5fc2a1c24c";
    for deployment_id in ["*", ID] {
        let row = json!({
            "actorId":"anna","actorSet":0,"kind":"project","targetId":"site","targetSet":1,
            "deploymentId":deployment_id,"sourceIds":[0],"conditionIds":[],
            "canDelegate":false,"canRemoveApproval":false,
            "added":["deployments.read"],"removed":[],"effective":["deployments.read"]
        });
        let result: nrz_api::Validate200ResponseChange =
            serde_json::from_value(row.clone()).unwrap();
        assert_eq!(serde_json::to_value(result).unwrap(), row);
        let probe = json!({
            "actorId":"anna","kind":"project","targetId":"site",
            "deploymentId":deployment_id,"action":"deployments.read"
        });
        let request = serde_json::from_value::<nrz_api::ExplainRequestBody>(probe.clone());
        if deployment_id == "*" {
            assert!(request.is_err());
        } else {
            assert_eq!(serde_json::to_value(request.unwrap()).unwrap(), probe);
        }
    }
}

#[test]
fn attachment_catalog_preserves_project_filters_and_omits_owner_when_empty() {
    let db = "00000000-0000-4000-8000-000000000001";
    let project = "00000000-0000-4000-8000-000000000002";
    let mut query = nrz_api::GetV1kaikiDatabasesByIdAttachmentTargetsRequestQuery {
        project_ids: Some(project.to_owned()),
        search: None,
        after: None,
    };
    assert_eq!(
        serde_json::to_value(&query).unwrap(),
        json!({"projectIds": project})
    );
    let mut page = json!({
        "database": {"id": db},
        "services": [], "consumerEnvironments": [], "ownerEnvironments": [],
        "nativeBranchChoices": []
    });
    let parsed: nrz_api::AttachmentTarget200Response =
        serde_json::from_value(page.clone()).unwrap();
    assert!(parsed.database.owner_product_id.is_none());
    assert!(parsed.next_project_id.is_none());
    assert_eq!(serde_json::to_value(parsed).unwrap(), page);
    page["database"]["ownerProductId"] = json!(project);
    page["nextProjectId"] = json!(project);
    page["services"] = json!([{
        "productId": project, "productName": "app",
        "serviceId": "00000000-0000-4000-8000-000000000003", "serviceName":"api"
    }]);
    let parsed: nrz_api::AttachmentTarget200Response =
        serde_json::from_value(page.clone()).unwrap();
    assert_eq!(parsed.database.owner_product_id, parsed.next_project_id);
    query.project_ids = None;
    query.search = Some("api".to_owned());
    query.after = parsed.next_project_id;
    assert_eq!(
        serde_json::to_value(query).unwrap(),
        json!({"after": project, "search": "api"})
    );
    assert_eq!(serde_json::to_value(parsed).unwrap(), page);
}
