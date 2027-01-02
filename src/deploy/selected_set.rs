use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, ensure};
use clap::Parser;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::ApiClient;
use crate::cli::deployment_set::DeploymentSetArgs;
use crate::{auth, execution_context, output};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PendingCommand {
    project_id: Uuid,
    environment_id: Uuid,
    environment_selector: String,
    local: BTreeMap<Uuid, PathBuf>,
    all: bool,
    selected_services: Vec<Uuid>,
    request: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    operation_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    jobs: Vec<AdmittedJob>,
    #[serde(default)]
    approval_pending: bool,
}

// A receipt only stores identities. Current status requires a fresh read.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdmittedJob {
    id: Uuid,
    service_id: Uuid,
    #[serde(skip_serializing)]
    status: Option<String>,
}

fn hidden_receipt(error: anyhow::Error) -> anyhow::Result<Value> {
    if let Some(api) = error.downcast_ref::<crate::api::StructuredApiError>()
        && api.status == reqwest::StatusCode::CONFLICT
        && let Some(details) = &api.details
        && details["reason"] == "DEPLOYMENT_ALREADY_ADMITTED"
    {
        let jobs: Vec<AdmittedJob> = serde_json::from_value(details["deployments"].clone())
            .context("missing deployment identities in the admission receipt")?;
        let ids: std::collections::BTreeSet<Uuid> =
            serde_json::from_value(details["deploymentIds"].clone())?;
        ensure!(
            ids.len() == jobs.len() && ids == jobs.iter().map(|job| job.id).collect(),
            "deployment identities do not match the admission receipt"
        );
        return Ok(json!({
            "operationId":details["operationId"], "deploymentIds":details["deploymentIds"],
            "deployments":jobs, "replayed":true
        }));
    }
    Err(error)
}

impl PendingCommand {
    fn resume_read(&self, command: &str) -> anyhow::Result<(Uuid, Vec<AdmittedJob>)> {
        for (index, job) in self.jobs.iter().enumerate() {
            if command == format!("GET /v1/deployments/{}/status", job.id) {
                return Ok((job.id, Vec::new()));
            }
            if command == format!("GET /v1/deployments/{}/runner-context", job.id)
                && self.local.contains_key(&job.service_id)
            {
                return Ok((self.jobs[0].id, self.jobs[index..].to_vec()));
            }
        }
        anyhow::bail!("The deployment approval must match a job in the saved admission")
    }

    fn publication(
        &mut self,
        admitted: &Value,
        command: Option<&str>,
        receipt: &Path,
        json_mode: bool,
    ) -> anyhow::Result<(Uuid, Vec<AdmittedJob>)> {
        let operation: Uuid = serde_json::from_value(admitted["operationId"].clone())
            .context("missing operation ID")?;
        ensure!(
            self.operation_id
                .is_none_or(|previous| previous == operation),
            "replayed admission changed its operation ID"
        );
        let jobs: Vec<AdmittedJob> = serde_json::from_value(admitted["deployments"].clone())
            .context("selected admission omitted jobs")?;
        let anchor = jobs
            .first()
            .context("selected admission omitted its operation")?
            .id;
        let mut services = jobs.iter().map(|job| job.service_id).collect::<Vec<_>>();
        services.sort();
        ensure!(
            services.windows(2).all(|pair| pair[0] != pair[1]),
            "admission repeated a Service"
        );
        ensure!(
            self.all || services == self.selected_services,
            "admission changed the selected Service set"
        );
        ensure!(
            self.local.keys().all(|id| services.contains(id)),
            "admission omitted a mapped local Source"
        );
        if !self.jobs.is_empty() {
            let original = self
                .jobs
                .iter()
                .map(|job| (job.id, job.service_id))
                .collect::<BTreeMap<_, _>>();
            ensure!(
                jobs.len() == original.len()
                    && jobs
                        .iter()
                        .all(|job| original.get(&job.id) == Some(&job.service_id)),
                "replayed admission changed its deployments"
            );
        } else {
            self.operation_id = Some(operation);
            self.jobs = jobs.clone();
            if let Err(error) = self.record_admission(receipt) {
                output::warn(
                    json_mode,
                    format!("Could not record admission {operation} in the local receipt: {error}"),
                    output::Phase::Deploy,
                );
            }
        }
        if let Some(step) = command.filter(|step| step.starts_with("GET /v1/deployments/")) {
            return self.resume_read(step);
        }
        Ok((
            anchor,
            jobs.into_iter()
                .filter(|job| {
                    job.status
                        .as_deref()
                        .is_none_or(|status| status == "BUILDING")
                })
                .collect(),
        ))
    }

