use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

use anyhow::Context;
use nrz::config::{BuildSettingSource, EffectiveProjectConfig};
use serde::Serialize;

use crate::artifact::source_bundle_v1::{
    RuntimeDependencyPackaging, RuntimeReadinessContract, SourceRuntimeMetadata,
};
#[cfg(test)]
use crate::artifact::source_bundle_v1::{SourceBundlePlan, build_source_bundle_plan_with_root};
use nrz_contract::application_package_v1::APPLICATION_EROFS_PROFILE_V1;
use nrz_source_bundle::source_bundle_v2::{
    SourceBundleV2ManifestSummary, VerifiedSourceBundleV2Manifest,
};
use nrz_source_bundle::{BuildToolchainFamily, SourceBuildContext};

use crate::artifact::{
    ArtifactFileCollection, ArtifactRootScope, BuildArtifact, BuildManifestSource, FileEntry,
    RuntimeArtifact, RuntimeArtifactFileBreakdown, RuntimeArtifactScan,
};
use crate::build;
use crate::build::manifest as build_manifest;
use crate::cli::{BuildArgs, DeployArgs};
use crate::detect::types::{ComputeType, PackageManagerType};
use crate::output;

#[cfg(test)]
#[path = "plan_endpoint_tests.rs"]
mod endpoint_tests;

#[cfg(test)]
#[path = "plan_python_scan_tests.rs"]
mod python_scan_tests;

#[cfg(test)]
#[path = "plan_native_output_tests.rs"]
mod native_output_tests;

pub(super) struct DeployPlanRequest<'a> {
    pub(super) args: &'a DeployArgs,
    pub(super) command: &'a crate::context::CommandContext,
    pub(super) explicit_compute: Option<ComputeType>,
    pub(super) build_logs: Option<&'a super::BuildLogEmitter>,
    pub(super) execution_env: &'a [(String, String)],
    pub(super) target_production: Option<bool>,
    pub(super) platform_runner: bool,
    pub(super) admitted_local: bool,
}

fn admitted_static_source_without_package(
    effective: &EffectiveProjectConfig,
    resolved: &SourceBuildContext,
) -> bool {
    // A selected local build may have only the checkout's declared compute type.
    let static_source = match effective.requested_source_build_context() {
        Some(frozen) => frozen == resolved,
        None => effective
            .config()
            .deploy
            .compute
            .as_deref()
            .is_some_and(|compute| compute.eq_ignore_ascii_case("static")),
    };
    static_source
        && resolved.application_runtime.is_none()
        && matches!(
            resolved.build_toolchain.family,
            BuildToolchainFamily::Node | BuildToolchainFamily::Bun
        )
        && !effective.project_dir().join("package.json").exists()
}

pub(super) fn skip_admitted_static_preset_install(
    effective: &EffectiveProjectConfig,
    resolved: &SourceBuildContext,
) -> bool {
    effective
        .install_command()
        .is_some_and(|setting| setting.source == Some(BuildSettingSource::Preset))
        && admitted_static_source_without_package(effective, resolved)
}

pub(super) fn skip_admitted_static_preset_build(
    effective: &EffectiveProjectConfig,
    resolved: &SourceBuildContext,
) -> bool {
    resolved.build_toolchain.family == BuildToolchainFamily::Node
        && effective.config().build.command.is_none()
        && effective.build_command().is_some_and(|setting| {
            setting.source == Some(BuildSettingSource::Preset)
                && setting.value().is_some_and(|command| {
                    command
                        == crate::detect::package_manager::build_command(
                            PackageManagerType::Npm,
                            "build",
                        )
                })
        })
        && admitted_static_source_without_package(effective, resolved)
        // npm resolves a package above the command's working directory.
        && !effective
            .project_dir()
            .ancestors()
            .skip(1)
            .any(|directory| directory.join("package.json").exists())
}

/// A typed recipe owns only its generated output, never the project or a symlink target.
pub(super) fn clear_native_build_output(
    project_dir: &Path,
    output_directory: &str,
) -> anyhow::Result<()> {
    if output_directory.contains(['\\', ':'])
        || output_directory
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        anyhow::bail!("native build output must be a canonical relative directory");
    }
    let mut output = project_dir.canonicalize()?;
    for component in Path::new(output_directory).components() {
        let std::path::Component::Normal(component) = component else {
            anyhow::bail!("native build output must stay inside the project directory");
        };
        output.push(component);
        let metadata = match std::fs::symlink_metadata(&output) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error).context("cannot inspect native build output"),
        };
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            anyhow::bail!("native build output must not contain symlinks or source files");
        }
    }
    std::fs::remove_dir_all(&output).context("cannot remove stale native build output")
}

#[cfg(test)]
pub(super) async fn scan_runtime_artifact_for_plan(
    root_dir: PathBuf,
    scan: RuntimeArtifactScan,
) -> anyhow::Result<Vec<FileEntry>> {
    let owner = nrz_runtime_artifact::ArtifactRoot::open(&root_dir).map_err(|error| {
        output::coded_error(
            "UPLOAD_FAILED",
            format!(
                "failed to scan runtime artifact {}: cannot open root: {error}",
                root_dir.display()
            ),
        )
    })?;
    scan_runtime_artifact_for_plan_rooted(owner, scan).await
}

