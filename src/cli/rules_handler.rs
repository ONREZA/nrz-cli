use std::io::{BufRead, IsTerminal, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::api::ApiClient;
use crate::cli::rules::{RulesArgs, RulesCheckArgs, RulesCommand, RulesPublishArgs, RulesScope};
use crate::errors::CliError;
use crate::execution_context;
use crate::functions;
use crate::output;
use nrz::config::ProjectConfig;

#[path = "rules_explain.rs"]
mod explain;

const RULES_FILENAME: &str = "onreza.rules.toml";
const EDGE_RULE_SET_SCHEMA_VERSION: &str = "EDGE_RULE_SET_V1";

pub async fn run(
    args: RulesArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    match args.command {
        RulesCommand::Check(args) => check(args, json),
        RulesCommand::Publish(args) => publish(args, json, token, workspace, config).await,
        RulesCommand::Pull(args) => {
            let (project_dir, ctx) =
                prepare_remote_context(&args.dir, token, workspace, config, &args.scope, json)
                    .await?;
            pull(args.force, json, &project_dir, ctx).await
        }
        RulesCommand::Status(args) => {
            let (project_dir, ctx) =
                prepare_remote_context(&args.dir, token, workspace, config, &args.scope, json)
                    .await?;
            if args.effective {
                effective_status(json, &ctx).await
            } else {
                status(json, &project_dir, &ctx).await
            }
        }
        RulesCommand::Explain(args) => explain::run(args, json, token, workspace, config).await,
    }
}

fn check(args: RulesCheckArgs, json: bool) -> anyhow::Result<()> {
    let project_dir = canonical_project_dir(&args.dir)?;
    let Some(report) = functions::check_edge_rules(&project_dir)? else {
        return Err(output::coded_error(
            "ONREZA_RULES_NOT_FOUND",
            format!("{} not found", project_dir.join(RULES_FILENAME).display()),
        ));
    };

    if json {
        output::json_output(&report);
    } else {
        report_check_human(&report);
        output::success(
            false,
            format!(
                "rules check passed ({} edge rule(s), {} image source(s))",
                report.rule_count, report.image_source_count
            ),
            output::Phase::Rules,
        );
    }
    Ok(())
}

async fn pull(
    force: bool,
    json: bool,
    project_dir: &Path,
    ctx: RemoteContext,
) -> anyhow::Result<()> {
    let active = get_active_rule_set(&ctx).await?;
    let authoring = active_rule_set_to_authoring_value(&active)?;
    let content = edge_rule_set_authoring_to_toml(&authoring)?;
    let path = project_dir.join(RULES_FILENAME);

    confirm_overwrite(&path, force, json)?;
    write_rules_file(&path, content.as_bytes())?;

    let rule_count = authoring
        .get("rules")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let image_source_count = authoring
        .get("imageSources")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let output = RulesPullOutput {
        path: path.display().to_string(),
        project_id: ctx.project_id,
        environment_id: ctx.environment_id,
        service_id: ctx.service_id,
        user_id: active.id,
        rule_count,
        image_source_count,
        version: active.version,
        source: active.source,
        checksum: active.checksum,
    };

    if json {
        output::json_output(&output);
    } else {
        output::success(
            false,
            format!(
                "pulled {} edge rule(s) and {} image source(s) into {}",
                output.rule_count, output.image_source_count, output.path
            ),
            output::Phase::Rules,
        );
    }
    Ok(())
}

async fn publish(
    args: RulesPublishArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    let expected_user_id = args
        .expected_user_id
        .as_deref()
        .map(parse_expected_user_id)
        .transpose()?;
    let wait_timeout = match args.wait_timeout.as_deref() {
        Some(value) => {
            let timeout = parse_positive_u32(value, "--wait-timeout")?;
            if !args.wait {
                return Err(invalid_argument("--wait-timeout", "requires --wait"));
            }
            timeout
        }
        None => 1800,
    };
    let project_dir = canonical_project_dir(&args.dir)?;
    let edge_rules = functions::load_edge_rules(&project_dir)?.ok_or_else(|| {
        output::coded_error(
            "ONREZA_RULES_NOT_FOUND",
            format!("{} not found", project_dir.join(RULES_FILENAME).display()),
        )
    })?;
    let rule_count = functions::edge_rule_count(&edge_rules);
    let image_source_count = functions::edge_image_source_count(&edge_rules);
    let ctx = remote_context(token, workspace, config, &project_dir, &args.scope, json).await?;
    if let Some(command) = ctx.client.approval_command() {
        let project = format!("/v1/projects/{}", ctx.project_id);
        let activation = format!(
            "{project}/function-activations/environments/{}",
            ctx.environment_id
        );
        anyhow::ensure!(
            command == format!("GET {project}/services")
                || command == format!("POST {project}/execution-context/resolve")
                || command == format!("GET {activation}/edge-rules")
                || command == format!("POST {activation}/functions/publish"),
            "This approval cannot publish Edge Rules for this environment. Inspect the existing deployment instead."
        );
    }
    let edge_rules = serde_json::from_value(edge_rules)
        .context("Edge Rules do not match the server contract")?;
    let snapshot = get_snapshot(&ctx).await?;
    require_observed_snapshot(snapshot.active_known, ctx.service_id)?;
    let observed_user_id = snapshot.rule_set.as_ref().map(|rules| rules.id.to_string());
    let expected_user_id = expected_user_id
        .unwrap_or_else(|| observed_user_id.unwrap_or_else(|| "absent".to_string()));
    let body = nrz_api::PublishRequestBody {
        origin: nrz_api::PublishRequestBodyOrigin::Cli,
        service_id: Some(ctx.service_id),
        expected_user_id: Some(expected_user_id),
        functions: None,
        edge_rules,
        edge_rules_force: Some(args.force_rules),
        generated_edge_rule_sets: None,
    };
    let response = match ctx
        .client
        .approved_step(async |api| {
            api.publish_edge_rules(ctx.project_id, ctx.environment_id, body.clone())
                .await
        })
        .await
    {
        Ok(response) => response,
        Err(error) => return Err(map_publish_error(error, json)),
    };
    let response_project = response
        .project_id
        .parse::<uuid::Uuid>()
        .context("invalid Project ID in Edge Rules publication response")?;
    let response_environment = response
        .environment_id
        .parse::<uuid::Uuid>()
        .context("invalid Environment ID in Edge Rules publication response")?;
    anyhow::ensure!(
        response_project == ctx.project_id && response_environment == ctx.environment_id,
        "Edge Rules publication response belongs to another Project or Environment"
    );
    let deployment_id = response.deployment_id;
    anyhow::ensure!(
        response.activation_status == "QUEUED",
        "Edge Rules publication response has no queued deployment"
    );
    let queued_message = format!(
        "queued Edge Rules deployment {deployment_id} ({rule_count} rule(s), {image_source_count} image source(s))"
    );
    let activation = if args.wait {
        if !json {
            output::success(false, &queued_message, output::Phase::Rules);
        }
        let status = crate::deploy::wait_for_deployment(
            &ctx.client,
            &deployment_id.to_string(),
            Duration::from_secs(wait_timeout.into()),
            |_| {},
        )
        .await?;
        Some(RulesActivationOutput {
            deployment_id: status.id,
            status: "LIVE",
            url: status.url,
        })
    } else {
        None
    };
    let response = serde_json::to_value(response)?;

    if json {
        output::json_output(&RulesPublishOutput {
            environment_id: ctx.environment_id,
            service_id: ctx.service_id,
            rule_count,
            image_source_count,
            result: response,
            activation,
        });
    } else if let Some(active) = activation {
        let url = active
            .url
            .map(|url| format!(" at {}", output::terminal_line(&url)))
            .unwrap_or_default();
        output::success(
            false,
            format!("Edge Rules deployment {deployment_id} is live{url}"),
            output::Phase::Rules,
        );
    } else {
        output::success(false, queued_message, output::Phase::Rules);
    }
    Ok(())
}

fn invalid_argument(flag: &str, message: &str) -> anyhow::Error {
    output::coded_error("INVALID_ARGUMENT", format!("{flag}: {message}"))
}

fn parse_positive_u32(value: &str, flag: &str) -> anyhow::Result<u32> {
    value
        .parse::<NonZeroU32>()
        .map(NonZeroU32::get)
        .map_err(|_| invalid_argument(flag, "expected an integer between 1 and 4294967295"))
}

fn parse_expected_user_id(value: &str) -> anyhow::Result<String> {
    if value == "absent" {
        return Ok(value.to_string());
    }
    value
        .parse::<uuid::Uuid>()
        .map(|id| id.to_string())
        .map_err(|_| {
            invalid_argument(
                "--expected-user-id",
                "expected a USER contribution UUID or 'absent'",
            )
        })
}

async fn status(json: bool, project_dir: &Path, ctx: &RemoteContext) -> anyhow::Result<()> {
    let local = load_local_rules_for_status(project_dir);
    let request = build_edge_rules_status_request(local.edge_rules, local.local_invalid)?;
    let response = get_edge_rules_status(ctx, request).await?;
    let output = RulesStatusOutput::from_contract(response, ctx.project_id, local.file)?;

    if json {
        output::json_output(&output);
    } else {
        report_status_human(&output);
    }
    Ok(())
}

async fn effective_status(json: bool, ctx: &RemoteContext) -> anyhow::Result<()> {
    let snapshot = get_snapshot(ctx).await?;
    if json {
        let mut output = serde_json::to_value(snapshot)?;
        output["projectId"] = json!(ctx.project_id);
        output["environmentId"] = json!(ctx.environment_id);
        output::json_output(&output);
    } else {
        eprintln!(
            "  Service {} · Environment {}",
            ctx.service_id, ctx.environment_id
        );
        if snapshot.active_known != Some(true) {
            eprintln!("  The serving release is unknown.");
            return Ok(());
        }
        if let Some(release) = snapshot.runtime_release_id.flatten() {
            eprintln!("  Runtime release {release}");
        }
        if let Some(deployment) = snapshot.deployment_id.flatten() {
            eprintln!("  Deployment {deployment}");
        }
        if let Some(user) = snapshot.rule_set {
            eprintln!("  USER {} ({})", user.id, user.source);
        }
        if let Some(effective) = snapshot.effective_rule_set.flatten() {
            eprintln!(
                "  Ordered rules (sha256 {})",
                output::terminal_line(&effective.checksum)
            );
            for (position, item) in effective.rules.iter().enumerate() {
                let id = item.rule["id"].as_str().unwrap_or("<unknown>");
                let action = item.rule["action"]["type"].as_str().unwrap_or("<unknown>");
                eprintln!(
                    "    {}. {} · {} · {}",
                    position + 1,
                    output::terminal_line(&item.producer),
                    output::terminal_line(id),
                    output::terminal_line(action)
                );
            }
        } else {
            eprintln!("  No active ruleset.");
        }
    }
    Ok(())
}

struct RemoteContext {
    client: ApiClient,
    project_id: uuid::Uuid,
    environment_id: uuid::Uuid,
    service_id: uuid::Uuid,
}

async fn prepare_remote_context(
    dir: &str,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
    scope: &RulesScope,
    json: bool,
) -> anyhow::Result<(PathBuf, RemoteContext)> {
    let project_dir = canonical_project_dir(dir)?;
    let ctx = remote_context(token, workspace, config, &project_dir, scope, json).await?;
    Ok((project_dir, ctx))
}

async fn remote_context(
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
    project_dir: &Path,
    scope: &RulesScope,
    json: bool,
) -> anyhow::Result<RemoteContext> {
    if scope
        .service_id
        .as_deref()
        .is_some_and(|id| id.parse::<uuid::Uuid>().is_err())
    {
        return Err(invalid_argument("--service-id", "expected a Service UUID"));
    }
    let client =
        crate::auth::connect_workflow(token, workspace, json, output::Phase::Rules).await?;
    let project_id = nrz::config::resolve_project_id(scope.project_id.as_deref(), config)?;
    let project_id = project_id
        .parse::<uuid::Uuid>()
        .context("invalid Project ID")?;
    let context = execution_context::resolve_for_selected_service(
        &client,
        &project_id.to_string(),
        project_dir,
        scope.environment.as_deref(),
        scope.service_id.as_deref(),
    )
    .await?;
    let service_id = context
        .service_id
        .parse()
        .context("invalid resolved Service ID")?;
    Ok(RemoteContext {
        client,
        project_id,
        environment_id: context
            .product_environment_id
            .parse()
            .context("invalid resolved Environment ID")?,
        service_id,
    })
}

pub(crate) fn map_publish_error(error: anyhow::Error, json: bool) -> anyhow::Error {
    let Some(api_error) = error.downcast_ref::<crate::api::StructuredApiError>() else {
        return error.context("failed to publish Edge Rules");
    };
    if api_error.code == "CONFLICT" {
        return CliError::new(&api_error.code, &api_error.message)
            .phase(output::Phase::Rules)
            .details(api_error.details.clone().unwrap_or(Value::Null))
            .hint("Read the current state with nrz rules status and reconcile it with your changes before retrying.")
            .with_source(error)
            .into_anyhow();
    }
    if api_error.code != "EDGE_RULES_DIVERGED" {
        return error.context("failed to publish Edge Rules");
    }

    let message = format_edge_rules_diverged_failure(api_error);
    if json {
        return output::report_terminal_error(
            "rules",
            &message,
            "EDGE_RULES_DIVERGED",
            api_error.details.as_ref(),
        );
    }
    output::coded_error("EDGE_RULES_DIVERGED", message).context("failed to publish Edge Rules")
}

fn format_edge_rules_diverged_failure(error: &crate::api::StructuredApiError) -> String {
    let message = error
        .details
        .as_ref()
        .and_then(|details| details.get("message"))
        .and_then(Value::as_str)
        .unwrap_or(error.message.as_str());
    format!(
        "Edge Rules diverged: {message}. Run `nrz rules pull` to import dashboard-authored rules. Use `nrz rules publish --force-rules` only if you intend to take ownership after reviewing the active rules."
    )
}

async fn get_snapshot(ctx: &RemoteContext) -> anyhow::Result<nrz_api::ActiveEdgeRulesResponse> {
    let response = ctx
        .client
        .approved_step(async |api| {
            api.active_edge_rules(ctx.project_id, ctx.environment_id, ctx.service_id)
                .await
        })
        .await
        .context("failed to fetch active Edge Rules")?;
    verify_response_service(response.service_id, ctx.service_id)?;
    if let Some(rule_set) = &response.rule_set {
        anyhow::ensure!(
            rule_set.environment_id == ctx.environment_id,
            "Edge Rules response belongs to another Environment",
        );
    }
    Ok(response)
}

fn verify_response_service(
    service: Option<uuid::Uuid>,
    expected: uuid::Uuid,
) -> anyhow::Result<()> {
    if service != Some(expected) {
        return Err(CliError::new(
            "EDGE_RULES_SCOPE_UNCONFIRMED",
            format!("Edge Rules response did not confirm the requested Service {expected}"),
        )
        .phase(output::Phase::Rules)
        .details(json!({ "serviceId": expected, "observedServiceId": service }))
        .into_anyhow());
    }
    Ok(())
}

fn require_observed_snapshot(
    active_known: Option<bool>,
    service: uuid::Uuid,
) -> anyhow::Result<()> {
    if active_known != Some(true) {
        return Err(CliError::new(
            "EDGE_RULES_SNAPSHOT_UNAVAILABLE",
            format!("The serving Edge Rules snapshot is unknown for Service {service}"),
        )
        .phase(output::Phase::Rules)
        .details(json!({ "serviceId": service }))
        .hint("Read the serving state with nrz rules status before retrying.")
        .into_anyhow());
    }
    Ok(())
}

async fn get_active_rule_set(ctx: &RemoteContext) -> anyhow::Result<ActiveEdgeRuleSet> {
    let response = get_snapshot(ctx).await?;
    require_observed_snapshot(response.active_known, ctx.service_id)?;
    let rule_set = response.rule_set.ok_or_else(|| {
        output::coded_error(
            "ONREZA_RULES_NOT_FOUND",
            "no user-authored Edge Rules found for this environment",
        )
    })?;
    Ok(ActiveEdgeRuleSet {
        id: rule_set.id.to_string(),
        version: rule_set.version,
        schema_version: Some(rule_set.schema_version),
        source: rule_set.source.to_string(),
        rules: rule_set.rules,
        image_sources: serde_json::from_value(rule_set.image_sources)
            .context("invalid active image sources")?,
        checksum: rule_set.checksum,
    })
}

async fn get_edge_rules_status(
    ctx: &RemoteContext,
    request: nrz_api::StatusRequestBody,
) -> anyhow::Result<nrz_api::EdgeRulesStatusResponse> {
    let response = ctx
        .client
        .approved_step(async |api| {
            api.edge_rules_status(
                ctx.project_id,
                ctx.environment_id,
                ctx.service_id,
                request.clone(),
            )
            .await
        })
        .await
        .context("failed to fetch Edge Rules status")?;
    verify_response_service(response.service_id, ctx.service_id)?;
    anyhow::ensure!(
        response.environment_id == ctx.environment_id,
        "Edge Rules status response belongs to another environment"
    );
    Ok(response)
}

fn canonical_project_dir(dir: &str) -> anyhow::Result<PathBuf> {
    Path::new(dir)
        .canonicalize()
        .with_context(|| format!("project directory not found: {dir}"))
}

fn rules_file_metadata(path: &Path) -> anyhow::Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("failed to inspect {}", path.display())),
    }
}

