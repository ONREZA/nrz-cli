use super::*;

const MANIFEST_RUNTIME_MEMORY_MB_MIN: i64 = 32;
const MANIFEST_RUNTIME_MEMORY_MB_MAX: i64 = 8192;

// ── PROCESS validation ───────────────────────────────────────

pub(super) fn manifest_has_compute_layer(manifest: &build_manifest::Manifest) -> bool {
    manifest
        .layers
        .iter()
        .any(|layer| layer.target == build_manifest::LayerTarget::Compute)
}

/// Resolve a guaranteed-present manifest for the given compute mode.
///
/// Returns `Value` (not `Option<Value>`) because the server requires `manifest`
/// on `POST /v1/projects/:id/deployments` (DEP-326 schema). Three cases:
///
/// - manifest already present → passes through `validate_compute_manifest_contract`
///   (guards compute/manifest combinations) and is returned as-is.
/// - STATIC without manifest → auto-gen via `generate_static_manifest()`. The
///   build step auto-gens this only when detection suggested Static; this branch
///   covers `--compute static` overrides for projects detected as Process.
/// - PROCESS without manifest → `validate_compute_manifest_contract` bails with a
///   user-facing error (PROCESS auto-gen runs earlier in `run()`, so this case
///   here means PROCESS auto-gen failed somewhere upstream).
///
/// Replaces the `manifest_raw.expect(...)` runtime invariant with a typed
/// signature, so missing-manifest bugs surface at type-check time on call-sites.
pub(super) fn resolve_manifest_for_compute(
    compute: ComputeType,
    manifest_raw: Option<serde_json::Value>,
) -> anyhow::Result<serde_json::Value> {
    if let Some(manifest) = manifest_raw {
        validate_compute_manifest_contract(compute, true)?;
        return Ok(manifest);
    }

    if compute == ComputeType::Static {
        let auto = build_manifest::generate_static_manifest();
        return serde_json::to_value(&auto)
            .context("failed to serialize auto-generated STATIC manifest");
    }

    // PROCESS without manifest: defer to validate for the user-facing message.
    validate_compute_manifest_contract(compute, false)?;
    // validate_compute_manifest_contract must return Err for these; reaching here
    // means its contract was changed. Surface as a bug, not a panic.
    bail!(
        "Internal error: validate_compute_manifest_contract accepted {compute:?} without a manifest.\n\
         This is a CLI bug — please report at github.com/onreza/nrz-cli/issues."
    );
}

/// Wire boundary for the build manifest. `CreateDeploymentBody.manifest` is parsed
/// by the platform against its `ManifestSchema`, so the bytes the CLI sends must
/// match the server contract regardless of how the manifest is modelled internally.
/// Round-tripping through the generated contract type rejects unknown or legacy
/// fields (`deny_unknown_fields`) and enforces the schema's limits before anything
/// leaves the CLI; the internal `build_manifest::Manifest` stays ergonomic.
pub(super) fn conform_manifest_to_wire_contract(
    manifest: serde_json::Value,
) -> anyhow::Result<serde_json::Value> {
    let wire: nrz_contract::manifest::OnrezaBuildOutputManifest = serde_json::from_value(manifest)
        .map_err(|error| {
            anyhow::anyhow!(
                "built manifest does not match the server manifest contract: {error}.\n\
                 This nrz may be behind the platform — try upgrading with `nrz upgrade`."
            )
        })?;
    for layer in &wire.layers {
        let nrz_contract::manifest::OnrezaBuildOutputManifestLayersItem::Compute {
            name,
            runtime: Some(runtime),
            ..
        } = layer
        else {
            continue;
        };
        // Source V2 cannot carry the old graph's per-layer concurrency field.
        if runtime.max_concurrency.is_some() {
            bail!(
                "layer '{}' runtime.maxConcurrency is unsupported in Source V2. Remove it before deploying.",
                name.as_str()
            );
        }
        // Typify leaves this bounded JSON Schema integer as i64.
        if let Some(memory_mb) = runtime.memory_mb
            && !(MANIFEST_RUNTIME_MEMORY_MB_MIN..=MANIFEST_RUNTIME_MEMORY_MB_MAX)
                .contains(&memory_mb)
        {
            bail!(
                "built manifest does not match the server manifest contract: layer '{}' runtime.memoryMb must be between {} and {}",
                name.as_str(),
                MANIFEST_RUNTIME_MEMORY_MB_MIN,
                MANIFEST_RUNTIME_MEMORY_MB_MAX,
            );
        }
    }
    serde_json::to_value(&wire).context("failed to serialize wire manifest")
}

/// Wire boundary for the ONREZA Functions publish payload, which rides in
/// the deployment source request and is re-validated by the platform against its
/// OpenAPI schema. Round-trip through the generated SDK type so an
/// unknown field or a bad origin is rejected before the bytes leave the CLI. The edge
/// rule set is passed through opaquely — the platform owns its validation.
pub(super) fn conform_functions_to_wire_contract(
    payload: Option<crate::functions::FunctionPublishPayload>,
) -> anyhow::Result<Option<serde_json::Value>> {
    let Some(payload) = payload else {
        return Ok(None);
    };
    let value =
        serde_json::to_value(&payload).context("failed to serialize functions publish payload")?;
    let wire: nrz_api::MetadatumRequestBodyFunctions =
        serde_json::from_value(value).map_err(|error| {
            anyhow::anyhow!(
                "functions publish payload does not match the server contract: {error}.\n\
                 This nrz may be behind the platform — try upgrading with `nrz upgrade`."
            )
        })?;
    Ok(Some(
        serde_json::to_value(&wire).context("failed to serialize wire functions payload")?,
    ))
}