    fn check_local_revisions(&self) -> anyhow::Result<()> {
        let services = self.request["services"]
            .as_array()
            .context("missing Service selection")?;
        let mut remaining = self.local.clone();
        for service in services.iter().filter(|item| item["mode"] == "LOCAL") {
            let id: Uuid = service["serviceId"]
                .as_str()
                .context("missing local Service ID")?
                .parse()?;
            let checkout = remaining
                .remove(&id)
                .context("missing or duplicate checkout for local Service")?;
            super::require_local_revision(
                &checkout,
                service["branch"].as_str().context("missing local branch")?,
                service["commitSha"]
                    .as_str()
                    .context("missing local revision")?,
            )
            .with_context(|| format!("Service {id} checkout changed"))?;
        }
        ensure!(
            remaining.is_empty(),
            "stored admission omitted a local Service"
        );
        Ok(())
    }

    fn record_admission(&self, receipt: &Path) -> anyhow::Result<()> {
        let mut saved = tempfile::NamedTempFile::new_in(
            receipt.parent().context("missing receipt directory")?,
        )?;
        serde_json::to_writer(&mut saved, self)?;
        saved.as_file().sync_all()?;
        saved.persist(receipt)?;
        Ok(())
    }
}

pub(crate) async fn run(
    args: DeploymentSetArgs,
    json_mode: bool,
    token: Option<&str>,
    workspace: Option<&str>,
) -> anyhow::Result<()> {
    let context = auth::workspace::resolve_workspace_context(token, workspace)?;
    let client = context.connect(json_mode).await?;
    let resolved_token = context.token;
    let client = client.wait_for_approvals(&resolved_token, json_mode, output::Phase::Deploy);
    let local = local_checkouts(&args.local)?;
    let admission = args.admission_command();
    let selecting = client.approval_command().is_some_and(|step| {
        let project = args.project_id;
        step == format!("GET /v1/projects/{project}/services")
            || step == format!("POST /v1/projects/{project}/execution-context/resolve")
            || step.starts_with("GET /v1/environments/")
    });
    let creation = if selecting {
        client.after_approval()?
    } else {
        client.clone()
    };
    // Only a fresh set needs the API clock. A retry must recover its saved
    // membership and key even when the current Service listing is unavailable.
    let mut listing = None;
    let (creation, key) = if args.idempotency_key.is_none() && creation.approval_command().is_none()
    {
        let (services, date) = client
            .approved_step(async |api| api.list_services_with_date(args.project_id).await)
            .await?;
        listing = Some(services);
        let (creation, seed) = creation.creation_attempt_at(true, date)?;
        (creation, seed.id(&admission))
    } else {
        creation.creation_key(args.idempotency_key, &admission)?
    };
    ensure!(
        key.get_version_num() == 7,
        "--idempotency-key requires UUIDv7"
    );
    let receipt_root = std::env::current_dir()?.join(".onreza/deployment-sets");
    let receipt = receipt_root.join(format!("{key}.json"));
    if let Some(command) = client.approval_command() {
        ensure!(
            command == admission || selecting || receipt.is_file(),
            "Resuming a later deployment-set step requires the original command receipt and --idempotency-key."
        );
    }
    std::fs::create_dir_all(&receipt_root)?;
    let executed = crate::api::client::resuming_executed_admission();
    ensure!(
        !executed || receipt.is_file(),
        "Recovering an executed deployment set requires the original receipt."
    );
    let saved = receipt.is_file();
    ensure!(
        !selecting || !saved,
        "A stored deployment set has already completed Service selection"
    );
    let mut pending = prepare_command(&args, &client, key, &receipt, local, listing).await?;
    let later_step = client
        .approval_command()
        .filter(|step| !selecting && *step != admission);
    if let Some(step) = later_step {
        ensure!(
            !pending.approval_pending
                && step.starts_with("GET /v1/deployments/")
                && (step.ends_with("/status") || step.ends_with("/runner-context")),
            "This approval cannot resume the saved deployment set"
        );
        if !pending.jobs.is_empty() {
            pending.resume_read(step)?;
        }
    }
    // A client that lost the admission response has only the original command.
    // Ask the server for a receipt without allowing it to start or cancel jobs.
    let mut replay_only = executed || pending.operation_id.is_some() || later_step.is_some();
    if !replay_only
        && !pending.local.is_empty()
        && let Err(error) = pending.check_local_revisions()
    {
        if saved
            && args.idempotency_key.is_some()
            && client.approval_command().is_none()
            && !pending.approval_pending
        {
            replay_only = true;
        } else {
            return Err(with_set_recovery(error, None, key, &receipt));
        }
    }
    let creation = if replay_only {
        creation.replay_only()?
    } else {
        creation
    };
    if pending.approval_pending {
        pending.approval_pending = false;
        pending.record_admission(&receipt)?;
    }
    let progress = if replay_only {
        "Retrieving Service set receipt"
    } else {
        "Admitting Service set"
    };
    output::status(
        json_mode,
        "~",
        format!("{progress} (retry key {key})"),
        output::Phase::Deploy,
    );
    let admitted = if pending.local.is_empty() {
        creation
            .create_deployment_set(pending.request.clone())
            .await
    } else {
        creation
            .admit_deployment_set(args.project_id, pending.request.clone())
            .await
    }
    .or_else(hidden_receipt)
    .map_err(|error| {
        if !replay_only && crate::errors::pending_approval(&error).is_some() {
            pending.approval_pending = true;
            if let Err(save_error) = pending.record_admission(&receipt) {
                output::warn(
                    json_mode,
                    format!("Could not record pending approval: {save_error}"),
                    output::Phase::Deploy,
                );
            }
        }
        with_set_recovery(error, None, key, &receipt)
    })?;
    let result = async {
        let (anchor, jobs) =
            pending.publication(&admitted, client.approval_command(), &receipt, json_mode)?;
        for job in jobs {
            let service_id = job.service_id;
            if let Some(path) = pending.local.get(&service_id) {
                let deployment_id = job.id;
                let config = nrz::config::ProjectConfig::default();
                let deploy = crate::cli::DeployArgs::try_parse_from([
                    "deploy",
                    path.to_str().context("checkout path is not UTF-8")?,
                ])?;
                super::workflow::publish_admitted(
                    deploy,
                    json_mode,
                    Some(&resolved_token),
                    workspace,
                    &config,
                    super::workflow::LocalAdmission {
                        id: deployment_id,
                        service: service_id,
                        project: pending.project_id,
                        environment: pending.environment_id,
                    },
                )
                .await
                .with_context(|| format!("Service {service_id} publication failed"))?;
            }
        }
        let state = super::wait_for_deployment(
            &client,
            &anchor.to_string(),
            Duration::from_secs(args.wait_timeout.into()),
            |_| {},
        )
        .await?;
        if json_mode {
            output::json_output(&json!({
                "operation": admitted,
                "status": state.status,
                "activationConfirmed": true,
                "deploymentId": anchor,
                "receipt": receipt,
                "environmentId": pending.environment_id,
            }));
        } else {
            output::success(
                false,
                format!(
                    "Service set {} activated. Check the current release with nrz deployments --id {}",
                    admitted["operationId"], anchor
                ),
                output::Phase::Deploy,
            );
        }
        Ok(())
    }
    .await;
    result
        .map_err(|error| with_set_recovery(error, admitted["operationId"].as_str(), key, &receipt))
}