fn confirm_overwrite(path: &Path, force: bool, json: bool) -> anyhow::Result<()> {
    let metadata = rules_file_metadata(path)?;
    if metadata
        .as_ref()
        .is_some_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(output::coded_error(
            "UNSAFE_FILE_TARGET",
            format!("refusing to overwrite symbolic link {}", path.display()),
        ));
    }
    if metadata.is_none() || force {
        return Ok(());
    }
    if json || !std::io::stdin().is_terminal() {
        return Err(output::coded_error(
            "FILE_EXISTS",
            format!(
                "{} already exists; pass --force to overwrite it",
                path.display()
            ),
        ));
    }

    eprint!(
        "  Overwrite {}? [y/N]: ",
        output::terminal_line(&path.display().to_string())
    );
    std::io::stderr().flush()?;
    let mut line = String::new();
    let bytes = std::io::stdin().lock().read_line(&mut line)?;
    if bytes == 0 || !matches!(line.trim(), "y" | "Y" | "yes" | "YES") {
        return Err(output::coded_error(
            "CANCELLED",
            format!("left {} unchanged", path.display()),
        ));
    }
    Ok(())
}

pub(crate) fn write_rules_file(path: &Path, content: &[u8]) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("rules path has no parent: {}", path.display()))?;
    #[cfg(unix)]
    let existing_permissions = rules_file_metadata(path)?
        .filter(std::fs::Metadata::is_file)
        .map(|metadata| metadata.permissions());
    let temp_path = parent.join(format!(
        ".{RULES_FILENAME}.tmp-{}",
        uuid::Uuid::now_v7().simple()
    ));
    let write_result = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .with_context(|| format!("failed to create {}", temp_path.display()))?;
        file.write_all(content)
            .with_context(|| format!("failed to write {}", temp_path.display()))?;
        #[cfg(unix)]
        if let Some(permissions) = existing_permissions {
            file.set_permissions(permissions).with_context(|| {
                format!("failed to preserve permissions for {}", path.display())
            })?;
        }
        file.sync_all()
            .with_context(|| format!("failed to sync {}", temp_path.display()))?;
        drop(file);

        #[cfg(windows)]
        {
            replace_file_with_rollback(&temp_path, path)
        }

        #[cfg(not(windows))]
        {
            std::fs::rename(&temp_path, path)
                .with_context(|| format!("failed to replace {}", path.display()))
        }
    })();
    if write_result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    write_result
}