pub(super) fn validate_compute_manifest_contract(
    compute: ComputeType,
    has_manifest: bool,
) -> anyhow::Result<()> {
    // Safety net: PROCESS auto-generation should have produced a manifest
    // before this point. Reaching here without one is an unexpected internal state.
    if compute == ComputeType::Process && !has_manifest {
        bail!(
            "Internal error: PROCESS deploy reached validation without a manifest.\n\
             This is unexpected — please report this at github.com/onreza/nrz-cli/issues.\n\n\
             If you see this consistently, work around it by creating .onreza/manifest.json\n\
             manually."
        );
    }

    // When a manifest is present, its layers define the compute targets —
    // any compute type derived from the manifest is valid.

    Ok(())
}

/// Framework-specific hint about switching to static export.
pub(super) fn framework_static_hint(framework: &str) -> &'static str {
    match framework {
        "nextjs" | "blitzjs" | "payload" => "add `output: 'export'` to next.config",
        "nuxt" => "set `ssr: false` in nuxt.config",
        "sveltekit" => "use `adapter-static` in svelte.config.js",
        "astro" => "remove `output: 'server'` from astro.config",
        "react-router" | "hydrogen" => "set `ssr: false` in react-router.config.ts",
        "tanstack-start" => "set `ssr: false` in app.config.ts",
        "remix" => "set `ssr: false` in the Remix Vite plugin options",
        "solidstart" => "set `ssr: false` in app.config.ts",
        "qwik" => "use the static adaptor in vite.config",
        "analog" => "set `ssr: false` in the Analog plugin options",
        _ => "",
    }
}

/// Pre-flight validation for PROCESS deployments.
///
/// Checks that the output directory is compatible with PROCESS before
/// expensive operations (entry resolution, bundling, upload).
pub(super) fn validate_process_output(
    output_dir: &Path,
    project_dir: &Path,
    detection: &crate::detect::types::DetectionResult,
    config_entry: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(msg) =
        detect_workers_runtime_target(project_dir, output_dir, detection, config_entry)?
    {
        return Err(output::coded_error("FRAMEWORK_UNSUPPORTED", msg));
    }

    match detection.framework.as_str() {
        "nextjs" | "blitzjs" | "payload" => {
            let has_standalone = detection
                .metadata
                .ssr_analysis
                .as_ref()
                .is_some_and(|ssr| ssr.has_standalone_output());
            let standalone_server = output_dir.join("server.js");

            if !standalone_server.is_file() {
                if has_standalone {
                    bail!(
                        "Next.js `output: 'standalone'` is configured, but PROCESS output is invalid.\n\n\
                         Missing file: {}/server.js\n\n\
                         Make sure build output points to `.next/standalone` and `next build` completed successfully.",
                        output_dir.display()
                    );
                }

                let dir_name = output_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");

                if dir_name == "standalone" {
                    bail!(
                        "Next.js standalone output directory found, but server.js is missing.\n\n\
                         Expected: {}/server.js\n\n\
                         Make sure `next build` completed successfully and the standalone \
                         output contains server.js.",
                        output_dir.display()
                    );
                }

                bail!(
                    "Next.js PROCESS deployment requires `output: 'standalone'` \
                     in next.config.\n\n\
                     Current output is not a runnable standalone server directory \
                     (missing `{}/server.js`).\n\n\
                     Add to your next.config.{{js,mjs,ts}}:\n\
                     \x20 module.exports = {{ output: 'standalone' }}\n\n\
                     Then rebuild and redeploy. For static export, use --compute static \
                     with `output: 'export'`.",
                    output_dir.display()
                );
            }
        }
        "nuxt" => {
            let server_entry = output_dir.join("server/index.mjs");
            if !server_entry.is_file() {
                bail!(
                    "Nuxt PROCESS deployment expects server/index.mjs in {}.\n\n\
                     This file is created by `npx nuxi build`. If you used \
                     `nuxi generate`, the output is static-only and should be \
                     deployed with --compute static.",
                    output_dir.display()
                );
            }
        }
        _ => {}
    }
    Ok(())
}

fn workers_dependency(pkg: &crate::detect::package_json::PackageJson) -> Option<&'static str> {
    ["@cloudflare/vite-plugin", "@shopify/mini-oxygen"]
        .into_iter()
        .find(|name| pkg.has_dependency(name))
}

/// A single repository can build both a Workers module and a Node server.
/// Warn before install but let the selected build output determine compatibility.
pub(super) fn workers_prebuild_warning(project_dir: &Path, compute: ComputeType) -> Option<String> {
    if compute != ComputeType::Process {
        return None;
    }
    let pkg = crate::detect::package_json::PackageJson::load(project_dir)?;
    let dependency = workers_dependency(&pkg)?;
    Some(format!(
        "{dependency} detected. PROCESS requires a Node/Bun server listening on a port. Select a server build or use --compute static for a static export. Workers handlers cannot run as PROCESS."
    ))
}