fn with_set_recovery(
    mut error: anyhow::Error,
    operation_id: Option<&str>,
    key: Uuid,
    receipt: &Path,
) -> anyhow::Error {
    if let Some(approval) = crate::errors::approval_required(&error) {
        error = approval.into_anyhow();
    }
    if error.downcast_ref::<crate::errors::CliError>().is_none() {
        let (code, details) =
            if let Some(api) = error.downcast_ref::<crate::api::StructuredApiError>() {
                (api.code.clone(), api.details.clone())
            } else if let Some(api) = error
                .downcast_ref::<nrz_source_publisher::SourcePublicationError>()
                .and_then(nrz_source_publisher::SourcePublicationError::structured_control_plane)
            {
                (api.code.clone(), api.details.clone())
            } else if let Some(coded) = error.downcast_ref::<output::CodedError>() {
                (coded.code.clone(), None)
            } else {
                ("DEPLOY_SET_FAILED".into(), None)
            };
        let mut diagnostic =
            crate::errors::CliError::new(code, format!("{error:#}")).phase(output::Phase::Deploy);
        diagnostic.details = details;
        error = diagnostic.with_source(error).into_anyhow();
    }
    let recovery = format!(
        "retry --idempotency-key {key}; command receipt {} is preserved",
        receipt.display()
    );
    let context = match operation_id {
        Some(id) => format!("Service set {id} was admitted; {recovery}"),
        None => recovery,
    };
    if let Some(diagnostic) = error.downcast_mut::<crate::errors::CliError>() {
        diagnostic.message = format!("{context}: {}", diagnostic.message);
        let details = diagnostic.details.get_or_insert_with(|| json!({}));
        if !details.is_object() {
            *details = json!({"originalDetails": details.take()});
        }
        if let Some(details) = details.as_object_mut() {
            if let Some(id) = operation_id {
                details.insert("operationId".into(), json!(id));
            }
            details.insert("idempotencyKey".into(), json!(key));
            details.insert("receipt".into(), json!(receipt));
        }
        error
    } else {
        unreachable!("selected-set errors carry a terminal diagnostic")
    }
}