#[cfg(any(windows, test))]
pub(crate) fn replace_file_with_rollback(temp_path: &Path, path: &Path) -> anyhow::Result<()> {
    let metadata = rules_file_metadata(path)?;
    let Some(metadata) = metadata else {
        return std::fs::rename(temp_path, path)
            .with_context(|| format!("failed to install {}", path.display()));
    };
    if !metadata.is_file() && !metadata.file_type().is_symlink() {
        anyhow::bail!("rules target is not a file: {}", path.display());
    }

    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("rules path has no parent: {}", path.display()))?;
    let backup_path = parent.join(format!(
        ".{RULES_FILENAME}.backup-{}",
        uuid::Uuid::now_v7().simple()
    ));
    std::fs::rename(path, &backup_path)
        .with_context(|| format!("failed to preserve {}", path.display()))?;

    if let Err(install_error) = std::fs::rename(temp_path, path) {
        if let Err(restore_error) = std::fs::rename(&backup_path, path) {
            anyhow::bail!(
                "failed to install {} ({install_error}) and failed to restore it \
                 ({restore_error}); previous file remains at {}",
                path.display(),
                backup_path.display()
            );
        }
        return Err(install_error).with_context(|| {
            format!(
                "failed to install {}; previous file was restored",
                path.display()
            )
        });
    }

    if let Err(error) = std::fs::remove_file(&backup_path) {
        tracing::warn!(
            path = %backup_path.display(),
            error = %error,
            "failed to remove replaced rules backup"
        );
    }
    Ok(())
}