fn detect_workers_runtime_target(
    project_dir: &Path,
    output_dir: &Path,
    detection: &crate::detect::types::DetectionResult,
    config_entry: Option<&str>,
) -> anyhow::Result<Option<String>> {
    // Declared entries are checked against their own output by the final manifest.
    // Avoid rejecting an unrelated server/ directory in a multi-target build.
    let pkg = crate::detect::package_json::PackageJson::load_strict(project_dir)?;
    if config_entry.is_some()
        || detection
            .metadata
            .application_runtime()
            .is_some_and(|runtime| runtime.entry.is_some())
    {
        return Ok(None);
    }
    let dependency = pkg.as_ref().and_then(workers_dependency);
    if dependency.is_none() && !output_dir.join("server").is_dir() {
        return Ok(None);
    }
    // A framework server is a valid alternative to a Workers build. A
    // recursive scan alone can select a Worker chunk rather than a server.
    use crate::detect::{EntryPointResolution, EntryPointSource};
    if let EntryPointResolution::Found(entry) =
        crate::detect::resolve_entry_point_detailed(&detection.framework, output_dir, project_dir)
    {
        if entry.source == EntryPointSource::HeuristicScan
            && let Some(message) = workers_marker(output_dir, Path::new("server"))?
        {
            return Ok(Some(message));
        }
        if entry.source == EntryPointSource::FrameworkHint || dependency.is_none() {
            let directory = Path::new(&entry.path)
                .parent()
                .context("missing COMPUTE entry directory")?;
            return workers_entry_marker(project_dir, output_dir, directory);
        }
    } else if let Some(message) = workers_marker(output_dir, Path::new("server"))? {
        return Ok(Some(message));
    }
    let Some(dependency) = dependency else {
        return Ok(None);
    };
    let (runtime, trigger, remedy) = if dependency == "@cloudflare/vite-plugin" {
        (
            "Cloudflare Workers",
            "@cloudflare/vite-plugin is in your package.json",
            "Replace @cloudflare/vite-plugin with Nitro in vite.config.ts:\n\
             \x20      import { nitro } from 'nitro/vite'\n\
             \x20      // plugins: [tanstackStart(), nitro(), viteReact()]\n\
             \x20    Nitro's default `node-server` preset emits .output/server/index.mjs, \
             which PROCESS can run directly.",
        )
    } else {
        (
            "Shopify Oxygen (Cloudflare Workers)",
            "@shopify/mini-oxygen is in your package.json",
            "Apply the Hydrogen Express recipe to switch to a Node runtime:\n\
             \x20    https://github.com/Shopify/hydrogen/tree/main/cookbook/recipes/express\n\
             \x20    It replaces the Oxygen server with Express and emits build/server/index.js \
             plus a server.mjs entry at the project root.",
        )
    };

    Ok(Some(workers_runtime_message(runtime, trigger, remedy)))
}

pub(super) fn detect_workers_manifest_target(
    project_dir: &Path,
    output_dir: &Path,
    manifest: &build_manifest::Manifest,
) -> anyhow::Result<Option<String>> {
    for layer in &manifest.layers {
        if layer.target != build_manifest::LayerTarget::Compute {
            continue;
        }
        let entry =
            join_runtime_artifact_paths(&layer.directory, layer.entry.as_deref().unwrap_or("."))?;
        let path = Path::new(&entry);
        let directory = if layer.entry.is_some() {
            path.parent().context("missing COMPUTE entry directory")?
        } else {
            path
        };
        if let Some(message) = workers_entry_marker(project_dir, output_dir, directory)? {
            return Ok(Some(message));
        }
    }
    Ok(None)
}

// A plugin may emit a stub and place the actual Worker in a nested assets/
// directory. Follow the selected entry's ancestors within the output tree.
fn workers_entry_marker(
    project_dir: &Path,
    output_dir: &Path,
    directory: &Path,
) -> anyhow::Result<Option<String>> {
    for parent in directory.ancestors() {
        // A project-level configuration can describe a separate deployment.
        // Treat markers as build evidence only inside a dedicated output.
        if (parent.as_os_str().is_empty() || parent == Path::new("."))
            && output_dir.canonicalize()? == project_dir.canonicalize()?
        {
            break;
        }
        if let Some(message) = workers_marker(output_dir, parent)? {
            return Ok(Some(message));
        }
    }
    Ok(None)
}

fn workers_marker(output_dir: &Path, directory: &Path) -> anyhow::Result<Option<String>> {
    let candidate = output_dir.join(directory);
    if !candidate.is_dir() {
        return Ok(None);
    }
    let root = output_dir.canonicalize()?;
    build_manifest::ensure_path_inside_output(&root, &candidate)?;
    let (runtime, marker, remedy) = if candidate.join("wrangler.json").is_file() {
        (
            "Cloudflare Workers",
            "wrangler.json",
            "Remove the Cloudflare Vite plugin from vite.config.ts and rebuild with \
             a Node-compatible preset (e.g. Nitro's node-server).",
        )
    } else if candidate.join("oxygen.json").is_file() {
        (
            "Shopify Oxygen (Cloudflare Workers)",
            "oxygen.json",
            "Apply the Hydrogen Express recipe to rebuild for Node:\n\
             \x20    https://github.com/Shopify/hydrogen/tree/main/cookbook/recipes/express",
        )
    } else {
        return Ok(None);
    };
    build_manifest::ensure_path_inside_output(&root, &candidate.join(marker))?;
    let marker = path_to_runtime_artifact_string(&directory.join(marker))?;
    let trigger = format!("{marker} was emitted into the build output");
    Ok(Some(workers_runtime_message(runtime, &trigger, remedy)))
}

pub(super) fn workers_runtime_message(runtime: &str, trigger: &str, remedy: &str) -> String {
    format!(
        "{runtime} target detected ({trigger}).\n\n\
         ONREZA PROCESS compute runs Node/Bun servers, not the Workers runtime (workerd), \
         so this build cannot be deployed as-is.\n\n\
         Pick one:\n\
         \x20 1. Deploy as static (if your app has no server functions):\n\
         \x20    nrz deploy --compute static\n\n\
         \x20 2. Switch to a Node server build.\n\
         \x20    {remedy}"
    )
}

