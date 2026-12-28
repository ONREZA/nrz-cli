//! Project configuration from `onreza.toml`.

#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod env_decl_tests;
mod explain;
#[cfg(test)]
mod explain_tests;
#[cfg(test)]
mod serving_mode_tests;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

// ── Health check path configuration ─────────────────────────

/// Health check path configuration for PROCESS deployments.
///
/// - `Http(path)` — HTTP GET check at the given path (e.g. `/health`)
/// - `Tcp` — explicit opt-out from HTTP health checks (TCP port check only)
#[derive(Debug, Clone, PartialEq)]
pub enum HealthCheckPathConfig {
    /// HTTP health check at the given path.
    Http(String),
    /// Explicit TCP-only mode (user set `false` in config).
    Tcp,
}

impl Serialize for HealthCheckPathConfig {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Http(path) => serializer.serialize_str(path),
            Self::Tcp => serializer.serialize_bool(false),
        }
    }
}

impl<'de> Deserialize<'de> for HealthCheckPathConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct HcVisitor;

        impl<'de> Visitor<'de> for HcVisitor {
            type Value = HealthCheckPathConfig;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(r#"a string path like "/health" or false for TCP-only"#)
            }

            fn visit_bool<E: de::Error>(self, v: bool) -> Result<HealthCheckPathConfig, E> {
                if v {
                    Err(de::Error::custom(
                        "health_check_path: true is not valid, use a path string or false",
                    ))
                } else {
                    Ok(HealthCheckPathConfig::Tcp)
                }
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<HealthCheckPathConfig, E> {
                Ok(HealthCheckPathConfig::Http(v.to_string()))
            }
        }

        deserializer.deserialize_any(HcVisitor)
    }
}

/// Top-level config loaded from `onreza.toml`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ProjectConfig {
    pub services: Option<Vec<AuthoredComputeEndpoint>>,
    pub project: ProjectSection,
    pub dev: DevSection,
    pub build: BuildSection,
    pub deploy: DeploySection,
    pub db: DbSection,
    /// Environment variable declarations: `[env]` section.
    pub env: EnvSection,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredComputeEndpoint {
    pub name: String,
    pub exposure: String,
    #[serde(default)]
    pub ports: Vec<nrz_source_bundle::ComputePort>,
    pub readiness: Option<nrz_source_bundle::ComputeEndpointReadiness>,
    pub idle_timeout_seconds: Option<u32>,
    pub allow_concurrent_instances: Option<bool>,
    #[serde(default)]
    pub allow_from: Vec<AuthoredComputeCaller>,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredComputeCaller {
    pub service_id: Option<String>,
    pub layer_name: String,
}
impl AuthoredComputeEndpoint {
    pub fn resolve(&self, service_id: &str) -> anyhow::Result<nrz_source_bundle::ComputeNetwork> {
        let exposure = match self.exposure.as_str() {
            "public" => "PUBLIC",
            "private" => "PRIVATE",
            "none" => "NONE",
            _ => anyhow::bail!("endpoint exposure must be public, private or none"),
        };
        let network = nrz_source_bundle::ComputeNetwork {
            schema_version: nrz_source_bundle::COMPUTE_NETWORK_SCHEMA_VERSION.into(),
            exposure: exposure.into(),
            ports: self.ports.clone(),
            readiness: self.readiness.clone(),
            allow_from: self
                .allow_from
                .iter()
                .map(|caller| nrz_source_bundle::ComputeCaller {
                    service_id: caller
                        .service_id
                        .clone()
                        .unwrap_or_else(|| service_id.into()),
                    layer_name: caller.layer_name.clone(),
                })
                .collect(),
        };
        network.validate().map_err(anyhow::Error::msg)?;
        network
            .validate_sleep(self.idle_timeout_seconds)
            .map_err(anyhow::Error::msg)?;
        Ok(network)
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ProjectSection {
    pub id: Option<String>,
    pub name: Option<String>,
    pub workspace: Option<String>,
    pub framework: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DevSection {
    pub command: Option<String>,
    pub port: Option<u16>,
    pub host: Option<String>,

    pub data_dir: Option<String>,

    /// Named command profiles, defined as `[dev.aliases]` in onreza.toml.
    /// Run with `nrz dev --alias <name>`.
    pub aliases: HashMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BuildSection {
    #[serde(
        deserialize_with = "deserialize_build_toolchain",
        serialize_with = "serialize_build_toolchain"
    )]
    pub toolchain: Option<nrz_source_bundle::BuildToolchainFamily>,
    #[serde(
        deserialize_with = "nrz_source_bundle::python::deserialize_python_version_declaration"
    )]
    pub python_version: Option<String>,
    pub output_dirs: Option<Vec<String>>,
    pub command: Option<String>,
    pub install_command: Option<String>,
    #[serde(alias = "output_dir")]
    pub output_directory: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeploySection {
    /// Authored runtime hint, independent of the available compiler binding.
    #[serde(
        deserialize_with = "nrz_source_bundle::python::deserialize_python_version_declaration"
    )]
    pub python_version: Option<String>,
    /// Application launcher, independent of install/build commands.
    #[serde(serialize_with = "serialize_runtime_family")]
    pub runtime: Option<nrz_source_bundle::ApplicationRuntimeFamily>,
    /// Arguments after the application entry (not interpreter flags).
    pub args: Option<Vec<String>>,
    /// Python module run through an immutable deployment bootstrap.
    pub module: Option<String>,
    /// Python import string (module:callable) for the selected server.
    pub application: Option<String>,
    /// Production Python server profile: asgi/uvicorn or wsgi/gunicorn.
    pub server: Option<String>,
    /// Compute type override: "static", "process".
    pub compute: Option<String>,
    /// Explicit entry point for PROCESS deployments (e.g. "server.ts").
    #[serde(alias = "entrypoint")]
    pub entry: Option<String>,
    /// Health check path for PROCESS deployments.
    /// String → HTTP check at that path; `false` → TCP only; absent → autodetect.
    pub health_check_path: Option<HealthCheckPathConfig>,
    /// Monorepo app/workspace to deploy (name, directory basename, or path).
    pub app: Option<String>,
}

