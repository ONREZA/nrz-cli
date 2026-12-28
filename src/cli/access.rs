mod review;
use std::io::Read;
use std::path::PathBuf;

use anyhow::Context;
use clap::{Args, Subcommand};
use nrz_api::*;
use uuid::Uuid;

use crate::{api, auth, output};

#[derive(Args)]
pub struct AccessArgs {
    #[command(subcommand)]
    command: Operation,
}

#[derive(Subcommand)]
enum Operation {
    /// List actors, targets, fragments, assignments and Kaiki branch sharing
    Catalog,
    /// Compare all granted project actions with those available now for this credential
    Permissions {
        #[arg(long)]
        project_id: Uuid,
    },
    /// Validate KDL with reusable groups, resources, roles and approval rules
    Validate(Document),
    /// Preview changes, including potential rights for disabled actors, and calculate the digest
    Plan(Document),
    /// Apply the exact plan or request approval for it
    Apply {
        #[command(flatten)]
        document: Document,
        /// SHA-256 digest returned by plan
        #[arg(long)]
        digest: String,
        /// Unique operation ID. Reuse it for retries and after approval
        #[arg(long)]
        request_id: Uuid,
    },
    /// Check an actor's effective access without acting as that actor
    Check(Probe),
    /// Explain an access decision including its sources and conditions
    Explain(Probe),
    /// Request a temporary approval for your own account
    Request(Probe),
    /// List up to 50 approval summaries or inspect a request and its digest
    Approvals {
        /// Request UUID to review before approving or cancelling
        id: Option<Uuid>,
        /// Continue from the nextCursor UUID returned by the previous page
        #[arg(long, conflicts_with = "id")]
        cursor: Option<Uuid>,
    },
    /// Approve the reviewed request
    Approve(Decision),
    /// Cancel the reviewed request
    Cancel(Decision),
}

#[derive(Args)]
struct Document {
    /// Path to the KDL file or - for stdin
    file: PathBuf,
}

impl Document {
    fn read(self) -> anyhow::Result<String> {
        if self.file.as_os_str() == "-" {
            let mut kdl = String::new();
            std::io::stdin().read_to_string(&mut kdl)?;
            Ok(kdl)
        } else {
            std::fs::read_to_string(&self.file)
                .with_context(|| format!("failed to read {}", self.file.display()))
        }
    }
}

#[derive(Args)]
struct Decision {
    /// Request UUID from the approval list
    id: Uuid,
    /// Digest of the reviewed command
    #[arg(long)]
    digest: String,
}

#[derive(Args)]
struct Probe {
    #[arg(long, visible_alias = "actor")]
    actor_id: String,
    #[arg(long, value_parser = parse::<Catalog200ResponseResourceKind>)]
    kind: Catalog200ResponseResourceKind,
    #[arg(long)]
    target_id: String,
    #[arg(long, value_parser = parse::<Catalog200ResponseRoleAction>)]
    action: Catalog200ResponseRoleAction,
    #[arg(long, group = "context")]
    environment_id: Option<String>,
    /// Kaiki branch ID. Defaults to main for passwords, user reads, SQL, settings, statistics and restore
    #[arg(long, group = "context")]
    branch_id: Option<String>,
    /// Deployment in the selected project
    #[arg(long, group = "context")]
    deployment_id: Option<Uuid>,
    /// Exact approval request for approvals.decide checks
    #[arg(long, group = "context")]
    approval_id: Option<Uuid>,
    /// Specific cloud-builder execution, together with the deployment
    #[arg(long, requires = "deployment_id")]
    execution_id: Option<Uuid>,
    /// Also enforce the limits of another key of your own on checks and requests
    #[arg(long)]
    key_id: Option<String>,
}

fn parse<T: serde::de::DeserializeOwned>(value: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(value.to_owned()))
        .map_err(|_| format!("unknown value '{value}'"))
}

impl Probe {
    fn body(self) -> anyhow::Result<ExplainRequestBody> {
        use Catalog200ResponseResourceKind as Kind;
        let probe = self;
        if probe.branch_id.is_some() && probe.kind != Kind::Database {
            anyhow::bail!("--branch-id requires --kind database");
        }
        if probe.deployment_id.is_some() && probe.kind != Kind::Project {
            anyhow::bail!("--deployment-id requires --kind project");
        }
        if probe.execution_id.is_some() && probe.actor_id != "cloud-builder" {
            anyhow::bail!("--execution-id requires --actor-id cloud-builder");
        }
        if probe.action == Catalog200ResponseRoleAction::AccessExpand {
            anyhow::bail!("access.expand is a policy condition. Use access plan instead.");
        }
        if (probe.action == Catalog200ResponseRoleAction::ApprovalsDecide)
            != probe.approval_id.is_some()
        {
            anyhow::bail!("--approval-id is required exclusively for approvals.decide");
        }
        if probe.approval_id.is_some() && probe.kind != Kind::Workspace {
            anyhow::bail!("--approval-id requires --kind workspace");
        }
        Ok(ExplainRequestBody {
            approval_id: probe.approval_id,
            execution_id: probe.execution_id,
            branch_id: probe.branch_id,
            deployment_id: probe.deployment_id,
            actor_id: probe.actor_id,
            kind: probe.kind,
            target_id: probe.target_id,
            action: probe.action,
            environment_id: probe.environment_id,
            key_id: probe.key_id,
        })
    }
}

