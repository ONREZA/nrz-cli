mod api;
mod artifact;
mod auth;
mod build;
mod cache;
#[cfg(test)]
mod cache_tests;
mod cli;
mod context;
#[cfg(test)]
mod context_tests;
mod deploy;
mod deployments;
#[cfg(test)]
mod deployments_tests;
mod detect_sync;
#[cfg(test)]
mod detect_sync_tests;
mod dev;
mod errors;
mod execution_context;
mod frameworks;
mod functions;
mod functions_runtime;
mod init;
mod link;
mod logs;
#[cfg(test)]
mod logs_tests;
#[cfg(test)]
mod main_tests;
#[cfg(test)]
#[path = "../tests/support/network_fixture.rs"]
mod network_fixture;
mod nextjs_adapter;
mod output;
#[cfg(test)]
mod output_tests;
mod preview;
mod project_context;
#[cfg(test)]
mod project_context_tests;
mod project_settings;
mod rollback;
#[cfg(test)]
mod rollback_tests;
#[cfg(test)]
mod test_support;
mod upgrade;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use clap::Parser;
use cli::{Cli, Command};
use nrz::config::{self, ProjectConfig};
use nrz::detect;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .init();

    let cli = Cli::parse();
    let json = !cli.human && (cli.json || !std::io::stdout().is_terminal());
    let platform_runner = std::env::var("NRZ_RUNNER").is_ok_and(|value| value == "PLATFORM");
    if platform_runner && let Err(error) = auth::harden_platform_runner_process() {
        emit_terminal_error(json, &error);
        std::process::exit(1);
    }
    let token_file = std::env::var_os("NRZ_TOKEN_FILE").map(PathBuf::from);
    let token = match auth::consume_process_token(cli.token.clone(), token_file.as_deref()) {
        Ok(token) => token,
        Err(error) => {
            emit_terminal_error(json, &error);
            std::process::exit(1);
        }
    };
    let workspace = cli.workspace.clone();

    let config = match load_initial_config(&cli.command) {
        Ok(c) => c,
        Err(e) => {
            let coded = output::coded_error("INVALID_CONFIG", format!("{e:#}"));
            emit_terminal_error(json, &coded);
            std::process::exit(1);
        }
    };

    if let Some(id) = cli.access_request_id {
        if matches!(
            &cli.command,
            Command::Deploy(_)
                | Command::DeploySet(_)
                | Command::Build(_)
                | Command::Dev(_)
                | Command::Env(_)
                | Command::Db(_)
                | Command::Context(_)
                | Command::Rollback(_)
                | Command::Domains(_)
                | Command::Publish(_)
                | Command::Functions(_)
                | Command::Rules(_)
        ) {
            let bound = async {
                let key = auth::resolve_token(token.as_deref(), workspace.as_deref())?;
                let receipt = match &cli.command {
                    Command::DeploySet(args) if args.idempotency_key.is_some() => {
                        Some(args.admission_command())
                    }
                    _ => None,
                };
                api::client::bind_access_command(id, &key, receipt.as_deref()).await
            }
            .await;
            if let Err(error) = bound {
                emit_terminal_error(json, &error);
                std::process::exit(1);
            }
        }
        api::client::set_access_request_id(id);
    }
    let result = run_command(
        cli.command,
        json,
        token.as_deref(),
        workspace.as_deref(),
        &config,
    )
    .await;

    if let Err(ref e) = result {
        emit_terminal_error(json, e);
        std::process::exit(1);
    }
}

fn load_initial_config(command: &Command) -> anyhow::Result<ProjectConfig> {
    if matches!(
        command,
        Command::Access(_) | Command::DeploySet(_) | Command::Fork(_) | Command::Publish(_)
    ) || matches!(command, Command::Deployments(args) if args.id.is_some())
    {
        return Ok(ProjectConfig::default());
    }
    if matches!(
        command,
        Command::Deploy(args) if args.resume_deployment.is_some()
    ) {
        // The platform runner must not read mutable checkout-root settings before
        // the deployment-scoped runner context selects the immutable rootDirectory.
        return Ok(ProjectConfig::default());
    }
    nrz::config::load(&config_dir_for_command(command))
}

fn config_dir_for_command(command: &Command) -> PathBuf {
    match command {
        Command::Dev(args) => Path::new(&args.dir).to_path_buf(),
        Command::Build(args) => Path::new(&args.dir).to_path_buf(),
        Command::Deploy(args) => Path::new(&args.dir).to_path_buf(),
        Command::Rollback(args) => Path::new(&args.dir).to_path_buf(),
        Command::Context(args) => Path::new(&args.dir).to_path_buf(),
        Command::Config(args) => match &args.command {
            cli::config::ConfigCommand::Explain(args) => Path::new(&args.dir).to_path_buf(),
        },
        Command::Preview(_) => std::env::current_dir().unwrap_or_default(),
        Command::Link(args) => Path::new(&args.dir).to_path_buf(),
        Command::Detect(args) => Path::new(&args.dir).to_path_buf(),
        Command::Functions(args) => match &args.command {
            cli::functions::FunctionsCommand::Check(args) => Path::new(&args.dir).to_path_buf(),
            cli::functions::FunctionsCommand::Invoke(args) => Path::new(&args.dir).to_path_buf(),
            cli::functions::FunctionsCommand::Runtime(_) => {
                std::env::current_dir().unwrap_or_default()
            }
        },
        Command::Rules(args) => match &args.command {
            cli::rules::RulesCommand::Check(args) => Path::new(&args.dir).to_path_buf(),
            cli::rules::RulesCommand::Pull(args) => Path::new(&args.dir).to_path_buf(),
            cli::rules::RulesCommand::Publish(args) => Path::new(&args.dir).to_path_buf(),
            cli::rules::RulesCommand::Status(args) => Path::new(&args.dir).to_path_buf(),
            cli::rules::RulesCommand::Explain(args) => Path::new(&args.dir).to_path_buf(),
        },
        _ => std::env::current_dir().unwrap_or_default(),
    }
}