/// Framework-specific diagnostic when entry point resolution fails.
pub(super) fn framework_process_diagnostic(
    framework: &str,
    detection: &crate::detect::types::DetectionResult,
    output_dir: &Path,
) -> Option<String> {
    match framework {
        "nextjs" | "blitzjs" | "payload" => {
            let has_standalone = detection
                .metadata
                .ssr_analysis
                .as_ref()
                .is_some_and(|ssr| ssr.has_standalone_output());

            if has_standalone {
                Some(format!(
                    "Next.js `output: 'standalone'` is configured, but server.js not found \
                     in {}.\n\n\
                     Make sure `next build` completed successfully.\n\
                     Expected: .next/standalone/server.js",
                    output_dir.display()
                ))
            } else {
                Some(
                    "Next.js PROCESS deployment requires `output: 'standalone'` \
                     in next.config.\n\n\
                     Add to your next.config.{js,mjs,ts}:\n\
                     \x20 module.exports = { output: 'standalone' }\n\n\
                     Then rebuild and redeploy. This creates a self-contained \
                     server at .next/standalone/server.js."
                        .to_string(),
                )
            }
        }
        "nuxt" => Some(
            "Nuxt PROCESS deployment expects server/index.mjs in the .output/ directory.\n\n\
             Make sure you ran `npx nuxi build` (not `nuxi generate`).\n\
             The build should create .output/server/index.mjs."
                .to_string(),
        ),
        "sveltekit" => Some(
            "SvelteKit PROCESS deployment requires adapter-node.\n\n\
             Install it:\n\
             \x20 npm install -D @sveltejs/adapter-node\n\n\
             Update svelte.config.js:\n\
             \x20 import adapter from '@sveltejs/adapter-node';\n\n\
             Rebuild and redeploy."
                .to_string(),
        ),
        "astro" => Some(format!(
            "Astro Node adapter PROCESS deployment expects server/entry.mjs in {}.\n\n\
             Configure @astrojs/node with mode: 'standalone', run `astro build`, and keep \
             the default dist output so the build creates dist/server/entry.mjs.",
            output_dir.display()
        )),
        "react-router" => Some(format!(
            "React Router PROCESS deployment expects server/index.js in {}.\n\n\
             Make sure you ran `npx react-router build` and the build \
             output contains build/server/index.js.",
            output_dir.display()
        )),
        "remix" => Some(format!(
            "Remix PROCESS deployment expects server/index.js in {}.\n\n\
             Make sure you ran the build command and the output \
             contains build/server/index.js.",
            output_dir.display()
        )),
        "hono" => Some(
            "Hono PROCESS deployment requires a built entry point.\n\n\
             Make sure your build script produces a runnable file in dist/ \
             (e.g. dist/index.js)."
                .to_string(),
        ),
        "elysia" => Some(
            "Elysia PROCESS deployment requires a built entry point.\n\n\
             Make sure your build script produces a runnable file in dist/ \
             (e.g. dist/index.js). Elysia runs on Bun."
                .to_string(),
        ),
        "nestjs" => Some(
            "NestJS PROCESS deployment expects main.js in the dist/ directory.\n\n\
             Make sure you ran `npm run build` (nest build).\n\
             The build should create dist/main.js."
                .to_string(),
        ),
        "fastify" => Some(
            "Fastify PROCESS deployment requires a runnable entry point.\n\n\
             Set \"main\" in package.json to your server file, \
             or add a \"start\" script."
                .to_string(),
        ),
        "adonis" => Some(
            "AdonisJS PROCESS deployment expects bin/server.js in the build/ directory.\n\n\
             Make sure you ran `node ace build`.\n\
             The build should create build/bin/server.js."
                .to_string(),
        ),
        "express" => Some(
            "Express PROCESS deployment requires a runnable entry point.\n\n\
             Set \"main\" in package.json to your server file \
             (e.g. \"main\": \"server.js\"), or add a \"start\" script."
                .to_string(),
        ),
        "koa" => Some(
            "Koa PROCESS deployment requires a runnable entry point.\n\n\
             Set \"main\" in package.json to your server file \
             (e.g. \"main\": \"server.js\"), or add a \"start\" script."
                .to_string(),
        ),
        "h3" => Some(
            "H3 PROCESS deployment requires a runnable entry point.\n\n\
             Make sure your build produces a file in dist/ \
             (e.g. dist/index.mjs), or set \"main\" in package.json."
                .to_string(),
        ),
        "nitro" => Some(
            "Nitro PROCESS deployment expects server/index.mjs in the .output/ directory.\n\n\
             Make sure you ran the build command.\n\
             The build should create .output/server/index.mjs."
                .to_string(),
        ),
        "tanstack-start" => Some(format!(
            "TanStack Start PROCESS deployment expects server/index.mjs in {}.\n\n\
             Make sure you ran `npm run build` and the output \
             contains .output/server/index.mjs (Nitro default preset).\n\n\
             If you see `dist/server/` with a worker-entry-*.js instead, your project is \
             configured for Cloudflare Workers via @cloudflare/vite-plugin, which is not \
             supported by PROCESS. Either remove that plugin and use Nitro's default \
             node-server preset, or deploy with --compute static.",
            output_dir.display()
        )),
        "hydrogen" => Some(format!(
            "Hydrogen PROCESS deployment could not resolve a runnable entry in {}.\n\n\
             Hydrogen has two build layouts:\n\
             \x20 - Oxygen (default): emits dist/server/index.js as a Workers bundle — \
             not executable by PROCESS. Apply the Hydrogen Express recipe \
             (https://github.com/Shopify/hydrogen/tree/main/cookbook/recipes/express) \
             to switch to Node.\n\
             \x20 - Express recipe: emits build/server/index.js plus a server.mjs at the \
             project root; the `start` script runs `node server.mjs`.\n\n\
             If you used the Express recipe, make sure `npm run build` completed and the \
             `start` script or package.json `main` points to server.mjs.",
            output_dir.display()
        )),
        _ => None,
    }
}

/// Frameworks where PROCESS output must be explicit and validated.
///
/// For these, a failed entry-point resolution triggers `framework_process_diagnostic`
/// and `bail!` with actionable guidance. Non-strict frameworks silently fall back
/// to `bun <output_dir>`, which for SSR frameworks is almost always a 404-machine —
/// so every SSR framework we ship support for is listed here explicitly.
pub(super) fn is_strict_process_framework(framework: &str) -> bool {
    matches!(
        framework,
        "nextjs"
            | "nuxt"
            | "sveltekit"
            | "astro"
            | "remix"
            | "react-router"
            | "solidstart"
            | "qwik"
            | "analog"
            | "blitzjs"
            | "payload"
            | "tanstack-start"
            | "hydrogen"
    )
}

