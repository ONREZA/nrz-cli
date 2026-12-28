use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "source_bundle_v1_test_support.rs"]
mod archive;
#[cfg(test)]
use archive::write_source_bundle;
#[cfg(test)]
pub(crate) use archive::{
    SourceBundlePlan, build_source_bundle_plan, build_source_bundle_plan_with_root,
    build_source_bundle_plan_with_scan,
};

#[cfg(test)]
#[path = "source_bundle_v1_tests.rs"]
mod tests;

use crate::artifact::{FileEntry, RuntimeArtifactScan};
use crate::build::manifest::{LayerTarget, Manifest};
use crate::deploy::hash::sha256_hex;
#[cfg(test)]
use crate::deploy::hash_open_file_streaming;
use nrz_runtime_artifact::ArtifactRoot;

pub(crate) const SOURCE_BUNDLE_SCHEMA_VERSION: &str = "SOURCE_BUNDLE_V1.0";
const SOURCE_BUNDLE_METADATA_DIR: &str = ".__onreza";
const SOURCE_BUNDLE_METADATA_PREFIX: &str = ".__onreza/";
pub(crate) const SOURCE_BUNDLE_LINK_TARGET_MAX_CHARACTERS: usize = 512;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RuntimeReadinessContract<'a> {
    Tcp,
    Http(&'a str),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceLogicalManifest {
    pub(crate) schema_version: String,
    pub(crate) capabilities: Vec<String>,
    pub(crate) files: Vec<SourceLogicalManifestFile>,
    pub(crate) layers: Vec<SourceLogicalManifestLayer>,
    pub(crate) routes: Vec<SourceLogicalManifestRoute>,
    pub(crate) entrypoints: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceLogicalManifestFile {
    pub(crate) path: String,
    pub(crate) sha256: String,
    pub(crate) size: u64,
    #[serde(rename = "entryType", skip_serializing_if = "Option::is_none")]
    pub(crate) entry_type: Option<SourceLogicalManifestEntryType>,
    #[serde(rename = "linkTarget", skip_serializing_if = "Option::is_none")]
    pub(crate) link_target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) content_type: Option<String>,
    pub(crate) role: SourceLogicalManifestFileRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) layer_name: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) executable: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SourceLogicalManifestEntryType {
    File,
    Symlink,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum SourceLogicalManifestFileRole {
    Static,
    Compute,
    Prerender,
    Dependency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuntimeDependencyPackaging {
    Embedded,
    TrustedMaterialization,
}

fn is_false(value: &bool) -> bool {
    !value
}

fn is_executable(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceLogicalManifestLayer {
    pub(crate) name: String,
    pub(crate) target: SourceLogicalManifestLayerTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) root_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) entrypoint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) runtime_config: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) enum SourceLogicalManifestLayerTarget {
    Static,
    Compute,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceLogicalManifestRoute {
    pub(crate) pattern: String,
    pub(crate) layer_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) priority: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) methods: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fallthrough_when: Option<Vec<crate::build::manifest::RouteFallthroughCondition>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) headers: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Debug, Clone)]
pub(super) struct SourceBundleEntry {
    pub(super) path: String,
    pub(super) size: u64,
    pub(super) sha256: String,
    pub(super) executable: bool,
    pub(super) kind: SourceBundleEntryKind,
}

#[derive(Debug, Clone)]
pub(super) enum SourceBundleEntryKind {
    File {
        source_path: PathBuf,
        root: ArtifactRoot,
    },
    Symlink {
        link_target: String,
        resolved_path: String,
    },
}

#[derive(Debug)]
struct SourceSymlinkTarget {
    link_target: String,
    resolved_path: String,
}

#[derive(Default)]
pub(crate) struct SourceRuntimeMetadata<'a> {
    pub(crate) readiness: Option<RuntimeReadinessContract<'a>>,
    pub(crate) runtime_policy_lineage: Option<(&'a str, &'a str)>,
}

#[derive(Clone, Copy)]
pub(super) enum SourceFileVerification {
    #[cfg(test)]
    Inventory,
    DuringCopy,
}

