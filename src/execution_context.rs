use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::api::ApiClient;

pub(crate) mod wire;
#[cfg(test)]
mod wire_tests;
use crate::auth;
use crate::cli::execution_context::{ContextArgs, ContextCommand};
use crate::output;
use nrz::config::{self, ProjectConfig};

pub const EXECUTION_CONTEXT_PROTOCOL: &str = "execution-context-v3";
pub const RUNNER_CONTEXT_PROTOCOL: &str = "runner-context-v6";
const SAVED_CONTEXT_VERSION: u8 = 1;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionContext {
    pub product_id: String,
    pub product_environment_id: String,
    pub workspace_environment_id: String,
    pub workspace_binding_generation: String,
    pub service_id: String,
    pub source_id: String,
    pub workspace_id: String,
    pub workspace_slug: String,
    pub project_name: String,
    pub environment_name: String,
    pub environment_type: String,
    pub source_ref: Option<String>,
    pub selection_source: String,
}

impl ExecutionContext {
    pub(crate) fn same_execution_target(&self, other: &Self) -> bool {
        self.workspace_id == other.workspace_id
            && self.product_id == other.product_id
            && self.product_environment_id == other.product_environment_id
            && self.workspace_environment_id == other.workspace_environment_id
            && self.workspace_binding_generation == other.workspace_binding_generation
            && self.service_id == other.service_id
            && self.source_id == other.source_id
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterializedSnapshot {
    pub fingerprint: String,
    pub resolved_at: String,
    pub source: String,
    pub deployment_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterializedExecutionContext {
    pub protocol_version: String,
    pub context: ExecutionContext,
    pub variables: HashMap<String, String>,
    pub secret_keys: Vec<String>,
    pub snapshot: MaterializedSnapshot,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedExecutionContext {
    version: u8,
    environment_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    service_id: Option<String>,
}

pub(crate) async fn select_service(
    client: &ApiClient,
    project_id: &str,
    project_dir: &Path,
    explicit: Option<uuid::Uuid>,
) -> anyhow::Result<uuid::Uuid> {
    if let Some(service) = explicit {
        return Ok(service);
    }
    let saved_service = saved_service_id(project_dir)?;
    select_saved_or_single_service(client, project_id, saved_service.as_deref()).await
}

async fn select_saved_or_single_service(
    client: &ApiClient,
    project_id: &str,
    saved_service: Option<&str>,
) -> anyhow::Result<uuid::Uuid> {
    if let Some(service) = saved_service {
        return service.parse().context("invalid saved Service ID");
    }
    let services = client
        .approved_step(async |api| {
            api.list_services(project_id.parse().context("invalid Product ID")?)
                .await
        })
        .await?;
    select_single_service(&services.services)
}

fn select_single_service(
    services: &[nrz_api::Service200ResponseService],
) -> anyhow::Result<uuid::Uuid> {
    let mut available = services
        .iter()
        .filter(|service| service.deletion_requested_at.is_none());
    if let Some(service) = available.next()
        && available.next().is_none()
    {
        return Ok(service.service_id);
    }
    Err(output::coded_error(
        "SERVICE_SELECTION_REQUIRED",
        "This Product does not have exactly one available Service. Select a Service with `nrz context use <environment> --service <ID>`.",
    ))
}

pub async fn run(
    args: ContextArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    match args.command {
        ContextCommand::Show => {
            let saved = load_saved(Path::new(&args.dir))?
                .context("no saved environment context; run `nrz context use <environment>`")?;
            let client = auth::connect_workflow(token, workspace, json, output::Phase::Env).await?;
            let project_id = config::resolve_project_id(args.project_id.as_deref(), config)?;
            let resolved = resolve_repository_context(
                &client,
                &project_id,
                &saved.environment_id,
                None,
                saved.service_id.as_deref(),
            )
            .await?;
            if json {
                output::json_output(&resolved);
            } else {
                report_context_human(&resolved);
            }
            Ok(())
        }
        ContextCommand::Clear => {
            let path = context_path(Path::new(&args.dir));
            if path.exists() {
                std::fs::remove_file(&path)
                    .with_context(|| format!("failed to remove {}", path.display()))?;
            }
            output::success(json, "Execution context cleared", output::Phase::Env);
            Ok(())
        }
        ContextCommand::Use {
            environment,
            service,
        } => {
            let client = auth::connect_workflow(token, workspace, json, output::Phase::Env).await?;
            let project_id = config::resolve_project_id(args.project_id.as_deref(), config)?;
            let service =
                select_service(&client, &project_id, Path::new(&args.dir), service).await?;
            let resolved = resolve_service(
                &client,
                &project_id,
                &environment,
                None,
                "EXPLICIT",
                Some(&service.to_string()),
            )
            .await?;
            save(Path::new(&args.dir), &resolved)?;
            if json {
                output::json_output(&resolved);
            } else {
                report_context_human(&resolved);
                output::success(false, "Execution context saved", output::Phase::Env);
            }
            Ok(())
        }
    }
}

pub async fn resolve_for_mutation(
    client: &ApiClient,
    project_id: &str,
    project_dir: &Path,
    explicit: Option<&str>,
    source_ref: Option<&str>,
) -> anyhow::Result<ExecutionContext> {
    resolve_for_service_mutation(client, project_id, project_dir, explicit, source_ref, None).await
}

pub async fn resolve_optional_for_service(
    client: &ApiClient,
    project_id: &str,
    project_dir: &Path,
    explicit: Option<&str>,
    source_ref: Option<&str>,
    service_id: Option<&str>,
) -> anyhow::Result<Option<ExecutionContext>> {
    let saved = load_saved(project_dir)?;
    let process_environment = std::env::var("NRZ_ENVIRONMENT").ok();
    let selection =
        match select_environment(explicit, process_environment.as_deref(), saved.as_ref()) {
            Ok(selection) => selection,
            Err(_) => return Ok(None),
        };
    let service_id =
        service_id.or_else(|| saved.as_ref().and_then(|saved| saved.service_id.as_deref()));
    resolve_selection(client, project_id, source_ref, selection, service_id)
        .await
        .map(Some)
}

async fn resolve_selection(
    client: &ApiClient,
    project_id: &str,
    source_ref: Option<&str>,
    selection: EnvironmentSelection,
    service_id: Option<&str>,
) -> anyhow::Result<ExecutionContext> {
    if selection.source == "REPOSITORY" {
        resolve_repository_context(
            client,
            project_id,
            &selection.selector,
            source_ref,
            service_id,
        )
        .await
    } else {
        resolve_service(
            client,
            project_id,
            &selection.selector,
            source_ref,
            selection.source,
            service_id,
        )
        .await
    }
}

async fn resolve_repository_context(
    client: &ApiClient,
    project_id: &str,
    environment_id: &str,
    source_ref: Option<&str>,
    service_id: Option<&str>,
) -> anyhow::Result<ExecutionContext> {
    resolve_service(
        client,
        project_id,
        environment_id,
        source_ref,
        "REPOSITORY",
        service_id,
    )
    .await
    .map_err(map_repository_context_error)
}

fn map_repository_context_error(error: anyhow::Error) -> anyhow::Error {
    let stale = error
        .downcast_ref::<crate::api::StructuredApiError>()
        .is_some_and(|api_error| api_error.code == "ENVIRONMENT_NOT_FOUND");
    if stale {
        return output::coded_error(
            "ENVIRONMENT_CONTEXT_STALE",
            "saved environment context is stale or belongs to another project; run `nrz context use <environment>`",
        );
    }
    error
}

pub async fn resolve_for_service_mutation(
    client: &ApiClient,
    project_id: &str,
    project_dir: &Path,
    explicit: Option<&str>,
    source_ref: Option<&str>,
    service_id: Option<&str>,
) -> anyhow::Result<ExecutionContext> {
    let saved = load_saved(project_dir)?;
    let process_environment = std::env::var("NRZ_ENVIRONMENT").ok();
    let selection = select_environment(explicit, process_environment.as_deref(), saved.as_ref())?;
    let service_id =
        service_id.or_else(|| saved.as_ref().and_then(|saved| saved.service_id.as_deref()));
    resolve_selection(client, project_id, source_ref, selection, service_id).await
}

pub(crate) async fn resolve_for_selected_service(
    client: &ApiClient,
    project_id: &str,
    project_dir: &Path,
    environment: Option<&str>,
    service_id: Option<&str>,
) -> anyhow::Result<ExecutionContext> {
    let saved = load_saved(project_dir)?;
    let process_environment = std::env::var("NRZ_ENVIRONMENT").ok();
    let selection =
        select_environment(environment, process_environment.as_deref(), saved.as_ref())?;
    if (service_id.is_some()
        || saved
            .as_ref()
            .is_some_and(|entry| entry.service_id.is_some()))
        && client
            .approval_command()
            .is_some_and(|step| step == format!("GET /v1/projects/{project_id}/services"))
    {
        bail!("The explicit or saved Service skips the approved Service selection");
    }
    let service_id = match service_id {
        Some(id) => id.parse::<uuid::Uuid>().context("invalid Service ID")?,
        None => {
            select_saved_or_single_service(
                client,
                project_id,
                saved.as_ref().and_then(|saved| saved.service_id.as_deref()),
            )
            .await?
        }
    };
    resolve_selection(
        client,
        project_id,
        None,
        selection,
        Some(&service_id.to_string()),
    )
    .await
}

async fn resolve_service(
    client: &ApiClient,
    project_id: &str,
    selector: &str,
    source_ref: Option<&str>,
    selection_source: &str,
    service_id: Option<&str>,
) -> anyhow::Result<ExecutionContext> {
    let selector = if selector.len() == 36 {
        selector.parse::<uuid::Uuid>().ok()
    } else {
        None
    }
    .map_or_else(|| selector.to_owned(), |id| id.to_string());
    let body = nrz_api::ResolveRequestBody {
        additional_properties: Default::default(),
        environment: selector,
        service_id: service_id
            .map(str::parse)
            .transpose()
            .context("invalid Service ID")?,
        source_ref: Some(source_ref.map(str::to_owned)),
        selection_source: wire::selection_source(selection_source)?,
    };
    let response = client
        .approved_step(async |api| {
            api.resolve_execution_context(project_id, body.clone())
                .await
        })
        .await
        .context("failed to resolve execution context")?;
    require_protocol(&response.protocol_version)?;
    Ok(response.context.into())
}

pub async fn materialize_desired(
    client: &ApiClient,
    context: &ExecutionContext,
    source_ref: Option<&str>,
    purpose: &str,
) -> anyhow::Result<MaterializedExecutionContext> {
    let response: MaterializedExecutionContext = client
        .approved_step(async |api| {
            api.materialize_execution_context(
                &context.product_id,
                nrz_api::MaterializeRequestBody {
                    additional_properties: Default::default(),
                    service_id: Some(context.service_id.parse().context("invalid Service ID")?),
                    environment_id: context
                        .product_environment_id
                        .parse()
                        .context("invalid environment ID")?,
                    source_ref: Some(source_ref.map(str::to_owned)),
                    purpose: wire::purpose(purpose)?,
                    selection_source: wire::selection_source(&context.selection_source)?,
                },
            )
            .await
        })
        .await
        .context("failed to materialize environment configuration")?
        .into();
    require_protocol(&response.protocol_version)?;
    validate_snapshot_binding(&response, "DESIRED_STATE", None)?;
    if !response.context.same_execution_target(context) {
        bail!("ENV_SNAPSHOT_SCOPE_MISMATCH: materialized context changed during resolution");
    }
    Ok(response)
}

pub async fn materialize_deployment(
    client: &ApiClient,
    deployment_id: &str,
    purpose: &str,
) -> anyhow::Result<MaterializedExecutionContext> {
    let response: MaterializedExecutionContext = client
        .materialize_deployment_context(
            deployment_id,
            nrz_api::PurposeRequestBody {
                additional_properties: Default::default(),
                purpose: wire::purpose(purpose)?,
            },
        )
        .await
        .context("failed to materialize deployment environment snapshot")?
        .into();
    require_protocol(&response.protocol_version)?;
    validate_snapshot_binding(&response, "DEPLOYMENT", Some(deployment_id))?;
    Ok(response)
}

fn validate_snapshot_binding(
    materialized: &MaterializedExecutionContext,
    expected_source: &str,
    expected_deployment_id: Option<&str>,
) -> anyhow::Result<()> {
    let fingerprint = materialized.snapshot.fingerprint.as_str();
    let valid_fingerprint = fingerprint.strip_prefix("v1:").is_some_and(|digest| {
        digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
    });
    if !valid_fingerprint || materialized.snapshot.resolved_at.trim().is_empty() {
        bail!("ENV_SNAPSHOT_INVALID: materialized snapshot metadata is invalid");
    }
    if materialized.snapshot.source != expected_source
        || materialized.snapshot.deployment_id.as_deref() != expected_deployment_id
    {
        bail!("ENV_SNAPSHOT_SCOPE_MISMATCH: materialized snapshot binding is invalid");
    }
    Ok(())
}

pub fn execution_environment(
    materialized: &MaterializedExecutionContext,
) -> HashMap<String, String> {
    let mut variables = materialized.variables.clone();
    variables.retain(|key, _| !is_private_cli_environment_key(key));
    variables
}

pub fn secret_values(materialized: &MaterializedExecutionContext) -> Vec<String> {
    let secret_keys = materialized
        .secret_keys
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    materialized
        .variables
        .iter()
        .filter(|(key, value)| secret_keys.contains(key.as_str()) && !value.is_empty())
        .map(|(_, value)| value.clone())
        .collect()
}

fn is_private_cli_environment_key(key: &str) -> bool {
    key.starts_with("NRZ_")
}

pub fn private_cli_environment_keys() -> Vec<std::ffi::OsString> {
    let mut keys = [
        "NRZ_TOKEN",
        "NRZ_TOKEN_FILE",
        "NRZ_API_URL",
        "NRZ_WORKSPACE",
        "NRZ_RUNNER",
        "NRZ_DEPLOYMENT_ID",
        "NRZ_BUILD_LOG_SESSION_ID",
        "NRZ_BUILD_LOG_PRODUCER_ID",
        "NRZ_BUILD_LOG_ATTEMPT",
    ]
    .into_iter()
    .map(std::ffi::OsString::from)
    .collect::<std::collections::BTreeSet<_>>();
    keys.extend(
        std::env::vars_os()
            .map(|(key, _)| key)
            .filter(|key| is_private_cli_environment_key(&key.to_string_lossy())),
    );
    keys.into_iter().collect()
}

pub fn warn_local_dotenv_drift(project_dir: &Path, json: bool) -> anyhow::Result<()> {
    let mut filenames = Vec::new();
    for entry in std::fs::read_dir(project_dir)
        .with_context(|| format!("failed to inspect {}", project_dir.display()))?
    {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(".env") || name.ends_with(".example") {
            continue;
        }
        let ignored = if name == ".env.local" {
            true
        } else {
            let mut command = std::process::Command::new("git");
            crate::deploy::remove_git_repository_environment(&mut command);
            command
                .args(["check-ignore", "-q", "--", &name])
                .current_dir(project_dir);
            for key in private_cli_environment_keys() {
                command.env_remove(key);
            }
            command.status().is_ok_and(|status| status.success())
        };
        if ignored {
            filenames.push(name);
        }
    }
    filenames.sort();
    if !filenames.is_empty() {
        output::warn(
            json,
            format!(
                "Local dotenv files may override platform values when read directly by tooling: {}",
                filenames.join(", ")
            ),
            output::Phase::Env,
        );
    }
    Ok(())
}

fn require_protocol(protocol: &str) -> anyhow::Result<()> {
    if protocol == EXECUTION_CONTEXT_PROTOCOL {
        return Ok(());
    }
    bail!(
        "unsupported execution context protocol {protocol}; expected {EXECUTION_CONTEXT_PROTOCOL}"
    )
}

fn context_path(project_dir: &Path) -> PathBuf {
    project_dir.join(".onreza").join("environment.json")
}

#[derive(Debug, PartialEq, Eq)]
struct EnvironmentSelection {
    selector: String,
    source: &'static str,
}

fn select_environment(
    explicit: Option<&str>,
    process_environment: Option<&str>,
    saved: Option<&SavedExecutionContext>,
) -> anyhow::Result<EnvironmentSelection> {
    if let Some(environment) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(EnvironmentSelection {
            selector: environment.to_owned(),
            source: "EXPLICIT",
        });
    }
    if let Some(environment) = process_environment
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(EnvironmentSelection {
            selector: environment.to_owned(),
            source: "PROCESS",
        });
    }
    if let Some(saved) = saved {
        return Ok(EnvironmentSelection {
            selector: saved.environment_id.clone(),
            source: "REPOSITORY",
        });
    }
    bail!(
        "CONTEXT_NOT_LINKED: select an environment with --environment, NRZ_ENVIRONMENT, or `nrz context use`"
    )
}

pub(crate) fn saved_service_id(project_dir: &Path) -> anyhow::Result<Option<String>> {
    Ok(load_saved(project_dir)?.and_then(|saved| saved.service_id))
}

fn load_saved(project_dir: &Path) -> anyhow::Result<Option<SavedExecutionContext>> {
    let path = context_path(project_dir);
    if !path.exists() {
        return Ok(None);
    }
    let saved: SavedExecutionContext = serde_json::from_slice(
        &std::fs::read(&path).with_context(|| format!("failed to read {}", path.display()))?,
    )
    .with_context(|| format!("failed to parse {}", path.display()))?;
    if saved.version != SAVED_CONTEXT_VERSION {
        bail!(
            "unsupported saved execution context version {}",
            saved.version
        );
    }
    Ok(Some(saved))
}

fn save(project_dir: &Path, context: &ExecutionContext) -> anyhow::Result<()> {
    let path = context_path(project_dir);
    let parent = path
        .parent()
        .context("execution context path has no parent")?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("failed to create {}", parent.display()))?;
    crate::init::add_to_gitignore(project_dir);
    let saved = SavedExecutionContext {
        version: SAVED_CONTEXT_VERSION,
        environment_id: context.product_environment_id.clone(),
        service_id: Some(context.service_id.clone()),
    };
    std::fs::write(&path, serde_json::to_vec_pretty(&saved)?)
        .with_context(|| format!("failed to write {}", path.display()))
}

fn report_context_human(context: &ExecutionContext) {
    eprintln!(
        "  Workspace:   {} ({})",
        output::terminal_line(&context.workspace_slug),
        output::terminal_line(&context.workspace_id)
    );
    eprintln!(
        "  Project:     {} ({})",
        output::terminal_line(&context.project_name),
        output::terminal_line(&context.product_id)
    );
    eprintln!(
        "  Environment: {} ({}, {})",
        output::terminal_line(&context.environment_name),
        output::terminal_line(&context.product_environment_id),
        output::terminal_line(&context.environment_type)
    );
    eprintln!(
        "  Source:      {}",
        output::terminal_line(&context.selection_source)
    );
}

#[cfg(test)]
#[path = "execution_context_tests.rs"]
mod tests;
