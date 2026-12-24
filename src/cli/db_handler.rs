//! CLI handler for `nrz db` subcommands — managed PostgreSQL (kaiki).

use std::io::{IsTerminal, Write};

use anyhow::{Context, bail};

use super::db::{BranchesCommand, ConfigArgs, ConnectionMode, DbArgs, DbCommand};
use crate::api::ApiClient;
use crate::auth;
use crate::output;
use nrz::config::ProjectConfig;

mod attachment;
mod branches;
mod databases;
mod models;
mod operations;
mod query;
mod sql;
mod wire;
use attachment::*;
use branches::*;
use databases::*;
use models::*;
use operations::*;
use query::*;
use sql::execute_sql_locally;

// ── Main entry point ────────────────────────────────────────

pub async fn run(
    args: DbArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    let client = auth::connect_workspace(token, workspace, json).await?;
    execute(args, json, &client, config).await
}

async fn execute(
    args: DbArgs,
    json: bool,
    client: &ApiClient,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    let project_id = args
        .project_id
        .as_deref()
        .or(config.project.id.as_deref())
        .map(|id| nrz::config::resolve_project_id(Some(id), config))
        .transpose()?;

    match args.command {
        DbCommand::List => cmd_list(client, project_id.as_deref(), json).await,
        DbCommand::Create {
            name,
            cu_size,
            pg_version,
            wait,
            idempotency_key,
        } => {
            cmd_create(
                client,
                json,
                name,
                cu_size,
                pg_version,
                wait,
                idempotency_key,
            )
            .await
        }
        DbCommand::Operation {
            operation_id,
            database,
            wait,
        } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            cmd_operation(client, &db_id, operation_id, wait, json).await
        }
        DbCommand::Info { database } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            cmd_info(client, project_id.as_deref(), &db_id, json).await
        }
        DbCommand::Delete { database, force } => {
            let db_id = resolve_db(client, project_id.as_deref(), Some(&database), config).await?;
            cmd_delete(client, &db_id, json, force).await
        }
        DbCommand::Start { database } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            cmd_start_stop(client, &db_id, json, "start").await
        }
        DbCommand::Stop { database } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            cmd_start_stop(client, &db_id, json, "stop").await
        }
        DbCommand::Connection {
            database,
            branch,
            mode,
        } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            cmd_connection(client, &db_id, json, branch.as_deref(), mode).await
        }
        DbCommand::Query {
            database,
            sql,
            file,
            branch,
        } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            let sql = resolve_sql(sql.as_deref(), file.as_deref())?;
            cmd_query(client, &db_id, json, &sql, branch.as_deref()).await
        }
        DbCommand::Branches(bargs) => {
            let db_id = resolve_db(
                client,
                project_id.as_deref(),
                bargs.database.as_deref(),
                config,
            )
            .await?;
            match bargs.command {
                None | Some(BranchesCommand::List) => cmd_branches_list(client, &db_id, json).await,
                Some(BranchesCommand::Create {
                    name,
                    idempotency_key,
                }) => cmd_branches_create(client, &db_id, json, &name, idempotency_key).await,
                Some(BranchesCommand::Delete { branch }) => {
                    cmd_branches_delete(client, &db_id, json, &branch).await
                }
                Some(BranchesCommand::Connection { branch, mode }) => {
                    cmd_connection(client, &db_id, json, Some(&branch), mode).await
                }
            }
        }
        DbCommand::Config(cargs) => {
            binding_body(&cargs)?;
            let project_id = nrz::config::resolve_project_id(project_id.as_deref(), config)?;
            // Binding authoring can select an authorized database before it is attached.
            let db_id = resolve_db(client, None, cargs.database.as_deref(), config).await?;
            cmd_config(client, &project_id, &db_id, json, cargs).await
        }
        DbCommand::Schema { database, branch } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            cmd_schema(client, &db_id, json, branch.as_deref()).await
        }
    }
}

// ── Database resolution ─────────────────────────────────────