fn emit_terminal_error(json: bool, err: &anyhow::Error) {
    if err.chain().any(|c| c.is::<output::AlreadyReportedError>()) {
        return;
    }
    let upgrade = errors::required_upgrade(err)
        .or_else(|| errors::approval_required(err))
        .map(errors::CliError::into_anyhow);
    let err = upgrade.as_ref().unwrap_or(err);
    if !json {
        let rendered = output::terminal_text(&format!("{err:#}"))
            .lines()
            .map(output::terminal_line)
            .collect::<Vec<_>>()
            .join("\n  ");
        eprintln!("Error: {rendered}");
        return;
    }
    let message = format!("{err:#}");
    if let Some(cli_error) = errors::find_cli_error(err) {
        output::log_error_structured(
            cli_error.phase_name(),
            &message,
            &cli_error.code,
            cli_error.details.as_ref(),
        );
        output::json_output(&cli_error.json());
        return;
    }
    let coded = err
        .chain()
        .find_map(|c| c.downcast_ref::<output::CodedError>());
    match coded {
        Some(c) => {
            // Structured stderr channel: preserves the error code for JSON log
            // consumers even for fast failures that emit no prior frame.
            output::log_error_structured("error", &message, &c.code, None);
            // CLI/automation terminal envelope (stdout).
            output::terminal_error(&message, Some(&c.code));
        }
        None => output::terminal_error(&message, None),
    }
}

async fn run_command(
    command: Command,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    match command {
        Command::Connect(args) => cli::connect::run(args, json, token, workspace).await,
        Command::Doctor(args) => cli::doctor::run(args, json, token, workspace, config).await,
        Command::Dev(args) => dev::run(args, json, token, workspace, config).await,
        Command::Build(args) => build::run(args, json, config).await.map(|_| ()),
        Command::Deploy(args) => deploy::run(args, json, token, workspace, config).await,
        Command::DeploySet(args) => deploy::run_set(args, json, token, workspace).await,
        Command::Db(args) => cli::db_handler::run(args, json, token, workspace, config).await,
        Command::Kv(args) => cli::kv_handler::run(args, json).await,
        Command::KvV2(args) => cli::kv_v2_handler::run(args, json, token, workspace).await,
        Command::Access(args) => cli::access::run(args, json, token, workspace).await,
        Command::Login(args) => auth::login(json, token, args.into_request()).await,
        Command::Whoami => auth::whoami(json, token, workspace).await,
        Command::Logout(args) => auth::logout(json, workspace, args.all).await,
        Command::Link(args) => link::run(args, json, token, workspace, config).await,
        Command::Upgrade(args) => upgrade::run(args, json).await,
        Command::Projects(args) => cli::projects_handler::run(args, json, token, workspace).await,
        Command::Endpoints(args) => cli::endpoints_handler::run(args, json, token, workspace).await,
        Command::Fork(args) => cli::product_copy::fork(args, json, token, workspace).await,
        Command::Publish(args) => cli::product_copy::publish(args, json, token, workspace).await,
        Command::Services(args) => cli::services_handler::run(args, json, token, workspace).await,
        Command::Preview(args) => preview::run(args, json, token, workspace, config).await,
        Command::Config(args) => {
            cli::config_handler::run(args, json, token, workspace, config).await
        }
        Command::Deployments(args) => deployments::run(args, json, token, workspace, config).await,
        Command::Logs(args) => logs::run(args, json, token, workspace, config).await,
        Command::Env(args) => cli::env_handler::run(args, json, token, workspace, config).await,
        Command::Context(args) => {
            execution_context::run(args, json, token, workspace, config).await
        }
        Command::Domains(args) => {
            cli::domains_handler::run(args, json, token, workspace, config).await
        }
        Command::Rollback(args) => rollback::run(args, json, token, workspace, config).await,
        Command::Workspace(args) => cli::workspace_handler::run(args, json, token, workspace).await,
        Command::Init(args) => init::run(args, json, token, workspace, config).await,
        Command::Detect(args) => Ok(cli::detect_handler::run(args, json)?),
        Command::Functions(args) => {
            cli::functions_handler::run(args, json, token, workspace, config).await
        }
        Command::Rules(args) => cli::rules_handler::run(args, json, token, workspace, config).await,
    }
}