pub(super) fn prepare_source_bundle_inventory(
    root: &ArtifactRoot,
    manifest: &Manifest,
    files: &[FileEntry],
    scan: &RuntimeArtifactScan,
    dependency_packaging: RuntimeDependencyPackaging,
    metadata: SourceRuntimeMetadata<'_>,
    verification: SourceFileVerification,
) -> anyhow::Result<(Vec<SourceBundleEntry>, SourceLogicalManifest)> {
    let mut entries = source_entries_rooted(root, files, scan, verification)?;
    let mut native_files = HashMap::new();
    let has_native = manifest.layers.iter().any(|layer| {
        layer.target == LayerTarget::Compute
            && layer
                .runtime
                .as_ref()
                .and_then(|runtime| runtime.application_runtime.as_ref())
                .is_some_and(|intent| {
                    intent.family == nrz_source_bundle::ApplicationRuntimeFamily::Executable
                })
    });
    if has_native {
        for file in &entries {
            if let SourceBundleEntryKind::File { source_path, .. } = &file.kind {
                native_files.insert(
                    root.canonicalize(source_path)?,
                    (file.size, file.sha256.clone()),
                );
            }
        }
    }
    let mut native_closures = Vec::new();
    for layer in manifest
        .layers
        .iter()
        .filter(|layer| layer.target == LayerTarget::Compute)
    {
        let native = layer
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.application_runtime.as_ref())
            .is_some_and(|intent| {
                intent.family == nrz_source_bundle::ApplicationRuntimeFamily::Executable
            });
        if !native {
            continue;
        }
        let entry = layer
            .entry
            .as_deref()
            .context("native layer requires an entrypoint")?;
        let path = join_entrypoint(&normalize_layer_root(&layer.directory)?, entry)?;
        let file = entries
            .iter_mut()
            .find(|file| file.path == path)
            .context("native entry is absent from the deployment artifact")?;
        let SourceBundleEntryKind::File { source_path, .. } = &file.kind else {
            bail!("native entry must be a regular artifact file");
        };
        let (_, closure) =
            nrz_runtime_artifact::NativeExecutableRequirements::verify_rooted_artifact_closure(
                root,
                source_path,
                Path::new(&normalize_layer_root(&layer.directory)?),
                |path, bytes| {
                    let matches = native_files.get(path).is_some_and(|(size, hash)| {
                        *size == bytes.len() as u64 && *hash == sha256_hex(bytes)
                    });
                    if matches {
                        Ok(())
                    } else {
                        Err(nrz_runtime_artifact::RuntimeArtifactError::Invariant(
                            format!(
                                "native artifact changed during packaging or is not archived: {}",
                                path.display()
                            ),
                        ))
                    }
                },
            )?;
        native_closures.push((&layer.name, closure));
        // Artifact execution permission belongs to the declared native entry,
        // including publication from hosts without POSIX executable bits.
        file.executable = true;
    }
    let mut logical_manifest = build_logical_manifest(
        manifest,
        &entries,
        scan,
        dependency_packaging,
        metadata.readiness,
    )?;
    if let Some((layer_name, lineage)) = metadata.runtime_policy_lineage {
        let layer = logical_manifest
            .layers
            .iter_mut()
            .find(|layer| layer.name == layer_name)
            .context("runtime policy primary layer is missing")?;
        let config = layer
            .runtime_config
            .get_or_insert_with(|| serde_json::json!({}));
        config
            .as_object_mut()
            .context("runtime configuration is not an object")?
            .insert("runtimePolicyLineage".into(), serde_json::json!(lineage));
    }
    let mut native_owners = HashMap::new();
    for (layer, closure) in native_closures {
        for path in closure {
            let path = path
                .to_str()
                .context("native library path must be UTF-8")?
                .replace('\\', "/");
            if let Some(previous) = native_owners.insert(path.clone(), layer)
                && previous != layer
            {
                bail!(
                    "native library closure member '{path}' is claimed by multiple compute layers '{previous}' and '{layer}'"
                );
            }
        }
    }
    for (path, layer) in native_owners {
        let file = logical_manifest.files.iter_mut().find(|file| file.path == path)
            .with_context(|| format!("native library closure member '{path}' is not archived by its owning compute layer '{layer}'"))?;
        // SDK-verified closure membership can supply custody only for an
        // archived file without a matching source layer. The generic static
        // fallback is not authored custody; explicit layers, prerender files
        // and dependency materializations retain their existing ownership.
        if scan.source_layer_match(manifest, &path).is_none()
            && !scan.owns_as_dependency(&path)
            && file.role == SourceLogicalManifestFileRole::Static
        {
            file.role = SourceLogicalManifestFileRole::Compute;
            file.layer_name = Some(layer.clone());
        }
        if file.layer_name.as_deref() != Some(layer.as_str())
            || file.role != SourceLogicalManifestFileRole::Compute
        {
            bail!(
                "native library closure member '{path}' is not archived by its owning compute layer '{layer}'"
            );
        }
    }
    Ok((entries, logical_manifest))
}

