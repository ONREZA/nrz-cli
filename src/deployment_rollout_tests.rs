use super::describe_rollout;
use crate::cli::Cli;
use crate::test_support::serve_api;
use axum::{Json, Router, routing::get};
use clap::Parser;
use serde_json::json;
use uuid::Uuid;

const DEPLOYMENT: &str = "93e7913e-0b20-49bb-92cb-4b62bb87bf05";

#[test]
fn detail_and_project_listing_are_mutually_exclusive() {
    assert!(Cli::try_parse_from(["nrz", "deployments", "--id", DEPLOYMENT, "--json"]).is_ok());
    assert!(Cli::try_parse_from(["nrz", "deployments", "--id", "invalid"]).is_err());
    for flag in ["--limit", "--project-id"] {
        assert!(
            Cli::try_parse_from(["nrz", "deployments", "--id", DEPLOYMENT, flag, "1"]).is_err()
        );
    }
}

#[tokio::test]
async fn activation_and_late_failure_preserve_distinct_releases_and_causes() {
    let id = Uuid::parse_str(DEPLOYMENT).unwrap();
    let target = Uuid::from_u128(42);
    let previous = Uuid::from_u128(43);
    let body = json!({
        "publication":{"created":true,"s3Confirmed":false},
        "rollout":{
            "requestId":Uuid::from_u128(1),"environmentId":Uuid::from_u128(2),
            "phase":"FINISHED","result":"RECOVERY_FAILED","activationConfirmed":true,
            "targetActiveEverywhere":false,"activeKnown":true,
            "activeReleaseId":target,"activeDeploymentId":id,"detailExpired":false,
            "members":[{
                "assignmentId":Uuid::from_u128(3),"regionId":"ru","trafficPoolId":"main",
                "activatedAt":"2026-01-02T03:04:05Z",
                "recoveryTrigger":{"releaseId":target,"layerName":"worker","reason":"REPEATED_CRASH"},
                "state":"TERMINAL","result":"RECOVERY_FAILED",
                "failure":{"releaseId":previous,"layerName":"web",
                    "diagnostic":{"code":"STARTUP_TIMEOUT","kind":"health","message":"HTTP 503"}},
                "activeKnown":true,"cancelRequested":false,"cancelResult":null
            }]
        }
    });
    let wire = body.clone();
    let app = Router::new().route(
        "/v1/deployments/{id}/rollout",
        get(move || {
            let wire = wire.clone();
            async move { Json(wire) }
        }),
    );
    let (client, server) = serve_api(app).await;
    let report = client.deployment_rollout(id).await.unwrap();
    server.abort();
    let text = describe_rollout(id, &report).join("\n");
    for detail in [
        "Activation confirmed  true",
        "S3  unconfirmed",
        "Latest result  RECOVERY_FAILED",
        "REPEATED_CRASH",
        "worker",
        "web",
        "STARTUP_TIMEOUT",
        "HTTP 503",
        &format!("Active release  {target}"),
        &previous.to_string(),
    ] {
        assert!(text.contains(detail), "missing {detail} in {text}");
    }
    let json = serde_json::to_value(report).unwrap();
    assert_eq!(
        json["rollout"]["members"][0]["recoveryTrigger"],
        body["rollout"]["members"][0]["recoveryTrigger"]
    );
    assert_eq!(json["publication"]["s3Confirmed"], false);
}

#[test]
fn expired_details_and_pending_requests_do_not_infer_current_version() {
    let id = Uuid::parse_str(DEPLOYMENT).unwrap();
    let pending = serde_json::from_value(
        json!({"publication":{"created":true,"s3Confirmed":null},"rollout":null}),
    )
    .unwrap();
    let lines = describe_rollout(id, &pending).join("\n");
    assert!(lines.contains("no recorded request") && lines.contains("S3  unknown"));
    let expired = serde_json::from_value(json!({
        "publication":{"created":true,"s3Confirmed":true},
        "rollout":{
            "requestId":Uuid::from_u128(1),"environmentId":Uuid::from_u128(2),
            "phase":"FINISHED","result":"ROLLED_BACK","activationConfirmed":true,
            "targetActiveEverywhere":false,"activeKnown":false,
            "activeReleaseId":null,"activeDeploymentId":null,"detailExpired":true,"members":[]
        }
    }))
    .unwrap();
    let lines = describe_rollout(id, &expired).join("\n");
    assert!(lines.contains("ROLLED_BACK") && lines.contains("S3  confirmed"));
    assert!(lines.contains("Active release  unknown") && lines.contains("Member details expired"));
}
