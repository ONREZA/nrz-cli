//! CLI handler for `nrz db` subcommands — managed PostgreSQL (kaiki).

use std::io::{IsTerminal, Write};

use anyhow::{Context, bail};

use super::db::{
    BranchArg, BranchesCommand, ConfigArgs, ConnectionMode, DbArgs, DbCommand,
    FAMILY_CREDENTIAL_NOTICE,
};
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
mod targets;
use targets::cmd_targets;
mod wire;
use attachment::*;
use branches::*;
use databases::*;
use models::*;
use operations::*;
use query::*;

// ── Main entry point ────────────────────────────────────────

pub async fn run(
    args: DbArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    let context = auth::workspace::resolve_workspace_context(token, workspace)?;
    let client =
        context
            .connect(json)
            .await?
            .wait_for_approvals(&context.token, json, output::Phase::Db);
    execute(args, json, &client, config, &context.workspace_slug).await
}

async fn execute(
    args: DbArgs,
    json: bool,
    client: &ApiClient,
    config: &ProjectConfig,
    workspace: &str,
) -> anyhow::Result<()> {
    let project_id = args
        .project_id
        .as_deref()
        .or(config.project.id.as_deref())
        .map(|id| nrz::config::resolve_project_id(Some(id), config))
        .transpose()?
        .map(|id| id.parse::<uuid::Uuid>().map(|id| id.to_string()))
        .transpose()
        .context("invalid project ID")?;

    match args.command {
        DbCommand::List {
            cursor,
            search,
            limit,
        } => cmd_list(client, project_id.as_deref(), json, cursor, search, limit).await,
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
            user_id,
            database,
            branch,
            branch_id,
            mode,
        } => {
            let db_id =
                resolve_db(client, project_id.as_deref(), database.as_deref(), config).await?;
            let branch = match branch {
                Some(name) => Some(resolve_branch(client, &db_id, &name).await?),
                None => branch_id,
            };
            cmd_connection(client, &db_id, json, branch.as_deref(), mode, user_id).await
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
            cmd_query(client, &db_id, json, sql, branch).await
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
                Some(BranchesCommand::Delete(branch)) => {
                    let id = branch.resolve(client, &db_id).await?;
                    cmd_branches_delete(client, &db_id, json, &id).await
                }
                Some(BranchesCommand::Connection {
                    branch,
                    mode,
                    user_id,
                }) => {
                    let id = branch.resolve(client, &db_id).await?;
                    cmd_connection(client, &db_id, json, Some(&id), mode, user_id).await
                }
            }
        }
        DbCommand::Users {
            database,
            branch_id,
        } => {
            let db_id = resolve_db_by_id_or_name(client, None, &database).await?;
            cmd_users(client, db_id.parse()?, &branch_id, json).await
        }
        DbCommand::Targets { database } => {
            let project_id = nrz::config::resolve_project_id(project_id.as_deref(), config)?
                .parse()
                .context("invalid project ID")?;
            let db_id = resolve_db_by_id_or_name(client, None, &database).await?;
            cmd_targets(client, project_id, db_id.parse()?, json, workspace).await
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
            cmd_schema(client, &db_id, json, branch).await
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
    lookup_database(client, project_id, None).await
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
    lookup_database(client, project_id, Some(val)).await
}

// A later page may contain a second name match or a preferred injected
// binding. Two of each suffice to preserve the ambiguity check.
async fn lookup_database(
    client: &ApiClient,
    project_id: Option<&str>,
    name: Option<&str>,
) -> anyhow::Result<String> {
    let mut regular = Vec::new();
    let mut injected = Vec::new();
    let mut cursor = None;
    let mut poll = client.polling()?;
    loop {
        let page: ListResponse = poll()
            .approved_step(async |api| {
                api.databases(project_id, cursor.clone(), name.map(str::to_owned), 200)
                    .await
            })
            .await
            .context("failed to list databases")?
            .into();
        for db in page.data {
            if name.is_some_and(|expected| db.db_name.as_deref() != Some(expected))
                || project_id.is_some_and(|id| !db.belongs_to_project(id))
            {
                continue;
            }
            let bucket =
                if name.is_none() && project_id.is_some_and(|id| db.is_injected_for_project(id)) {
                    &mut injected
                } else {
                    &mut regular
                };
            if bucket.len() < 2 {
                bucket.push(db);
            }
        }
        let Some(next) = page.next else { break };
        if injected.len() == 2 || (regular.len() == 2 && (project_id.is_none() || name.is_some())) {
            break;
        }
        if cursor.as_ref() == Some(&next) {
            bail!("database cursor did not advance");
        }
        cursor = Some(next);
    }
    regular.extend(injected);
    Ok(select_database(&regular, project_id, name)?.id.clone())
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

async fn fetch_selected_uri(
    client: &ApiClient,
    db_id: &str,
    json: bool,
    branch_id: Option<&str>,
    mode: Option<ConnectionMode>,
    user_id: Option<uuid::Uuid>,
) -> anyhow::Result<ConnectionUri> {
    let direct = mode == Some(ConnectionMode::Direct);
    // Only the credential GET may be repeated. Keep branch, role and mode fixed.
    let mut waiting = false;
    let mut poll = client.polling()?;
    loop {
        // A pending route can be reported after the read was authorized.
        let client = poll();
        let result = match branch_id {
            Some(id) => {
                client
                    .approved_step(async |api| {
                        api.database_branch_connection(db_id, id, direct, user_id)
                            .await
                    })
                    .await
            }
            None => {
                client
                    .approved_step(async |api| {
                        api.database_connection(db_id, direct, user_id).await
                    })
                    .await
            }
        };
        let error = match result {
            Ok(response) => {
                let family_credential = response.family_credential;
                anyhow::ensure!(
                    user_id.is_none() || family_credential != Some(true),
                    "received a shared primary password for an additional role"
                );
                return Ok(ConnectionUri {
                    family_credential,
                    connection_uri: selected_uri(response, mode)?,
                });
            }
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
        let seconds = api.retry_after_seconds.unwrap_or(1).max(1);
        if !waiting {
            let mut message = format!("Waiting for PostgreSQL route. Retrying in {seconds}s.");
            crate::errors::request_details(api, &mut message);
            output::status(json, "…", message, output::Phase::Db);
            waiting = true;
        }
        tokio::time::sleep(std::time::Duration::from_secs(seconds)).await;
    }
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

impl BranchArg {
    async fn resolve(self, client: &ApiClient, db_id: &str) -> anyhow::Result<String> {
        if let Some(id) = self.branch_id {
            return Ok(id);
        }
        resolve_branch(
            client,
            db_id,
            self.branch.as_deref().context("select a branch")?,
        )
        .await
    }
}

async fn resolve_branch(client: &ApiClient, db_id: &str, branch: &str) -> anyhow::Result<String> {
    if let Ok(id) = branch.parse::<uuid::Uuid>() {
        return Ok(id.to_string());
    }
    let list = client
        .approved_step(async |api| api.database_branches(db_id).await)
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
        "multiple branches have this name; specify --branch-id"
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

#[cfg(test)]
#[path = "db_handler_tests.rs"]
mod db_handler_tests;

#[cfg(test)]
#[path = "db_handler/wire_tests.rs"]
mod wire_tests;