#[cfg(test)]
pub(crate) fn compute_logical_manifest_sha256(
    manifest: &SourceLogicalManifest,
) -> anyhow::Result<String> {
    Ok(sha256_hex(
        canonical_logical_manifest_json(manifest)?.as_bytes(),
    ))
}

#[cfg(test)]
pub(crate) fn canonical_logical_manifest_json(
    manifest: &SourceLogicalManifest,
) -> anyhow::Result<String> {
    let value = serde_json::to_value(manifest).context("failed to serialize logical manifest")?;
    Ok(nrz_source_bundle::canonical_source_logical_manifest_json(
        &value,
    ))
}

#[cfg(test)]
fn source_entries(
    output_dir: &Path,
    files: &[FileEntry],
    scan: &RuntimeArtifactScan,
) -> anyhow::Result<Vec<SourceBundleEntry>> {
    source_entries_rooted(
        &ArtifactRoot::open(output_dir)?,
        files,
        scan,
        SourceFileVerification::Inventory,
    )
}

pub(super) fn source_entries_rooted(
    root: &ArtifactRoot,
    files: &[FileEntry],
    scan: &RuntimeArtifactScan,
    verification: SourceFileVerification,
) -> anyhow::Result<Vec<SourceBundleEntry>> {
    let mut entries = Vec::with_capacity(files.len());
    for file in files {
        validate_source_path(&file.path)?;
        let source_path = PathBuf::from(&file.path);
        let kind = root
            .file_type(&source_path, false)
            .with_context(|| format!("failed to stat {}", source_path.display()))?;
        if kind.is_symlink() {
            let symlink = read_source_symlink_target(root, &source_path, &file.path)?;
            let sha256 = sha256_hex(symlink.link_target.as_bytes());
            if file.size != 0 || file.content_hash != sha256 {
                bail!(
                    "SOURCE_BUNDLE_V1 symlink changed during packaging: {}",
                    file.path
                );
            }
            entries.push(SourceBundleEntry {
                path: file.path.clone(),
                size: 0,
                sha256,
                executable: false,
                kind: SourceBundleEntryKind::Symlink {
                    link_target: symlink.link_target,
                    resolved_path: symlink.resolved_path,
                },
            });
            continue;
        }
        if !kind.is_file() {
            bail!(
                "SOURCE_BUNDLE_V1 only supports regular files in build output: {}",
                file.path
            );
        }
        let input = root.open_file(&source_path)?;
        let metadata = input.metadata()?;
        let (size, sha256) = match verification {
            #[cfg(test)]
            SourceFileVerification::Inventory => {
                let (size, sha256) = hash_open_file_streaming(input).with_context(|| {
                    format!("failed to hash SOURCE_BUNDLE_V1 file {}", file.path)
                })?;
                if size != file.size || sha256 != file.content_hash {
                    bail!(
                        "SOURCE_BUNDLE_V1 file changed during packaging: {}",
                        file.path
                    );
                }
                (size, sha256)
            }
            // V2 checks these planner expectations against every byte it copies.
            SourceFileVerification::DuringCopy => (file.size, file.content_hash.clone()),
        };
        entries.push(SourceBundleEntry {
            path: file.path.clone(),
            size,
            sha256,
            executable: is_executable(&metadata),
            kind: SourceBundleEntryKind::File {
                source_path,
                root: root.clone(),
            },
        });
    }
    let mut entries = project_workspace_dependencies(entries, scan)?;
    let path_index =
        nrz_source_bundle::SourceArchivePathIndex::from_entries(entries.iter().map(|entry| {
            let target = match &entry.kind {
                SourceBundleEntryKind::File { .. } => None,
                SourceBundleEntryKind::Symlink { link_target, .. } => Some(link_target.as_str()),
            };
            (entry.path.as_str(), target)
        }))?;
    for entry in &entries {
        if let SourceBundleEntryKind::Symlink {
            link_target,
            resolved_path,
        } = &entry.kind
        {
            path_index.validate_symlink(&entry.path).with_context(|| {
                format!(
                    "SOURCE_BUNDLE_V1 symlink target is not included in archive: {} -> {} resolved to {}",
                    entry.path, link_target, resolved_path
                )
            })?;
        }
    }
    entries.sort_by(|a, b| compare_utf8(&a.path, &b.path));
    Ok(entries)
}

