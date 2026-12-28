use super::*;

impl TryFrom<nrz_api::RunnerContext200Response> for RunnerContextResponse {
    type Error = anyhow::Error;
    fn try_from(value: nrz_api::RunnerContext200Response) -> anyhow::Result<Self> {
        Ok(Self {
            context: value.context.into(),
            deployment: RunnerDeploymentContext {
                branch: value.deployment.branch,
                commit_sha: value.deployment.commit_sha,
                build_deadline: value.deployment.build_deadline,
                id: value.deployment.id.to_string(),
                attempt: value
                    .deployment
                    .attempt
                    .try_into()
                    .context("invalid deployment attempt")?,
                status: value.deployment.status.to_string(),
            },
            settings: runner_settings(value.settings)?,
        })
    }
}

impl TryFrom<nrz_api::Admit200Response2> for AdmissionResponse {
    type Error = anyhow::Error;
    fn try_from(value: nrz_api::Admit200Response2) -> anyhow::Result<Self> {
        Ok(Self {
            context: value.context.into(),
            deployment: AdmissionDeployment {
                build_deadline: Some(value.deployment.build_deadline),
                id: value.deployment.id.to_string(),
                attempt: value
                    .deployment
                    .attempt
                    .try_into()
                    .context("invalid deployment attempt")?,
                status: value.deployment.status,
            },
        })
    }
}

fn runner_settings(
    value: nrz_api::RunnerContext200ResponseSettings,
) -> anyhow::Result<ProjectBuildSettings> {
    let source_build_context: Option<nrz_source_bundle::SourceBuildContext> = value
        .source_build_context
        .map(|context| {
            anyhow::ensure!(
                context.schema_version
                    == f64::from(nrz_source_bundle::SOURCE_BUILD_CONTEXT_SCHEMA_VERSION),
                "unsupported source build context schemaVersion"
            );
            let mut wire = serde_json::to_value(context)?;
            // The generated numeric literal is f64; the neutral schema version
            // is an integer. Canonicalize this validated constant at the adapter.
            wire["schemaVersion"] =
                serde_json::json!(nrz_source_bundle::SOURCE_BUILD_CONTEXT_SCHEMA_VERSION);
            serde_json::from_value(wire).map_err(anyhow::Error::from)
        })
        .transpose()?;
    if let Some(context) = &source_build_context {
        context.validate().map_err(anyhow::Error::msg)?;
    }
    Ok(ProjectBuildSettings {
        node_version: Some(value.node_version.to_string()),
        source_build_context,
        framework_preset: value.framework_preset,
        root_directory: value.root_directory,
        git_lfs_enabled: Some(value.git_lfs_enabled),
        package_manager: value.package_manager.to_string(),
        install_command: value.install_command,
        install_command_source: Some(setting_source(&value.install_command_source)?),
        build_command: value.build_command,
        build_command_source: Some(setting_source(&value.build_command_source)?),
        output_directory: value.output_directory,
        output_directory_source: Some(setting_source(&value.output_directory_source)?),
        ignored_build_behavior: Some(crate::project_settings::ignored_build_behavior(
            value.ignored_build_behavior,
        )),
        ignored_build_folder: value.ignored_build_folder,
        ignored_build_command: value.ignored_build_command,
    })
}

fn setting_source(value: &str) -> anyhow::Result<nrz::config::BuildSettingSource> {
    use nrz::config::BuildSettingSource;
    match value {
        "PRESET" => Ok(BuildSettingSource::Preset),
        "DETECTED" => Ok(BuildSettingSource::Detected),
        "USER" => Ok(BuildSettingSource::User),
        _ => bail!("unsupported build setting source in runner context"),
    }
}

pub(super) async fn load_runner_context(
    client: &ApiClient,
    deployment_id: Uuid,
) -> anyhow::Result<RunnerContextResponse> {
    let value = client.runner_context(&deployment_id.to_string()).await?;
    anyhow::ensure!(
        value.deployment.id == deployment_id,
        "runner context belongs to another deployment"
    );
    require_runner_context_protocol(&value.protocol_version)?;
    value.try_into()
}

pub(super) async fn admit(
    client: &ApiClient,
    project_id: &str,
    context: &crate::execution_context::ExecutionContext,
    branch: String,
    commit_sha: String,
    service_id: Option<&str>,
) -> anyhow::Result<AdmissionResponse> {
    let value = client
        .admit_deployment(
            project_id,
            nrz_api::AdmitRequestBody2 {
                service_id: service_id
                    .map(str::parse)
                    .transpose()
                    .context("invalid Service ID")?,
                additional_properties: Default::default(),
                protocol_version: crate::execution_context::EXECUTION_CONTEXT_PROTOCOL.to_string(),
                environment_id: context
                    .product_environment_id
                    .parse()
                    .context("invalid environment ID")?,
                branch,
                commit_sha,
                expected_context: Some(nrz_api::AdmitRequestBody2ExpectedContext {
                    workspace_id: context
                        .workspace_id
                        .parse()
                        .context("invalid workspace ID")?,
                    product_id: context.product_id.parse().context("invalid Product ID")?,
                    product_environment_id: context
                        .product_environment_id
                        .parse()
                        .context("invalid ProductEnvironment ID")?,
                    workspace_environment_id: context
                        .workspace_environment_id
                        .parse()
                        .context("invalid Workspace Environment ID")?,
                    workspace_binding_generation: context.workspace_binding_generation.clone(),
                    service_id: context.service_id.parse().context("invalid Service ID")?,
                    source_id: context.source_id.parse().context("invalid Source ID")?,
                    additional_properties: Default::default(),
                }),
                selection_source: crate::execution_context::wire::selection_source(
                    &context.selection_source,
                )?,
            },
        )
        .await?;
    anyhow::ensure!(
        value.protocol_version == crate::execution_context::EXECUTION_CONTEXT_PROTOCOL,
        "unsupported execution context protocol"
    );
    let response: AdmissionResponse = value.try_into()?;
    anyhow::ensure!(
        response.context.product_id == project_id.parse::<Uuid>()?.to_string()
            && response.context.same_execution_target(context),
        "admission response belongs to another workspace, Product, Service, Source or environment"
    );
    Ok(response)
}
