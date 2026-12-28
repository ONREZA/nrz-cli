use anyhow::Context;
use serde::Serialize;

use crate::cli::DeploymentsArgs;
use crate::output;
use nrz::config::ProjectConfig;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeploymentsResponse {
    deployments: Vec<Deployment>,
    total: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deployment {
    pub id: String,
    pub status: DeploymentStatus,
    pub is_preview: Option<bool>,
    pub is_rollback: Option<bool>,
    pub is_active: Option<bool>,
    pub commit_sha: Option<String>,
    pub branch: Option<String>,
    pub url: Option<String>,
    pub created_at: Option<String>,
    pub deployed_at: Option<String>,
    pub finished_at: Option<String>,
}

impl From<nrz_api::Project200Response6Deployment> for Deployment {
    fn from(value: nrz_api::Project200Response6Deployment) -> Self {
        Self {
            id: value.id.to_string(),
            status: value.status.into(),
            is_preview: Some(value.is_preview),
            is_rollback: Some(value.is_rollback),
            is_active: Some(value.is_active),
            commit_sha: Some(value.commit_sha),
            branch: Some(value.branch),
            url: value.url,
            created_at: Some(
                value
                    .created_at
                    .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true),
            ),
            deployed_at: value
                .deployed_at
                .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)),
            finished_at: value
                .finished_at
                .map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)),
        }
    }
}