fn review_limits(index: usize, change: &serde_json::Value) {
    let Some(keys) = change["keyLimits"].as_array() else {
        return;
    };
    for key in keys {
        let status = if key["enabled"] == true {
            "enabled"
        } else {
            "disabled"
        };
        eprintln!(
            "Change [{index}] key {} ({status}), excluded actions {}.",
            key["id"], key["excluded"]
        );
    }
}

fn consequences(value: &serde_json::Value) -> impl Iterator<Item = &str> {
    value["consequences"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
}

fn outstanding(value: &serde_json::Value) -> Option<usize> {
    let approvals = value["approvals"].as_array()?;
    match value["status"].as_str() {
        // A preview contains all requirements, including those covered by a window.
        None => Some(
            approvals
                .iter()
                .filter(|item| item["activeUntil"].is_null())
                .count(),
        ),
        // The persisted request has only the requirements left at submission.
        // Hidden requests may omit votes or reviewers needed for an exact count.
        Some(_) if value["hidden"] == true => None,
        Some("pending") => {
            let voters = value["approvedBy"]
                .as_array()?
                .iter()
                .filter(|id| **id != value["actorId"])
                .filter_map(serde_json::Value::as_str)
                .collect::<std::collections::HashSet<_>>();
            Some(
                approvals
                    .iter()
                    .filter(|condition| {
                        !condition["by"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(serde_json::Value::as_str)
                            .any(|id| voters.contains(id))
                    })
                    .count(),
            )
        }
        Some(_) => Some(0),
    }
}

fn review_notes(value: &serde_json::Value, request: Option<&serde_json::Value>) {
    review::family_credentials(value);
    if let (Some(granted), Some(available)) = (
        value["permissions"].as_array(),
        value["availablePermissions"].as_array(),
    ) {
        eprintln!(
            "{} of {} granted actions available now.",
            available.len(),
            granted.len()
        );
    }
    if let Some(links) = value["sharing"].as_array() {
        let planned = value["changes"].is_array();
        for link in links {
            let effect = match (planned, link["enabled"] == true) {
                (true, true) => "enable",
                (true, false) => "disable",
                (false, true) => "enabled",
                (false, false) => "disabled",
            };
            eprintln!(
                "Kaiki sharing {}: {effect} inheritance for people and agents in project {} (environment {}), database {}, branch {}.",
                link["id"],
                link["projectId"],
                link["environmentId"],
                link["databaseId"],
                link["branchId"]
            );
        }
        if planned && !links.is_empty() {
            eprintln!("Service connections are unchanged by this sharing setting.");
        }
    }
    review::selections(value);
    review::sources(value);
    let hidden = value["hidden"] == true || request.is_some_and(|item| item["hidden"] == true);
    if value["allowed"].is_boolean() {
        review::controls(value, None, hidden);
        eprintln!("Current controls include active approvals for the selected credential.");
    }
    if let Some(changes) = value["changes"].as_array() {
        if !changes.is_empty() {
            eprintln!(
                "Delegation and removal of own approval requirements use the proposed policy without temporary grants."
            );
        }
        if changes
            .iter()
            .any(|change| change.get("branchSet").is_some())
        {
            eprintln!(
                "Kaiki branchSet pairs each database with the branch at the same index before exclusions. targetId and branchId identify the first remaining pair."
            );
        }
        if changes.iter().any(|change| change["branchId"] == "*") {
            eprintln!(
                "Kaiki branchId \"*\": remaining and future branches, excluding branches listed separately."
            );
        }
        if changes.iter().any(|change| change["deploymentId"] == "*") {
            eprintln!(
                r#"Project deploymentId "*" covers remaining and future deployments in each selected project, excluding deployments listed separately for the same actor and project."#
            );
        }
        for (index, change) in changes.iter().enumerate() {
            review::controls(change, Some(index), hidden);
            review_limits(index, change);
        }
        match outstanding(request.unwrap_or(value)) {
            Some(missing) => eprintln!(
                "Plan: {} change rows, {missing} outstanding approval requirement{}.",
                changes.len(),
                if missing == 1 { "" } else { "s" }
            ),
            None => eprintln!("Plan: {} change rows.", changes.len()),
        }
        review::disabled_actors(changes);
    }
    if request.is_none()
        && let Some(deadline) = value["activeUntil"].as_str()
    {
        eprintln!(
            "Existing approval valid until {}.",
            output::terminal_line(deadline)
        );
    }
    if value["patchHidden"] == true {
        eprintln!("Some policy edits are outside your visibility.");
    }
    if value["hidden"] == true {
        eprintln!("Some details are outside your visibility.");
    }
    if let Some(id) = value["id"].as_str()
        && let Some(status) = value["status"].as_str()
    {
        eprintln!(
            "Request {} ({}).",
            output::terminal_line(id),
            output::terminal_line(status)
        );
    }
    if let Some(plan) = value.pointer("/policy/plan") {
        let planned: std::collections::HashSet<_> = consequences(plan).collect();
        for effect in consequences(value).filter(|effect| !planned.contains(effect)) {
            eprintln!("Additional consequence: {}", output::terminal_line(effect));
        }
        review_notes(plan, Some(value));
    }
    if let Some(approval) = value.get("approval") {
        review_notes(approval, None);
    }
    if request.is_none()
        && let Some(requests) = value["approvals"].as_array()
    {
        for request in requests {
            if let Some(until) = request["activeUntil"].as_str() {
                eprintln!(
                    "Approval for {} valid until {}.",
                    request["actions"],
                    output::terminal_line(until)
                );
            }
        }
    }
}

pub async fn run(
    args: AccessArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
) -> anyhow::Result<()> {
    let client =
        api::ApiClient::authenticated(&auth::resolve_token(token, workspace)?)?.platform()?;
    let list_approvals = matches!(args.command, Operation::Approvals { id: None, .. });
    let response = match args.command {
        Operation::Catalog => {
            client
                .get_v1access_catalog(GetV1accessCatalogRequest {})
                .await?
        }
        Operation::Permissions { project_id } => {
            client
                .get_v1project_access_by_project_id_permissions(
                    GetV1projectAccessByProjectIdPermissionsRequest {
                        path: GetV1projectAccessByProjectIdPermissionsRequestPath { project_id },
                    },
                )
                .await?
        }
        Operation::Validate(file) => {
            client
                .post_v1access_validate(PostV1accessValidateRequest {
                    body: KdlRequestBody { kdl: file.read()? },
                })
                .await?
        }
        Operation::Plan(file) => {
            client
                .post_v1access_plan(PostV1accessPlanRequest {
                    body: KdlRequestBody { kdl: file.read()? },
                })
                .await?
        }
        Operation::Apply {
            document,
            digest,
            request_id,
        } => {
            client
                .post_v1access_apply(PostV1accessApplyRequest {
                    body: ApplyRequestBody {
                        kdl: document.read()?,
                        digest,
                        request_id,
                    },
                })
                .await?
        }
        Operation::Check(probe) => {
            client
                .post_v1access_check(PostV1accessCheckRequest {
                    body: probe.body()?,
                })
                .await?
        }
        Operation::Explain(probe) => {
            client
                .post_v1access_explain(PostV1accessExplainRequest {
                    body: probe.body()?,
                })
                .await?
        }
        Operation::Request(probe) => {
            if probe.approval_id.is_some()
                || probe.action == Catalog200ResponseRoleAction::ApprovalsDecide
            {
                anyhow::bail!("Temporary access cannot be requested for an approval decision.");
            }
            client
                .post_v1access_request(PostV1accessRequestRequest {
                    body: probe.body()?,
                })
                .await?
        }
        Operation::Approvals { id: Some(id), .. } => {
            client
                .get_v1access_approvals_by_id(GetV1accessApprovalsByIdRequest {
                    path: GetV1accessApprovalsByIdRequestPath { id },
                })
                .await?
        }
        Operation::Approvals { id: None, cursor } => {
            client
                .get_v1access_approvals(GetV1accessApprovalsRequest {
                    query: GetV1accessApprovalsRequestQuery { cursor },
                })
                .await?
        }
        Operation::Approve(Decision { id, digest }) => {
            client
                .post_v1access_approvals_by_id_approve(PostV1accessApprovalsByIdApproveRequest {
                    path: PostV1accessApprovalsByIdApproveRequestPath { id },
                    body: DigestRequestBody { digest },
                })
                .await?
        }
        Operation::Cancel(Decision { id, digest }) => {
            client
                .post_v1access_approvals_by_id_cancel(PostV1accessApprovalsByIdCancelRequest {
                    path: PostV1accessApprovalsByIdCancelRequestPath { id },
                    body: DigestRequestBody { digest },
                })
                .await?
        }
    };
    // Preserve all server-side diagnostics and catalog extensions in machine output.
    let response = api::client::ensure_success(response).await?;
    if json {
        // Validate the entire document before printing anything. Preserve
        // unknown fields and exact numbers without building a second copy
        // of a potentially large plan in memory.
        let bytes = response.bytes().await?;
        let document = serde_json::from_slice::<&serde_json::value::RawValue>(&bytes)?.get();
        if document.contains(['\n', '\r']) {
            println!("{}", document.replace(['\n', '\r'], " "));
        } else {
            println!("{document}");
        }
    } else if list_approvals {
        review::approval_page(response.json().await?);
    } else {
        let result: serde_json::Value = response.json().await?;
        review_notes(&result, None);
        eprintln!(
            "{}",
            output::terminal_text(&serde_json::to_string_pretty(&result)?)
        );
    }
    Ok(())
}