// ── PROCESS entry point ──────────────────────────────────────

pub(super) fn is_windows_drive_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'/' || bytes[2] == b'\\')
}

/// Resolve an inferred source entry using the same output mapping as PROCESS
/// generation. Authored deploy entries are already output-relative.
pub(crate) fn application_runtime_in_output(
    declaration: Option<&nrz_source_bundle::ApplicationRuntimeDeclaration>,
    project_dir: &Path,
    output_dir: &Path,
    configured_output_entry: bool,
) -> Option<nrz_source_bundle::ApplicationRuntimeDeclaration> {
    declaration.cloned().map(|mut declaration| {
        if !configured_output_entry
            && let Some(entry) = declaration.entry.as_deref()
            && let Some(entry) =
                crate::detect::resolve_application_entry(entry, output_dir, project_dir)
        {
            declaration.entry = Some(entry);
        }
        declaration
    })
}

pub(crate) fn select_application_runtime_primary(
    manifest: &crate::build::manifest::Manifest,
    declaration: &nrz_source_bundle::ApplicationRuntimeDeclaration,
) -> anyhow::Result<Option<usize>> {
    let declared_entry = declaration
        .entry
        .as_deref()
        .map(normalize_runtime_artifact_path)
        .transpose()?;
    let mut candidates = manifest.layers.iter().enumerate().filter(|(_, layer)| {
        if layer.target != crate::build::manifest::LayerTarget::Compute || layer.entry.is_none() {
            return false;
        }
        if let Some(entry) = declared_entry.as_deref() {
            return join_runtime_artifact_paths(&layer.directory, layer.entry.as_deref().unwrap())
                .is_ok_and(|path| path == entry);
        }
        layer
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.application_runtime.as_ref())
            .is_none_or(|intent| {
                intent.family == declaration.family
                    && (declaration.args.is_empty() || intent.args == declaration.args)
            })
    });
    let primary = candidates.next().map(|(index, _)| index);
    if candidates.next().is_some() {
        return Err(output::coded_error(
            "APPLICATION_RUNTIME_INVALID",
            "runtime policy primary layer is ambiguous; declare its entry",
        ));
    }
    Ok(primary)
}

pub(crate) fn apply_rebuilt_application_runtime_manifest(
    manifest: &mut crate::build::manifest::Manifest,
    declaration: Option<&nrz_source_bundle::ApplicationRuntimeDeclaration>,
    target: Option<&str>,
    framework: &str,
) -> anyhow::Result<()> {
    let original_layers = manifest.layers.clone();
    if let (Some(declaration), Some(target)) = (declaration, target)
        && let Some(index) = select_application_runtime_primary(manifest, declaration)?
    {
        let layer = &mut manifest.layers[index];
        if layer
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.application_runtime.as_ref())
            .is_none_or(|intent| intent.family == declaration.family)
        {
            layer
                .runtime
                .get_or_insert_with(Default::default)
                .build_runtime_version = Some(target.into());
        }
    }
    let result = apply_application_runtime_manifest(manifest, declaration, target, framework);
    if result.is_err() {
        manifest.layers = original_layers;
    }
    result
}