impl BuildSection {
    /// Resolve authored compiler selectors without framework detection.
    pub fn selected_toolchain_family(&self) -> Option<nrz_source_bundle::BuildToolchainFamily> {
        self.toolchain.or_else(|| {
            self.python_version
                .as_ref()
                .map(|_| nrz_source_bundle::BuildToolchainFamily::Python)
        })
    }
}

impl DeploySection {
    /// Explicit runtime wins; Python launch fields imply Python when absent.
    /// Validation still rejects fields incompatible with that explicit runtime.
    pub fn selected_runtime_family(&self) -> Option<nrz_source_bundle::ApplicationRuntimeFamily> {
        self.runtime.or_else(|| {
            (self.python_version.is_some()
                || self.module.is_some()
                || self.application.is_some()
                || self.server.is_some())
            .then_some(nrz_source_bundle::ApplicationRuntimeFamily::Python)
        })
    }
}

fn deserialize_build_toolchain<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<nrz_source_bundle::BuildToolchainFamily>, D::Error> {
    let value: Option<String> = Option::deserialize(deserializer)?;
    value
        .map(|value| {
            serde_json::from_value(serde_json::Value::String(value.to_ascii_uppercase()))
                .map_err(serde::de::Error::custom)
        })
        .transpose()
}

fn serialize_build_toolchain<S: serde::Serializer>(
    family: &Option<nrz_source_bundle::BuildToolchainFamily>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    family
        .map(|family| {
            serde_json::to_value(family)
                .expect("build toolchain family serializes")
                .as_str()
                .expect("family is a string")
                .to_ascii_lowercase()
        })
        .serialize(serializer)
}

fn serialize_runtime_family<S: serde::Serializer>(
    family: &Option<nrz_source_bundle::ApplicationRuntimeFamily>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use nrz_source_bundle::ApplicationRuntimeFamily;
    family
        .map(|family| match family {
            ApplicationRuntimeFamily::Bun => "bun",
            ApplicationRuntimeFamily::Node => "node",
            ApplicationRuntimeFamily::Python => "python",
            ApplicationRuntimeFamily::Executable => "executable",
        })
        .serialize(serializer)
}

/// Managed database (kaiki) configuration.
///
/// ```toml
/// [db]
/// database = "my-db"    # id or name — auto-resolved if omitted
/// branch = "dev"        # branch for nrz dev — main if omitted
/// ```
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DbSection {
    /// Database ID or name. If omitted, uses first auto-inject-enabled DB.
    pub database: Option<String>,
    /// Branch name for `nrz dev`. If omitted, uses main connection.
    pub branch: Option<String>,
}

// ── Environment variable declarations ───────────────────────

/// Visibility of an environment variable on the platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EnvVisibility {
    Plain,
    Sensitive,
}

impl EnvVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Sensitive => "sensitive",
        }
    }
}

impl fmt::Display for EnvVisibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Declaration of a single environment variable in `[env]`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EnvVarDecl {
    pub visibility: EnvVisibility,
    pub required: bool,
}

impl<'de> Deserialize<'de> for EnvVarDecl {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct EnvVarDeclVisitor;

        impl<'de> Visitor<'de> for EnvVarDeclVisitor {
            type Value = EnvVarDecl;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(r#""sensitive", "plain", or { visibility = "...", required = ... }"#)
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<EnvVarDecl, E> {
                let visibility = EnvVisibility::deserialize(de::value::StrDeserializer::new(v))?;
                Ok(EnvVarDecl {
                    visibility,
                    required: true,
                })
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<EnvVarDecl, M::Error> {
                let mut visibility: Option<EnvVisibility> = None;
                let mut required: Option<bool> = None;

                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        "visibility" => {
                            visibility = Some(map.next_value::<EnvVisibility>()?);
                        }
                        "required" => {
                            required = Some(map.next_value()?);
                        }
                        other => {
                            let _: toml::Value = map.next_value()?;
                            return Err(de::Error::custom(format!(
                                "unknown field \"{other}\" in env var declaration"
                            )));
                        }
                    }
                }

                let visibility =
                    visibility.ok_or_else(|| de::Error::missing_field("visibility"))?;

                Ok(EnvVarDecl {
                    visibility,
                    required: required.unwrap_or(true),
                })
            }
        }

        deserializer.deserialize_any(EnvVarDeclVisitor)
    }
}

/// The `[env]` section: variable declarations.
///
/// ```toml
/// [env.declarations]
/// DATABASE_URL = "sensitive"
/// PUBLIC_API_URL = "plain"
/// OPTIONAL_VAR = { visibility = "plain", required = false }
/// ```
#[derive(Debug, Default, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct EnvSection {
    /// Variable declarations keyed by name.
    pub declarations: HashMap<String, EnvVarDecl>,
}

// ── Accessor methods with defaults ──────────────────────────