#[derive(Debug)]
struct WorkspaceDependencyProjection {
    dependency_root: String,
    link_path: String,
    workspace_root: String,
    retains_source: bool,
}

fn project_workspace_dependencies(
    entries: Vec<SourceBundleEntry>,
    scan: &RuntimeArtifactScan,
) -> anyhow::Result<Vec<SourceBundleEntry>> {
    let Some(symlink_roots) = scan.symlink_roots() else {
        return Ok(entries);
    };
    if symlink_roots.is_empty() {
        return Ok(entries);
    }

    let projections = entries
        .iter()
        .filter_map(|entry| {
            let SourceBundleEntryKind::Symlink { resolved_path, .. } = &entry.kind else {
                return None;
            };
            let workspace_root = symlink_roots
                .iter()
                .find(|root| root.as_str() == resolved_path)?;
            let dependency_root = dependency_root(&entry.path)?;
            Some(WorkspaceDependencyProjection {
                dependency_root,
                link_path: entry.path.clone(),
                workspace_root: workspace_root.clone(),
                retains_source: entries.iter().any(|entry| {
                    path_in_root(&entry.path, workspace_root)
                        && !scan.owns_as_dependency(&entry.path)
                }),
            })
        })
        .collect::<Vec<_>>();
    if projections.is_empty() {
        return Ok(entries);
    }

    let captured_dependency_roots = entries
        .iter()
        .filter(|entry| {
            scan.file_category(&entry.path) == super::RuntimeArtifactFileCategory::NodeModules
        })
        .filter_map(|entry| dependency_root(&entry.path))
        .collect::<HashSet<_>>();

    let mut projected = Vec::with_capacity(entries.len());
    for entry in &entries {
        if projections
            .iter()
            .any(|projection| projection.link_path == entry.path)
        {
            continue;
        }
        let requires_projection = projections
            .iter()
            .any(|projection| path_in_root(&entry.path, &projection.workspace_root));
        // An application's unchanged entry still resolves aliases at its source path.
        let retains_source = projections.iter().any(|projection| {
            projection.retains_source && path_in_root(&entry.path, &projection.workspace_root)
        });
        if !requires_projection || !scan.owns_as_dependency(&entry.path) || retains_source {
            projected.push(rewrite_dependency_symlink(entry, &projections)?);
        }
        if !requires_projection {
            continue;
        }

        for projection in projections
            .iter()
            .filter(|projection| path_in_root(&entry.path, &projection.workspace_root))
        {
            let suffix = entry
                .path
                .strip_prefix(&projection.workspace_root)
                .unwrap_or_default()
                .trim_start_matches('/');
            if suffix.is_empty() {
                continue;
            }
            let path = format!("{}/{suffix}", projection.link_path);
            let kind = match &entry.kind {
                SourceBundleEntryKind::File { source_path, root } => SourceBundleEntryKind::File {
                    source_path: source_path.clone(),
                    root: root.clone(),
                },
                SourceBundleEntryKind::Symlink { resolved_path, .. } => {
                    let projected_target = project_dependency_target(
                        resolved_path,
                        projection,
                        &projections,
                        &captured_dependency_roots,
                        scan,
                    )?;
                    let link_target = relative_symlink_target(&path, &projected_target)?;
                    SourceBundleEntryKind::Symlink {
                        link_target,
                        resolved_path: projected_target,
                    }
                }
            };
            projected.push(SourceBundleEntry {
                path,
                size: entry.size,
                sha256: match &kind {
                    SourceBundleEntryKind::File { .. } => entry.sha256.clone(),
                    SourceBundleEntryKind::Symlink { link_target, .. } => {
                        sha256_hex(link_target.as_bytes())
                    }
                },
                executable: entry.executable,
                kind,
            });
        }
    }
    Ok(projected)
}