/// Resolve database ID from explicit arg, config, or by listing databases.
async fn resolve_db(
    client: &ApiClient,
    project_id: Option<&str>,
    explicit: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<String> {
    // 1. Explicit argument
    if let Some(val) = explicit {
        let val = val.trim();
        if val.is_empty() {
            anyhow::bail!("--database requires a non-empty database ID or name");
        }
        return resolve_db_by_id_or_name(client, project_id, val).await;
    }

    // 2. Config: [db] database
    if let Some(val) = config
        .db_database()
        .map(str::trim)
        .filter(|val| !val.is_empty())
    {
        return resolve_db_by_id_or_name(client, project_id, val).await;
    }

    // Resolve only an unambiguous resource in the selected scope.
    let list: ListResponse = client
        .databases()
        .await
        .context("failed to list databases")?
        .into();

    Ok(select_database(&list.data, project_id, None)?.id.clone())
}

async fn resolve_db_by_id_or_name(
    client: &ApiClient,
    project_id: Option<&str>,
    val: &str,
) -> anyhow::Result<String> {
    // An exact ID is explicit resource selection. The operation's API checks authority;
    // it does not require an application attachment for a database-only Product.
    if let Ok(id) = val.parse::<uuid::Uuid>() {
        return Ok(id.to_string());
    }
    let list: ListResponse = client
        .databases()
        .await
        .context("failed to list databases")?
        .into();

    Ok(select_database(&list.data, project_id, Some(val))?
        .id
        .clone())
}

fn select_database<'a>(
    databases: &'a [ManagedDatabase],
    project_id: Option<&str>,
    value: Option<&str>,
) -> anyhow::Result<&'a ManagedDatabase> {
    let attached: Vec<_> = databases
        .iter()
        .filter(|db| project_id.is_none_or(|id| db.belongs_to_project(id)))
        .collect();
    let candidates: Vec<_> = if let Some(value) = value {
        if let Some(db) = attached.iter().find(|db| db.id == value) {
            return Ok(db);
        }
        attached
            .into_iter()
            .filter(|db| db.db_name.as_deref() == Some(value))
            .collect()
    } else {
        let injected: Vec<_> = attached
            .iter()
            .copied()
            .filter(|db| project_id.is_some_and(|id| db.is_injected_for_project(id)))
            .collect();
        if injected.is_empty() {
            attached
        } else {
            injected
        }
    };
    match candidates.as_slice() {
        [db] => Ok(db),
        [] => bail!("no matching database found in the selected scope"),
        _ => bail!("multiple databases match; specify an exact database ID"),
    }
}

fn resolve_sql(sql: Option<&str>, file: Option<&str>) -> anyhow::Result<String> {
    match (sql, file) {
        (Some(s), _) => Ok(s.to_string()),
        (_, Some(path)) => std::fs::read_to_string(path)
            .with_context(|| format!("failed to read SQL file: {path}")),
        (None, None) => {
            // Try stdin
            if std::io::stdin().is_terminal() {
                bail!("no SQL provided — pass as argument, --file, or pipe via stdin");
            }
            let mut buf = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)
                .context("failed to read SQL from stdin")?;
            if buf.trim().is_empty() {
                bail!("empty SQL input");
            }
            Ok(buf)
        }
    }
}

// ── Helpers ─────────────────────────────────────────────────

async fn fetch_connection_uri(
    client: &ApiClient,
    db_id: &str,
    branch: Option<&str>,
) -> anyhow::Result<String> {
    fetch_selected_uri(client, db_id, branch, Some(ConnectionMode::Direct)).await
}