fn report_check_human(report: &functions::EdgeRulesCheckReport) {
    output::status(
        false,
        "✓",
        format!(
            "{} edge rule(s), {} image source(s) in {}",
            report.rule_count, report.image_source_count, report.path
        ),
        output::Phase::Rules,
    );
    for warning in &report.warnings {
        eprintln!(
            "    {} [{}] {}: {}",
            warning.code,
            output::terminal_line(&warning.rule_id),
            output::terminal_line(&warning.field),
            output::terminal_line(&warning.message),
        );
    }
    for rule in &report.rules {
        eprintln!(
            "    {:<24} {:<14} {}",
            output::terminal_line(&rule.id),
            output::terminal_line(&rule.action),
            if rule.enabled { "enabled" } else { "disabled" }
        );
    }
}

pub(crate) fn active_rule_set_to_authoring_value(
    rule_set: &ActiveEdgeRuleSet,
) -> anyhow::Result<Value> {
    let rules = rule_set
        .rules
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("active Edge Rules response has non-array rules"))?;
    let mut indexed_rules: Vec<(usize, &Value)> = rules.iter().enumerate().collect();
    indexed_rules.sort_by_key(|(index, rule)| {
        (
            rule.get("position")
                .and_then(Value::as_i64)
                .unwrap_or(*index as i64),
            *index,
        )
    });

    let rules = indexed_rules
        .into_iter()
        .map(|(_, rule)| {
            let mut rule = rule.clone();
            if let Some(object) = rule.as_object_mut() {
                object.remove("position");
            }
            rule
        })
        .collect::<Vec<_>>();

    let value = json!({
        "schemaVersion": rule_set
            .schema_version
            .as_deref()
            .unwrap_or(EDGE_RULE_SET_SCHEMA_VERSION),
        "rules": rules,
        "imageSources": rule_set.image_sources,
    });
    serde_json::from_value::<nrz_contract::EdgeRuleSetAuthoring>(value.clone())
        .context("active Edge Rules cannot be converted to onreza.rules.toml authoring shape")?;
    Ok(value)
}