fn rewrite_dependency_symlink(
    entry: &SourceBundleEntry,
    projections: &[WorkspaceDependencyProjection],
) -> anyhow::Result<SourceBundleEntry> {
    let SourceBundleEntryKind::Symlink { resolved_path, .. } = &entry.kind else {
        return Ok(entry.clone());
    };
    let Some(root) = dependency_root(&entry.path) else {
        return Ok(entry.clone());
    };
    let Some(projection) = projections.iter().find(|candidate| {
        candidate.dependency_root == root && path_in_root(resolved_path, &candidate.workspace_root)
    }) else {
        return Ok(entry.clone());
    };
    let projected_target = replace_path_root(
        resolved_path,
        &projection.workspace_root,
        &projection.link_path,
    )?;
    let link_target = relative_symlink_target(&entry.path, &projected_target)?;
    Ok(SourceBundleEntry {
        path: entry.path.clone(),
        size: 0,
        sha256: sha256_hex(link_target.as_bytes()),
        executable: false,
        kind: SourceBundleEntryKind::Symlink {
            link_target,
            resolved_path: projected_target,
        },
    })
}

fn dependency_root(path: &str) -> Option<String> {
    let mut parts = Vec::new();
    for segment in path.split('/') {
        parts.push(segment);
        if segment == "node_modules" {
            return Some(parts.join("/"));
        }
    }
    None
}

fn project_dependency_target(
    resolved_path: &str,
    current: &WorkspaceDependencyProjection,
    projections: &[WorkspaceDependencyProjection],
    captured_dependency_roots: &HashSet<String>,
    scan: &RuntimeArtifactScan,
) -> anyhow::Result<String> {
    if path_in_root(resolved_path, &current.workspace_root) {
        return replace_path_root(resolved_path, &current.workspace_root, &current.link_path);
    }
    if path_in_root(resolved_path, &current.dependency_root) {
        return Ok(resolved_path.to_string());
    }
    if let Some(target) = projections.iter().find(|candidate| {
        candidate.dependency_root == current.dependency_root
            && path_in_root(resolved_path, &candidate.workspace_root)
    }) {
        return replace_path_root(resolved_path, &target.workspace_root, &target.link_path);
    }
    if scan.file_category(resolved_path) == super::RuntimeArtifactFileCategory::NodeModules
        && dependency_root(resolved_path)
            .is_some_and(|root| captured_dependency_roots.contains(&root))
    {
        return Ok(resolved_path.to_string());
    }
    bail!(
        "SOURCE_BUNDLE_V1 workspace dependency symlink escapes dependency root: {} -> {}",
        current.link_path,
        resolved_path
    )
}

fn replace_path_root(path: &str, root: &str, replacement: &str) -> anyhow::Result<String> {
    let suffix = path
        .strip_prefix(root)
        .context("workspace dependency path did not match its root")?
        .trim_start_matches('/');
    let projected = if suffix.is_empty() {
        replacement.to_string()
    } else {
        format!("{replacement}/{suffix}")
    };
    validate_source_path(&projected)?;
    Ok(projected)
}

fn relative_symlink_target(path: &str, target: &str) -> anyhow::Result<String> {
    validate_source_path(path)?;
    validate_source_path(target)?;
    let from = Path::new(path)
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>();
    let to = Path::new(target)
        .components()
        .filter_map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>();
    let common = from
        .iter()
        .zip(&to)
        .take_while(|(left, right)| left == right)
        .count();
    let mut relative = vec![".."; from.len().saturating_sub(common)];
    relative.extend(to[common..].iter().copied());
    if relative.is_empty() {
        bail!("SOURCE_BUNDLE_V1 recursive projected symlink: {path} -> {target}");
    }
    Ok(relative.join("/"))
}