async fn scan_runtime_artifact_for_plan_rooted(
    owner: nrz_runtime_artifact::ArtifactRoot,
    scan: RuntimeArtifactScan,
) -> anyhow::Result<Vec<FileEntry>> {
    tokio::task::spawn_blocking(move || super::scan::scan_runtime_artifact_rooted(&owner, &scan))
        .await
        .map_err(|error| {
            output::coded_error(
                "UPLOAD_FAILED",
                format!("runtime artifact scan task failed: {error}"),
            )
        })?
        .map_err(|error| {
            if error.chain().any(|cause| cause.is::<output::CodedError>()) {
                return error.context("failed to scan runtime artifact");
            }
            output::coded_error(
                "UPLOAD_FAILED",
                format!("failed to scan runtime artifact: {error:#}"),
            )
        })
}

pub(super) struct ArtifactPlan {
    pub(super) build: BuildArtifact,
    pub(super) runtime: RuntimeArtifact,
    pub(super) root: nrz_runtime_artifact::ArtifactRoot,
    pub(super) files: ArtifactFileCollection,
    pub(super) file_breakdown: RuntimeArtifactFileBreakdown,
}

pub(super) struct DeployPlan {
    pub(super) artifact: ArtifactPlan,
    pub(super) compute: ComputeType,
    pub(super) build_command: Option<String>,
    pub(super) build_skipped: bool,
    pub(super) production: Option<bool>,
    pub(super) manifest_raw: serde_json::Value,
    pub(super) manifest_source: BuildManifestSource,
    pub(super) files: Vec<FileEntry>,
    pub(super) functions: Option<crate::functions::FunctionPublishPayload>,
    pub(super) has_compute_layer: bool,
    pub(super) health_check: Option<super::ResolvedHealthCheck>,
    pub(super) warnings: Vec<String>,
    retained_platform_output: bool,
}

impl DeployPlan {
    pub(super) fn explain(
        &self,
        command: &crate::context::CommandContext,
        project_id: Option<&str>,
        source_bundle: &VerifiedSourceBundleV2Manifest,
    ) -> DeployPlanExplain {
        let detection = &self.artifact.build.detection;
        DeployPlanExplain {
            schema_version: "DEPLOY_PLAN_V2",
            project_id: project_id.map(str::to_string),
            root_dir: command.root_dir.to_string_lossy().into_owned(),
            project_dir: command.project_dir.to_string_lossy().into_owned(),
            selected_app: command.selected_app.as_ref().map(|app| SelectedAppExplain {
                requested: app.requested.clone(),
                path: app.path.clone(),
                source: app.source.as_str(),
            }),
            framework: FrameworkExplain {
                slug: detection.framework.clone(),
                name: detection.name.clone(),
                version: detection.version.clone(),
                reason: detection.reason.clone(),
                config_files: detection.metadata.config_files.clone(),
                structure: detection.metadata.structure.clone(),
                runtime: format!("{:?}", detection.metadata.runtime.runtime_type).to_lowercase(),
                runtime_version: detection.metadata.runtime.version.clone(),
                python_patch_version: None,
            },
            source_build_context: command
                .effective
                .platform_source_build_context()
                .cloned()
                .or_else(|| detection.metadata.source_build_context.clone())
                .expect("resolved deploy context"),
            build: BuildPlanExplain {
                command: self.build_command.clone(),
                skipped: self.build_skipped,
                output_dir: self
                    .artifact
                    .build
                    .output_dir
                    .to_string_lossy()
                    .into_owned(),
                output_manifest_source: self.artifact.build.manifest_source.as_str(),
                deployment_manifest_source: self.manifest_source.as_str(),
            },
            compute: self.compute,
            target: DeployTargetExplain {
                production: self.production,
                environment: match self.production {
                    Some(true) => "production",
                    Some(false) => "preview",
                    None => "default",
                },
            },
            runtime_artifact: RuntimeArtifactExplain {
                root_dir: self
                    .artifact
                    .runtime
                    .root_dir
                    .to_string_lossy()
                    .into_owned(),
                scan: self.artifact.runtime.scan.explain(),
                upload_strategy: "source_bundle_v2",
                has_compute_layer: self.has_compute_layer,
                file_breakdown: self.artifact.file_breakdown.clone(),
            },
            source_bundle: SourceBundleExplain {
                format: "SOURCE_BUNDLE_V2",
                package_profile: APPLICATION_EROFS_PROFILE_V1,
                manifest_blake3: source_bundle.manifest_blake3().to_string(),
                manifest_size_bytes: source_bundle.manifest_size_bytes(),
                summary: source_bundle.summary(),
            },
            files: self.artifact.files.summary.clone(),
            health_check: self
                .health_check
                .as_ref()
                .and_then(|health_check| serde_json::to_value(health_check.to_info()).ok()),
            warnings: self.warnings.clone(),
        }
    }