async fn fetch_selected_uri(
    client: &ApiClient,
    db_id: &str,
    branch: Option<&str>,
    mode: Option<ConnectionMode>,
) -> anyhow::Result<String> {
    let direct = mode == Some(ConnectionMode::Direct);
    let deadline = tokio::time::Instant::now() + sql::QUERY_TIMEOUT;
    let branch_id = match branch {
        Some(name) => Some(
            tokio::time::timeout_at(deadline, resolve_branch(client, db_id, name))
                .await
                .context("timed out resolving the database branch")??,
        ),
        None => None,
    };
    let get = || async {
        match &branch_id {
            Some(id) => client.database_branch_connection(db_id, id, direct).await,
            None => client.database_connection(db_id, direct).await,
        }
    };

    // Retry only the credential read, with a fixed branch and connection mode.
    let mut result = tokio::time::timeout_at(deadline, get())
        .await
        .context("timed out reading database credentials")?;
    let mut retries = 2;
    loop {
        let error = match result {
            Ok(response) => return selected_uri(response, mode),
            Err(error) => error,
        };
        let Some(api) = error
            .downcast_ref::<crate::api::StructuredApiError>()
            .filter(|api| {
                api.status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                    && api.code == "POSTGRES_ROUTE_PENDING"
            })
        else {
            return Err(error).context("failed to get database connection");
        };
        let delay = std::time::Duration::from_secs(api.retry_after_seconds.unwrap_or(1).max(1));
        if retries == 0 || delay >= deadline.saturating_duration_since(tokio::time::Instant::now())
        {
            return Err(pending_route_error(api));
        }
        retries -= 1;
        tokio::time::sleep(delay).await;
        let Ok(next) = tokio::time::timeout_at(deadline, get()).await else {
            return Err(pending_route_error(api));
        };
        result = next;
    }
}

fn pending_route_error(api: &crate::api::StructuredApiError) -> anyhow::Error {
    let mut message = String::from("PostgreSQL route is not ready.");
    let mut details = crate::errors::request_details(api, &mut message);
    let hint = if let Some(seconds) = api.retry_after_seconds {
        details["retryAfterSeconds"] = seconds.into();
        format!("Retry after {seconds}s.")
    } else {
        String::from("Retry in a few seconds.")
    };
    let mut error = crate::errors::CliError::new(&api.code, message)
        .details(details)
        .hint(hint);
    error.retryable = true;
    error.into_anyhow()
}

fn selected_uri(
    response: nrz_api::Connection200Response,
    mode: Option<ConnectionMode>,
) -> anyhow::Result<String> {
    use nrz_api::Connection200ResponseConnectionTargetsDirectMode as WireMode;
    let (target, expected) = match mode {
        None => return Ok(response.connection_uri),
        Some(ConnectionMode::Direct) => (response.connection_targets.direct, WireMode::Direct),
        Some(ConnectionMode::Pooled) => (
            response
                .connection_targets
                .pooled
                .flatten()
                .ok_or_else(|| {
                    output::coded_error(
                        "POOLER_UNAVAILABLE",
                        "transaction pooling is unavailable for this endpoint",
                    )
                })?,
            WireMode::Pooled,
        ),
    };
    if target.mode != expected || target.connection_uri.is_empty() {
        bail!("invalid database connection target");
    }
    Ok(target.connection_uri)
}

async fn resolve_branch(client: &ApiClient, db_id: &str, branch: &str) -> anyhow::Result<String> {
    if let Ok(id) = branch.parse::<uuid::Uuid>() {
        return Ok(id.to_string());
    }
    let list = client
        .database_branches(db_id)
        .await
        .context("failed to list branches")?;

    if let Some(found) = list.iter().find(|item| item.id == branch) {
        return Ok(found.id.clone());
    }
    let mut matching = list.iter().filter(|item| item.name == branch);
    let found = matching
        .next()
        .ok_or_else(|| anyhow::anyhow!("branch \"{branch}\" not found"))?;
    anyhow::ensure!(
        matching.next().is_none(),
        "multiple branches have this name; specify an exact branch ID"
    );
    Ok(found.id.clone())
}

fn format_status(s: &str) -> console::StyledObject<&str> {
    match s.to_lowercase().as_str() {
        "active" | "running" => console::style(s).green(),
        "creating" | "starting" => console::style(s).yellow(),
        "stopped" | "deleted" | "deleting" => console::style(s).red(),
        "error" => console::style(s).red().bold(),
        _ => console::style(s).dim(),
    }
}

fn format_cell(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "(null)".to_string(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        other => other.to_string(),
    }
}

fn value_as_str(row: &[serde_json::Value], idx: usize) -> Option<&str> {
    row.get(idx).and_then(|v| v.as_str())
}

#[cfg(test)]
#[path = "db_handler_tests.rs"]
mod db_handler_tests;

#[cfg(test)]
#[path = "db_handler/wire_tests.rs"]
mod wire_tests;