pub(super) fn build_logical_manifest(
    manifest: &Manifest,
    entries: &[SourceBundleEntry],
    scan: &RuntimeArtifactScan,
    dependency_packaging: RuntimeDependencyPackaging,
    readiness: Option<RuntimeReadinessContract<'_>>,
) -> anyhow::Result<SourceLogicalManifest> {
    if manifest.middleware.is_some() {
        bail!(
            "manifest middleware is no longer supported; declare HTTP function wiring in onreza.rules.toml with a pipeline action"
        );
    }
    let mut logical_files = Vec::with_capacity(entries.len());
    let prerender_paths = prerender_paths(manifest)?;

    for entry in entries {
        validate_source_path(&entry.path)?;
        let matched_layer = scan.source_layer_match(manifest, &entry.path);
        let (role, layer_name) = file_role(
            manifest,
            &entry.path,
            matched_layer,
            &prerender_paths,
            scan,
            dependency_packaging,
        )?;
        let (entry_type, link_target) = match &entry.kind {
            SourceBundleEntryKind::File { .. } => (None, None),
            SourceBundleEntryKind::Symlink { link_target, .. } => (
                Some(SourceLogicalManifestEntryType::Symlink),
                Some(link_target.clone()),
            ),
        };
        logical_files.push(SourceLogicalManifestFile {
            path: entry.path.clone(),
            sha256: entry.sha256.clone(),
            size: entry.size,
            entry_type,
            link_target,
            content_type: content_type_from_path(&entry.path).map(str::to_string),
            role,
            layer_name,
            executable: entry.executable,
        });
    }
    logical_files.sort_by(|a, b| compare_utf8(&a.path, &b.path));

    let layers = manifest
        .layers
        .iter()
        .map(|layer| source_layer_from_manifest(layer, scan, readiness))
        .collect::<anyhow::Result<Vec<_>>>()?;
    let entrypoints = layers
        .iter()
        .filter_map(|layer| layer.entrypoint.clone())
        .collect();
    let routes = manifest
        .routes
        .iter()
        .map(|route| SourceLogicalManifestRoute {
            pattern: route.pattern.clone(),
            layer_name: route.layer.clone(),
            priority: route.priority,
            methods: route.methods.clone(),
            fallthrough_when: route.fallthrough_when.clone(),
            headers: route.headers.as_ref().map(|headers| {
                headers
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect()
            }),
        })
        .collect();

    Ok(SourceLogicalManifest {
        schema_version: SOURCE_BUNDLE_SCHEMA_VERSION.to_string(),
        capabilities: vec![nrz_source_bundle::COMPUTE_NETWORK_SCHEMA_VERSION.to_string()],
        files: logical_files,
        layers,
        routes,
        entrypoints,
    })
}

fn prerender_paths(manifest: &Manifest) -> anyhow::Result<HashSet<String>> {
    let mut paths = HashSet::new();
    if let Some(prerender) = &manifest.prerender {
        let prerender_layer = manifest
            .layers
            .iter()
            .find(|layer| layer.name == prerender.layer)
            .with_context(|| {
                format!("prerender references unknown layer: '{}'", prerender.layer)
            })?;
        let root_path = normalize_layer_root(&prerender_layer.directory)?;
        for page in prerender.pages.values() {
            paths.insert(join_entrypoint(&root_path, &page.html)?);
            if let Some(data) = &page.data {
                paths.insert(join_entrypoint(&root_path, data)?);
            }
        }
    }
    Ok(paths)
}

fn file_role(
    manifest: &Manifest,
    path: &str,
    matched_layer: Option<&crate::build::manifest::Layer>,
    prerender_paths: &HashSet<String>,
    scan: &RuntimeArtifactScan,
    dependency_packaging: RuntimeDependencyPackaging,
) -> anyhow::Result<(SourceLogicalManifestFileRole, Option<String>)> {
    if dependency_packaging == RuntimeDependencyPackaging::TrustedMaterialization
        && scan.owns_as_dependency(path)
    {
        let Some(layer_match) =
            matched_layer.filter(|matched| matched.target == LayerTarget::Compute)
        else {
            bail!("dependency-owned file '{path}' is not assigned to a compute layer");
        };
        return Ok((
            SourceLogicalManifestFileRole::Dependency,
            Some(layer_match.name.clone()),
        ));
    }

    if prerender_paths.contains(path) {
        return Ok((
            SourceLogicalManifestFileRole::Prerender,
            manifest
                .prerender
                .as_ref()
                .map(|prerender| prerender.layer.clone()),
        ));
    }

    let Some(layer_match) = matched_layer else {
        let fallback_static = manifest
            .layers
            .iter()
            .find(|layer| layer.target == LayerTarget::Static)
            .map(|layer| layer.name.clone());
        return Ok((SourceLogicalManifestFileRole::Static, fallback_static));
    };

    let role = match layer_match.target {
        LayerTarget::Static => SourceLogicalManifestFileRole::Static,
        LayerTarget::Compute => SourceLogicalManifestFileRole::Compute,
    };
    Ok((role, Some(layer_match.name.clone())))
}

