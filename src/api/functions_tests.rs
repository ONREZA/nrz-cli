use crate::test_support::serve_api;
use axum::{
    Json, Router,
    extract::{Path, Query},
    routing::{get, post},
};
use serde_json::{Value, json};
use std::collections::HashMap;

const PROJECT: &str = "00000000-0000-0000-0000-000000000001";
const ENVIRONMENT: &str = "00000000-0000-0000-0000-000000000002";
const FUNCTION: &str = "00000000-0000-0000-0000-000000000003";
const REVISION: &str = "00000000-0000-0000-0000-000000000004";
const SERVICE: &str = "00000000-0000-0000-0000-000000000006";
const RULES_DEPLOYMENT: &str = "00000000-0000-0000-0000-000000000005";

#[tokio::test]
async fn functions_and_rules_use_typed_requests_and_responses() {
    let prefix = "/v1/projects/{id}/function-activations/environments/{environment_id}";
    let app = Router::new()
        .route(&format!("{prefix}/functions"), get(|Path((project, environment)): Path<(String, String)>, Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!((project.as_str(), environment.as_str()), (PROJECT, ENVIRONMENT));
            assert_eq!(query.get("serviceId").map(String::as_str), Some(SERVICE));
            Json(json!({"functions":[],"publishAttempts":[]}))
        }))
        .route(&format!("{prefix}/functions/{{function_id}}/revisions/{{revision_id}}/test-invoke"), post(
            |Path((project, environment, function, revision)): Path<(String,String,String,String)>, Json(body):Json<Value>| async move {
                assert_eq!((project.as_str(), environment.as_str(), function.as_str(), revision.as_str()), (PROJECT, ENVIRONMENT, FUNCTION, REVISION));
                assert_eq!(body, json!({"method":"POST","path":"/test","host":"test-invoke.onreza.internal","headers":[["accept","application/json"]]}));
                Json(json!({"invocation":{"invocationId":"request","ok":true,"response":{"status":200,"headers":[["content-type","application/json"]],"bodyBase64":"e30="}},
                    "debugTrace":{"serverTiming":null}, "revision":{"id":REVISION,"functionId":FUNCTION,"sourceSnapshotId":REVISION}}))
            }))
        .route(&format!("{prefix}/functions/publish"), post(|Query(query): Query<HashMap<String, String>>, Json(body):Json<Value>| async move {
            assert!(query.is_empty());
            assert_eq!(body, json!({"origin":"CLI","serviceId":SERVICE,"expectedUserId":"absent","edgeRulesForce":true,"edgeRules":{"schemaVersion":"EDGE_RULE_SET_V1","rules":[]}}));
            Json(json!({"projectId":PROJECT,"environmentId":ENVIRONMENT,"deploymentId":RULES_DEPLOYMENT,"activationStatus":"QUEUED","functionCount":0,"edgeRuleSetPublished":false,"warnings":[]}))
        }))
        .route(&format!("{prefix}/edge-rules"), get(|Query(query): Query<HashMap<String, String>>| async move {
            assert_eq!(query.get("serviceId").map(String::as_str), Some(SERVICE));
            Json(json!({"ruleSet":null,"generatedRuleSets":[],"effectiveImageSources":[]}))
        }))
        .route(&format!("{prefix}/edge-rules/status"), post(|Query(query): Query<HashMap<String, String>>, Json(body):Json<Value>| async move {
            assert_eq!(query.get("serviceId").map(String::as_str), Some(SERVICE));
            assert_eq!(body, json!({}));
            Json(json!({"environmentId":ENVIRONMENT,"status":"absent","active":{"present":false},"local":{"present":false}}))
        }));
    let (client, server) = serve_api(app).await;
    assert!(
        client
            .functions(PROJECT, ENVIRONMENT, Some(SERVICE))
            .await
            .unwrap()
            .functions
            .is_empty()
    );
    let invocation = client.test_invoke_function(PROJECT, ENVIRONMENT, FUNCTION, REVISION,
        serde_json::from_value(json!({"method":"POST","path":"/test","host":"test-invoke.onreza.internal","headers":[["accept","application/json"]]})).unwrap()
    ).await.unwrap();
    assert_eq!(
        invocation.invocation.response.unwrap().headers.unwrap(),
        vec![("content-type".to_owned(), "application/json".to_owned())]
    );
    let rules_deployment = client
        .publish_edge_rules(
            PROJECT.parse().unwrap(),
            ENVIRONMENT.parse().unwrap(),
            serde_json::from_value(json!({"origin":"CLI","serviceId":SERVICE,"expectedUserId":"absent","edgeRulesForce":true,"edgeRules":{"schemaVersion":"EDGE_RULE_SET_V1","rules":[]}})).unwrap()
        )
        .await
        .unwrap();
    assert_eq!(rules_deployment.deployment_id.to_string(), RULES_DEPLOYMENT);
    assert_eq!(rules_deployment.activation_status, "QUEUED");
    assert!(!rules_deployment.edge_rule_set_published);
    assert!(
        client
            .active_edge_rules(
                PROJECT.parse().unwrap(),
                ENVIRONMENT.parse().unwrap(),
                SERVICE.parse().unwrap()
            )
            .await
            .unwrap()
            .rule_set
            .is_none()
    );
    let status = client
        .edge_rules_status(
            PROJECT.parse().unwrap(),
            ENVIRONMENT.parse().unwrap(),
            SERVICE.parse().unwrap(),
            nrz_api::StatusRequestBody {
                edge_rules: None,
                local_invalid: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(status.status.to_string(), "absent");
    server.abort();
}
