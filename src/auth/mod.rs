pub mod config;
mod device_flow;
#[cfg(test)]
mod device_flow_tests;
mod hobby_activity;
pub mod workspace;

#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod token_file_tests;
#[cfg(test)]
mod workspace_tests;

use std::path::Path;

use anyhow::{Context, bail};
use indicatif::{ProgressBar, ProgressStyle};
use serde::Serialize;

use crate::api::ApiClient;
use crate::output;

#[derive(Serialize)]
struct LoginOutput {
    expires_in: Option<i64>,
    workspace_slug: String,
    workspace_name: String,
}

#[derive(Serialize)]
struct WhoamiOutput {
    email: String,
    name: Option<String>,
    username: Option<String>,
    workspace_slug: String,
    workspace_name: String,
}

#[derive(Serialize)]
struct StatusOutput {
    status: String,
}

/// Resolve token from explicit arg, workspace config, or legacy credentials.
pub fn resolve_token(token: Option<&str>, ws: Option<&str>) -> anyhow::Result<String> {
    let ctx = workspace::resolve_workspace_context(token, ws)?;
    Ok(ctx.token)
}

pub(crate) async fn connect_workspace(
    token: Option<&str>,
    workspace: Option<&str>,
    json: bool,
) -> anyhow::Result<ApiClient> {
    workspace::resolve_workspace_context(token, workspace)?
        .connect(json)
        .await
}

pub(crate) async fn connect_workflow(
    token: Option<&str>,
    workspace: Option<&str>,
    json: bool,
    phase: crate::output::Phase,
) -> anyhow::Result<ApiClient> {
    let identity = workspace::resolve_workspace_context(token, workspace)?;
    Ok(identity
        .connect(json)
        .await?
        .wait_for_approvals(&identity.token, json, phase))
}

const MAX_TOKEN_FILE_BYTES: u64 = 16 * 1024;

/// Consume an ephemeral token file before any user-controlled child process is started.
pub fn consume_process_token(
    explicit: Option<String>,
    token_file: Option<&Path>,
) -> anyhow::Result<Option<String>> {
    let Some(path) = token_file else {
        return Ok(explicit);
    };

    let metadata = std::fs::metadata(path)
        .with_context(|| format!("failed to inspect API token file {}", path.display()))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_TOKEN_FILE_BYTES {
        bail!(
            "API token file must be a non-empty regular file no larger than {MAX_TOKEN_FILE_BYTES} bytes"
        );
    }

    let read_result = std::fs::read(path);
    let remove_result = std::fs::remove_file(path);
    let mut bytes =
        read_result.with_context(|| format!("failed to read API token file {}", path.display()))?;
    remove_result.with_context(|| {
        format!(
            "failed to remove consumed API token file {}",
            path.display()
        )
    })?;

    if explicit.is_some() {
        bytes.fill(0);
        bail!("--token/NRZ_TOKEN conflicts with NRZ_TOKEN_FILE");
    }

    let mut token = String::from_utf8(bytes).context("API token file must contain valid UTF-8")?;
    if token.ends_with("\r\n") {
        token.truncate(token.len() - 2);
    } else if token.ends_with('\n') {
        token.pop();
    }
    if token.is_empty() || token.contains(['\0', '\r', '\n']) {
        bail!("API token file contains an invalid token");
    }
    Ok(Some(token))
}

/// Prevent same-UID build children from inspecting runner credentials in the parent process.
#[cfg(target_os = "linux")]
pub fn harden_platform_runner_process() -> anyhow::Result<()> {
    // SAFETY: PR_SET_DUMPABLE only changes the current process security flag.
    let result = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    if result == 0 {
        return Ok(());
    }
    Err(std::io::Error::last_os_error()).context("failed to harden platform runner process")
}

#[cfg(not(target_os = "linux"))]
pub fn harden_platform_runner_process() -> anyhow::Result<()> {
    bail!("platform runner credential isolation requires Linux")
}

fn save_workspace_credential(
    slug: &str,
    token: String,
    name: &str,
    json: bool,
) -> anyhow::Result<()> {
    let mut cfg = config::load();
    let personal = config::LEGACY_PERSONAL_CONTEXT;
    let legacy = cfg
        .workspaces
        .get(personal)
        .filter(|saved| !saved.verified_personal_slug);
    let matching_credential = legacy.is_some_and(|saved| saved.token == token);
    let legacy_default = legacy.is_some() && cfg.effective_default_workspace() == Some(personal);
    if slug == personal && legacy.is_some() && !matching_credential {
        bail!(
            "workspace '{slug}' conflicts with a saved context of unknown scope. Use `--token` on individual commands to keep that context, or run `nrz logout --workspace {slug}` before importing a replacement."
        );
    }
    cfg.add_workspace(slug, token, name.to_string());
    if legacy_default {
        cfg.default_workspace = Some(if matching_credential { slug } else { personal }.to_owned());
    }
    config::save(&cfg)?;
    if legacy_default && !matching_credential {
        output::warn(
            json,
            format!(
                "The legacy '{personal}' context is still the default. Run `nrz workspace switch {slug}` to use the workspace you just connected by default."
            ),
            output::Phase::Auth,
        );
    }
    Ok(())
}