    pub(super) fn apply_endpoint_declarations(
        &mut self,
        config: &crate::config::ProjectConfig,
        service_id: &str,
    ) -> anyhow::Result<()> {
        // Preserve generated health detection when upgrading the writer contract.
        // Authored endpoint readiness remains exact and is never overwritten.
        if config.services.is_none()
            && self.manifest_source != BuildManifestSource::File
            && let Some(path) = self
                .health_check
                .as_ref()
                .and_then(|health| health.path.as_ref())
        {
            for layer in &mut self.artifact.runtime.manifest.layers {
                if let Some(readiness) = layer
                    .runtime
                    .as_mut()
                    .and_then(|runtime| runtime.network.as_mut())
                    .and_then(|network| network.readiness.as_mut())
                {
                    readiness.protocol = "http".to_owned();
                    readiness.path = Some(path.clone());
                }
            }
        }
        if let Some(endpoints) = &config.services {
            anyhow::ensure!(endpoints.len() <= 10, "too many endpoints");
            let manifest = &mut self.artifact.runtime.manifest;
            let mut declared = std::collections::HashSet::new();
            for endpoint in endpoints {
                anyhow::ensure!(
                    declared.insert(endpoint.name.as_str()),
                    "duplicate endpoint '{}'",
                    endpoint.name
                );
                let layer = manifest
                    .layers
                    .iter_mut()
                    .find(|l| {
                        l.name == endpoint.name && l.target == build_manifest::LayerTarget::Compute
                    })
                    .with_context(|| {
                        format!("endpoint '{}' is not a COMPUTE layer", endpoint.name)
                    })?;
                let network = endpoint.resolve(service_id)?;
                if network.exposure != "PUBLIC" && self.manifest_source != BuildManifestSource::File
                {
                    manifest.routes.retain(|route| route.layer != endpoint.name);
                }
                let runtime = layer.runtime.get_or_insert_with(Default::default);
                runtime.network = Some(network);
                runtime.idle_timeout_seconds = endpoint
                    .idle_timeout_seconds
                    .or(runtime.idle_timeout_seconds);
                runtime.allow_concurrent_instances = endpoint
                    .allow_concurrent_instances
                    .or(runtime.allow_concurrent_instances);
            }
            anyhow::ensure!(
                manifest
                    .layers
                    .iter()
                    .filter(|l| l.target == build_manifest::LayerTarget::Compute)
                    .all(|l| declared.contains(l.name.as_str())),
                "endpoint declarations must cover every COMPUTE layer"
            );
        }
        let manifest = &self.artifact.runtime.manifest;
        build_manifest::validate(manifest)?;
        for layer in &manifest.layers {
            if let Some(network) = layer.runtime.as_ref().and_then(|r| r.network.as_ref()) {
                for caller in &network.allow_from {
                    if caller.service_id.eq_ignore_ascii_case(service_id) {
                        anyhow::ensure!(
                            manifest
                                .layers
                                .iter()
                                .any(|l| l.target == build_manifest::LayerTarget::Compute
                                    && l.name == caller.layer_name),
                            "caller references unknown sibling COMPUTE layer"
                        );
                    }
                }
            }
        }
        self.manifest_raw =
            super::conform_manifest_to_wire_contract(serde_json::to_value(manifest)?)?;
        Ok(())
    }

    fn source_dependency_packaging(
        &self,
        requested: RuntimeDependencyPackaging,
    ) -> RuntimeDependencyPackaging {
        if self.retained_platform_output {
            // Retained bytes are not receipts from a new installation.
            RuntimeDependencyPackaging::Embedded
        } else {
            requested
        }
    }