pub(crate) fn apply_application_runtime_manifest(
    manifest: &mut crate::build::manifest::Manifest,
    declaration: Option<&nrz_source_bundle::ApplicationRuntimeDeclaration>,
    build_runtime_version: Option<&str>,
    framework: &str,
) -> anyhow::Result<()> {
    let sole_compute = compute_layer_count(manifest) == 1;
    // The selected primary must exist before independent sibling owners can
    // be retained or untyped JS siblings can inherit its defaults.
    if let Some(declaration) = declaration
        && declaration.entry.is_none()
        && !manifest.layers.iter().any(|layer| {
            if layer.target != crate::build::manifest::LayerTarget::Compute || layer.entry.is_none()
            {
                return false;
            }
            let runtime = layer.runtime.as_ref();
            let Some(intent) = runtime.and_then(|runtime| runtime.application_runtime.as_ref())
            else {
                // Untyped owners retain the existing selected-runtime defaults.
                return true;
            };
            // Runtime-only config leaves the authored owner's literal argv open;
            // an explicit nonempty argv remains part of the selected launch.
            intent.family == declaration.family
                && (declaration.args.is_empty() || intent.args == declaration.args)
                && match runtime.and_then(|runtime| runtime.build_runtime_version.as_deref()) {
                    Some(target) => {
                        declaration.validate_target(Some(target)).is_ok()
                            && build_runtime_version.is_none_or(|primary| primary == target)
                    }
                    None => sole_compute,
                }
        })
    {
        return Err(output::coded_error(
            "APPLICATION_RUNTIME_INVALID",
            "build manifest lacks a compatible COMPUTE primary for the selected application runtime; include that primary alongside independent runtime layers",
        ));
    }
    if let Some(declaration) = declaration
        && let Some(entry) = declaration.entry.as_deref()
    {
        let entry = normalize_runtime_artifact_path(entry)
            .map_err(|error| output::with_default_code(error, "APPLICATION_RUNTIME_INVALID"))?;
        let matches_entry = |layer: &crate::build::manifest::Layer| {
            layer.entry.as_deref().is_some_and(|layer_entry| {
                join_runtime_artifact_paths(&layer.directory, layer_entry)
                    .is_ok_and(|layer_entry| layer_entry == entry)
            })
        };
        let primary_present = manifest
            .layers
            .iter()
            .filter(|layer| layer.target == crate::build::manifest::LayerTarget::Compute)
            .any(&matches_entry);
        if !primary_present {
            return Err(output::coded_error(
                "APPLICATION_RUNTIME_INVALID",
                "build manifest lacks a COMPUTE layer for the frozen application entry; include the selected primary alongside independent runtime layers",
            ));
        }
        for layer in &manifest.layers {
            if layer.target == crate::build::manifest::LayerTarget::Compute
                && layer
                    .runtime
                    .as_ref()
                    .and_then(|runtime| runtime.application_runtime.as_ref())
                    .is_none()
                && !matches_entry(layer)
                && !(primary_present
                    && matches!(
                        declaration.family,
                        nrz_source_bundle::ApplicationRuntimeFamily::Node
                            | nrz_source_bundle::ApplicationRuntimeFamily::Bun
                    ))
            {
                return Err(output::coded_error(
                    "APPLICATION_RUNTIME_INVALID",
                    "untyped COMPUTE manifest entry differs from the frozen application entry; select the declared entry or give an independent layer its own runtime and frozen target",
                ));
            }
        }
    }
    for layer in &mut manifest.layers {
        if layer.target != crate::build::manifest::LayerTarget::Compute {
            continue;
        }
        // A typed frozen owner remains independent when no primary serving
        // target was selected, regardless of physical STATIC output membership.
        let sole_primary = sole_compute
            && (build_runtime_version.is_some()
                || layer
                    .runtime
                    .as_ref()
                    .and_then(|runtime| runtime.build_runtime_version.as_ref())
                    .is_none());
        let identified_primary = if let (Some(declared_entry), Some(layer_entry)) = (
            declaration.and_then(|declaration| declaration.entry.as_deref()),
            layer.entry.as_deref(),
        ) {
            join_runtime_artifact_paths(&layer.directory, layer_entry)
                .map_err(|error| output::with_default_code(error, "APPLICATION_RUNTIME_INVALID"))?
                == normalize_runtime_artifact_path(declared_entry).map_err(|error| {
                    output::with_default_code(error, "APPLICATION_RUNTIME_INVALID")
                })?
        } else {
            false
        };
        if let Some(intent) = layer
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.application_runtime.as_ref())
        {
            if declaration.is_none() && sole_primary {
                intent
                    .validate()
                    .map_err(|error| output::coded_error("APPLICATION_RUNTIME_INVALID", error))?;
                crate::detect::application_runtime::validate_framework(framework, intent.family)
                    .map_err(|error| {
                        output::coded_error("APPLICATION_RUNTIME_INVALID", format!("{error:#}"))
                    })?;
                let witness = layer
                    .runtime
                    .as_ref()
                    .and_then(|runtime| runtime.build_runtime_version.as_deref());
                if witness.is_none()
                    && build_runtime_version.is_none()
                    && intent.family == nrz_source_bundle::ApplicationRuntimeFamily::Node
                {
                    // Code-only Node can defer its generic target to source compilation.
                    continue;
                }
            }
            if declaration.is_none() && (!sole_primary || build_runtime_version.is_none())
                || declaration.is_some_and(|declaration| {
                    !identified_primary
                        && (declaration.entry.is_some()
                            || !sole_compute
                            || declaration.intent() != *intent
                            || layer
                                .runtime
                                .as_ref()
                                .and_then(|runtime| runtime.build_runtime_version.as_deref())
                                .zip(build_runtime_version)
                                .is_some_and(|(sibling, primary)| sibling != primary))
                })
            {
                let target = layer
                    .runtime
                    .as_ref()
                    .and_then(|runtime| runtime.build_runtime_version.as_deref())
                    .or(match intent.family {
                        nrz_source_bundle::ApplicationRuntimeFamily::Node => Some("node"),
                        nrz_source_bundle::ApplicationRuntimeFamily::Python => Some("python"),
                        _ => None,
                    })
                    .ok_or_else(|| {
                        output::coded_error(
                            "APPLICATION_RUNTIME_INVALID",
                            "a sibling runtime requires its own frozen build target",
                        )
                    })?
                    .to_owned();
                intent
                    .validate_target(Some(&target))
                    .map_err(|error| output::coded_error("APPLICATION_RUNTIME_INVALID", error))?;
                layer
                    .runtime
                    .as_mut()
                    .expect("typed runtime exists")
                    .build_runtime_version
                    .get_or_insert(target);
                continue;
            }
            if declaration.is_some_and(|declaration| declaration.intent() != *intent) {
                return Err(output::coded_error(
                    "APPLICATION_RUNTIME_INVALID",
                    "build manifest application runtime conflicts with the pre-build declaration",
                ));
            }
        } else if let Some(declaration) = declaration {
            layer
                .runtime
                .get_or_insert_with(Default::default)
                .application_runtime = Some(declaration.intent());
        }
        if let Some(version) = build_runtime_version {
            let runtime = layer.runtime.get_or_insert_with(Default::default);
            if runtime
                .build_runtime_version
                .as_deref()
                .is_some_and(|declared| declared != version)
            {
                return Err(output::coded_error(
                    "APPLICATION_RUNTIME_INVALID",
                    "build manifest runtime version differs from validated pre-build runtime",
                ));
            }
            runtime.build_runtime_version = Some(version.to_string());
        }
        let runtime = layer.runtime.as_ref();
        let target = build_runtime_version
            .or_else(|| runtime.and_then(|runtime| runtime.build_runtime_version.as_deref()));
        let intent = runtime.and_then(|runtime| runtime.application_runtime.as_ref());
        let family = if let Some(intent) = intent {
            intent
                .validate()
                .map_err(|error| output::coded_error("APPLICATION_RUNTIME_INVALID", error))?;
            if target.is_some() {
                intent
                    .validate_target(target)
                    .map_err(|error| output::coded_error("APPLICATION_RUNTIME_INVALID", error))?;
            }
            Some(intent.family)
        } else if target.is_some_and(|version| version.starts_with("python-")) {
            // The artifact owner adds runtimeFamily=PYTHON after this boundary;
            // canonical_build_runtime_target validates its supported target.
            None
        } else {
            let target = target.ok_or_else(|| {
                output::coded_error(
                    "APPLICATION_RUNTIME_INVALID",
                    "a Bun COMPUTE layer requires a retained or admitted Bun build target",
                )
            })?;
            let launch = nrz_runtime_artifact::source_layer_launch_for_target(None, Some(target))
                .map_err(|error| {
                output::coded_error("APPLICATION_RUNTIME_INVALID", error.to_string())
            })?;
            match launch.profile {
                nrz_runtime_artifact::RuntimeProfile::Bun => {
                    Some(nrz_source_bundle::ApplicationRuntimeFamily::Bun)
                }
                nrz_runtime_artifact::RuntimeProfile::NodeAny
                | nrz_runtime_artifact::RuntimeProfile::Node(_) => {
                    Some(nrz_source_bundle::ApplicationRuntimeFamily::Node)
                }
                _ => None,
            }
        };
        if let Some(family) = family {
            crate::detect::application_runtime::validate_framework(framework, family).map_err(
                |error| output::coded_error("APPLICATION_RUNTIME_INVALID", format!("{error:#}")),
            )?;
        }
    }
    Ok(())
}

