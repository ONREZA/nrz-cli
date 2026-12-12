use anyhow::bail;

use super::config;

pub(crate) const NO_SAVED_WORKSPACES: &str = "not logged in to a workspace. Run `nrz login` to connect one. If you have no workspace, create one or accept an invitation in the dashboard first.";

#[derive(Clone)]
pub struct WorkspaceContext {
    pub token: String,
    pub workspace_slug: String,
}

impl std::fmt::Debug for WorkspaceContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceContext")
            .field("token", &"***")
            .field("workspace_slug", &self.workspace_slug)
            .finish()
    }
}

impl WorkspaceContext {
    pub(crate) async fn connect(&self, json: bool) -> anyhow::Result<crate::api::ApiClient> {
        let client = crate::api::ApiClient::authenticated(&self.token)?;
        super::hobby_activity::report(&client, &self.workspace_slug, json).await;
        Ok(client)
    }
}

/// Resolve workspace context.
///
/// Priority: --token → --workspace → .onreza/project.json workspace → default_workspace → only workspace → error
pub fn resolve_workspace_context(
    token: Option<&str>,
    workspace: Option<&str>,
) -> anyhow::Result<WorkspaceContext> {
    let cfg = config::load();
    let project_ws = resolve_project_workspace();
    resolve_workspace_context_with_config(token, workspace, &cfg, project_ws.as_deref())
}

pub(crate) fn resolve_workspace_context_with_config(
    token: Option<&str>,
    workspace: Option<&str>,
    cfg: &config::WorkspaceConfig,
    project_workspace: Option<&str>,
) -> anyhow::Result<WorkspaceContext> {
    // Explicit token bypasses workspace resolution
    if let Some(tok) = token {
        return Ok(WorkspaceContext {
            token: tok.to_string(),
            workspace_slug: String::new(),
        });
    }

    // Explicit workspace slug
    if let Some(slug) = workspace {
        return resolve_from_config(cfg, slug);
    }

    // Project-local workspace
    if let Some(slug) = project_workspace
        && cfg.workspaces.contains_key(slug)
    {
        return resolve_from_config(cfg, slug);
    }

    if let Some(slug) = cfg.effective_default_workspace() {
        return resolve_from_config(cfg, slug);
    }

    if cfg.workspaces.is_empty() {
        bail!(NO_SAVED_WORKSPACES);
    }

    bail!(
        "no workspace selected. Use `--workspace <slug>` or `nrz workspace switch <slug>`. Run `nrz workspace list` to see saved workspaces."
    )
}

fn resolve_from_config(
    cfg: &config::WorkspaceConfig,
    slug: &str,
) -> anyhow::Result<WorkspaceContext> {
    match cfg.workspaces.get(slug) {
        Some(info) => Ok(WorkspaceContext {
            token: info.token.clone(),
            workspace_slug: slug.to_string(),
        }),
        None => bail!(
            "workspace '{slug}' not found. Run `nrz workspace list` to see available workspaces."
        ),
    }
}

fn resolve_project_workspace() -> Option<String> {
    let cwd = std::env::current_dir().ok()?;
    let path = cwd.join(".onreza/project.json");
    let content = std::fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&content).ok()?;
    val.get("workspace_slug")?.as_str().map(String::from)
}
