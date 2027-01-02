use super::*;

async fn fetch_build_settings(
    client: &ApiClient,
    project_id: &str,
    service_id: Option<Uuid>,
    json: bool,
) -> anyhow::Result<Option<Box<ProjectBuildSettings>>> {
    use crate::project_settings::ProjectSettingsFetch;

    let settings =
        crate::project_settings::fetch_for_effective_config(client, project_id, service_id).await?;
    Ok(match settings {
        ProjectSettingsFetch::Applied(info) => {
            tracing::info!(
                ?info.build_command,
                ?info.build_command_source,
                ?info.install_command,
                ?info.install_command_source,
                ?info.output_directory,
                ?info.output_directory_source,
                ?info.framework_preset,
                "fetched project settings from server"
            );
            Some(info)
        }
        ProjectSettingsFetch::TransientFailure { message } => {
            output::warn(
                json,
                format!("Could not fetch project settings: {message}. Using local configuration."),
                output::Phase::Deploy,
            );
            None
        }
    })
}

pub async fn run(
    args: DeployArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<()> {
    run_mode(args, json, token, workspace, config, None).await
}

pub(super) struct LocalAdmission {
    pub id: Uuid,
    pub service: Uuid,
    pub project: Uuid,
    pub environment: Uuid,
}

pub(super) async fn publish_admitted(
    args: DeployArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
    admission: LocalAdmission,
) -> anyhow::Result<()> {
    run_mode(args, json, token, workspace, config, Some(admission)).await
}

async fn run_mode(
    mut args: DeployArgs,
    json: bool,
    token: Option<&str>,
    workspace: Option<&str>,
    config: &ProjectConfig,
    admission: Option<LocalAdmission>,
) -> anyhow::Result<()> {
    let admitted_id = admission.as_ref().map(|job| job.id);
    let runner_resume_deployment_id = args
        .resume_deployment
        .as_deref()
        .map(str::trim)
        .map(|deployment_id| {
            Uuid::parse_str(deployment_id).map_err(|_| {
                crate::errors::CliError::new(
                    "INVALID_ARGUMENT",
                    "--resume-deployment requires a valid deployment UUID",
                )
                .phase(output::Phase::Deploy)
                .details(serde_json::json!({ "argument": "--resume-deployment" }))
                .hint("Pass a deployment UUID or omit --resume-deployment.")
                .into_anyhow()
            })
        })
        .transpose()?;
    let resume_deployment_id = runner_resume_deployment_id.or(admitted_id);
    edge_handoff::validate_resume_arguments(&args)?;
    if resume_deployment_id.is_none() && args.prod && args.environment.is_some() {
        bail!("--prod conflicts with --environment; select one exact environment");
    }
    ingress_v2::validate_configuration()?;
    let mut command_context = if resume_deployment_id.is_some() {
        crate::context::CommandContext::resolve_platform_root(&args.dir, config, json)?
    } else {
        crate::context::CommandContext::resolve(&args.dir, config, args.app.as_deref(), json)?
    };
    if let Some(app) = &command_context.selected_app {
        output::status(
            json,
            "~",
            format!(
                "Monorepo: deploying app \"{}\" from {}/",
                app.requested, app.path
            ),
            output::Phase::Deploy,
        );
    }

    // Verify auth early to avoid wasting time on build if token is invalid
    let context = auth::workspace::resolve_workspace_context(token, workspace)?;
    let client = if runner_resume_deployment_id.is_some() {
        ApiClient::authenticated(&context.token)?
    } else {
        context.connect(json).await?
    };
    let tok = context.token;
    let edge_build_handoff = edge_handoff::EdgeBuildHandoffOutput::from_process_environment(
        runner_resume_deployment_id,
    )?;
    let dependency_packaging = if edge_build_handoff.is_some() {
        crate::artifact::source_bundle_v1::RuntimeDependencyPackaging::TrustedMaterialization
    } else {
        crate::artifact::source_bundle_v1::RuntimeDependencyPackaging::Embedded
    };
    let server_failure_mutations_enabled = edge_build_handoff.is_none();
    let client = if server_failure_mutations_enabled {
        client.wait_for_approvals(&tok, json, output::Phase::Deploy)
    } else {
        client
    };
    let pre_source_failure_client = server_failure_mutations_enabled.then_some(&client);

    let runner_context = if let Some(deployment_id) = resume_deployment_id {
        Some(
            client
                .approved_step(async |api| wire::load_runner_context(api, deployment_id).await)
                .await?,
        )
    } else {
        None
    };

    if let Some(runner) = &runner_context {
        if let Some(job) = &admission {
            anyhow::ensure!(
                runner.context.service_id == job.service.to_string()
                    && runner.context.product_id == job.project.to_string()
                    && runner.context.product_environment_id == job.environment.to_string(),
                "The runner does not match the admitted local Service"
            );
            // An identity-only receipt has no live status. Already published
            // jobs must never materialize credentials or publish a second time.
            if runner.deployment.status != "BUILDING" {
                return Ok(());
            }
            require_local_revision(
                &command_context.project_dir,
                &runner.deployment.branch,
                &runner.deployment.commit_sha,
            )?;
        }
        command_context.apply_platform_runner_settings(&runner.settings)?;
    } else {
        command_context.apply_project_id_override(args.project_id.as_deref())?;
    }
    let mut early_project_id = runner_context
        .as_ref()
        .map(|runner| runner.context.product_id.clone())
        .or_else(|| command_context.effective.project_id().map(str::to_string));
    if runner_context.is_none() && args.service_id.is_none() {
        args.service_id = crate::execution_context::saved_service_id(&command_context.project_dir)?;
    }
    // Local admission is forced. A later status or publication approval
    // cannot identify the original checkout and must never start another job.
    if runner_context.is_none()
        && !args.dry
        && let Some(command) = client.approval_command()
    {
        let project = early_project_id
            .as_deref()
            .context("Resuming a local deployment requires the original project ID")?
            .parse::<Uuid>()
            .context("invalid project ID")?;
        anyhow::ensure!(
            command == format!("POST /v1/projects/{project}/deployments/admit")
                || command == format!("POST /v1/projects/{project}/execution-context/resolve")
                || (args.service_id.is_none() && command == format!("GET /v1/projects/{project}")),
            "This approval cannot start a local deployment for this project. After admission, keep the original command running or inspect the existing deployment."
        );
    }
    if !args.dry && early_project_id.is_none() {
        if json {
            bail!(
                "no linked project. Use --project-id, set [project] id in onreza.toml, or run `nrz link` first."
            );
        }
        output::warn(
            false,
            "No linked project. Select one:",
            output::Phase::Deploy,
        );
        let selected = link::select_project_interactive(&client).await?;
        nrz::config::save_or_update(
            &command_context.project_dir,
            &selected.project_id,
            Some(&selected.project_name),
            None,
        )?;
        crate::init::add_to_gitignore(&command_context.project_dir);
        output::success(
            false,
            format!(
                "Linked to {}",
                console::style(&selected.project_name).bold()
            ),
            output::Phase::Deploy,
        );
        early_project_id = Some(selected.project_id);
    }

    // Keep the existing default Service read. Exact Service dry runs read their
    // settings after resolution; real deploys use the admitted snapshot.
    if runner_context.is_none()
        && args.service_id.is_none()
        && let Some(project_id) = &early_project_id
    {
        let settings = fetch_build_settings(&client, project_id, None, json).await?;
        command_context.apply_server_settings(settings.as_deref());
    }

    // Explicit compute intent is safe to resolve before build because it comes
    // only from CLI/config. Framework detection stays post-build: generated
    // outputs such as root index.html are part of the detection surface.
    let explicit_compute = resolve_explicit_compute_type(
        args.compute.as_deref(),
        command_context.effective.deploy_compute(),
    )?;
    if args.dry {
        let requires_service = args.service_id.is_some()
            || command_context
                .config
                .services
                .as_ref()
                .is_some_and(|endpoints| {
                    endpoints.iter().any(|endpoint| {
                        endpoint
                            .allow_from
                            .iter()
                            .any(|caller| caller.service_id.is_none())
                    })
                });
        let resolved_context;
        let execution_context = if let Some(runner) = &runner_context {
            Some(&runner.context)
        } else if requires_service {
            let project_id = early_project_id.as_deref().context(
                "dry-run caller declarations require a linked Product and exact Environment",
            )?;
            let selector = args
                .environment
                .as_deref()
                .or(args.prod.then_some("production"));
            resolved_context = crate::execution_context::resolve_for_service_mutation(
                &client,
                project_id,
                &command_context.project_dir,
                selector,
                git_revision(
                    &command_context.project_dir,
                    &["rev-parse", "--abbrev-ref", "HEAD"],
                )
                .as_deref(),
                args.service_id.as_deref(),
            )
            .await?;
            if args.service_id.is_some() {
                let settings = fetch_build_settings(
                    &client,
                    project_id,
                    Some(
                        resolved_context
                            .service_id
                            .parse()
                            .context("invalid resolved Service ID")?,
                    ),
                    json,
                )
                .await?;
                command_context.apply_server_settings(settings.as_deref());
            }
            Some(&resolved_context)
        } else {
            None
        };
        let service_id = execution_context.map_or("", |context| context.service_id.as_str());
        let target_production = execution_context
            .map(|context| context.environment_type == "PRODUCTION")
            .or_else(|| args.prod.then_some(true));
        let mut deploy_plan = plan::build(plan::DeployPlanRequest {
            args: &args,
            command: &command_context,
            explicit_compute,
            build_logs: None,
            execution_env: &[],
            target_production,
            platform_runner: edge_build_handoff.is_some(),
            admitted_local: false,
        })
        .await?;
        deploy_plan.apply_endpoint_declarations(&command_context.config, service_id)?;
        let frozen = tempfile::Builder::new()
            .prefix("nrz-dry-source-v2-")
            .tempdir()
            .context("failed to create dry Source V2 workspace")?;
        let (_, source_bundle) =
            deploy_plan.freeze_source_bundle(dependency_packaging, &frozen.path().join("tree"))?;
        let explain = deploy_plan.explain(
            &command_context,
            early_project_id.as_deref(),
            &source_bundle,
        );
        emit_deploy_plan_explain(json, &explain)?;
        return Ok(());
    }

    let project_id = early_project_id
        .clone()
        .context("project must be resolved before deployment admission")?;

    let (deployment, execution_context, materialized) = if let Some(runner) = &runner_context {
        let materialized = match client
            .with_build_deadline(runner.deployment.build_deadline)
            .approved_step(async |api| {
                crate::execution_context::materialize_deployment(
                    api,
                    &runner.deployment.id,
                    "DEPLOY",
                )
                .await
            })
            .await
        {
            Ok(materialized) => materialized,
            Err(error) => {
                report_pre_source_failure(
                    pre_source_failure_client,
                    &runner.deployment.id,
                    runner.deployment.attempt,
                    PreSourceFailureCode::MaterializationFailed,
                    Some(&error),
                    None,
                    json,
                )
                .await;
                return Err(error);
            }
        };
        (
            AdmissionDeployment {
                id: runner.deployment.id.clone(),
                build_deadline: runner.deployment.build_deadline,
                attempt: runner.deployment.attempt,
                status: runner.deployment.status.clone(),
            },
            runner.context.clone(),
            materialized,
        )
    } else {
        let selector = args
            .environment
            .as_deref()
            .or(args.prod.then_some("production"));
        let checkout = &command_context.project_dir;
        let revision = git_revision(checkout, &["rev-parse", "HEAD"]);
        let preliminary_branch = git_revision(checkout, &["rev-parse", "--abbrev-ref", "HEAD"]);
        let context = crate::execution_context::resolve_for_service_mutation(
            &client,
            &project_id,
            &command_context.project_dir,
            selector,
            preliminary_branch.as_deref(),
            args.service_id.as_deref(),
        )
        .await?;
        let branch = preliminary_branch
            .or_else(|| context.source_ref.clone())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "local".to_string());
        let command = format!(
            "POST /v1/projects/{}/deployments/admit",
            project_id.parse::<Uuid>()?
        );
        let (admission, seed) = client
            .for_command(&command)?
            .creation_attempt(revision.is_none())?;
        let commit_sha = revision.unwrap_or_else(|| {
            output::warn(
                json,
                "git not available, using a synthetic source revision",
                output::Phase::Deploy,
            );
            seed.id(&command).simple().to_string()
        });
        output::status(json, "~", "Admitting deployment...", output::Phase::Deploy);
        let admitted = admission
            .approved_step(async |api| {
                require_local_revision(checkout, &branch, &commit_sha)?;
                wire::admit(
                    api,
                    &project_id,
                    &context,
                    branch.clone(),
                    commit_sha.clone(),
                    args.service_id.as_deref(),
                )
                .await
            })
            .await
            .map_err(|error| map_create_deployment_error(error, json))?;
        let materialized = match client
            .with_build_deadline(admitted.deployment.build_deadline)
            .approved_step(async |api| {
                crate::execution_context::materialize_deployment(
                    api,
                    &admitted.deployment.id,
                    "DEPLOY",
                )
                .await
            })
            .await
        {
            Ok(materialized) => materialized,
            Err(error) => {
                report_pre_source_failure(
                    pre_source_failure_client,
                    &admitted.deployment.id,
                    admitted.deployment.attempt,
                    PreSourceFailureCode::MaterializationFailed,
                    Some(&error),
                    None,
                    json,
                )
                .await;
                return Err(error);
            }
        };
        (admitted.deployment, admitted.context, materialized)
    };

    let client = client.with_build_deadline(deployment.build_deadline);
    if deployment.status != "BUILDING" {
        let error = anyhow::anyhow!(
            "deployment {} is in {} state, expected BUILDING",
            deployment.id,
            deployment.status
        );
        report_pre_source_failure(
            pre_source_failure_client,
            &deployment.id,
            deployment.attempt,
            PreSourceFailureCode::ConfigInvalid,
            Some(&error),
            None,
            json,
        )
        .await;
        return Err(error);
    }
    if !materialized
        .context
        .same_execution_target(&execution_context)
    {
        let error = anyhow::anyhow!(
            "ENV_SNAPSHOT_SCOPE_MISMATCH: deployment context changed during admission"
        );
        report_pre_source_failure(
            pre_source_failure_client,
            &deployment.id,
            deployment.attempt,
            PreSourceFailureCode::ConfigInvalid,
            Some(&error),
            None,
            json,
        )
        .await;
        return Err(error);
    }
    if !args.skip_env_check
        && let Err(error) = crate::cli::env_handler::validate_materialized_env_for_deploy(
            &materialized.variables,
            json,
            &command_context.config,
        )
    {
        report_pre_source_failure(
            pre_source_failure_client,
            &deployment.id,
            deployment.attempt,
            PreSourceFailureCode::ConfigInvalid,
            Some(&error),
            None,
            json,
        )
        .await;
        return Err(error);
    }
    if let Err(error) =
        crate::execution_context::warn_local_dotenv_drift(&command_context.project_dir, json)
    {
        report_pre_source_failure(
            pre_source_failure_client,
            &deployment.id,
            deployment.attempt,
            PreSourceFailureCode::ConfigInvalid,
            Some(&error),
            None,
            json,
        )
        .await;
        return Err(error);
    }
    let mut execution_env = crate::execution_context::execution_environment(&materialized)
        .into_iter()
        .collect::<Vec<_>>();
    if let Some(runner) = &runner_context {
        let toolchain_environment = package_manager_toolchain::environment_from_process(
            &runner.settings.package_manager,
            &command_context.project_dir,
            &command_context.root_dir,
        )
        .map_err(|error| {
            output::coded_error(
                "PLATFORM_TOOLCHAIN_UNAVAILABLE",
                format!("failed to select the platform package-manager toolchain: {error:#}"),
            )
        })?;
        execution_env = merge_command_environment(&execution_env, &toolchain_environment);
    }
    execution_env.sort_by(|left, right| left.0.cmp(&right.0));
    let mut build_log_secret_values = crate::execution_context::secret_values(&materialized);
    build_log_secret_values.push(tok.clone());
    let pre_source_failure_redactor =
        match ExactValueRedactor::from_materialized_values(&build_log_secret_values) {
            Ok(redactor) => redactor,
            Err(error) => {
                let error = error.context("failed to initialize deployment output redaction");
                report_pre_source_failure(
                    pre_source_failure_client,
                    &deployment.id,
                    deployment.attempt,
                    PreSourceFailureCode::BuildFailed,
                    Some(&error),
                    None,
                    json,
                )
                .await;
                return Err(error);
            }
        };
    let mut build_log_session = BuildLogSession::start(build_logs::StartBuildLogSession {
        client: &client,
        project_id: &project_id,
        deployment_id: &deployment.id,
        workspace_id: &execution_context.workspace_id,
        project_dir: &command_context.project_dir,
        redactor: pre_source_failure_redactor.clone(),
        config: BuildLogUploadConfig::from_args(&args, deployment.attempt),
        json,
    })
    .await;
    let target_production = Some(execution_context.environment_type == "PRODUCTION");

    let admitted_deployment_id = deployment.id.clone();
    let mut source_registered = false;
    let mut skipped_by_ignored_build_step = false;
    let deploy_result = async {
        let local_revision = if let Some(runner) = &runner_context {
            admitted_id.map(|_| {
                (
                    runner.deployment.branch.clone(),
                    runner.deployment.commit_sha.clone(),
                )
            })
        } else {
            // The local admission freezes its settings separately from the build.
            let frozen = client
                .approved_step(async |api| {
                    wire::load_runner_context(api, deployment.id.parse()?).await
                })
                .await?;
            if !frozen.context.same_execution_target(&execution_context)
                || frozen.deployment.attempt != deployment.attempt
            {
                return Err(output::coded_error(
                    "APPLICATION_RUNTIME_INVALID",
                    "admitted deployment context scope changed before building",
                ));
            }
            command_context.effective.bind_admitted_node_version(
                frozen
                    .settings
                    .node_version
                    .as_deref()
                    .context("admitted deployment has no Node version")?,
            )?;
            command_context.apply_server_settings(Some(&frozen.settings));
            Some((frozen.deployment.branch, frozen.deployment.commit_sha))
        };
        // Materialization may wait for approval and install/build hooks can change HEAD.
        let check_checkout = || -> anyhow::Result<()> {
            if let Some((branch, revision)) = &local_revision {
                require_local_revision(&command_context.project_dir, branch, revision)?;
            }
            Ok(())
        };
        check_checkout()?;
        if let Some(runner) = &runner_context {
            match ignored_build::evaluate(IgnoredBuildRequest {
                settings: &runner.settings,
                environment_type: &execution_context.environment_type,
                project_dir: &command_context.project_dir,
                execution_env: &execution_env,
                json,
                build_logs: build_log_session
                    .as_ref()
                    .and_then(BuildLogSession::emitter),
            })
            .await?
            {
                IgnoredBuildOutcome::Continue { .. } => {}
                IgnoredBuildOutcome::Skip { reason } => {
                    mark_pre_source_skipped(&client, &deployment.id, deployment.attempt, &reason)
                        .await?;
                    skipped_by_ignored_build_step = true;
                    output::success(
                        json,
                        "Deployment marked SKIPPED; install and build were not started",
                        output::Phase::Deploy,
                    );
                    if json && admitted_id.is_none() {
                        output::json_output(&SkippedDeployOutput {
                            deployment_id: &deployment.id,
                            status: "skipped",
                        });
                    }
                    return Ok(());
                }
            }
        }

        let mut deploy_plan = plan::build(plan::DeployPlanRequest {
            args: &args,
            command: &command_context,
            explicit_compute,
            build_logs: build_log_session
                .as_ref()
                .and_then(BuildLogSession::emitter),
            execution_env: &execution_env,
            target_production,
            platform_runner: edge_build_handoff.is_some(),
            admitted_local: admitted_id.is_some(),
        })
        .await?;
        check_checkout()?;
        if let Some(emitter) = build_log_session
            .as_ref()
            .and_then(BuildLogSession::emitter)
        {
            emitter.info(BuildLogPhase::Detect, "Build output validated");
        }
        deploy_plan
            .apply_endpoint_declarations(&command_context.config, &execution_context.service_id)?;
        if let Some(publisher) = &edge_build_handoff {
            publisher.validate_v2_binding(
                &deployment.id,
                &execution_context.product_environment_id,
                deployment.attempt,
            )?;
        }
        register_deployment_source_v2_metadata(
            &client,
            &admitted_deployment_id,
            deployment.attempt,
            deploy_plan.manifest_raw.clone(),
            conform_functions_to_wire_contract(deploy_plan.functions.take())?,
            json && admitted_id.is_none(),
        )
        .await?;
        if let Some(publisher) = &edge_build_handoff {
            let handoff = publisher.publish_v2(
                &deploy_plan,
                &deployment.id,
                &execution_context.product_environment_id,
                deployment.attempt,
            )?;
            if json {
                output::json_output(&handoff);
            } else {
                output::success(
                    false,
                    "Source V2 handoff published for trusted Agent verification",
                    output::Phase::Deploy,
                );
            }
            return Ok(());
        }
        let runtime_artifact_files = deploy_plan.artifact.file_breakdown.clone();
        if let Some(emitter) = build_log_session
            .as_ref()
            .and_then(BuildLogSession::emitter)
        {
            emitter.info(BuildLogPhase::Upload, "Publishing Source V2");
        }
        ingress_v2::publish(
            &client,
            &deploy_plan,
            ingress_v2::PublicationScope {
                deployment_id: &deployment.id,
                workspace_id: &execution_context.workspace_id,
                project_id: &project_id,
                environment_id: &execution_context.product_environment_id,
                attempt: deployment.attempt,
            },
            &mut source_registered,
            json && admitted_id.is_none(),
            build_log_session
                .as_ref()
                .and_then(BuildLogSession::emitter),
        )
        .await?;
        // Selected local sets publish every component before their shared activation.
        if admitted_id.is_some() {
            return Ok(());
        }

        // ── Normal flow continues below ─────────────────────────────────

        let deploy_warnings = deploy_plan.warnings.clone();
        let deploy_runtime_artifact_files = runtime_artifact_files;
        let deploy_health_check = deploy_plan.health_check.clone();
        let deploy_production = deploy_plan.production;
        let sync_detection = deploy_plan.artifact.build.detection.clone();

        // Sync detection results to API (best-effort, non-blocking)
        let sync_client = client.clone();
        let sync_project_id = project_id.clone();
        let sync_service_id = execution_context.service_id.clone();
        let _sync = tokio::spawn(async move {
            crate::detect_sync::sync_detection_to_api(
                &sync_client,
                &sync_project_id,
                Some(&sync_service_id),
                &sync_detection,
            )
            .await;
        });

        // Sync compute config (health check path) for PROCESS deployments
        if let Some(ref hc) = deploy_health_check {
            let hc_client = client.clone();
            let hc_project_id = project_id.clone();
            let hc_service_id = execution_context.service_id.clone();
            let hc_clone = hc.clone();
            let _hc = tokio::spawn(async move {
                sync_compute_config(&hc_client, &hc_project_id, &hc_service_id, &hc_clone, json)
                    .await;
            });
        }

        if let Some(emitter) = build_log_session
            .as_ref()
            .and_then(BuildLogSession::emitter)
        {
            emitter.info(
                BuildLogPhase::Activate,
                "Deployment source uploaded; waiting for activation",
            );
        }

        let client = client.with_build_deadline(None);
        let spinner = make_spinner(json, "Waiting for activation...");
        let result = wait_for_deployment(
            &client,
            &deployment.id,
            Duration::from_secs(u64::from(args.wait_timeout)),
            |status| {
                if let Some(spinner) = &spinner {
                    spinner.set_message(format!("Status: {}...", output::terminal_line(status)));
                }
            },
        )
        .await;
        finish_spinner(spinner, "");
        let status = result?;
        let url = status.url.as_deref();
        let target = deploy_target_output(deploy_production);
        let preview_protected = status.preview_protected;
        let verification = if args.verify {
            Some(
                verify::verify_deployment(verify::DeployVerificationRequest {
                    api_client: &client,
                    activation: &status,
                    project_id: &project_id,
                    health_check: deploy_health_check.as_ref(),
                    json,
                })
                .await?,
            )
        } else {
            None
        };

        if json {
            output::json_output(&DeployOutput {
                deployment_id: deployment.id,
                activation_confirmed: true,
                url: url.map(str::to_string),
                status: "live".into(),
                target,
                preview_protected,
                runtime_artifact_files: deploy_runtime_artifact_files.clone(),
                warnings: deploy_warnings.clone(),
                health_check: deploy_health_check.as_ref().map(|hc| hc.to_info()),
                verification,
            });
        } else {
            eprintln!();
            if let Some(url) = url {
                let visible_url = output::terminal_line(url);
                eprintln!(
                    "  {} Deployed to {}",
                    console::style("✓").green().bold(),
                    console::style(&visible_url).underlined().bold(),
                );
            } else {
                eprintln!(
                    "  {} Deployment activated; Environment address unavailable",
                    console::style("✓").green().bold()
                );
            }
            eprintln!(
                "  Check the current release and S3 confirmation with nrz deployments --id {}",
                output::terminal_line(&deployment.id)
            );
            if let Some(verification) = &verification {
                let verified_url = output::terminal_line(&verification.url);
                eprintln!(
                    "  {} Verified {} ({})",
                    console::style("✓").green().bold(),
                    console::style(verified_url).underlined(),
                    verification.status_code
                );
            }
            eprintln!();
            if preview_protected == Some(true) {
                crate::preview::print_preview_access_hint(&project_id, url);
            }
        }
        Ok(())
    }
    .await;

    if let Err(error) = &deploy_result
        && !source_registered
    {
        report_pre_source_failure(
            pre_source_failure_client,
            &admitted_deployment_id,
            deployment.attempt,
            PreSourceFailureCode::BuildFailed,
            Some(error),
            Some(&pre_source_failure_redactor),
            json,
        )
        .await;
    }
    if let Some(session) = build_log_session.as_mut() {
        let success = if skipped_by_ignored_build_step {
            BuildLogSuccess::DeploymentSkipped
        } else if edge_build_handoff.is_some() {
            BuildLogSuccess::EdgeHandoffPublished
        } else {
            BuildLogSuccess::ArtifactsUploaded
        };
        let outcome = match &deploy_result {
            Ok(()) => BuildLogOutcome::Completed(success),
            Err(error) if is_activation_observation_error(error) => {
                BuildLogOutcome::ObservationStopped { success, error }
            }
            Err(error) => BuildLogOutcome::Failed(error),
        };
        session.finish(outcome).await;
    }
    deploy_result
}