pub async fn login(
    json: bool,
    token: Option<&str>,
    policy: nrz_api::DeviceRequestBody,
) -> anyhow::Result<()> {
    if let Some(tok) = token {
        if policy != nrz_api::DeviceRequestBody::default() {
            bail!("Login options require device authorization. Remove --token and NRZ_TOKEN.");
        }
        let client = ApiClient::authenticated(tok)?;
        let user = client
            .user()
            .await
            .context("invalid token — failed to fetch user info")?;
        let (workspace_slug, workspace_name) = client.workspace_for_token().await?;

        save_workspace_credential(&workspace_slug, tok.to_string(), &workspace_name, json)?;

        if json {
            output::json_output(&serde_json::json!({
                "email": user.email,
                "name": user.name,
            }));
        } else {
            output::success(
                false,
                format!(
                    "Token saved. Logged in as {} to {workspace_name} ({workspace_slug})",
                    user.email
                ),
                output::Phase::Auth,
            );
        }
        return Ok(());
    }

    let client = ApiClient::anonymous()?;
    let device = device_flow::request_device_code(&client, policy).await?;

    if json {
        output::log_info_structured(
            "auth",
            "Waiting for device authorization",
            &serde_json::json!({
                "user_code": device.user_code,
                "verification_uri": device.verification_uri,
                "verification_uri_complete": device.verification_uri_complete,
                "expires_in": device.expires_in,
                "status": "awaiting_authorization",
            }),
        );
    } else {
        eprintln!();
        eprintln!(
            "  Your code: {}",
            console::style(&device.user_code).bold().cyan(),
        );
        eprintln!();

        if open::that(&device.verification_uri_complete).is_err() {
            eprintln!(
                "  Open this URL in your browser:\n  {}",
                console::style(&device.verification_uri_complete).underlined(),
            );
        } else {
            eprintln!("  Browser opened. Waiting for authorization...");
        }
        eprintln!();
    }

    // Poll for token
    let spinner = if !json {
        let s = ProgressBar::new_spinner();
        s.set_style(
            ProgressStyle::with_template("  {spinner} {msg}")
                .unwrap()
                .tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"),
        );
        s.set_message("Waiting for authorization...");
        s.enable_steady_tick(std::time::Duration::from_millis(80));
        Some(s)
    } else {
        None
    };

    let token_resp = device_flow::poll_for_token(
        &client,
        &device.device_code,
        device.interval,
        device.expires_in,
    )
    .await;

    if let Some(s) = &spinner {
        s.finish_and_clear();
    }

    let nrz_api::Token200Response {
        access_token,
        expires_in,
        workspace_slug,
        workspace_name,
        ..
    } = token_resp?;
    save_workspace_credential(&workspace_slug, access_token.clone(), &workspace_name, json)?;
    if let Ok(client) = ApiClient::authenticated(&access_token) {
        hobby_activity::report(&client, &workspace_slug, json).await;
    }
    if json {
        output::json_output(&LoginOutput {
            expires_in,
            workspace_slug,
            workspace_name,
        });
    } else {
        output::success(
            false,
            format!(
                "Logged in to workspace: {} ({workspace_slug})",
                console::style(&workspace_name).bold()
            ),
            output::Phase::Auth,
        );
    }

    Ok(())
}

pub async fn whoami(json: bool, token: Option<&str>, ws: Option<&str>) -> anyhow::Result<()> {
    let ctx = workspace::resolve_workspace_context(token, ws)?;

    let client = ctx.connect(json).await?;
    let user = client.user().await.context("failed to fetch user info")?;

    let cfg = config::load();
    let workspace_name = cfg
        .workspaces
        .get(&ctx.workspace_slug)
        .map(|w| w.name.clone())
        .unwrap_or_default();

    if json {
        output::json_output(&WhoamiOutput {
            email: user.email,
            name: Some(user.name),
            username: user.username,
            workspace_slug: ctx.workspace_slug,
            workspace_name,
        });
    } else {
        eprintln!("  {} {}", console::style("Email:").dim(), user.email);
        if !user.name.is_empty() {
            eprintln!("  {} {}", console::style("Name:").dim(), user.name);
        }
        if let Some(username) = &user.username {
            eprintln!("  {} {}", console::style("Username:").dim(), username);
        }
        if !workspace_name.is_empty() {
            eprintln!(
                "  {} {} ({})",
                console::style("Workspace:").dim(),
                workspace_name,
                ctx.workspace_slug,
            );
        }
    }

    Ok(())
}

pub async fn logout(json: bool, ws: Option<&str>, all: bool) -> anyhow::Result<()> {
    let mut cfg = config::load();

    if all {
        cfg.workspaces.clear();
        cfg.default_workspace = None;
    } else if let Some(slug) = ws {
        cfg.remove_workspace(slug);
    } else if let Some(slug) = cfg.effective_default_workspace().map(str::to_owned) {
        cfg.remove_workspace(&slug);
    } else if cfg.workspaces.is_empty() {
        bail!(workspace::NO_SAVED_WORKSPACES);
    } else {
        anyhow::bail!("multiple workspaces found. Use --workspace <slug> or --all.");
    }

    config::save(&cfg)?;

    if json {
        output::json_output(&StatusOutput {
            status: "ok".into(),
        });
    } else {
        output::success(false, "Logged out.", output::Phase::Auth);
    }
    Ok(())
}