impl ProjectConfig {
    pub fn merge_child(&self, child: ProjectConfig) -> ProjectConfig {
        let mut parent = self.clone();
        let parent_runtime = parent.deploy.selected_runtime_family();
        let child_runtime = child.deploy.selected_runtime_family();
        let parent_static = parent
            .deploy
            .compute
            .as_deref()
            .is_some_and(|compute| compute.eq_ignore_ascii_case("static"));
        let child_static = child
            .deploy
            .compute
            .as_deref()
            .is_some_and(|compute| compute.eq_ignore_ascii_case("static"));
        let child_process = child
            .deploy
            .compute
            .as_deref()
            .is_some_and(|compute| compute.eq_ignore_ascii_case("process"));
        let child_process_declaration = child_process
            || child_runtime.is_some()
            || child.deploy.entry.is_some()
            || child.deploy.args.is_some();
        if child_static
            || parent_static && child_process_declaration
            || child_runtime.is_some() && child_runtime != parent_runtime
        {
            // A new serving mode or runtime family owns a fresh launch namespace.
            // Preserve authored child fields so invalid combinations still fail.
            parent.deploy.runtime = None;
            parent.deploy.entry = None;
            parent.deploy.args = None;
            parent.deploy.python_version = None;
            parent.deploy.module = None;
            parent.deploy.application = None;
            parent.deploy.server = None;
        }
        if parent_static && child_process_declaration {
            parent.deploy.compute = None;
        }
        if child_runtime
            .is_none_or(|family| family == nrz_source_bundle::ApplicationRuntimeFamily::Python)
        {
            // An explicit child launch mode replaces competing parent defaults.
            // Keep every authored child field so invalid combinations still fail.
            if child.deploy.entry.is_some() || child.deploy.module.is_some() {
                parent.deploy.application = None;
                parent.deploy.server = None;
            }
            if child.deploy.entry.is_some()
                || child.deploy.application.is_some()
                || child.deploy.server.is_some()
            {
                parent.deploy.module = None;
            }
            if child.deploy.module.is_some()
                || child.deploy.application.is_some()
                || child.deploy.server.is_some()
            {
                parent.deploy.entry = None;
            }
        }

        let mut aliases = parent.dev.aliases;
        aliases.extend(child.dev.aliases);

        let mut declarations = parent.env.declarations;
        declarations.extend(child.env.declarations);

        ProjectConfig {
            services: child.services.or(parent.services),
            project: ProjectSection {
                id: merge_project_string(child.project.id, parent.project.id),
                name: merge_project_string(child.project.name, parent.project.name),
                workspace: merge_project_string(child.project.workspace, parent.project.workspace),
                framework: merge_project_string(child.project.framework, parent.project.framework),
            },
            dev: DevSection {
                command: child.dev.command.or(parent.dev.command),
                port: child.dev.port.or(parent.dev.port),
                host: child.dev.host.or(parent.dev.host),
                data_dir: child.dev.data_dir.or(parent.dev.data_dir),
                aliases,
            },
            build: BuildSection {
                toolchain: child
                    .build
                    .selected_toolchain_family()
                    .or(parent.build.toolchain),
                python_version: if child
                    .build
                    .toolchain
                    .is_some_and(|family| family != nrz_source_bundle::BuildToolchainFamily::Python)
                {
                    child.build.python_version
                } else {
                    child.build.python_version.or(parent.build.python_version)
                },
                output_dirs: child.build.output_dirs.or(parent.build.output_dirs),
                command: child.build.command.or(parent.build.command),
                install_command: child.build.install_command.or(parent.build.install_command),
                output_directory: child
                    .build
                    .output_directory
                    .or(parent.build.output_directory),
            },
            deploy: DeploySection {
                python_version: child.deploy.python_version.or(parent.deploy.python_version),
                runtime: child.deploy.runtime.or(parent.deploy.runtime),
                args: child.deploy.args.or(parent.deploy.args),
                module: child.deploy.module.or(parent.deploy.module),
                application: child.deploy.application.or(parent.deploy.application),
                server: child.deploy.server.or(parent.deploy.server),
                compute: child.deploy.compute.or(parent.deploy.compute),
                entry: child.deploy.entry.or(parent.deploy.entry),
                health_check_path: child
                    .deploy
                    .health_check_path
                    .or(parent.deploy.health_check_path),
                app: child.deploy.app.or(parent.deploy.app),
            },
            db: DbSection {
                database: child.db.database.or(parent.db.database),
                branch: child.db.branch.or(parent.db.branch),
            },
            env: EnvSection { declarations },
        }
    }

    pub fn merge_child_for_selected_app(
        &self,
        child: ProjectConfig,
        selected_app: &str,
    ) -> ProjectConfig {
        let mut merged = self.merge_child(child);
        merged.deploy.app = Some(selected_app.to_string());
        merged
    }

    pub fn dev_alias_command(&self, name: &str) -> Option<&str> {
        self.dev.aliases.get(name).map(|s| s.as_str())
    }

    pub fn dev_port(&self) -> u16 {
        self.dev.port.unwrap_or(4321)
    }

    pub fn dev_host(&self) -> &str {
        self.dev.host.as_deref().unwrap_or("127.0.0.1")
    }

    pub fn data_dir_relative(&self) -> &str {
        self.dev.data_dir.as_deref().unwrap_or(".onreza/data")
    }

    pub fn data_dir_path(&self, project_dir: &Path) -> PathBuf {
        project_dir.join(self.data_dir_relative())
    }

    pub fn db_database(&self) -> Option<&str> {
        self.db.database.as_deref()
    }

    pub fn db_branch(&self) -> Option<&str> {
        self.db.branch.as_deref()
    }

    pub fn output_dirs(&self) -> Vec<&str> {
        match &self.build.output_dirs {
            Some(dirs) => dirs.iter().map(|s| s.as_str()).collect(),
            None => vec![
                "dist",
                ".output",
                "build",
                "out",
                "_site",
                "www",
                ".vitepress/dist",
            ],
        }
    }

    pub fn build_command(&self) -> Option<&str> {
        self.build.command.as_deref()
    }

    pub fn install_command(&self) -> Option<&str> {
        self.build.install_command.as_deref()
    }

    pub fn output_directory(&self) -> Option<&str> {
        self.build.output_directory.as_deref()
    }

    pub fn deploy_compute(&self) -> Option<&str> {
        self.deploy.compute.as_deref()
    }

    pub fn deploy_entry(&self) -> Option<&str> {
        self.deploy.entry.as_deref()
    }

    pub fn deploy_app(&self) -> Option<&str> {
        self.deploy.app.as_deref()
    }

    pub fn health_check_path(&self) -> Option<&HealthCheckPathConfig> {
        self.deploy.health_check_path.as_ref()
    }