fn source_layer_from_manifest(
    layer: &crate::build::manifest::Layer,
    scan: &RuntimeArtifactScan,
    readiness: Option<RuntimeReadinessContract<'_>>,
) -> anyhow::Result<SourceLogicalManifestLayer> {
    let root_path = normalize_layer_root(&layer.directory)?;
    let entrypoint = layer
        .entry
        .as_deref()
        .map(|entry| join_entrypoint(&root_path, entry))
        .transpose()?;
    let runtime_config = runtime_config_value(layer, scan, readiness);
    Ok(SourceLogicalManifestLayer {
        name: layer.name.clone(),
        target: match layer.target {
            LayerTarget::Static => SourceLogicalManifestLayerTarget::Static,
            LayerTarget::Compute => SourceLogicalManifestLayerTarget::Compute,
        },
        root_path: (root_path != ".").then_some(root_path),
        entrypoint,
        runtime_config,
    })
}

fn runtime_config_value(
    layer: &crate::build::manifest::Layer,
    scan: &RuntimeArtifactScan,
    readiness: Option<RuntimeReadinessContract<'_>>,
) -> Option<serde_json::Value> {
    let mut object = serde_json::Map::new();
    if let Some(runtime) = layer.runtime.as_ref() {
        if let Some(network) = &runtime.network {
            object.insert("network".into(), serde_json::json!(network));
        }
        if let Some(version) = &runtime.build_runtime_version {
            object.insert("buildRuntimeVersion".into(), serde_json::json!(version));
        }
        if let Some(intent) = &runtime.application_runtime {
            object.insert("applicationRuntime".into(), serde_json::json!(intent));
            if intent.family == nrz_source_bundle::ApplicationRuntimeFamily::Executable {
                object.insert("isBinaryEntry".into(), serde_json::json!(true));
            }
            if intent.family == nrz_source_bundle::ApplicationRuntimeFamily::Python {
                object.insert("runtimeFamily".into(), serde_json::json!("PYTHON"));
            }
        }
        if let Some(value) = runtime.idle_timeout_seconds {
            object.insert("idleTimeoutSeconds".into(), serde_json::json!(value));
        }
        if let Some(value) = runtime.allow_concurrent_instances {
            object.insert("allowConcurrentInstances".into(), serde_json::json!(value));
        }
        if let Some(value) = runtime.timeout_ms {
            object.insert("timeoutMs".to_string(), serde_json::json!(value));
        }
        if let Some(value) = runtime.memory_mb {
            object.insert("memoryMb".to_string(), serde_json::json!(value));
        }
        if let Some(value) = runtime.max_concurrency {
            object.insert("maxConcurrency".to_string(), serde_json::json!(value));
        }
    }
    if layer.target == LayerTarget::Compute
        && scan.is_python_runtime_root()
        && layer
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.application_runtime.as_ref())
            .is_none()
    {
        object.insert("runtimeFamily".to_string(), serde_json::json!("PYTHON"));
    }
    if layer.target == LayerTarget::Compute
        && layer
            .runtime
            .as_ref()
            .and_then(|r| r.network.as_ref())
            .is_none()
        && let Some(readiness) = readiness
    {
        let readiness = match readiness {
            RuntimeReadinessContract::Tcp => serde_json::json!({ "protocol": "TCP" }),
            RuntimeReadinessContract::Http(path) => {
                serde_json::json!({ "protocol": "HTTP", "path": path })
            }
        };
        object.insert(
            nrz_source_bundle::RUNTIME_READINESS_CONFIG_KEY.to_string(),
            readiness,
        );
    }
    (!object.is_empty()).then_some(serde_json::Value::Object(object))
}