pub(super) fn sanitize_config_entry(entry: &str) -> anyhow::Result<String> {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        bail!("[deploy] entry in onreza.toml must not be empty");
    }
    if looks_like_shell_command_entry(trimmed) {
        bail!(
            "[deploy] entry must be a relative file path inside the build output, not a shell command. Use entry = \"index.js\" instead of \"{entry}\"."
        );
    }

    let normalized = trimmed.replace('\\', "/");
    let lowered = normalized.to_ascii_lowercase();
    let path = Path::new(&normalized);
    if path.is_absolute() || lowered.starts_with("file:") || is_windows_drive_absolute(&normalized)
    {
        bail!(
            "[deploy] entry must be a relative path within the output directory, got: \"{entry}\""
        );
    }

    let mut cleaned = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(seg) => cleaned.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!(
                    "[deploy] entry must be a relative path within the output directory, got: \"{entry}\""
                );
            }
        }
    }

    if cleaned.as_os_str().is_empty() {
        bail!("[deploy] entry in onreza.toml must not be empty");
    }

    Ok(cleaned.to_string_lossy().replace('\\', "/"))
}

pub(super) fn looks_like_shell_command_entry(entry: &str) -> bool {
    let mut words = entry.split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    words.next().is_some()
        && matches!(
            first,
            "node"
                | "bun"
                | "deno"
                | "tsx"
                | "ts-node"
                | "npm"
                | "pnpm"
                | "yarn"
                | "npx"
                | "python"
                | "python3"
                | "python3.12"
                | "python3.13"
                | "python3.14"
        )
}

/// Resolve and ensure entry point for PROCESS deployments.
///
/// 1. Resolve entry: config `[deploy] entry` > framework auto-detect
/// 2. Validate file existence when entry is resolved
/// 3. If unresolved, return an actionable error.
pub(super) fn ensure_process_entry(
    output_dir: &Path,
    project_dir: &Path,
    config_entry: Option<&str>,
    detection: &crate::detect::types::DetectionResult,
    json: bool,
) -> anyhow::Result<(Option<String>, Option<String>)> {
    // 1. Resolve entry point
    let entry = if let Some(e) = config_entry {
        Some(
            sanitize_config_entry(e)
                .map_err(|err| output::with_default_code(err, "INVALID_DEPLOY_ENTRY"))?,
        )
    } else if let Some(entry) = detection
        .metadata
        .application_runtime()
        .and_then(|runtime| runtime.entry.as_deref())
    {
        Some(crate::detect::resolve_application_entry(entry, output_dir, project_dir)
            .ok_or_else(|| output::coded_error("MISSING_PROCESS_ENTRY", format!("Declared application entry {entry} is missing from build output; set [deploy] entry to its output-relative path")))?)
    } else {
        if detection.framework == "astro" && !output_dir.join("server/entry.mjs").is_file() {
            return Err(output::coded_error(
                "MISSING_PROCESS_ENTRY",
                framework_process_diagnostic(&detection.framework, detection, output_dir)
                    .expect("Astro PROCESS diagnostic must exist"),
            ));
        }
        match crate::detect::resolve_entry_point_detailed(
            &detection.framework,
            output_dir,
            project_dir,
        ) {
            crate::detect::EntryPointResolution::Found(resolved) => {
                output::status(
                    json,
                    "~",
                    format!(
                        "Entry point resolved from {:?}: {}",
                        resolved.source, resolved.path
                    ),
                    output::Phase::Deploy,
                );
                Some(resolved.path)
            }
            crate::detect::EntryPointResolution::Ambiguous(candidates) => {
                if is_strict_process_framework(&detection.framework) {
                    return Err(output::coded_error(
                        "ENTRY_POINT_AMBIGUOUS",
                        format!(
                            "Cannot determine entry point for PROCESS deployment: multiple candidates found.\n\n\
                             Candidates in {}:\n\
                             {}\n\n\
                             Set [deploy] entry in onreza.toml to pick one explicitly.",
                            output_dir.display(),
                            candidates
                                .iter()
                                .map(|c| format!("  - {c}"))
                                .collect::<Vec<_>>()
                                .join("\n")
                        ),
                    ));
                }

                return Err(output::coded_error(
                    "ENTRY_POINT_AMBIGUOUS",
                    format!(
                        "Entry point auto-detection is ambiguous for PROCESS deployment ({} candidates in {}).\n\
                     Set [deploy] entry in onreza.toml to make startup explicit.",
                        candidates.len(),
                        output_dir.display()
                    ),
                ));
            }
            crate::detect::EntryPointResolution::NotFound => {
                if is_strict_process_framework(&detection.framework)
                    && let Some(diagnostic) =
                        framework_process_diagnostic(&detection.framework, detection, output_dir)
                {
                    bail!("{diagnostic}");
                }
                bail!(
                    "Cannot determine entry point for PROCESS deployment.\n\n\
                     No entry point found in output directory: {}\n\n\
                     Options:\n\
                     \x20 1. Set [deploy] entry = \"server.ts\" in onreza.toml\n\
                     \x20 2. Add \"main\" or \"module\" field to package.json\n\
                     \x20 3. Add a start/serve script with an explicit file path",
                    output_dir.display()
                );
            }
            crate::detect::EntryPointResolution::Error(err) => {
                bail!(
                    "Cannot determine entry point for PROCESS deployment.\n\n\
                     {err}\n\n\
                     Set [deploy] entry in onreza.toml to override auto-detection."
                );
            }
        }
    };

    // 2. Validate file exists and is within output_dir
    if let Some(ref entry) = entry {
        let entry_path = output_dir.join(entry);
        if !entry_path.is_file() {
            return Err(output::coded_error(
                "INVALID_DEPLOY_ENTRY",
                missing_entrypoint_message(entry, output_dir),
            ));
        }
        let canonical_entry = entry_path
            .canonicalize()
            .with_context(|| format!("failed to resolve entry point path: {entry}"))?;
        let canonical_output = output_dir
            .canonicalize()
            .context("failed to resolve output directory path")?;
        if !canonical_entry.starts_with(&canonical_output) {
            return Err(output::coded_error(
                "INVALID_DEPLOY_ENTRY",
                format!("entry point must be inside the output directory, got: \"{entry}\""),
            ));
        }

        output::status(
            json,
            "~",
            format!("Entry point: {entry}"),
            output::Phase::Deploy,
        );
    } else {
        output::status(
            json,
            "~",
            format!(
                "Entry point: <runtime default bun {}>",
                output_dir.display()
            ),
            output::Phase::Deploy,
        );
    }

    Ok((entry, None))
}

