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
fn lost_publication_reports_the_action_even_before_activation() {
    let id = Uuid::parse_str(DEPLOYMENT).unwrap();
    for (outcome, action, recovery) in [
        ("REUPLOAD", "upload the CLI release again", false),
        (
            "SNAPSHOT_UNAVAILABLE",
            "original build snapshot is unavailable",
            false,
        ),
        ("WITHDRAWN", "automatic recovery stopped", false),
        ("QUEUED", "queued or in progress", true),
        ("REBUILD_FAILED", "automatic rebuild failed", true),
        ("REPLACEMENT", "produced a different release", true),
    ] {
        let rebuild = recovery.then(|| Uuid::from_u128(43));
        let body = json!({
            "publication": {
                "created": true,
                "s3Confirmed": false,
                "loss": {"outcome": outcome, "rebuildId": rebuild}
            },
            "rollout": null
        });
        let report = serde_json::from_value(body.clone()).unwrap();
        let text = describe_rollout(id, &report).join("\n");
        assert!(text.contains(&format!("Last artifact copy lost  {outcome}  ")));
        assert!(text.contains(action));
        assert!(text.contains("S3  unconfirmed"));
        if let Some(other) = rebuild {
            assert!(text.contains(&format!("Recovery deployment  {other}")));
        } else {
            assert!(!text.contains("Recovery deployment"));
        }
        let value = serde_json::to_value(report).unwrap();
        assert_eq!(value["publication"], body["publication"]);
    }
}

#[test]
fn pending_rollback_shows_the_command_even_before_rollout() {
    let command = Uuid::from_u128(12);
    let response: nrz_api::Rollout200Response =
        serde_json::from_value(json!({"cancellableRollbackId":command,"rollout":null})).unwrap();
    let text = describe_rollout(Uuid::parse_str(DEPLOYMENT).unwrap(), &response).join("\n");
    assert!(text.contains(&format!("Cancellable activation  {command}")));
    assert!(!text.contains("no recorded request"));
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
    let mut expired = serde_json::from_value(json!({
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
    let next = Uuid::from_u128(42);
    expired.preparation = Some(
        serde_json::from_value(json!({
            "operationId":next, "requestedAt":"2026-03-20T14:00:00Z",
            "layers":[], "code":"RELEASE_MATERIALIZATION_PENDING"
        }))
        .unwrap(),
    );
    let lines = describe_rollout(id, &expired).join("\n");
    assert!(lines.contains(&format!("Preparation pending  {next}")));
    assert!(lines.contains(&format!(
        "Previous activation {}  FINISHED",
        Uuid::from_u128(1)
    )));
    assert!(lines.contains("Previous result  ROLLED_BACK"));
    assert!(!lines.contains("Latest result"));
}