fn normalize_layer_root(path: &str) -> anyhow::Result<String> {
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        return Ok(".".to_string());
    }
    validate_source_path(trimmed)?;
    Ok(trimmed.to_string())
}

fn join_entrypoint(root_path: &str, entry: &str) -> anyhow::Result<String> {
    let entry = super::normalize_layer_relative_path(entry)
        .ok_or_else(|| anyhow::anyhow!("unsafe SOURCE_BUNDLE_V1 path: {entry}"))?;
    validate_source_path(&entry)?;
    if root_path == "." {
        Ok(entry)
    } else {
        Ok(format!("{root_path}/{entry}"))
    }
}

fn path_in_root(path: &str, root: &str) -> bool {
    path == root || path.starts_with(&format!("{root}/"))
}

fn validate_source_path(path: &str) -> anyhow::Result<()> {
    if path.contains('\\') || path.contains('\0') {
        bail!("invalid SOURCE_BUNDLE_V1 path: {path}");
    }
    if path == SOURCE_BUNDLE_METADATA_DIR || path.starts_with(SOURCE_BUNDLE_METADATA_PREFIX) {
        bail!(
            "SOURCE_BUNDLE_V1 reserves metadata namespace {SOURCE_BUNDLE_METADATA_PREFIX}: {path}"
        );
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            bail!("unsafe SOURCE_BUNDLE_V1 path: {path}");
        }
    }
    Ok(())
}

fn read_source_symlink_target(
    root: &ArtifactRoot,
    path: &Path,
    rel_path: &str,
) -> anyhow::Result<SourceSymlinkTarget> {
    let target = root
        .read_link(path)
        .with_context(|| format!("failed to read SOURCE_BUNDLE_V1 symlink {}", path.display()))?;
    let target = target.to_str().ok_or_else(|| {
        anyhow::anyhow!(
            "SOURCE_BUNDLE_V1 symlink target is not UTF-8: {}",
            path.display()
        )
    })?;
    validate_source_symlink_target(rel_path, target)?;
    let relative = root.canonicalize(path).map_err(|error| {
        let reason = if error.kind() == std::io::ErrorKind::PermissionDenied {
            "symlink escapes build output"
        } else {
            "broken symlink in build output"
        };
        anyhow::Error::new(error)
            .context(format!("SOURCE_BUNDLE_V1 {reason}: {rel_path} -> {target}"))
    })?;
    if Path::new(rel_path).starts_with(&relative) {
        bail!(
            "SOURCE_BUNDLE_V1 recursive symlink is not supported: {} -> {} resolved to {}",
            rel_path,
            target,
            relative.display()
        );
    }
    let resolved_path = relative.to_string_lossy().replace('\\', "/");
    validate_source_path(&resolved_path)?;
    Ok(SourceSymlinkTarget {
        link_target: target.to_string(),
        resolved_path,
    })
}

fn validate_source_symlink_target(rel_path: &str, target: &str) -> anyhow::Result<()> {
    if target.is_empty() || target.contains('\\') || target.contains('\0') {
        bail!("unsafe SOURCE_BUNDLE_V1 symlink target for {rel_path}: {target}");
    }
    if source_bundle_contract_characters(target) > SOURCE_BUNDLE_LINK_TARGET_MAX_CHARACTERS {
        bail!(
            "SOURCE_BUNDLE_V1 symlink target too long for {rel_path}: {target} (max {SOURCE_BUNDLE_LINK_TARGET_MAX_CHARACTERS} characters)"
        );
    }
    let target_path = Path::new(target);
    if target_path.is_absolute() {
        bail!("SOURCE_BUNDLE_V1 symlink has absolute target: {rel_path} -> {target}");
    }

    Ok(())
}

pub(crate) fn source_bundle_contract_characters(value: &str) -> usize {
    value.encode_utf16().count()
}

fn compare_utf8(a: &str, b: &str) -> Ordering {
    a.as_bytes().cmp(b.as_bytes())
}

fn content_type_from_path(path: &str) -> Option<&'static str> {
    let ext = PathBuf::from(path)
        .extension()
        .and_then(|e| e.to_str())?
        .to_ascii_lowercase();
    Some(match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" | "cjs" => "application/javascript; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "wasm" => "application/wasm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "pdf" => "application/pdf",
        _ => return None,
    })
}