pub(super) const MISPLACED_ENTRYPOINT_MAX_DEPTH: usize = 4;
pub(super) const MISPLACED_ENTRYPOINT_MAX_MATCHES: usize = 5;

pub(super) fn missing_entrypoint_message(entry: &str, output_dir: &Path) -> String {
    let mut message = format!(
        "Entry point \"{entry}\" not found in output directory: {}\n\n\
         Make sure the file exists after running your build command.",
        output_dir.display()
    );

    let candidates = find_nested_entrypoint_candidates(output_dir, entry);
    if candidates.is_empty() {
        return message;
    }

    message.push_str("\n\nFound matching entry point file outside the selected output root:");
    for candidate in &candidates {
        message.push_str(&format!("\n  - {candidate}"));
    }

    if let Some(output_hint) = output_directory_hint_for_nested_entry(&candidates[0], entry) {
        message.push_str(&format!(
            "\n\nThis usually means outputDirectory points at {} while the build emits a nested deploy artifact.\n\
             Set [build] output_directory = \"{output_hint}\" and keep [deploy] entry = \"{entry}\".",
            output_dir.display()
        ));
    } else {
        message.push_str(
            "\n\nThis usually means outputDirectory and [deploy] entry describe different roots. \
             Point outputDirectory at the directory that contains the entry point.",
        );
    }

    message
}

pub(super) fn output_directory_hint_for_nested_entry(
    candidate: &str,
    entry: &str,
) -> Option<String> {
    let candidate = Path::new(candidate);
    let entry_depth = Path::new(entry).components().count();
    let mut output_dir = candidate;
    for _ in 0..entry_depth {
        output_dir = output_dir.parent()?;
    }

    if output_dir.as_os_str().is_empty() {
        return None;
    }

    Some(output_dir.to_string_lossy().replace('\\', "/"))
}

pub(super) fn find_nested_entrypoint_candidates(output_dir: &Path, entry: &str) -> Vec<String> {
    let entry_path = Path::new(entry);
    let direct_entry = output_dir.join(entry_path);
    let mut matches = Vec::new();
    collect_nested_entrypoint_candidates(
        output_dir,
        output_dir,
        entry_path,
        &direct_entry,
        0,
        &mut matches,
    );
    matches.sort();
    matches.truncate(MISPLACED_ENTRYPOINT_MAX_MATCHES);
    matches
}

pub(super) fn collect_nested_entrypoint_candidates(
    base: &Path,
    current: &Path,
    entry: &Path,
    direct_entry: &Path,
    depth: usize,
    matches: &mut Vec<String>,
) {
    if matches.len() >= MISPLACED_ENTRYPOINT_MAX_MATCHES || depth >= MISPLACED_ENTRYPOINT_MAX_DEPTH
    {
        return;
    }

    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };

    for entry_result in entries {
        if matches.len() >= MISPLACED_ENTRYPOINT_MAX_MATCHES {
            return;
        }

        let Ok(dir_entry) = entry_result else {
            continue;
        };
        let path = dir_entry.path();
        let Ok(file_type) = dir_entry.file_type() else {
            continue;
        };

        if file_type.is_dir() {
            if should_skip_misplaced_entrypoint_dir(&path) {
                continue;
            }
            collect_nested_entrypoint_candidates(
                base,
                &path,
                entry,
                direct_entry,
                depth + 1,
                matches,
            );
            continue;
        }

        if file_type.is_file()
            && path != direct_entry
            && path.ends_with(entry)
            && let Ok(rel) = path.strip_prefix(base)
        {
            matches.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

pub(super) fn should_skip_misplaced_entrypoint_dir(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|name| name.to_str()),
        Some("node_modules" | ".git" | ".cache" | ".next" | "target")
    )
}

#[cfg(test)]
#[path = "runtime_artifact_tests.rs"]
mod tests;