impl From<nrz_api::Project200ResponseProjectLatestDeploymentStatus> for DeploymentStatus {
    fn from(value: nrz_api::Project200ResponseProjectLatestDeploymentStatus) -> Self {
        use nrz_api::Project200ResponseProjectLatestDeploymentStatus as Wire;
        match value {
            Wire::Pending => Self::Pending,
            Wire::Queued => Self::Queued,
            Wire::Building => Self::Building,
            Wire::Uploading => Self::Uploading,
            Wire::Ingesting => Self::Ingesting,
            Wire::Skipped => Self::Skipped,
            Wire::SmokeTesting => Self::SmokeTesting,
            Wire::Live => Self::Live,
            Wire::Stopped => Self::Stopped,
            Wire::Failed => Self::Failed,
            Wire::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatus {
    Pending,
    Queued,
    Building,
    Uploading,
    Ingesting,
    Skipped,
    SmokeTesting,
    Live,
    Stopped,
    Failed,
    Cancelled,
}

impl std::fmt::Display for DeploymentStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pending => write!(f, "pending"),
            Self::Queued => write!(f, "queued"),
            Self::Building => write!(f, "building"),
            Self::Uploading => write!(f, "uploading"),
            Self::Ingesting => write!(f, "ingesting"),
            Self::Skipped => write!(f, "skipped"),
            Self::SmokeTesting => write!(f, "smoke_testing"),
            Self::Live => write!(f, "live"),
            Self::Stopped => write!(f, "stopped"),
            Self::Failed => write!(f, "failed"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

pub async fn run(
    args: DeploymentsArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    if let Some(id) = args.id {
        let client = crate::auth::connect_workspace(token, workspace, json).await?;
        let report = client
            .deployment_rollout(id)
            .await
            .context("failed to read deployment rollout")?;
        if json {
            output::json_output(&serde_json::json!({
                "deploymentId": id, "publication": report.publication,
                "cancellableRollbackId": report.cancellable_rollback_id,
                "rollout": report.rollout, "preparation": report.preparation,
            }));
        } else {
            for line in describe_rollout(id, &report) {
                eprintln!("  {}", output::terminal_line(&line));
            }
        }
        return Ok(());
    }

    let (client, project_id) = crate::cli::remote::project_client(
        token,
        workspace,
        args.project_id.as_deref(),
        config,
        json,
    )
    .await?;

    let page = client
        .project_deployments(&project_id, args.limit, 0)
        .await
        .context("failed to fetch deployments")?;
    let resp = DeploymentsResponse {
        deployments: page.deployments.into_iter().map(Deployment::from).collect(),
        total: page.total.try_into().context("invalid deployment count")?,
    };

    if json {
        output::json_output(&resp);
    } else {
        if resp.deployments.is_empty() {
            eprintln!("  No deployments found.");
            return Ok(());
        }

        eprintln!();
        eprintln!(
            "  {:<12} {:<12} {:<15} {:<35} {}",
            console::style("ID").bold(),
            console::style("Status").bold(),
            console::style("Branch").bold(),
            console::style("URL").bold(),
            console::style("Created").bold(),
        );
        eprintln!("  {}", "-".repeat(90));

        for d in &resp.deployments {
            let id = output::terminal_line(&d.id);
            let short_id = truncate_id(&id, 8);
            let branch = output::terminal_line(d.branch.as_deref().unwrap_or("-"));
            let url = output::terminal_line(d.url.as_deref().unwrap_or("-"));
            let created = output::terminal_line(d.created_at.as_deref().unwrap_or("-"));
            eprintln!(
                "  {:<12} {:<12} {:<15} {:<35} {}",
                short_id, d.status, branch, url, created
            );
        }

        eprintln!();
        eprintln!(
            "  {} {} deployment(s)",
            console::style("Total:").dim(),
            resp.total,
        );
        if let Some(url) = first_preview_url(&resp.deployments) {
            eprintln!();
            crate::preview::print_preview_access_hint(&project_id, Some(url));
        }
    }

    Ok(())
}

pub(crate) fn first_preview_url(deployments: &[Deployment]) -> Option<&str> {
    deployments
        .iter()
        .find(|d| d.is_preview == Some(true) && d.url.is_some())
        .and_then(|d| d.url.as_deref())
}

pub fn truncate_id(s: &str, max: usize) -> &str {
    s.get(..max).unwrap_or(s)
}

fn describe_rollout(id: uuid::Uuid, report: &nrz_api::Rollout200Response) -> Vec<String> {
    let mut lines = vec![format!("Deployment {id}")];
    if let Some(publication) = &report.publication {
        lines.push(format!("Publication created  {}", publication.created));
    }
    let archive = match report.publication.as_ref().and_then(|p| p.s3confirmed) {
        Some(true) => "confirmed",
        Some(false) => "unconfirmed",
        None => "unknown",
    };
    lines.push(format!("S3  {archive}"));
    if let Some(loss) = report.publication.as_ref().and_then(|p| p.loss.as_ref()) {
        use nrz_api::Rollout200ResponsePublicationLossOutcome as Outcome;
        let detail = match loss.outcome {
            Outcome::Reupload => "upload the CLI release again",
            Outcome::SnapshotUnavailable => "the original build snapshot is unavailable",
            Outcome::Withdrawn => "automatic recovery stopped",
            Outcome::Queued => "automatic rebuild queued or in progress",
            Outcome::Replacement => "the rebuild produced a different release",
            Outcome::RebuildFailed => "automatic rebuild failed",
        };
        lines.push(format!(
            "Last artifact copy lost  {}  {detail}",
            loss.outcome
        ));
        if let Some(id) = loss.rebuild_id {
            lines.push(format!("Recovery deployment  {id}"));
        }
    }
    if let Some(command) = report.cancellable_rollback_id {
        lines.push(format!("Cancellable activation  {command}"));
    }
    if let Some(preparation) = &report.preparation {
        lines.push(format!("Preparation pending  {}", preparation.operation_id));
    }
    let Some(rollout) = &report.rollout else {
        if report.preparation.is_none() && report.cancellable_rollback_id.is_none() {
            lines.push("Activation  no recorded request".into());
        }
        return lines;
    };
    let previous = report
        .preparation
        .as_ref()
        .is_some_and(|pending| pending.operation_id != rollout.request_id);
    let activation = if previous {
        "Previous activation"
    } else {
        "Activation"
    };
    lines.push(format!(
        "{activation} {}  {}",
        rollout.request_id, rollout.phase
    ));
    lines.push(format!(
        "{activation} confirmed  {}",
        rollout.activation_confirmed
    ));
    if let Some(result) = &rollout.result {
        let label = if previous {
            "Previous result"
        } else {
            "Latest result"
        };
        lines.push(format!("{label}  {result}"));
    }
    if rollout.active_known {
        let release = rollout.active_release_id.flatten().map_or_else(
            || {
                if rollout.active_deployment_id.is_some() {
                    "unknown".into()
                } else {
                    "none".into()
                }
            },
            |release| release.to_string(),
        );
        lines.push(format!("Active release  {release}"));
        if let Some(active) = rollout.active_deployment_id {
            lines.push(format!("Active deployment  {active}"));
        }
    } else {
        lines.push("Active release  unknown".into());
    }
    lines.push(format!(
        "Target active everywhere  {}",
        rollout.target_active_everywhere
    ));
    for member in &rollout.members {
        if let Some(trigger) = member.recovery_trigger.as_ref().and_then(Option::as_ref) {
            lines.push(format!(
                "Recovery trigger on {}  {}  {}  {}",
                member.assignment_id, trigger.release_id, trigger.layer_name, trigger.reason
            ));
        }
        if let Some(failure) = member.failure.as_ref().and_then(Option::as_ref) {
            lines.push(format!(
                "Failure on {}  {}  {}  {}  {}",
                member.assignment_id,
                failure
                    .release_id
                    .map_or_else(|| "unknown".into(), |release| release.to_string()),
                failure.layer_name.as_deref().unwrap_or("unknown"),
                failure.diagnostic.code,
                failure.diagnostic.message
            ));
        }
    }
    if rollout.detail_expired {
        lines.push("Member details expired".into());
    }
    lines
}

#[cfg(test)]
#[path = "deployment_rollout_tests.rs"]
mod rollout_tests;