pub(crate) fn edge_rule_set_authoring_to_toml(value: &Value) -> anyhow::Result<String> {
    let object = value
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("Edge Rules authoring value must be an object"))?;
    let rules = object
        .get("rules")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("Edge Rules authoring value must contain rules[]"))?;

    let mut out = String::new();
    if let Some(schema_version) = object.get("schemaVersion") {
        write_assignment(&mut out, "schemaVersion", schema_version)?;
    }
    if let Some(source) = object.get("source") {
        write_assignment(&mut out, "source", source)?;
    }

    if rules.is_empty() {
        out.push_str("rules = []\n");
    }

    if let Some(image_sources) = object.get("imageSources").and_then(Value::as_array) {
        for source in image_sources {
            let source = source
                .as_object()
                .ok_or_else(|| anyhow::anyhow!("Edge Rules image source must be an object"))?;
            out.push('\n');
            out.push_str("[[imageSources]]\n");
            for key in ordered_image_source_keys(source) {
                write_assignment(
                    &mut out,
                    key,
                    source
                        .get(key)
                        .expect("ordered image source key must exist"),
                )?;
            }
        }
    }

    for rule in rules {
        let rule = rule
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Edge Rules rule must be an object"))?;
        out.push('\n');
        out.push_str("[[rules]]\n");
        for key in ordered_rule_keys(rule) {
            let value = rule.get(key).expect("ordered key must exist");
            write_assignment(&mut out, key, value)?;
        }
    }
    Ok(out)
}