    fn source_runtime_metadata(&self) -> SourceRuntimeMetadata<'_> {
        SourceRuntimeMetadata {
            readiness: self.health_check.as_ref().map(|health_check| {
                health_check.path.as_deref().map_or(
                    RuntimeReadinessContract::Tcp,
                    RuntimeReadinessContract::Http,
                )
            }),
            runtime_policy_lineage: None,
        }
    }

    pub(super) fn freeze_source_bundle(
        &self,
        dependency_packaging: RuntimeDependencyPackaging,
        destination: &Path,
    ) -> anyhow::Result<(
        Vec<u8>,
        nrz_source_bundle::source_bundle_v2::VerifiedSourceBundleV2Manifest,
    )> {
        crate::artifact::source_bundle_v2::freeze_source_bundle(
            &self.artifact.root,
            &self.artifact.runtime.manifest,
            &self.files,
            &self.artifact.runtime.scan,
            self.source_dependency_packaging(dependency_packaging),
            destination,
            self.source_runtime_metadata(),
        )
    }

    #[cfg(test)]
    pub(super) fn materialize_source_bundle(
        &self,
        json: bool,
        dependency_packaging: RuntimeDependencyPackaging,
    ) -> anyhow::Result<SourceBundlePlan> {
        output::status(
            json,
            "~",
            "Validating SOURCE_BUNDLE_V1 archive...",
            output::Phase::Deploy,
        );
        build_source_bundle_plan_with_root(
            &self.artifact.root,
            &self.artifact.runtime.manifest,
            &self.files,
            &self.artifact.runtime.scan,
            self.source_dependency_packaging(dependency_packaging),
            self.source_runtime_metadata().readiness,
            self.source_runtime_metadata().runtime_policy_lineage,
        )
        .context("failed to prepare SOURCE_BUNDLE_V1 upload plan")
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeployPlanExplain {
    schema_version: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String>,
    root_dir: String,
    project_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected_app: Option<SelectedAppExplain>,
    framework: FrameworkExplain,
    build: BuildPlanExplain,
    source_build_context: nrz_source_bundle::SourceBuildContext,
    compute: ComputeType,
    target: DeployTargetExplain,
    runtime_artifact: RuntimeArtifactExplain,
    source_bundle: SourceBundleExplain,
    files: crate::artifact::ArtifactFileSummary,
    #[serde(skip_serializing_if = "Option::is_none")]
    health_check: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SelectedAppExplain {
    requested: String,
    path: String,
    source: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FrameworkExplain {
    slug: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    reason: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    config_files: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    structure: Vec<String>,
    runtime: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    runtime_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    python_patch_version: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BuildPlanExplain {
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    skipped: bool,
    output_dir: String,
    output_manifest_source: &'static str,
    deployment_manifest_source: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeployTargetExplain {
    #[serde(skip_serializing_if = "Option::is_none")]
    production: Option<bool>,
    environment: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeArtifactExplain {
    root_dir: String,
    scan: serde_json::Value,
    upload_strategy: &'static str,
    has_compute_layer: bool,
    file_breakdown: RuntimeArtifactFileBreakdown,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceBundleExplain {
    format: &'static str,
    package_profile: &'static str,
    manifest_blake3: String,
    manifest_size_bytes: u64,
    summary: SourceBundleV2ManifestSummary,
}

pub(super) async fn build(request: DeployPlanRequest<'_>) -> anyhow::Result<DeployPlan> {
    let args = request.args;
    let command = request.command;
    let json = command.json;
    let project_dir = &command.project_dir;
    let mut resolved_effective = command.effective.clone();
    let effective = &command.effective;
    let mut warnings = Vec::new();
    let production = request.target_production;
    let runtime_platform = request
        .platform_runner
        .then(crate::artifact::native_dependencies::RuntimePlatform::from_environment)
        .transpose()?;

    // The hosted snapshot is derived from pinned source by `nrz detect`.
    // Service presets select a recipe independently of that snapshot.
    let serving_framework_override = if request.platform_runner {
        nrz::config::normalize_authoritative_framework(
            effective.config().project.framework.as_deref(),
        )
    } else {
        effective.framework_override()
    };
    let fs = crate::detect::fs::LocalFs::new(project_dir);
    let mut detection = if request.platform_runner {
        crate::detect::detect_with_fs(&fs)
    } else {
        crate::detect::detect_with_framework_override(project_dir, serving_framework_override)
    };
    let mut source_build_context =
        crate::detect::application_runtime::resolve_and_bind_source_build_context(
            &fs,
            &mut detection,
            effective.config(),
            serving_framework_override,
            if request.platform_runner {
                None
            } else {
                request.explicit_compute
            },
        )
        .map_err(|error| {
            output::coded_error("APPLICATION_RUNTIME_INVALID", format!("{error:#}"))
        })?;
    let native_compiler =
        source_build_context.build_toolchain.family == BuildToolchainFamily::Native;
    let recipe_detection = (request.platform_runner && native_compiler)
        .then(|| {
            crate::detect::detect_recipe_override(&fs, effective.framework_override(), &detection)
        })
        .flatten();
    let recipe_framework = &recipe_detection.as_ref().unwrap_or(&detection).framework;
    let native_recipe = native_compiler
        .then(|| crate::detect::native::native_recipe(recipe_framework))
        .flatten();
    if !args.skip_build
        && let Some(recipe) = native_recipe
        && super::native_build::default_command(
            args.build_command.as_deref(),
            effective.build_command(),
        )
        && let Some(output) = effective
            .output_directory()
            .and_then(|setting| setting.value())
        && Path::new(output)
            .components()
            .filter(|component| *component != std::path::Component::CurDir)
            .ne(Path::new(recipe.output_directory()).components())
    {
        anyhow::bail!(
            "build.output_directory '{output}' differs from the default {} recipe output '{}'; use that output or set build.command for a custom output directory",
            recipe_framework,
            recipe.output_directory(),
        );
    }
    let resolved = super::validate_application_runtime_before_build(
        &source_build_context,
        effective,
        request.platform_runner,
        !args.skip_build,
        request.execution_env,
    )
    .await?;
    let python_interpreter = resolved.python_interpreter;
    if request.platform_runner || !args.skip_build {
        resolved_effective.bind_resolved_platform_context(
            resolved.context.clone(),
            resolved.application_target,
            resolved.node_version,
        );
        source_build_context = resolved.context;
        crate::detect::application_runtime::bind_source_build_context(
            &fs,
            &mut detection,
            &source_build_context,
            resolved_effective.config(),
            serving_framework_override,
            request.explicit_compute,
        )?;
    } else {
        resolved_effective.bind_application_runtime_target(resolved.application_target);
    }
    let effective = &resolved_effective;
    if !args.skip_build
        && let Some(message) = super::workers_prebuild_warning(
            project_dir,
            request
                .explicit_compute
                .unwrap_or(detection.suggested_compute),
        )
    {
        output::warn(json, &message, output::Phase::Deploy);
        if let Some(logs) = request.build_logs {
            logs.warn(super::BuildLogPhase::Detect, &message);
        }
        warnings.push(message);
    }
    let retained_context = command.effective.platform_source_build_context();
    let skip_admitted_install = request.admitted_local
        && skip_admitted_static_preset_install(&command.effective, &source_build_context);
    let install = if !args.skip_build && !args.skip_install && !skip_admitted_install {
        super::run_install_step(
            project_dir,
            json,
            effective,
            request.execution_env,
            request.build_logs,
            request.platform_runner,
            python_interpreter.as_deref(),
        )
        .await?
    } else {
        super::InstallExecution::default()
    };
    let authored_install_executed = install.authored;

    // Prebuilt deploys consume the existing output without preparing a build adapter.
    let build_preparation = if args.skip_build || native_recipe.is_some() {
        crate::frameworks::BuildPreparation::default()
    } else {
        crate::frameworks::prepare_build(project_dir)?
    };
    for warning in &build_preparation.warnings {
        output::warn(json, warning, output::Phase::Deploy);
        warnings.push(warning.clone());
    }
    for patch in &build_preparation.env {
        if !patch.message.is_empty() {
            output::status(json, "~", &patch.message, output::Phase::Deploy);
        }
    }
    let mut build_env =
        super::merge_command_environment(request.execution_env, &build_preparation.env_pairs());

    let native_plan = if !args.skip_build
        && let Some(recipe) = native_recipe
        && super::native_build::default_command(
            args.build_command.as_deref(),
            effective.build_command(),
        ) {
        Some(super::native_build::recipe_commands(
            project_dir,
            recipe,
            request.platform_runner,
        )?)
    } else {
        None
    };
    let build_command = if let Some(plan) = &native_plan {
        Some(plan.build.display())
    } else if request.admitted_local
        && args.build_command.is_none()
        && skip_admitted_static_preset_build(&command.effective, &source_build_context)
    {
        None
    } else {
        super::resolve_build_command(args.build_command.as_deref(), project_dir, effective)
            .filter(|command| native_recipe.is_none() || !command.trim().is_empty())
    };
    let actual_build_planned = !args.skip_build
        && build_command
            .as_ref()
            .is_some_and(|command| !command.trim().is_empty());
    if actual_build_planned
        && let Some(minor) = source_build_context.build_toolchain.resolved_python_minor()
    {
        let mode = if request.platform_runner {
            super::python_toolchain::PythonInstallMode::PinnedPlatform
        } else {
            super::python_toolchain::PythonInstallMode::ManagedLocal
        };
        let python_env = super::python_toolchain::build_environment(
            project_dir,
            mode,
            minor,
            &build_env,
            python_interpreter.as_deref(),
        )
        .await?;
        build_env = super::merge_command_environment(&build_env, &python_env);
    }
    let mut build_executed = false;
    if let Some(plan) = &native_plan {
        super::run_native_build_step(
            plan,
            native_recipe.unwrap(),
            project_dir,
            json,
            &build_env,
            request.build_logs,
            request.platform_runner,
        )
        .await?;
        build_executed = true;
    } else if !args.skip_build
        && let Some(cmd) = build_command.as_deref()
    {
        crate::frameworks::clear_before_build(project_dir)?;
        super::run_build_step(cmd, project_dir, json, &build_env, request.build_logs)?;
        build_executed = true;
    }

    if !build_executed
        && !install.executed
        && let Some(original) = retained_context
    {
        source_build_context = original.clone();
    }
    let mut materialized_python_launch = None;
    if let Some(declaration) =
        source_build_context
            .application_runtime
            .as_ref()
            .filter(|declaration| {
                declaration.family == nrz_source_bundle::ApplicationRuntimeFamily::Python
            })
    {
        let entry = declaration
            .entry
            .clone()
            .context("Python launch entry is absent")?;
        if build_executed || install.executed || !project_dir.join(&entry).is_file() {
            let launch = crate::detect::python_launch::PythonLaunch {
                entry,
                args: declaration.args.clone(),
            };
            // Entry validation precedes closure planning; finalize its dependency root below.
            super::python_launch::materialize_python_entry(project_dir, &launch, None).map_err(
                |error| output::coded_error("APPLICATION_RUNTIME_INVALID", format!("{error:#}")),
            )?;
            materialized_python_launch = Some(launch);
        }
    }

    detection =
        crate::detect::detect_with_framework_override(project_dir, serving_framework_override);
    crate::detect::application_runtime::bind_source_build_context(
        &fs,
        &mut detection,
        &source_build_context,
        effective.config(),
        serving_framework_override,
        request.explicit_compute,
    )
    .map_err(|error| output::coded_error("APPLICATION_RUNTIME_INVALID", format!("{error:#}")))?;

    output::status(
        json,
        "~",
        "Validating build output...",
        output::Phase::Deploy,
    );
    let mut publication_effective = effective.clone();
    if build_executed || (install.executed && !install.authored) {
        publication_effective.mark_primary_runtime_rebuilt();
    }
    let effective = &publication_effective;
    let recipe_detection = request
        .platform_runner
        .then(|| {
            crate::detect::detect_recipe_override(&fs, effective.framework_override(), &detection)
        })
        .flatten();
    let build_result = build::run_with_recipe_detection(
        BuildArgs {
            dir: project_dir.to_string_lossy().into_owned(),
            skip_validation: false,
        },
        json,
        effective,
        Some(&detection),
        recipe_detection.as_ref(),
        false,
        &command.root_dir,
        request.explicit_compute,
        request.execution_env,
    )
    .await
    .map_err(|error| {
        contextualize_missing_build_output(error, build_command.as_deref(), args.skip_build)
    })?;

    if let Some(recipe) = native_recipe {
        let mut entries = build_result
            .manifest
            .as_ref()
            .into_iter()
            .flat_map(|manifest| &manifest.layers)
            .filter(|layer| layer.target == build_manifest::LayerTarget::Compute)
            .filter(|layer| {
                layer
                    .runtime
                    .as_ref()
                    .and_then(|runtime| runtime.application_runtime.as_ref())
                    .is_none_or(|runtime| {
                        runtime.family == nrz_source_bundle::ApplicationRuntimeFamily::Executable
                    })
            })
            .map(|layer| {
                Ok((
                    build_result.output_dir.join(&layer.directory),
                    layer
                        .entry
                        .as_deref()
                        .map(|entry| super::join_runtime_artifact_paths(&layer.directory, entry))
                        .transpose()?,
                ))
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        if entries.is_empty()
            && !build_result.manifest.as_ref().is_some_and(|manifest| {
                manifest
                    .layers
                    .iter()
                    .any(|layer| layer.target == build_manifest::LayerTarget::Compute)
            })
        {
            entries.push((
                build_result.output_dir.clone(),
                effective
                    .deploy_entry()
                    .or_else(|| {
                        detection
                            .metadata
                            .build_info
                            .as_ref()
                            .and_then(|info| info.entry_point.as_deref())
                    })
                    .map(str::to_owned),
            ));
        }
        for (launch_cwd, entry) in entries {
            let evidence = super::native_build::validate_output(
                &build_result.output_dir,
                &launch_cwd,
                recipe,
                entry.as_deref(),
            )
            .map_err(|error| output::coded_error("NATIVE_OUTPUT_INVALID", format!("{error:#}")))?;
            tracing::debug!(
                entry = evidence.entry.as_deref(),
                target = evidence.target,
                interpreter = evidence.interpreter.as_deref(),
                library_count = evidence.libraries.len(),
                library_path_count = evidence.library_paths.len(),
                "native build output validated"
            );
        }
    }

    let mut deployment_manifest_source = build_result.manifest_source;
    let mut build_artifact = BuildArtifact {
        output_dir: build_result.output_dir,
        manifest: build_result.manifest,
        manifest_source: build_result.manifest_source,
        detection,
    };
    if let (Some(explicit), Some(manifest)) =
        (request.explicit_compute, build_artifact.manifest.as_ref())
        && super::compute_type_from_manifest(manifest) != explicit
    {
        if explicit == ComputeType::Process
            && build_artifact.manifest_source == BuildManifestSource::Generated
        {
            // A generic STATIC fallback is an inference, not an authored routing
            // contract. Resolve the requested PROCESS entry below before packing.
            build_artifact.manifest = None;
        } else {
            return Err(output::coded_error(
                "COMPUTE_MANIFEST_MISMATCH",
                "Explicit compute mode conflicts with the build manifest. Update the manifest or build the matching export before deploying.",
            ));
        }
    }
    let has_build_manifest = build_artifact.manifest.is_some();
    let compute = super::resolve_deploy_compute_type(
        request.explicit_compute,
        build_artifact.manifest.as_ref(),
        &build_artifact.detection,
    );

    if !has_build_manifest
        && args.compute.is_none()
        && effective.deploy_compute().is_none()
        && crate::detect::presets::is_ssr_framework(&build_artifact.detection.framework)
    {
        let msg = match compute {
            ComputeType::Process => {
                let mut message = format!(
                    "{} deploying as PROCESS (server runtime).",
                    build_artifact.detection.name
                );
                let hint = super::framework_static_hint(&build_artifact.detection.framework);
                if !hint.is_empty() {
                    message.push_str(&format!(
                        " For a fully static export, {hint} and redeploy with --compute static."
                    ));
                }
                message
            }
            ComputeType::Static => format!(
                "{} deploying as STATIC. \
                 For server-side rendering, use --compute process.",
                build_artifact.detection.name
            ),
        };
        output::warn(json, &msg, output::Phase::Deploy);
        warnings.push(msg);
    }

    let mut manifest_raw: Option<serde_json::Value> = build_artifact
        .manifest
        .as_ref()
        .map(serde_json::to_value)
        .transpose()
        .context("failed to serialize manifest")?;

    // Generated SSR manifests describe the layout, not the execution environment.
    if compute == ComputeType::Process
        && let Some(manifest) = &build_artifact.manifest
        && let Some(message) =
            super::detect_workers_manifest_target(&build_artifact.output_dir, manifest)?
    {
        return Err(output::coded_error("FRAMEWORK_UNSUPPORTED", message));
    }

    if compute == ComputeType::Process && !has_build_manifest {
        let process_entry_root = if effective.deploy_entry().is_none()
            && build_artifact
                .detection
                .metadata
                .application_runtime()
                .is_some_and(|runtime| {
                    runtime.family == nrz_source_bundle::ApplicationRuntimeFamily::Python
                        && runtime.entry.as_deref()
                            == Some(crate::detect::python_launch::PYTHON_BOOTSTRAP_ENTRY)
                }) {
            // The generated Python bootstrap and its imports/dependencies are
            // project-owned even when the build emits a separate output tree.
            project_dir
        } else {
            &build_artifact.output_dir
        };
        super::validate_process_output(
            process_entry_root,
            project_dir,
            &build_artifact.detection,
            effective.deploy_entry(),
        )
        .map_err(|e| output::with_default_code(e, "MISSING_PROCESS_ENTRY"))?;
        let (entry, warning) = super::ensure_process_entry(
            process_entry_root,
            project_dir,
            effective.deploy_entry(),
            &build_artifact.detection,
            json,
        )
        .map_err(|e| output::with_default_code(e, "MISSING_PROCESS_ENTRY"))?;
        if let Some(warning) = warning {
            output::warn(json, &warning, output::Phase::Deploy);
            warnings.push(warning);
        }
        match entry {
            Some(entry) => {
                let mut auto = build_manifest::generate_compute_manifest(&entry);
                let application_runtime = super::application_runtime_in_output(
                    build_artifact.detection.metadata.application_runtime(),
                    project_dir,
                    process_entry_root,
                    effective.deploy_entry().is_some(),
                );
                let target = super::manifest_build_runtime_target(
                    &build_artifact.detection.metadata.runtime,
                    effective,
                    &auto,
                    application_runtime.as_ref(),
                    request.execution_env,
                )
                .await?;
                super::apply_application_runtime_manifest(
                    &mut auto,
                    application_runtime.as_ref(),
                    target.as_deref(),
                    crate::detect::application_runtime::serving_framework(
                        effective.config(),
                        &build_artifact.detection.framework,
                    ),
                )?;
                build_manifest::validate(&auto)
                    .map_err(|error| output::with_default_code(error, "INVALID_MANIFEST"))?;
                build_manifest::verify_files(process_entry_root, &auto)
                    .map_err(|error| output::with_default_code(error, "MISSING_BUILD_OUTPUT"))?;
                output::status(
                    json,
                    "~",
                    format!("Auto-generated COMPUTE manifest (entry: {entry})"),
                    output::Phase::Deploy,
                );
                manifest_raw = Some(
                    serde_json::to_value(&auto)
                        .context("failed to serialize auto-generated manifest")?,
                );
                deployment_manifest_source = BuildManifestSource::Generated;
            }
            None => {
                return Err(output::coded_error(
                    "MISSING_PROCESS_ENTRY",
                    format!(
                        "Cannot auto-generate COMPUTE manifest: entry point not detected in {}.\n\n\
                         Create .onreza/manifest.json manually.\n\
                         See: docs.onreza.ru/manifest",
                        build_artifact.output_dir.display()
                    ),
                ));
            }
        }
    } else if compute == ComputeType::Static && manifest_raw.is_none() {
        deployment_manifest_source = BuildManifestSource::Generated;
    }

    let manifest_raw = super::resolve_manifest_for_compute(compute, manifest_raw)?;
    let manifest_for_planning: build_manifest::Manifest =
        serde_json::from_value(manifest_raw.clone())
            .context("failed to parse resolved deployment manifest")?;
    let mut runtime_artifact = super::resolve_runtime_artifact_with_manifest_source(
        &command.root_dir,
        project_dir,
        build_artifact.output_dir.clone(),
        manifest_for_planning,
        &build_artifact.detection,
        json,
        super::RuntimeArtifactManifestContext {
            source: deployment_manifest_source,
            configured_output_entry: effective.deploy_entry().is_some(),
        },
    )?;
    if let Some(launch) = materialized_python_launch {
        super::python_launch::materialize_python_entry(
            project_dir,
            &launch,
            super::artifact_python_runtime_minor(&runtime_artifact)?,
        )
        .map_err(|error| {
            output::coded_error("APPLICATION_RUNTIME_INVALID", format!("{error:#}"))
        })?;
    }
    if native_recipe == Some(crate::detect::native::NativeRecipe::FlutterWeb) {
        super::native_build::apply_flutter_static_cache_policy(&mut runtime_artifact.manifest);
    }
    let manifest_raw = super::conform_manifest_to_wire_contract(
        serde_json::to_value(&runtime_artifact.manifest)
            .context("failed to serialize runtime artifact manifest")?,
    )?;

    output::status(
        json,
        "~",
        "Scanning runtime artifact...",
        output::Phase::Deploy,
    );
    let requires_python_dependencies = super::requires_retained_python_runtime_dependencies(
        project_dir,
        &runtime_artifact,
        &build_artifact.detection,
    )?;
    let has_compute_layer = super::manifest_has_compute_layer(&runtime_artifact.manifest);
    let health_check = if has_compute_layer {
        Some(super::resolve_health_check(
            args.health_check_path.as_deref(),
            &command.config,
            project_dir,
            &build_artifact.detection,
            &build_artifact.output_dir,
            json,
        )?)
    } else {
        None
    };
    let root_scope = artifact_root_scope(&runtime_artifact.root_dir, project_dir);
    let artifact_root = nrz_runtime_artifact::ArtifactRoot::open(&runtime_artifact.root_dir)
        .map_err(|error| {
            output::coded_error(
                "UPLOAD_FAILED",
                format!(
                    "failed to scan runtime artifact {}: cannot open root: {error}",
                    runtime_artifact.root_dir.display()
                ),
            )
        })?;
    let runtime_artifact_scan = runtime_artifact.scan.clone();
    let scanned_files =
        scan_runtime_artifact_for_plan_rooted(artifact_root.clone(), runtime_artifact_scan).await?;

    let scanned_files = if let Some(platform) = runtime_platform
        .as_ref()
        .filter(|_| compute != ComputeType::Static)
    {
        let pruned =
            crate::artifact::native_dependencies::prune_optional_native_dependencies_rooted(
                &artifact_root,
                scanned_files,
                platform,
            )?;
        if pruned.packages > 0 {
            output::status(
                json,
                "~",
                format!(
                    "Excluded {} incompatible optional runtime packages ({} bytes)",
                    pruned.packages, pruned.bytes
                ),
                output::Phase::Deploy,
            );
        }
        pruned.files
    } else {
        scanned_files
    };

    let artifact_files = super::prepare_artifact_files(
        &runtime_artifact.manifest,
        scanned_files,
        &build_artifact.detection,
        root_scope,
        &runtime_artifact.scan,
        json,
    );
    super::validate_retained_python_runtime_dependencies(
        requires_python_dependencies,
        &runtime_artifact,
        &artifact_files,
    )?;
    super::python_toolchain::validate_retained_python_native_platform_rooted(
        &artifact_root,
        &runtime_artifact,
        &artifact_files,
    )?;
    let files = artifact_files.deployable_entries();
    if authored_install_executed {
        super::python_toolchain::validate_authored_python_dependency_output_rooted(
            &artifact_root,
            &runtime_artifact,
            &artifact_files,
            if request.platform_runner {
                super::python_toolchain::PythonInstallMode::PinnedPlatform
            } else {
                super::python_toolchain::PythonInstallMode::ManagedLocal
            },
        )?;
    }
    if build_executed && !request.platform_runner {
        super::python_toolchain::validate_local_python_build_output_rooted(
            &artifact_root,
            &runtime_artifact,
            &artifact_files,
        )?;
    }
    if files.is_empty() {
        return Err(output::coded_error(
            "INVALID_BUILD_OUTPUT",
            format!(
                "output directory has no deployable files after framework normalization: {}",
                runtime_artifact.root_dir.display()
            ),
        ));
    }
    super::scan::ensure_no_unresolved_lfs_pointers_rooted(
        &artifact_root,
        &files,
        effective.git_lfs_enabled(),
    )?;
    let file_breakdown = runtime_artifact.scan.file_breakdown(&files);
    emit_runtime_artifact_file_breakdown(json, &file_breakdown, request.build_logs);

    let functions =
        super::build_functions_payload(effective.config(), project_dir, json, args.force_rules)
            .await?;

    Ok(DeployPlan {
        artifact: ArtifactPlan {
            build: build_artifact,
            runtime: runtime_artifact,
            root: artifact_root,
            files: artifact_files,
            file_breakdown,
        },
        compute,
        build_command,
        build_skipped: args.skip_build,
        production,
        manifest_raw,
        manifest_source: deployment_manifest_source,
        files,
        functions,
        has_compute_layer,
        health_check,
        warnings,
        retained_platform_output: request.platform_runner && !build_executed && !install.executed,
    })
}

fn emit_runtime_artifact_file_breakdown(
    json: bool,
    breakdown: &RuntimeArtifactFileBreakdown,
    build_logs: Option<&super::BuildLogEmitter>,
) {
    let categories = breakdown
        .categories()
        .map(|(label, count)| format!("{label}: {count}"))
        .collect::<Vec<_>>();
    let summary = format!(
        "Runtime artifact files: {}; total: {}",
        categories.join(", "),
        breakdown.total
    );
    if json {
        output::log_info_structured(
            output::Phase::Deploy.as_str(),
            &summary,
            &serde_json::json!({ "runtimeArtifactFiles": breakdown }),
        );
    } else {
        output::status(false, "~", &summary, output::Phase::Deploy);
    }
    if let Some(build_logs) = build_logs {
        build_logs.info(super::BuildLogPhase::Detect, &summary);
    }
    if breakdown.includes_installed_dependencies() {
        const DEPENDENCY_EXPLANATION: &str = "PROCESS runtime includes installed dependencies because the application entry resolves packages at runtime; Output Directory only selects the build output.";
        output::status(json, "~", DEPENDENCY_EXPLANATION, output::Phase::Deploy);
        if let Some(build_logs) = build_logs {
            build_logs.info(super::BuildLogPhase::Detect, DEPENDENCY_EXPLANATION);
        }
    }
}

pub(super) fn contextualize_missing_build_output(
    error: anyhow::Error,
    build_command: Option<&str>,
    build_skipped: bool,
) -> anyhow::Error {
    let is_missing_output = error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<output::CodedError>())
        .any(|coded| coded.code == "MISSING_BUILD_OUTPUT");
    if !is_missing_output {
        return error;
    }

    let guidance = if build_skipped {
        "Build execution was skipped, but no prebuilt deployment output was found. \
         Run the build first or deploy again without `--skip-build`."
    } else if build_command.is_none() {
        "No build command was configured or detected, and no prebuilt deployment output was found. \
         Add a package build script, pass `--build-command`, or set `[build].command` in onreza.toml."
    } else {
        return error;
    };

    output::coded_error("MISSING_BUILD_OUTPUT", format!("{guidance}\n\n{error}"))
}

fn artifact_root_scope(runtime_root: &Path, project_dir: &Path) -> ArtifactRootScope {
    let runtime_root = runtime_root
        .canonicalize()
        .unwrap_or_else(|_| runtime_root.to_path_buf());
    let project_dir = project_dir
        .canonicalize()
        .unwrap_or_else(|_| project_dir.to_path_buf());
    if runtime_root == project_dir {
        ArtifactRootScope::ProjectRoot
    } else {
        ArtifactRootScope::BuildOutput
    }
}
