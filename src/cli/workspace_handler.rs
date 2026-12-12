use std::io::{BufRead, IsTerminal, Write};

use anyhow::Context;
use nrz_api::Activity200ResponseState;
use serde::Serialize;

use crate::api::ApiClient;
use crate::auth::config;
use crate::auth::workspace::{NO_SAVED_WORKSPACES, resolve_workspace_context};
use crate::output;

use super::workspace::{WorkspaceArgs, WorkspaceCommand};

#[derive(Serialize)]
struct WorkspaceListEntry {
    slug: String,
    name: String,
    default: bool,
}

pub async fn run(
    args: WorkspaceArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
) -> anyhow::Result<()> {
    match args.command {
        WorkspaceCommand::List => list(json),
        WorkspaceCommand::Switch { slug } => switch(&slug, json),
        WorkspaceCommand::Resume { force } => resume(token, workspace, force, json).await,
    }
}

fn list(json: bool) -> anyhow::Result<()> {
    let cfg = config::load();
    let default = cfg.effective_default_workspace();

    if json {
        let entries: Vec<WorkspaceListEntry> = cfg
            .workspaces
            .iter()
            .map(|(slug, info)| WorkspaceListEntry {
                slug: slug.clone(),
                name: info.name.clone(),
                default: default == Some(slug.as_str()),
            })
            .collect();
        output::json_output(&entries);
    } else {
        if cfg.workspaces.is_empty() {
            eprintln!("  {NO_SAVED_WORKSPACES}");
            return Ok(());
        }

        eprintln!();
        for (slug, info) in &cfg.workspaces {
            let is_default = default == Some(slug.as_str());
            let marker = if is_default { " (default)" } else { "" };
            eprintln!(
                "  {} {}{}",
                console::style(slug).bold(),
                info.name,
                console::style(marker).dim(),
            );
        }
        eprintln!();
    }

    Ok(())
}

fn switch(slug: &str, json: bool) -> anyhow::Result<()> {
    let mut cfg = config::load();

    if !cfg.workspaces.contains_key(slug) {
        anyhow::bail!(
            "workspace '{slug}' not found. Run `nrz workspace list` to see available workspaces."
        );
    }

    cfg.default_workspace = Some(slug.to_string());
    config::save(&cfg)?;

    if json {
        output::json_output(&serde_json::json!({
            "default_workspace": slug,
            "status": "ok",
        }));
    } else {
        output::success(
            false,
            format!("Switched to workspace {}", console::style(slug).bold(),),
            output::Phase::Workspace,
        );
    }

    Ok(())
}

async fn resume(
    token: Option<&str>,
    workspace: Option<&str>,
    force: bool,
    json: bool,
) -> anyhow::Result<()> {
    let context = resolve_workspace_context(token, workspace)?;
    if !force && (json || !std::io::stdin().is_terminal()) {
        anyhow::bail!("--force is required in non-interactive mode");
    }
    let client = ApiClient::authenticated(&context.token)?;
    let slug = if token.is_some() {
        workspace
            .context("--workspace is required when using an explicit token")?
            .to_owned()
    } else {
        let (current_slug, _) = client.workspace_for_token().await?;
        current_slug
    };
    confirm_resume(&slug, force)?;
    let result = client
        .resume_hobby_workspace(&slug)
        .await
        .context("failed to resume Hobby workspace")?;

    if json {
        output::json_output(&result);
    } else {
        let slug = output::terminal_line(&slug);
        let message = match result.state {
            Activity200ResponseState::Resuming => {
                format!("Resumption requested for {slug}.")
            }
            Activity200ResponseState::Active => format!("Workspace {slug} is active."),
            Activity200ResponseState::Inactive => {
                format!("Hobby inactivity rules are inactive for {slug}.")
            }
            Activity200ResponseState::Cleaning => format!("Workspace {slug} cleanup has started."),
            state => format!("Workspace {slug} is {state}."),
        };
        output::status(false, "~", message, output::Phase::Workspace);
    }
    Ok(())
}

fn confirm_resume(slug: &str, force: bool) -> anyhow::Result<()> {
    if force {
        return Ok(());
    }
    eprint!("  Resume workspace {}? [y/N] ", output::terminal_line(slug));
    std::io::stderr().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    if !line.trim().eq_ignore_ascii_case("y") && !line.trim().eq_ignore_ascii_case("yes") {
        anyhow::bail!("resumption cancelled");
    }
    Ok(())
}