fn ordered_rule_keys(rule: &Map<String, Value>) -> Vec<&str> {
    let preferred = ["id", "name", "enabled", "condition", "action"];
    let mut keys = Vec::with_capacity(rule.len());
    for key in preferred {
        if rule.contains_key(key) {
            keys.push(key);
        }
    }
    keys
}

fn ordered_image_source_keys(source: &Map<String, Value>) -> Vec<&str> {
    let preferred = [
        "id", "name", "enabled", "protocol", "hostname", "pathname", "search",
    ];
    let mut keys = Vec::with_capacity(source.len());
    for key in preferred {
        if source.contains_key(key) {
            keys.push(key);
        }
    }
    for key in source.keys() {
        let key = key.as_str();
        if !preferred.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

fn write_assignment(out: &mut String, key: &str, value: &Value) -> anyhow::Result<()> {
    out.push_str(&format!(
        "{} = {}\n",
        toml_key(key),
        toml_inline_value(&json_to_toml_value(value)?)?
    ));
    Ok(())
}

fn json_to_toml_value(value: &Value) -> anyhow::Result<toml::Value> {
    match value {
        Value::Null => Err(anyhow::anyhow!("null cannot be represented in TOML")),
        Value::Bool(value) => Ok(toml::Value::Boolean(*value)),
        Value::Number(value) => {
            if let Some(value) = value.as_i64() {
                Ok(toml::Value::Integer(value))
            } else if let Some(value) = value.as_u64() {
                let value = i64::try_from(value)
                    .context("TOML integer value exceeds signed 64-bit range")?;
                Ok(toml::Value::Integer(value))
            } else if let Some(value) = value.as_f64() {
                Ok(toml::Value::Float(value))
            } else {
                Err(anyhow::anyhow!("unsupported JSON number"))
            }
        }
        Value::String(value) => Ok(toml::Value::String(value.clone())),
        Value::Array(values) => values
            .iter()
            .map(json_to_toml_value)
            .collect::<anyhow::Result<Vec<_>>>()
            .map(toml::Value::Array),
        Value::Object(values) => {
            let mut table = toml::map::Map::new();
            for (key, value) in values {
                table.insert(key.clone(), json_to_toml_value(value)?);
            }
            Ok(toml::Value::Table(table))
        }
    }
}

fn toml_inline_value(value: &toml::Value) -> anyhow::Result<String> {
    match value {
        toml::Value::Array(values) => {
            let values = values
                .iter()
                .map(toml_inline_value)
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(format!("[{}]", values.join(", ")))
        }
        toml::Value::Table(table) => {
            let entries = table
                .iter()
                .map(|(key, value)| {
                    Ok(format!("{} = {}", toml_key(key), toml_inline_value(value)?))
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            Ok(format!("{{ {} }}", entries.join(", ")))
        }
        toml::Value::String(_)
        | toml::Value::Integer(_)
        | toml::Value::Float(_)
        | toml::Value::Boolean(_)
        | toml::Value::Datetime(_) => Ok(value.to_string()),
    }
}

fn toml_key(key: &str) -> String {
    toml::Value::String(key.to_string()).to_string()
}

pub(crate) fn build_edge_rules_status_request(
    edge_rules: Option<Value>,
    local_invalid: bool,
) -> anyhow::Result<nrz_api::StatusRequestBody> {
    let body = match (edge_rules, local_invalid) {
        (Some(_), true) => {
            return Err(anyhow::anyhow!(
                "localInvalid cannot be used with local Edge Rules"
            ));
        }
        (Some(edge_rules), false) => json!({ "edgeRules": edge_rules }),
        (None, true) => json!({ "localInvalid": true }),
        (None, false) => json!({}),
    };
    serde_json::from_value(body)
        .context("ONREZA Edge Rules status request does not match CLI contract")
}

fn load_local_rules_for_status(project_dir: &Path) -> LocalRulesForStatus {
    let path = project_dir.join(RULES_FILENAME).display().to_string();
    match functions::load_edge_rules(project_dir) {
        Ok(Some(edge_rules)) => {
            let rule_count = functions::edge_rule_count(&edge_rules);
            LocalRulesForStatus {
                edge_rules: Some(edge_rules),
                local_invalid: false,
                file: LocalRulesFileStatus {
                    path,
                    rule_count: Some(rule_count),
                    valid: true,
                    error: None,
                },
            }
        }
        Ok(None) => LocalRulesForStatus {
            edge_rules: None,
            local_invalid: false,
            file: LocalRulesFileStatus {
                path,
                rule_count: None,
                valid: false,
                error: Some("not found".to_string()),
            },
        },
        Err(error) => LocalRulesForStatus {
            edge_rules: None,
            local_invalid: true,
            file: LocalRulesFileStatus {
                path,
                rule_count: None,
                valid: false,
                error: Some(format!("{error:#}")),
            },
        },
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ActiveEdgeRuleSet {
    pub(crate) id: String,
    pub(crate) version: i64,
    pub(crate) schema_version: Option<String>,
    pub(crate) source: String,
    pub(crate) rules: Value,
    #[serde(default)]
    pub(crate) image_sources: Vec<Value>,
    pub(crate) checksum: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RulesPullOutput {
    path: String,
    project_id: uuid::Uuid,
    environment_id: uuid::Uuid,
    service_id: uuid::Uuid,
    user_id: String,
    rule_count: usize,
    image_source_count: usize,
    version: i64,
    source: String,
    checksum: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RulesPublishOutput {
    environment_id: uuid::Uuid,
    service_id: uuid::Uuid,
    rule_count: usize,
    image_source_count: usize,
    result: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    activation: Option<RulesActivationOutput>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RulesActivationOutput {
    deployment_id: String,
    status: &'static str,
    url: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RulesStatusOutput {
    project_id: uuid::Uuid,
    environment_id: uuid::Uuid,
    service_id: uuid::Uuid,
    active_known: bool,
    runtime_release_id: Option<uuid::Uuid>,
    deployment_id: Option<uuid::Uuid>,
    status: String,
    active: Value,
    local: Value,
    local_file: LocalRulesFileStatus,
}

impl RulesStatusOutput {
    fn from_contract(
        response: nrz_api::EdgeRulesStatusResponse,
        project_id: uuid::Uuid,
        local_file: LocalRulesFileStatus,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            project_id,
            environment_id: response.environment_id,
            service_id: response
                .service_id
                .context("missing requested Service ID")?,
            active_known: response
                .active_known
                .context("missing serving observation state")?,
            runtime_release_id: response.runtime_release_id.flatten(),
            deployment_id: response.deployment_id.flatten(),
            status: response.status.to_string(),
            active: serde_json::to_value(response.active)
                .context("failed to serialize Edge Rules active status")?,
            local: serde_json::to_value(response.local)
                .context("failed to serialize Edge Rules local status")?,
            local_file,
        })
    }
}

#[derive(Debug)]
struct LocalRulesForStatus {
    edge_rules: Option<Value>,
    local_invalid: bool,
    file: LocalRulesFileStatus,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalRulesFileStatus {
    path: String,
    rule_count: Option<usize>,
    valid: bool,
    error: Option<String>,
}

impl LocalRulesFileStatus {
    fn summary(&self) -> String {
        match self.rule_count {
            Some(count) => format!("{} ({count} rule(s), valid)", self.path),
            None => self
                .error
                .as_deref()
                .expect("missing or invalid local rules must have an error")
                .to_string(),
        }
    }
}

fn report_status_human(output: &RulesStatusOutput) {
    eprintln!("  Environment: {}", output.environment_id);
    eprintln!("  Service: {}", output.service_id);
    if !output.active_known {
        eprintln!("  The serving release is unknown.");
    }
    if let Some(release) = output.runtime_release_id {
        eprintln!("  Runtime release {release}");
    }
    if let Some(deployment) = output.deployment_id {
        eprintln!("  Deployment {deployment}");
    }
    eprintln!("  Status: {}", output::terminal_line(&output.status));
    eprintln!(
        "  Active: {}",
        output::terminal_line(&format_status_side(&output.active, true))
    );
    eprintln!(
        "  Local: {}",
        output::terminal_line(&format_status_side(&output.local, false))
    );
    eprintln!(
        "  Local file: {}",
        output::terminal_line(&output.local_file.summary())
    );
}

fn format_status_side(value: &Value, active: bool) -> String {
    if value
        .get("invalid")
        .and_then(Value::as_bool)
        .is_some_and(|invalid| invalid)
    {
        return "invalid".to_string();
    }

    if value
        .get("present")
        .and_then(Value::as_bool)
        .is_some_and(|present| !present)
    {
        return "absent".to_string();
    }

    let mut parts = Vec::new();
    if let Some(rule_count) = value.get("ruleCount").and_then(Value::as_i64) {
        parts.push(format!("{rule_count} rule(s)"));
    }
    if let Some(image_source_count) = value.get("imageSourceCount").and_then(Value::as_i64) {
        parts.push(format!("{image_source_count} image source(s)"));
    }
    if active {
        if let Some(id) = value.get("id").and_then(Value::as_str) {
            parts.push(format!("USER {id}"));
        }
        if let Some(version) = value.get("version").and_then(Value::as_i64) {
            parts.push(format!("v{version}"));
        }
        if let Some(source) = value.get("source").and_then(Value::as_str) {
            parts.push(source.to_string());
        }
        if let Some(published_at) = value.get("publishedAt").and_then(Value::as_str) {
            parts.push(format!("published {published_at}"));
        }
    }
    if let Some(checksum) = value.get("checksum").and_then(Value::as_str) {
        parts.push(format!("sha256 {checksum}"));
    }
    if parts.is_empty() {
        "present".to_string()
    } else {
        parts.join(", ")
    }
}