async fn prepare_command(
    args: &DeploymentSetArgs,
    client: &ApiClient,
    key: Uuid,
    receipt: &Path,
    local: BTreeMap<Uuid, PathBuf>,
    listing: Option<nrz_api::Service200Response>,
) -> anyhow::Result<PendingCommand> {
    if receipt.exists() {
        let pending: PendingCommand = serde_json::from_slice(&std::fs::read(receipt)?)?;
        ensure!(
            pending.project_id == args.project_id
                && pending.environment_selector == args.environment
                && pending.local == local,
            "stored admission belongs to another Product, Environment, or checkout mapping"
        );
        let mut selected = args.service_ids.clone();
        selected.sort();
        ensure!(
            pending.all == args.all && (args.all || pending.selected_services == selected),
            "stored admission selects a different Service set"
        );
        ensure!(
            pending.request["idempotencyKey"].as_str() == Some(key.to_string().as_str()),
            "stored admission has another retry key"
        );
        if let Some(generation) = &args.expected_generation {
            ensure!(
                pending.request["expectedGeneration"].as_str() == Some(generation.as_str()),
                "stored admission has another expected generation"
            );
        }
        return Ok(pending);
    }
    let services = match listing {
        Some(services) => services,
        None => {
            client
                .approved_step(async |api| api.list_services(args.project_id).await)
                .await?
        }
    };
    let mut selected = if args.all {
        services
            .services
            .iter()
            .filter(|item| item.deletion_requested_at.is_none())
            .map(|item| item.service_id)
            .collect::<Vec<_>>()
    } else {
        args.service_ids.clone()
    };
    selected.sort();
    ensure!(!selected.is_empty(), "select at least one active Service");
    ensure!(
        selected.windows(2).all(|pair| pair[0] != pair[1]),
        "select each Service once"
    );
    ensure!(
        local.keys().all(|id| selected.contains(id)),
        "each checkout must belong to the selected Service set"
    );
    for id in &selected {
        let service = services
            .services
            .iter()
            .find(|item| item.service_id == *id && item.deletion_requested_at.is_none())
            .context("selected Service is unavailable")?;
        ensure!(
            service.source_type == "GIT" || local.contains_key(id),
            "local Source for Service {id} requires --local {id}=PATH"
        );
    }
    // Resolve the reviewed Service first, then reuse its context in the set.
    let primary = if client
        .approval_command()
        .is_some_and(|step| step.ends_with("/execution-context/resolve"))
    {
        let id = crate::api::client::approved_service().unwrap_or(selected[0]);
        ensure!(
            id == selected[0] || local.contains_key(&id),
            "The approved Service is not part of this deployment-set resolution"
        );
        id
    } else {
        selected[0]
    };
    let context = execution_context::resolve_for_service_mutation(
        client,
        &args.project_id.to_string(),
        local.get(&primary).map_or(Path::new("."), PathBuf::as_path),
        Some(&args.environment),
        None,
        Some(&primary.to_string()),
    )
    .await?;
    let environment_id = context.product_environment_id.parse::<Uuid>()?;
    if let Some(command) = client
        .approval_command()
        .filter(|step| step.starts_with("GET /v1/environments/"))
    {
        ensure!(
            command == format!("GET /v1/environments/{environment_id}/serving"),
            "This approval does not cover the selected deployment-set environment."
        );
    }
    let pending = {
        let serving = client
            .approved_step(async |api| {
                api.environment_serving(&context.product_environment_id)
                    .await
            })
            .await?;
        let generation = args
            .expected_generation
            .clone()
            .unwrap_or(serving.desired.generation);
        // Each local checkout resolves the same endpoint again. The initial
        // Service selection may already have consumed the manual decision.
        let local_reads = client.after_approval()?;
        let mut entries = Vec::new();
        for id in &selected {
            if let Some(path) = local.get(id) {
                let context = if *id == primary {
                    context.clone()
                } else {
                    execution_context::resolve_for_service_mutation(
                        &local_reads,
                        &args.project_id.to_string(),
                        path,
                        Some(&args.environment),
                        None,
                        Some(&id.to_string()),
                    )
                    .await?
                };
                let branch = super::git_revision(path, &["rev-parse", "--abbrev-ref", "HEAD"])
                    .or(context.source_ref.clone())
                    .unwrap_or_else(|| "local".into());
                let commit = super::git_revision(path, &["rev-parse", "HEAD"])
                    .unwrap_or_else(|| Uuid::now_v7().simple().to_string());
                entries.push(json!({ "mode": "LOCAL", "serviceId": id, "branch": branch, "commitSha": commit, "expectedContext": {
                    "workspaceId": context.workspace_id, "productId": context.product_id, "productEnvironmentId": context.product_environment_id,
                    "workspaceEnvironmentId": context.workspace_environment_id, "workspaceBindingGeneration": context.workspace_binding_generation,
                    "serviceId": context.service_id, "sourceId": context.source_id,
                }}));
            } else {
                entries.push(json!({ "mode": "REMOTE", "serviceId": id }));
            }
        }
        let request = if local.is_empty() {
            json!({ "projectId": args.project_id, "environmentId": environment_id, "expectedGeneration": generation, "idempotencyKey": key,
                "selection": if args.all { json!({ "kind": "ALL" }) } else { json!({ "kind": "SERVICES", "services": selected.iter().map(|id| json!({ "serviceId": id })).collect::<Vec<_>>() }) }, "envVars": {} })
        } else {
            json!({ "protocolVersion": execution_context::EXECUTION_CONTEXT_PROTOCOL, "environmentId": environment_id, "expectedGeneration": generation,
                "idempotencyKey": key, "selection": { "kind": if args.all { "ALL" } else { "SERVICES" } }, "services": entries })
        };
        let pending = PendingCommand {
            project_id: args.project_id,
            environment_id,
            environment_selector: args.environment.clone(),
            local,
            all: args.all,
            selected_services: selected.clone(),
            operation_id: None,
            jobs: Vec::new(),
            approval_pending: false,
            request,
        };
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(receipt)?;
        serde_json::to_writer(&mut file, &pending)?;
        file.sync_all()?;
        pending
    };
    Ok(pending)
}

#[cfg(test)]
#[path = "selected_set_tests.rs"]
mod tests;

fn local_checkouts(values: &[String]) -> anyhow::Result<BTreeMap<Uuid, PathBuf>> {
    let mut mappings = BTreeMap::new();
    for value in values {
        let (id, path) = value
            .split_once('=')
            .context("--local requires SERVICE_UUID=PATH")?;
        let id = id.parse::<Uuid>().context("invalid local Service ID")?;
        let path = std::fs::canonicalize(path).context("local checkout is unavailable")?;
        ensure!(path.is_dir(), "local checkout must be a directory");
        ensure!(
            mappings.insert(id, path).is_none(),
            "each local Service may be mapped once"
        );
    }
    Ok(mappings)
}