    /// Returns keys of all required env vars declared in `[env]`.
    pub fn required_env_vars(&self) -> Vec<&str> {
        self.env
            .declarations
            .iter()
            .filter(|(_, decl)| decl.required)
            .map(|(key, _)| key.as_str())
            .collect()
    }

    /// Returns the declared visibility for a key, if declared.
    pub fn env_visibility(&self, key: &str) -> Option<EnvVisibility> {
        self.env.declarations.get(key).map(|d| d.visibility)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BuildSettingSource {
    Preset,
    Detected,
    User,
}

impl BuildSettingSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preset => "PRESET",
            Self::Detected => "DETECTED",
            Self::User => "USER",
        }
    }

    pub fn is_user_explicit(self) -> bool {
        self == Self::User
    }

    pub fn is_authoritative_command_absence(self) -> bool {
        self == Self::User
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IgnoredBuildBehavior {
    Automatic,
    OnlyProduction,
    OnlyPreview,
    OnlyChanges,
    ChangesInFolder,
    Never,
    BashScript,
    NodeScript,
    Custom,
}

impl IgnoredBuildBehavior {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Automatic => "AUTOMATIC",
            Self::OnlyProduction => "ONLY_PRODUCTION",
            Self::OnlyPreview => "ONLY_PREVIEW",
            Self::OnlyChanges => "ONLY_CHANGES",
            Self::ChangesInFolder => "CHANGES_IN_FOLDER",
            Self::Never => "NEVER",
            Self::BashScript => "BASH_SCRIPT",
            Self::NodeScript => "NODE_SCRIPT",
            Self::Custom => "CUSTOM",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectBuildSettings {
    #[serde(default)]
    pub node_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_build_context: Option<nrz_source_bundle::SourceBuildContext>,
    pub framework_preset: Option<String>,
    pub root_directory: String,
    pub git_lfs_enabled: Option<bool>,
    pub package_manager: String,
    pub install_command: Option<String>,
    pub install_command_source: Option<BuildSettingSource>,
    pub build_command: Option<String>,
    pub build_command_source: Option<BuildSettingSource>,
    pub output_directory: Option<String>,
    pub output_directory_source: Option<BuildSettingSource>,
    pub ignored_build_behavior: Option<IgnoredBuildBehavior>,
    pub ignored_build_folder: Option<String>,
    pub ignored_build_command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAwareSetting {
    pub value: Option<String>,
    pub source: Option<BuildSettingSource>,
    pub origin: EffectiveSettingOrigin,
}

impl SourceAwareSetting {
    fn from_user(value: Option<String>) -> Option<Self> {
        value.map(|value| Self {
            value: normalize_optional_string(Some(value)),
            source: Some(BuildSettingSource::User),
            origin: EffectiveSettingOrigin::LocalConfig,
        })
    }

    fn from_server_command(
        value: Option<String>,
        source: Option<BuildSettingSource>,
    ) -> Option<Self> {
        let value = normalize_optional_string(value);

        match source {
            Some(BuildSettingSource::Preset | BuildSettingSource::Detected) => None,
            Some(source) => {
                if value.is_some() || source.is_authoritative_command_absence() {
                    Some(Self {
                        value,
                        source: Some(source),
                        origin: EffectiveSettingOrigin::ServerSettings,
                    })
                } else {
                    None
                }
            }
            None => value.map(|value| Self {
                value: Some(value),
                source: None,
                origin: EffectiveSettingOrigin::ServerSettings,
            }),
        }
    }

    fn from_platform_runner(
        value: Option<String>,
        source: Option<BuildSettingSource>,
    ) -> Option<Self> {
        let value = normalize_optional_string(value);
        if value.is_none() && source.is_none() {
            return None;
        }
        Some(Self {
            value,
            source,
            origin: EffectiveSettingOrigin::ServerSettings,
        })
    }

    fn from_server_output(
        value: Option<String>,
        source: Option<BuildSettingSource>,
    ) -> Option<Self> {
        normalize_optional_string(value).map(|value| Self {
            value: Some(value),
            source: Some(source.unwrap_or(BuildSettingSource::Preset)),
            origin: EffectiveSettingOrigin::ServerSettings,
        })
    }

    pub fn value(&self) -> Option<&str> {
        self.value.as_deref()
    }

    pub fn source_or_preset(&self) -> BuildSettingSource {
        self.source.unwrap_or(BuildSettingSource::Preset)
    }

    pub fn origin(&self) -> EffectiveSettingOrigin {
        self.origin
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectiveSettingOrigin {
    Cli,
    LocalConfig,
    ServerSettings,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveConfigValue {
    pub value: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveConfigList {
    pub values: Vec<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveConfigExplanation {
    pub project_dir: String,
    pub project_id: EffectiveConfigValue,
    pub framework: EffectiveConfigValue,
    pub install_command: EffectiveConfigValue,
    pub build_command: EffectiveConfigValue,
    pub output_directory: EffectiveConfigValue,
    pub output_dirs: EffectiveConfigList,
    pub build_toolchain: EffectiveConfigValue,
    pub build_python_version: EffectiveConfigValue,
    pub deploy_compute: EffectiveConfigValue,
    pub deploy_entry: EffectiveConfigValue,
    pub deploy_python_version: EffectiveConfigValue,
    pub deploy_app: EffectiveConfigValue,
}

#[derive(Debug, Clone)]
pub struct EffectiveProjectConfig {
    is_platform_runner: bool,
    node_version: Option<String>,
    source_build_context: Option<nrz_source_bundle::SourceBuildContext>,
    application_runtime_target: Option<String>,
    requested_source_build_context: Option<(nrz_source_bundle::SourceBuildContext, Option<String>)>,
    primary_runtime_rebuilt: bool,
    project_dir: PathBuf,
    config: ProjectConfig,
    project_id: Option<String>,
    project_id_source: Option<EffectiveSettingOrigin>,
    framework_override: Option<String>,
    framework_override_source: Option<EffectiveSettingOrigin>,
    deploy_app: Option<String>,
    deploy_app_source: Option<EffectiveSettingOrigin>,
    install_command: Option<SourceAwareSetting>,
    build_command: Option<SourceAwareSetting>,
    output_directory: Option<SourceAwareSetting>,
    git_lfs_enabled: Option<bool>,
}

impl EffectiveProjectConfig {
    pub fn from_project_config(project_dir: PathBuf, config: ProjectConfig) -> Self {
        let project_id = normalize_optional_string(config.project.id.clone());
        let project_id_source = project_id
            .as_ref()
            .map(|_| EffectiveSettingOrigin::LocalConfig);
        let framework_override =
            normalize_authoritative_framework(config.project.framework.as_deref())
                .map(str::to_string);
        let framework_override_source = framework_override
            .as_ref()
            .map(|_| EffectiveSettingOrigin::LocalConfig);
        let deploy_app = normalize_optional_string(config.deploy.app.clone());
        let deploy_app_source = deploy_app
            .as_ref()
            .map(|_| EffectiveSettingOrigin::LocalConfig);
        let install_command = SourceAwareSetting::from_user(config.build.install_command.clone());
        let build_command = SourceAwareSetting::from_user(config.build.command.clone());
        let output_directory = normalize_optional_string(config.build.output_directory.clone())
            .map(|value| SourceAwareSetting {
                value: Some(value),
                source: Some(BuildSettingSource::User),
                origin: EffectiveSettingOrigin::LocalConfig,
            });

        Self {
            is_platform_runner: false,
            node_version: None,
            source_build_context: None,
            application_runtime_target: None,
            requested_source_build_context: None,
            primary_runtime_rebuilt: false,
            project_dir,
            config,
            project_id,
            project_id_source,
            framework_override,
            framework_override_source,
            deploy_app,
            deploy_app_source,
            install_command,
            build_command,
            output_directory,
            git_lfs_enabled: None,
        }
    }

    pub fn load(project_dir: PathBuf) -> anyhow::Result<Self> {
        let config = load(&project_dir)?;
        Ok(Self::from_project_config(project_dir, config))
    }

    pub fn apply_project_id_override(&mut self, project_id: Option<&str>) -> anyhow::Result<()> {
        let Some(project_id) = project_id else {
            return Ok(());
        };
        let Some(project_id) = normalize_optional_string(Some(project_id.to_string())) else {
            anyhow::bail!("--project-id must not be empty");
        };

        self.project_id = Some(project_id);
        self.project_id_source = Some(EffectiveSettingOrigin::Cli);
        Ok(())
    }

    pub fn apply_deploy_app_cli_override(
        &mut self,
        deploy_app: Option<&str>,
    ) -> anyhow::Result<()> {
        let Some(deploy_app) = deploy_app else {
            return Ok(());
        };
        let Some(deploy_app) = normalize_optional_string(Some(deploy_app.to_string())) else {
            anyhow::bail!("--app must not be empty");
        };

        self.deploy_app = Some(deploy_app);
        self.deploy_app_source = Some(EffectiveSettingOrigin::Cli);
        Ok(())
    }

    pub fn apply_server_settings(&mut self, settings: Option<&ProjectBuildSettings>) {
        let Some(settings) = settings else {
            return;
        };
        self.node_version.clone_from(&settings.node_version);

        if self
            .framework_override_source
            .is_none_or(|source| source == EffectiveSettingOrigin::ServerSettings)
        {
            self.framework_override =
                normalize_authoritative_framework(settings.framework_preset.as_deref())
                    .map(str::to_owned);
            self.framework_override_source = self
                .framework_override
                .as_ref()
                .map(|_| EffectiveSettingOrigin::ServerSettings);
        }

        if self
            .install_command
            .as_ref()
            .is_none_or(|setting| setting.origin == EffectiveSettingOrigin::ServerSettings)
        {
            self.install_command = SourceAwareSetting::from_server_command(
                settings.install_command.clone(),
                settings.install_command_source,
            );
        }

        if self
            .build_command
            .as_ref()
            .is_none_or(|setting| setting.origin == EffectiveSettingOrigin::ServerSettings)
        {
            self.build_command = SourceAwareSetting::from_server_command(
                settings.build_command.clone(),
                settings.build_command_source,
            );
        }

        if self
            .output_directory
            .as_ref()
            .is_none_or(|setting| setting.origin == EffectiveSettingOrigin::ServerSettings)
        {
            self.output_directory = SourceAwareSetting::from_server_output(
                settings.output_directory.clone(),
                settings.output_directory_source,
            );
        }

        self.git_lfs_enabled = settings.git_lfs_enabled;
    }

    pub fn apply_platform_runner_settings(&mut self, settings: &ProjectBuildSettings) {
        self.is_platform_runner = true;
        self.application_runtime_target = None;
        self.primary_runtime_rebuilt = false;
        self.requested_source_build_context = settings
            .source_build_context
            .clone()
            .map(|context| (context, settings.node_version.clone()));
        self.node_version.clone_from(&settings.node_version);
        self.source_build_context
            .clone_from(&settings.source_build_context);
        self.framework_override =
            normalize_authoritative_framework(settings.framework_preset.as_deref())
                .map(str::to_string);
        self.framework_override_source = self
            .framework_override
            .as_ref()
            .map(|_| EffectiveSettingOrigin::ServerSettings);
        self.install_command = SourceAwareSetting::from_platform_runner(
            settings.install_command.clone(),
            settings.install_command_source,
        );
        self.build_command = SourceAwareSetting::from_platform_runner(
            settings.build_command.clone(),
            settings.build_command_source,
        );
        let output_directory = SourceAwareSetting::from_platform_runner(
            settings.output_directory.clone(),
            settings.output_directory_source,
        );
        // Matching frozen defaults must not erase the authority of the source's authored output.
        let matches_authored_output = matches!(
            (&self.output_directory, &output_directory),
            (Some(authored), Some(frozen))
                if authored.origin == EffectiveSettingOrigin::LocalConfig
                    && authored.source == Some(BuildSettingSource::User)
                    && authored.value.is_some()
                    && frozen.source == Some(BuildSettingSource::Preset)
                    && authored.value == frozen.value
        );
        if !matches_authored_output {
            self.output_directory = output_directory;
        }
        self.git_lfs_enabled = settings.git_lfs_enabled;
    }

    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    pub fn node_version(&self) -> Option<&str> {
        self.node_version.as_deref()
    }

    pub fn bind_admitted_node_version(&mut self, node_version: &str) -> anyhow::Result<()> {
        nrz_source_bundle::validate_runtime_version_declaration(node_version)
            .map_err(anyhow::Error::msg)?;
        self.node_version = Some(node_version.to_string());
        Ok(())
    }

    pub fn platform_source_build_context(&self) -> Option<&nrz_source_bundle::SourceBuildContext> {
        self.source_build_context.as_ref()
    }

    pub fn is_platform_runner(&self) -> bool {
        self.is_platform_runner
    }

    pub fn bind_resolved_platform_context(
        &mut self,
        context: nrz_source_bundle::SourceBuildContext,
        application_target: Option<String>,
        node_version: Option<String>,
    ) {
        if self.requested_source_build_context.is_none() {
            self.requested_source_build_context = self
                .source_build_context
                .clone()
                .map(|context| (context, self.node_version.clone()));
        }
        self.source_build_context = Some(context);
        self.application_runtime_target = application_target;
        self.node_version = node_version;
    }

    pub fn requested_source_build_context(&self) -> Option<&nrz_source_bundle::SourceBuildContext> {
        self.requested_source_build_context
            .as_ref()
            .map(|(context, _)| context)
    }

    pub fn requested_node_version(&self) -> Option<&str> {
        self.requested_source_build_context
            .as_ref()
            .and_then(|(_, node)| node.as_deref())
    }

    pub fn application_runtime_target(&self) -> Option<&str> {
        self.application_runtime_target.as_deref()
    }

    pub fn bind_application_runtime_target(&mut self, target: Option<String>) {
        self.application_runtime_target = target;
    }

    pub fn mark_primary_runtime_rebuilt(&mut self) {
        self.primary_runtime_rebuilt = true;
    }

    pub fn primary_runtime_rebuilt(&self) -> bool {
        self.primary_runtime_rebuilt
    }

    pub fn config(&self) -> &ProjectConfig {
        &self.config
    }

    pub fn framework_override(&self) -> Option<&str> {
        self.framework_override.as_deref()
    }

    pub fn install_command(&self) -> Option<&SourceAwareSetting> {
        self.install_command.as_ref()
    }

    pub fn build_command(&self) -> Option<&SourceAwareSetting> {
        self.build_command.as_ref()
    }

    pub fn output_directory(&self) -> Option<&SourceAwareSetting> {
        self.output_directory.as_ref()
    }

    pub fn output_dirs(&self) -> Vec<&str> {
        self.config.output_dirs()
    }

    pub fn deploy_compute(&self) -> Option<&str> {
        self.config.deploy_compute()
    }

    pub fn deploy_entry(&self) -> Option<&str> {
        self.config.deploy_entry()
    }

    pub fn deploy_app(&self) -> Option<&str> {
        self.deploy_app.as_deref()
    }

    pub fn project_id(&self) -> Option<&str> {
        self.project_id.as_deref()
    }

    pub fn git_lfs_enabled(&self) -> bool {
        self.git_lfs_enabled.unwrap_or(false)
    }
}

fn merge_project_string(child: Option<String>, parent: Option<String>) -> Option<String> {
    normalize_optional_string(child).or_else(|| normalize_optional_string(parent))
}

fn normalize_optional_string(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub fn normalize_authoritative_framework(framework: Option<&str>) -> Option<&str> {
    let framework = framework?.trim();
    if framework.is_empty() || framework.eq_ignore_ascii_case("other") {
        return None;
    }
    Some(framework)
}

// ── Load / Save ─────────────────────────────────────────────

const CONFIG_FILENAME: &str = "onreza.toml";

/// Load `onreza.toml` from project directory. Returns `Default` if file not found.
pub fn load(project_dir: &Path) -> anyhow::Result<ProjectConfig> {
    let path = project_dir.join(CONFIG_FILENAME);
    match std::fs::read_to_string(&path) {
        Ok(content) => {
            let config: ProjectConfig = toml::from_str(&content)
                .with_context(|| format!("failed to parse {}", path.display()))?;
            // Validate [deploy] entry: must be non-empty relative path
            if let Some(ref entry) = config.deploy.entry {
                let trimmed = entry.trim();
                if trimmed.is_empty() {
                    anyhow::bail!("[deploy] entry must not be empty");
                }
                if looks_like_shell_command(trimmed) {
                    anyhow::bail!(
                        "[deploy] entry must be a relative file path inside the build output, not a shell command. Use entry = \"index.js\" instead of \"{entry}\"."
                    );
                }
                if trimmed.starts_with('/') {
                    anyhow::bail!("[deploy] entry must be a relative path, got: \"{entry}\"");
                }
                if trimmed.contains("..") {
                    anyhow::bail!("[deploy] entry must not contain \"..\", got: \"{entry}\"");
                }
            }
            // Validate [deploy] health_check_path
            if let Some(HealthCheckPathConfig::Http(ref path)) = config.deploy.health_check_path {
                if !path.starts_with('/') {
                    anyhow::bail!(
                        "[deploy] health_check_path must start with '/', got: \"{path}\""
                    );
                }
                if path.contains("..") {
                    anyhow::bail!(
                        "[deploy] health_check_path must not contain '..', got: \"{path}\""
                    );
                }
                if path.contains('?') || path.contains('#') {
                    anyhow::bail!(
                        "[deploy] health_check_path must not contain query or fragment, got: \"{path}\""
                    );
                }
            }
            // Validate env var names: must match ^[A-Z][A-Z0-9_]*$
            for key in config.env.declarations.keys() {
                let valid = !key.is_empty()
                    && key.as_bytes()[0].is_ascii_uppercase()
                    && key
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
                if !valid {
                    anyhow::bail!(
                        "invalid env var name \"{}\" in [env.declarations]: \
                         must be UPPER_SNAKE_CASE (start with A-Z, contain only A-Z, 0-9, _)",
                        key
                    );
                }
            }
            // Validate [db] section
            if let Some(ref db) = config.db.database
                && db.trim().is_empty()
            {
                anyhow::bail!("[db] database must not be empty");
            }
            if let Some(ref branch) = config.db.branch
                && branch.trim().is_empty()
            {
                anyhow::bail!("[db] branch must not be empty");
            }
            Ok(config)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ProjectConfig::default()),
        Err(e) => Err(anyhow::anyhow!("failed to read {}: {e}", path.display())),
    }
}

fn looks_like_shell_command(entry: &str) -> bool {
    let mut words = entry.split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    words.next().is_some()
        && matches!(
            first,
            "node" | "bun" | "deno" | "tsx" | "ts-node" | "npm" | "pnpm" | "yarn" | "npx"
        )
}

/// Generate a template `onreza.toml` with commented-out defaults.
///
/// If `project_id` is `None`, the template is created without a project ID
/// (local-only scaffold before platform linking).
pub fn generate_template(
    project_id: Option<&str>,
    project_name: Option<&str>,
    workspace_slug: Option<&str>,
) -> String {
    let mut project_lines = String::from(
        "#:schema https://docs.onreza.ru/schemas/onreza-project-v1.schema.json\n\n[project]\n",
    );
    if let Some(id) = project_id {
        let id = escape_toml_value(id);
        project_lines.push_str(&format!("id = \"{id}\"\n"));
    } else {
        project_lines.push_str("# id = \"\"\n");
    }
    if let Some(name) = project_name {
        let name = escape_toml_value(name);
        project_lines.push_str(&format!("name = \"{name}\"\n"));
    } else {
        project_lines.push_str("# name = \"\"\n");
    }
    if let Some(ws) = workspace_slug {
        let ws = escape_toml_value(ws);
        project_lines.push_str(&format!("workspace = \"{ws}\"\n"));
    }

    format!(
        r#"{project_lines}
# [dev]
# command = ""
# port = 4321
# host = "127.0.0.1"

# data_dir = ".onreza/data"

# [dev.aliases]
# network = "npm run dev -- --host 0.0.0.0"
# staging = "npm run dev -- --host 0.0.0.0 --port 3001"

# [build]
# install_command = "npm install"
# command = "npm run build"
# output_directory = "dist"
# output_dirs = ["dist", ".output", "build", "out", "_site", "www", ".vitepress/dist"]

# [deploy]
# compute = "static"    # "static" or "process"
# entry = "server.ts"   # entry point for PROCESS deployments
# health_check_path = "/health"  # HTTP health check path, or false for TCP only

# [db]
# database = ""          # managed database id or name (auto-resolved if omitted)
# branch = ""            # branch for nrz dev (main if omitted)

# [env.declarations]
# DATABASE_URL = "sensitive"
# PUBLIC_API_URL = "plain"
# OPTIONAL_VAR = {{ visibility = "plain", required = false }}
"#
    )
}

/// Create or update `onreza.toml`.
///
/// If the file exists, update `[project]` fields in-place preserving other content.
/// If the file doesn't exist, generate from template.
pub fn save_or_update(
    project_dir: &Path,
    project_id: &str,
    project_name: Option<&str>,
    workspace_slug: Option<&str>,
) -> anyhow::Result<()> {
    let path = project_dir.join(CONFIG_FILENAME);

    if path.exists() {
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;

        let config: ProjectConfig = toml::from_str(&content)
            .with_context(|| format!("failed to parse {}", path.display()))?;

        let id_matches = config.project.id.as_deref() == Some(project_id);
        let name_matches = project_name.is_none() || config.project.name.as_deref() == project_name;
        let ws_matches =
            workspace_slug.is_none() || config.project.workspace.as_deref() == workspace_slug;

        if id_matches && name_matches && ws_matches {
            return Ok(());
        }

        // Update fields in-place preserving comments and formatting
        let updated =
            update_project_fields_in_toml(&content, project_id, project_name, workspace_slug);
        std::fs::write(&path, updated)
            .with_context(|| format!("failed to write {}", path.display()))?;
    } else {
        let content = generate_template(Some(project_id), project_name, workspace_slug);
        std::fs::write(&path, content)
            .with_context(|| format!("failed to write {}", path.display()))?;
    }

    Ok(())
}

/// Save detected framework slug to `onreza.toml` `[project]` section.
///
/// If the file exists, updates `framework` field in-place.
/// If not, does nothing (scaffold must exist first).
pub fn save_framework(project_dir: &Path, framework: &str) -> anyhow::Result<bool> {
    let path = project_dir.join(CONFIG_FILENAME);
    if !path.exists() {
        return Ok(false);
    }

    let content = std::fs::read_to_string(&path)
        .with_context(|| format!("failed to read {}", path.display()))?;

    let config: ProjectConfig =
        toml::from_str(&content).with_context(|| format!("failed to parse {}", path.display()))?;

    if config.project.framework.as_deref() == Some(framework) {
        return Ok(true);
    }

    let updated = update_single_field_in_toml(&content, "framework", framework);
    std::fs::write(&path, updated)
        .with_context(|| format!("failed to write {}", path.display()))?;

    Ok(true)
}

/// Update a single field in the `[project]` section in-place.
fn update_single_field_in_toml(content: &str, key: &str, value: &str) -> String {
    let escaped = escape_toml_value(value);
    let mut result = String::new();
    let mut in_project_section = false;
    let mut field_replaced = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with('[') && !trimmed.starts_with("[[") {
            if in_project_section && !field_replaced {
                result.push_str(&format!("{key} = \"{escaped}\"\n"));
                field_replaced = true;
            }
            in_project_section = trimmed == "[project]";
        }

        if in_project_section
            && !field_replaced
            && let Some(replaced) = try_replace_field(trimmed, key, &escaped)
        {
            result.push_str(&replaced);
            result.push('\n');
            field_replaced = true;
            continue;
        }

        result.push_str(line);
        result.push('\n');
    }

    if in_project_section && !field_replaced {
        result.push_str(&format!("{key} = \"{escaped}\"\n"));
    }

    result
}

/// Resolve project ID from explicit flag, config, or fail.
pub fn resolve_project_id(
    explicit: Option<&str>,
    config: &ProjectConfig,
) -> anyhow::Result<String> {
    if let Some(id) = explicit {
        let id = id.trim();
        if id.is_empty() {
            anyhow::bail!("--project-id requires a non-empty project ID");
        }
        return Ok(id.to_string());
    }

    if let Some(id) = &config.project.id
        && !id.trim().is_empty()
    {
        return Ok(id.trim().to_string());
    }

    anyhow::bail!(
        "no project specified. Use --project-id, set [project] id in onreza.toml, or run `nrz link` first."
    );
}

/// Update `[project]` fields in-place, preserving the rest of the file content
/// including comments.
fn update_project_fields_in_toml(
    content: &str,
    new_id: &str,
    new_name: Option<&str>,
    new_workspace: Option<&str>,
) -> String {
    let escaped_id = escape_toml_value(new_id);
    let escaped_name = new_name.map(escape_toml_value);
    let escaped_ws = new_workspace.map(escape_toml_value);

    let mut result = String::new();
    let mut in_project_section = false;
    let mut id_replaced = false;
    let mut name_replaced = false;
    let mut workspace_replaced = false;

    for line in content.lines() {
        let trimmed = line.trim();

        // Detect section headers
        if trimmed.starts_with('[') && !trimmed.starts_with("[[") {
            // Before leaving [project] section, insert any missing fields
            if in_project_section {
                if !id_replaced {
                    result.push_str(&format!("id = \"{escaped_id}\"\n"));
                    id_replaced = true;
                }
                if !name_replaced && let Some(ref name) = escaped_name {
                    result.push_str(&format!("name = \"{name}\"\n"));
                    name_replaced = true;
                }
                if !workspace_replaced && let Some(ref ws) = escaped_ws {
                    result.push_str(&format!("workspace = \"{ws}\"\n"));
                    workspace_replaced = true;
                }
            }
            in_project_section = trimmed == "[project]";
        }

        if in_project_section {
            if let Some(replaced) = try_replace_field(trimmed, "id", &escaped_id)
                && !id_replaced
            {
                result.push_str(&replaced);
                result.push('\n');
                id_replaced = true;
                continue;
            }
            if let Some(ref name) = escaped_name
                && let Some(replaced) = try_replace_field(trimmed, "name", name)
                && !name_replaced
            {
                result.push_str(&replaced);
                result.push('\n');
                name_replaced = true;
                continue;
            }
            if let Some(ref ws) = escaped_ws
                && let Some(replaced) = try_replace_field(trimmed, "workspace", ws)
                && !workspace_replaced
            {
                result.push_str(&replaced);
                result.push('\n');
                workspace_replaced = true;
                continue;
            }
        }

        result.push_str(line);
        result.push('\n');
    }

    // Handle end-of-file: if still in [project] section, insert missing fields
    if in_project_section {
        if !id_replaced {
            result.push_str(&format!("id = \"{escaped_id}\"\n"));
            id_replaced = true;
        }
        if !name_replaced && let Some(ref name) = escaped_name {
            result.push_str(&format!("name = \"{name}\"\n"));
        }
        if !workspace_replaced && let Some(ref ws) = escaped_ws {
            result.push_str(&format!("workspace = \"{ws}\"\n"));
        }
    }

    // If we never found [project] section
    if !id_replaced {
        let has_project_section = result.lines().any(|l| l.trim() == "[project]");
        if !has_project_section {
            let mut header = format!("[project]\nid = \"{escaped_id}\"\n");
            if let Some(ref name) = escaped_name {
                header.push_str(&format!("name = \"{name}\"\n"));
            }
            if let Some(ref ws) = escaped_ws {
                header.push_str(&format!("workspace = \"{ws}\"\n"));
            }
            header.push('\n');
            return format!("{header}{result}");
        }
        let mut final_result = String::new();
        for line in result.lines() {
            final_result.push_str(line);
            final_result.push('\n');
            if line.trim() == "[project]" {
                final_result.push_str(&format!("id = \"{escaped_id}\"\n"));
                if let Some(ref name) = escaped_name {
                    final_result.push_str(&format!("name = \"{name}\"\n"));
                }
                if let Some(ref ws) = escaped_ws {
                    final_result.push_str(&format!("workspace = \"{ws}\"\n"));
                }
            }
        }
        return final_result;
    }

    result
}

/// Try to match and replace a `key = "..."` or `# key = "..."` line.
/// Returns `Some(replacement)` if matched (handles both active and commented-out lines).
fn try_replace_field(trimmed: &str, key: &str, value: &str) -> Option<String> {
    // Strip leading `# ` for commented-out lines
    let effective = trimmed
        .strip_prefix('#')
        .map(|s| s.trim_start())
        .unwrap_or(trimmed);

    if !effective.starts_with(key) {
        return None;
    }
    let rest = effective.strip_prefix(key)?;
    let rest = rest.trim_start();
    if rest.starts_with('=') {
        Some(format!("{key} = \"{value}\""))
    } else {
        None
    }
}

/// Escape a string value for safe TOML insertion.
fn escape_toml_value(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}
