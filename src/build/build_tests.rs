use super::{
    BuildSettingSource, OutputDirectoryHint, copy_dir_recursive, copy_missing_prisma_packages,
    detect_output_dir, detect_output_dir_for_framework, prepare_copy_destination,
    prepare_nextjs_standalone, run, run_with_hint, try_generate_ssr_manifest,
};
use crate::cli::BuildArgs;
use crate::frameworks::compute_aware_output_dirs;
use crate::test_support::make_detection;

fn output_hint(path: &str, source: BuildSettingSource) -> OutputDirectoryHint<'_> {
    OutputDirectoryHint { path, source }
}

fn write_build_file(root: &std::path::Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

async fn build_fixture(
    project: &std::path::Path,
    detection: Option<&crate::detect::types::DetectionResult>,
    skip_validation: bool,
    hint: Option<OutputDirectoryHint<'_>>,
) -> anyhow::Result<super::BuildResult> {
    let args = BuildArgs {
        dir: project.to_string_lossy().into_owned(),
        skip_validation,
    };
    run_with_hint(args, true, &Default::default(), detection, hint).await
}

pub(super) fn assert_static_server_routes(
    manifest: &super::manifest::Manifest,
    asset_pattern: &str,
) {
    assert_eq!(manifest.routes.len(), 3);
    assert_eq!(manifest.routes[0].pattern, asset_pattern);
    assert_eq!(manifest.routes[0].priority, Some(100));
    assert_eq!(manifest.routes[1].pattern, "^/.*$");
    assert_eq!(manifest.routes[1].layer, "static-assets");
    assert_eq!(manifest.routes[1].priority, Some(50));
    assert_eq!(manifest.routes[2].pattern, "^/.*$");
    assert_eq!(manifest.routes[2].layer, "server");
    assert_eq!(manifest.routes[2].priority, Some(0));

    let serialized = serde_json::to_value(manifest).unwrap();
    let contract: nrz_contract::manifest::OnrezaBuildOutputManifest =
        serde_json::from_value(serialized.clone()).unwrap();
    let frozen: nrz_api::MetadatumRequestBodyManifest =
        serde_json::from_value(serde_json::to_value(contract).unwrap()).unwrap();
    for wire in [serialized, serde_json::to_value(frozen).unwrap()] {
        assert_eq!(wire["routes"][1]["fallthrough"], true);
        assert!(wire["routes"][0].get("fallthrough").is_none());
        assert!(wire["routes"][2].get("fallthrough").is_none());
    }
}

fn make_ssr_detection(framework: &str, feature: &str) -> crate::detect::types::DetectionResult {
    make_detection(
        framework,
        Some(crate::detect::types::SsrAnalysis {
            is_static_compatible: false,
            ssr_features: vec![feature.into()],
        }),
    )
}

async fn build_nextjs_fixture(
    project: &std::path::Path,
    hint: Option<OutputDirectoryHint<'_>>,
) -> super::BuildResult {
    let detection = make_detection("nextjs", None);
    build_fixture(project, Some(&detection), false, hint)
        .await
        .unwrap()
}

fn nextjs_static_outputs(project: &std::path::Path) -> serde_json::Value {
    serde_json::json!({ "staticFiles": [{
        "type": "STATIC_FILE",
        "pathname": "/_next/static/chunks/main.js",
        "filePath": project.join(".next/static/chunks/main.js")
    }] })
}

fn write_nextjs_adapter_output(project: &std::path::Path, outputs: serde_json::Value) {
    let descriptor = serde_json::json!({
        "version": 1,
        "adapter": { "name": "@onreza/nrz-next-adapter", "version": "0.34.1" },
        "nextVersion": "16.2.9",
        "buildId": "build-123",
        "outputs": outputs
    });
    write_build_file(
        project,
        ".onreza/next-adapter-output.json",
        &descriptor.to_string(),
    );
}

fn nextjs_middleware_project() -> (tempfile::TempDir, serde_json::Value) {
    let project = tempfile::tempdir().unwrap();
    write_build_file(project.path(), ".next/standalone/server.js", "// server");
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");
    write_build_file(project.path(), "public/robots.txt", "User-agent: *");
    let mut outputs = nextjs_static_outputs(project.path());
    outputs["middleware"] = serde_json::json!({
        "type": "MIDDLEWARE", "pathname": "/_middleware", "runtime": "edge",
        "edgeRuntime": { "entryKey": "middleware" }
    });
    (project, outputs)
}

async fn assert_nested_nextjs_entry(project: &std::path::Path, expected: &str, label: &str) {
    let result = build_nextjs_fixture(
        project,
        Some(output_hint(".next", BuildSettingSource::Detected)),
    )
    .await;
    let manifest = result
        .manifest
        .expect("nested Next.js standalone output should produce a manifest");
    assert_eq!(
        manifest.layers.last().unwrap().entry.as_deref(),
        Some(expected),
        "{label}"
    );
}

#[test]
fn build_output_serializes_nextjs_compatibility_report() {
    let output = super::BuildOutput {
        layers: vec![super::LayerInfo {
            name: "server".to_string(),
            target: "COMPUTE".to_string(),
            directory: ".".to_string(),
            entry: Some("server.js".to_string()),
        }],
        routes: 1,
        output_dir: ".next/standalone".to_string(),
        manifest_source: crate::artifact::BuildManifestSource::Generated,
        framework: Some("nextjs".to_string()),
        framework_version: Some("16.2.9".to_string()),
        compatibility: Some(serde_json::json!({
            "platform": {
                "prerenders": { "status": "partial_static_split" }
            }
        })),
    };

    let value = serde_json::to_value(output).unwrap();
    assert_eq!(
        value["compatibility"]["platform"]["prerenders"]["status"],
        "partial_static_split"
    );
}

fn write_manifest(output_dir: &std::path::Path) {
    std::fs::create_dir_all(output_dir.join(".onreza")).unwrap();
    std::fs::write(output_dir.join(".onreza/manifest.json"), "{}").unwrap();
}

#[cfg(unix)]
#[test]
fn copy_destination_rejects_symlinked_parent() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("nested")).unwrap();

    let error =
        prepare_copy_destination(root.path(), std::path::Path::new("nested/file.js")).unwrap_err();

    assert!(error.to_string().contains("must not be a symbolic link"));
    assert!(!outside.path().join("file.js").exists());
}

#[cfg(unix)]
#[test]
fn copy_destination_rejects_symlinked_root() {
    let parent = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let root = parent.path().join("_static");
    std::os::unix::fs::symlink(outside.path(), &root).unwrap();

    let error = prepare_copy_destination(&root, std::path::Path::new("file.js")).unwrap_err();

    assert!(
        error
            .to_string()
            .contains("root must not be a symbolic link")
    );
    assert!(!outside.path().join("file.js").exists());
}

#[cfg(unix)]
#[test]
fn copy_destination_rejects_final_symlink() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("file.js")).unwrap();

    let error = prepare_copy_destination(root.path(), std::path::Path::new("file.js")).unwrap_err();

    assert!(error.to_string().contains("must not be a symbolic link"));
}

#[test]
fn framework_dirs_checked_before_config_dirs() {
    let dir = tempfile::tempdir().unwrap();
    // Both dirs exist, but framework-specific should be preferred
    std::fs::create_dir(dir.path().join("dist")).unwrap();
    std::fs::create_dir_all(dir.path().join(".next")).unwrap();

    let (found, _) = detect_output_dir(dir.path(), &["dist"], &[".next"], None).unwrap();
    assert_eq!(found.file_name().unwrap(), ".next");
}

#[test]
fn manifest_dir_wins_over_plain_dir() {
    let dir = tempfile::tempdir().unwrap();
    // "dist" exists as plain dir, ".output" has .onreza/manifest.json inside.
    std::fs::create_dir(dir.path().join("dist")).unwrap();
    write_manifest(&dir.path().join(".output"));

    let (found, has_manifest) =
        detect_output_dir(dir.path(), &["dist", ".output"], &[], None).unwrap();
    assert_eq!(found.file_name().unwrap(), ".output");
    assert!(has_manifest);
}

#[test]
fn bare_onreza_dir_does_not_count_as_manifest() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();
    std::fs::create_dir_all(dir.path().join(".output/.onreza")).unwrap();

    let (found, has_manifest) =
        detect_output_dir(dir.path(), &["dist", ".output"], &[], None).unwrap();

    assert_eq!(found.file_name().unwrap(), "dist");
    assert!(!has_manifest);
}

#[test]
fn dedup_preserves_order() {
    let dir = tempfile::tempdir().unwrap();
    // "dist" is in both framework_dirs and config_dirs
    std::fs::create_dir(dir.path().join("dist")).unwrap();

    let (found, _) = detect_output_dir(dir.path(), &["dist"], &["dist", "build"], None).unwrap();
    assert_eq!(found.file_name().unwrap(), "dist");
}

#[test]
fn error_lists_all_checked_dirs() {
    let dir = tempfile::tempdir().unwrap();
    // No dirs exist
    let err = detect_output_dir(dir.path(), &["build"], &[".next", "out"], None).unwrap_err();
    let msg = err.to_string();
    // framework dirs + config dirs should all appear in error
    assert!(msg.contains(".next/"), "error should list .next: {msg}");
    assert!(msg.contains("out/"), "error should list out: {msg}");
    assert!(msg.contains("build/"), "error should list build: {msg}");
    let coded = err
        .chain()
        .find_map(|c| c.downcast_ref::<crate::output::CodedError>())
        .expect("missing-output error must carry a CodedError for Builder classification");
    assert_eq!(coded.code, "MISSING_BUILD_OUTPUT");
}

#[test]
fn empty_framework_dirs_falls_back_to_config() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();

    let (found, _) = detect_output_dir(dir.path(), &["dist"], &[], None).unwrap();
    assert_eq!(found.file_name().unwrap(), "dist");
}

#[test]
fn framework_manifest_dir_wins_over_config_manifest_dir() {
    let dir = tempfile::tempdir().unwrap();
    // Both have .onreza/manifest.json, but framework dir should be checked first.
    write_manifest(&dir.path().join("dist"));
    write_manifest(&dir.path().join(".next"));

    let (found, has_manifest) = detect_output_dir(dir.path(), &["dist"], &[".next"], None).unwrap();
    assert_eq!(found.file_name().unwrap(), ".next");
    assert!(has_manifest);
}

#[test]
fn framework_existing_dir_wins_over_config_manifest_dir() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".next")).unwrap();
    write_manifest(&dir.path().join("dist"));

    let (found, has_manifest) = detect_output_dir(dir.path(), &["dist"], &[".next"], None).unwrap();

    assert_eq!(found.file_name().unwrap(), ".next");
    assert!(!has_manifest);
}

// ── detect_output_dir with output_directory_hint ─────────────────

#[test]
fn output_directory_hint_used_when_no_framework_or_config_match() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("hint-out")).unwrap();

    let (found, _) = detect_output_dir(
        dir.path(),
        &["dist"],
        &[],
        Some(output_hint("hint-out", BuildSettingSource::Preset)),
    )
    .unwrap();
    assert_eq!(found.file_name().unwrap(), "hint-out");
}

#[test]
fn framework_dir_wins_over_output_directory_hint() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".next")).unwrap();
    std::fs::create_dir(dir.path().join("hint-out")).unwrap();

    let (found, _) = detect_output_dir(
        dir.path(),
        &["dist"],
        &[".next"],
        Some(output_hint("hint-out", BuildSettingSource::Preset)),
    )
    .unwrap();
    assert_eq!(found.file_name().unwrap(), ".next");
}

#[test]
fn frozen_runner_output_preserves_matching_authored_express_root() {
    let dir = tempfile::tempdir().unwrap();
    write_build_file(
        dir.path(),
        "onreza.toml",
        "[build]\noutput_directory = 'dist'\n[deploy]\nentry = 'app/cloud.mjs'\n",
    );
    write_build_file(dir.path(), "dist/app/cloud.mjs", "export {};\n");
    let config = nrz::config::load(dir.path()).unwrap();
    let mut effective =
        nrz::config::EffectiveProjectConfig::from_project_config(dir.path().to_path_buf(), config);
    effective.apply_platform_runner_settings(&nrz::config::ProjectBuildSettings {
        framework_preset: Some("express".into()),
        output_directory: Some("dist".into()),
        output_directory_source: Some(BuildSettingSource::Preset),
        ..Default::default()
    });
    let setting = effective.output_directory().unwrap();
    let detection = make_detection("express", None);
    let (output, _) = detect_output_dir_for_framework(
        dir.path(),
        &effective.output_dirs(),
        &compute_aware_output_dirs(&detection),
        Some(output_hint(
            setting.value().unwrap(),
            setting.source_or_preset(),
        )),
        "express",
    )
    .unwrap();

    assert_eq!(output, dir.path().join("dist").canonicalize().unwrap());
    assert!(output.join("app/cloud.mjs").is_file());
    assert_eq!(setting.source_or_preset(), BuildSettingSource::User);
    assert_eq!(
        setting.origin(),
        nrz::config::EffectiveSettingOrigin::LocalConfig
    );
}

#[test]
fn output_directory_hint_wins_over_config_dir() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("hint-out")).unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();

    // hint-out is checked before config "dist"
    let (found, _) = detect_output_dir(
        dir.path(),
        &["dist"],
        &[],
        Some(output_hint("hint-out", BuildSettingSource::Preset)),
    )
    .unwrap();
    assert_eq!(found.file_name().unwrap(), "hint-out");
}

#[test]
fn output_directory_hint_appears_in_error_when_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let err = detect_output_dir(
        dir.path(),
        &["dist"],
        &[".next"],
        Some(output_hint("hint-out", BuildSettingSource::Preset)),
    )
    .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("hint-out/"),
        "error should list hint-out: {msg}"
    );
}

#[test]
fn explicit_output_dir_missing_fails_without_fallback() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".next/standalone")).unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();

    let err = detect_output_dir(
        dir.path(),
        &["dist"],
        &[".next/standalone", ".next"],
        Some(output_hint("custom-out", BuildSettingSource::User)),
    )
    .unwrap_err();
    let msg = err.to_string();

    assert!(msg.contains("explicit outputDirectory"), "{msg}");
    assert!(msg.contains("custom-out"), "{msg}");
    assert!(msg.contains("no fallback"), "{msg}");
}

#[test]
fn explicit_output_dir_wins_over_framework_and_config_dirs() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".next/standalone/.onreza")).unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();
    std::fs::create_dir(dir.path().join("hint-out")).unwrap();

    let (found, has_manifest) = detect_output_dir(
        dir.path(),
        &["dist"],
        &[".next/standalone", ".next"],
        Some(output_hint("hint-out", BuildSettingSource::User)),
    )
    .unwrap();

    assert_eq!(found.file_name().unwrap(), "hint-out");
    assert!(!has_manifest);
}

#[test]
fn user_output_dir_does_not_refine_to_nested_framework_output() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("build/client/.onreza")).unwrap();

    let (found, has_manifest) = detect_output_dir(
        dir.path(),
        &["dist"],
        &["build/client", "build"],
        Some(output_hint("build", BuildSettingSource::User)),
    )
    .unwrap();

    assert!(found.ends_with("build"));
    assert!(!has_manifest);
}

#[test]
fn user_output_dir_must_stay_inside_project() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();

    let absolute = detect_output_dir(
        dir.path(),
        &["dist"],
        &[],
        Some(output_hint(
            outside.path().to_str().unwrap(),
            BuildSettingSource::User,
        )),
    )
    .unwrap_err();
    assert!(
        absolute
            .to_string()
            .contains("must stay inside the project")
    );

    let parent = detect_output_dir(
        dir.path(),
        &["dist"],
        &[],
        Some(output_hint("../outside", BuildSettingSource::User)),
    )
    .unwrap_err();
    assert!(parent.to_string().contains("must stay inside the project"));
}

#[cfg(unix)]
#[test]
fn user_output_dir_rejects_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("dist")).unwrap();

    let error = detect_output_dir(
        dir.path(),
        &["dist"],
        &[],
        Some(output_hint("dist", BuildSettingSource::User)),
    )
    .unwrap_err();

    assert!(error.to_string().contains("must not be a symbolic link"));
}

#[test]
fn user_root_output_dir_does_not_refine_to_framework_output() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("dist/.onreza")).unwrap();

    let (found, has_manifest) = detect_output_dir(
        dir.path(),
        &["dist"],
        &["dist"],
        Some(output_hint(".", BuildSettingSource::User)),
    )
    .unwrap();

    assert_eq!(found, dir.path().join("."));
    assert!(!has_manifest);
}

#[test]
fn nextjs_user_root_output_dir_allows_standalone_refinement() {
    let dir = tempfile::tempdir().unwrap();
    write_manifest(&dir.path().join(".next/standalone"));

    let (found, has_manifest) = detect_output_dir_for_framework(
        dir.path(),
        &["dist"],
        &[".next/standalone", ".next"],
        Some(output_hint(".", BuildSettingSource::User)),
        "nextjs",
    )
    .unwrap();

    assert!(found.ends_with(".next/standalone"));
    assert!(has_manifest);
}

#[test]
fn nextjs_user_root_output_dir_preserves_root_manifest() {
    let dir = tempfile::tempdir().unwrap();
    write_build_file(dir.path(), ".onreza/manifest.json", "{}");
    std::fs::create_dir_all(dir.path().join(".next/standalone/.onreza")).unwrap();

    let (found, has_manifest) = detect_output_dir_for_framework(
        dir.path(),
        &["dist"],
        &[".next/standalone", ".next"],
        Some(output_hint(".", BuildSettingSource::User)),
        "nextjs",
    )
    .unwrap();

    assert_eq!(found, dir.path().join("."));
    assert!(has_manifest);
}

#[test]
fn non_nextjs_user_root_output_dir_stays_exact() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("out/.onreza")).unwrap();

    let (found, has_manifest) = detect_output_dir_for_framework(
        dir.path(),
        &["dist"],
        &["out"],
        Some(output_hint(".", BuildSettingSource::User)),
        "vite",
    )
    .unwrap();

    assert_eq!(found, dir.path().join("."));
    assert!(!has_manifest);
}

#[test]
fn detected_output_dir_wins_over_framework_dir_without_being_strict() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("custom-dist")).unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();

    let (found, _) = detect_output_dir(
        dir.path(),
        &["build"],
        &["dist"],
        Some(output_hint("custom-dist", BuildSettingSource::Detected)),
    )
    .unwrap();

    assert_eq!(found.file_name().unwrap(), "custom-dist");

    let (fallback, _) = detect_output_dir(
        dir.path(),
        &["build"],
        &["dist"],
        Some(output_hint(
            "missing-custom-dist",
            BuildSettingSource::Detected,
        )),
    )
    .unwrap();

    assert_eq!(fallback.file_name().unwrap(), "dist");
}

#[test]
fn detected_output_dir_wins_over_lower_priority_manifest_dir() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("custom-dist")).unwrap();
    write_manifest(&dir.path().join("dist"));

    let (found, has_manifest) = detect_output_dir(
        dir.path(),
        &["build"],
        &["dist"],
        Some(output_hint("custom-dist", BuildSettingSource::Detected)),
    )
    .unwrap();

    assert_eq!(found.file_name().unwrap(), "custom-dist");
    assert!(!has_manifest);
}

#[test]
fn detected_root_allows_framework_refinement() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();

    let (found, _) = detect_output_dir(
        dir.path(),
        &["fallback"],
        &["dist"],
        Some(output_hint(".", BuildSettingSource::Detected)),
    )
    .unwrap();

    assert_eq!(found.file_name().unwrap(), "dist");
}

#[test]
fn detected_root_stays_root_when_framework_root_is_current_output() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("dist")).unwrap();

    let (found, has_manifest) = detect_output_dir(
        dir.path(),
        &["dist"],
        &["."],
        Some(output_hint(".", BuildSettingSource::Detected)),
    )
    .unwrap();

    assert_eq!(found, dir.path().join("."));
    assert!(!has_manifest);
}

#[test]
fn detected_parent_allows_framework_refinement_matrix() {
    let cases = [
        (".next", ".next/standalone"),
        (".output", ".output/public"),
        ("build", "build/client"),
        ("dist", "dist/client"),
    ];

    for (parent, child) in cases {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(child)).unwrap();

        let (found, _) = detect_output_dir(
            dir.path(),
            &["fallback"],
            &[child, parent],
            Some(output_hint(parent, BuildSettingSource::Detected)),
        )
        .unwrap();

        assert!(
            found.ends_with(child),
            "detected {parent} should refine to {child}, got {}",
            found.display()
        );
    }
}

// ── compute_aware_output_dirs ────────────────────────────────

#[test]
fn nextjs_default_ssr_includes_standalone_probe() {
    let detection = make_detection("nextjs", None);
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec![".next/standalone", ".next"]);
}

#[test]
fn nextjs_standalone_returns_standalone_first() {
    let detection = make_ssr_detection("nextjs", "output: 'standalone'");
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec![".next/standalone", ".next"]);
}

#[test]
fn nextjs_export_returns_out() {
    let ssr = crate::detect::types::SsrAnalysis {
        is_static_compatible: true,
        ssr_features: vec!["output: 'export' (static)".into()],
    };
    let detection = make_detection("nextjs", Some(ssr));
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec!["out"]);
}

#[test]
fn vite_delegates_to_presets() {
    let detection = make_detection("vite", None);
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec!["dist"]);
}

#[test]
fn nextjs_standalone_found_before_dot_next() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".next/standalone")).unwrap();
    std::fs::create_dir_all(dir.path().join(".next/server")).unwrap();

    let (found, _) = detect_output_dir(
        dir.path(),
        &["dist", ".output", "build"],
        &[".next/standalone", ".next"],
        None,
    )
    .unwrap();
    assert!(
        found.ends_with(".next/standalone"),
        "should find standalone first, got: {}",
        found.display()
    );
}

#[test]
fn nextjs_output_hints_allow_standalone_refinement() {
    for (label, source) in [
        ("preset", BuildSettingSource::Preset),
        ("detected", BuildSettingSource::Detected),
        ("user", BuildSettingSource::User),
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".next/standalone")).unwrap();
        std::fs::create_dir_all(dir.path().join(".next/server")).unwrap();
        let (found, _) = detect_output_dir(
            dir.path(),
            &["dist"],
            &[".next/standalone", ".next"],
            Some(output_hint(".next", source)),
        )
        .unwrap();
        assert!(
            found.ends_with(".next/standalone"),
            "{label}: {}",
            found.display()
        );
    }
}

#[test]
fn user_project_root_refinement_is_limited_to_next_like_frameworks() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".next/standalone")).unwrap();
    std::fs::create_dir(dir.path().join("out")).unwrap();

    let (found, _) = detect_output_dir_for_framework(
        dir.path(),
        &["dist"],
        &[".next/standalone", "out"],
        Some(output_hint(".", BuildSettingSource::User)),
        "nextjs",
    )
    .unwrap();
    assert!(found.ends_with(".next/standalone"));

    let (found, _) = detect_output_dir_for_framework(
        dir.path(),
        &["dist"],
        &[".next/standalone", "out"],
        Some(output_hint(".", BuildSettingSource::User)),
        "vite",
    )
    .unwrap();
    assert_eq!(found, dir.path().join("."));
}

#[test]
fn nextjs_output_hints_allow_static_export_refinement() {
    for (label, source) in [
        ("user", BuildSettingSource::User),
        ("detected", BuildSettingSource::Detected),
        ("preset", BuildSettingSource::Preset),
    ] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("out")).unwrap();
        std::fs::create_dir_all(dir.path().join(".next")).unwrap();
        let (found, _) = detect_output_dir(
            dir.path(),
            &["dist"],
            &["out"],
            Some(output_hint(".next", source)),
        )
        .unwrap();
        assert_eq!(found.file_name().unwrap(), "out", "{label}");
    }
}

#[test]
fn generic_process_user_output_dir_wins_over_root_framework_dir() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("hint-out")).unwrap();

    let (found, _) = detect_output_dir(
        dir.path(),
        &["dist"],
        &["."],
        Some(output_hint("hint-out", BuildSettingSource::User)),
    )
    .unwrap();

    assert_eq!(found.file_name().unwrap(), "hint-out");
}

// ── STATIC auto-gen in run_with_hint ─────────────────────────

fn make_static_detection(framework: &str) -> crate::detect::types::DetectionResult {
    let mut detection = make_detection(framework, None);
    detection.suggested_compute = crate::detect::types::ComputeType::Static;
    detection
}

#[tokio::test]
async fn static_project_without_adapter_auto_generates_manifest() {
    let dir = tempfile::tempdir().unwrap();
    // Create a "dist" output dir with a file but no .onreza/ subdir
    write_build_file(dir.path(), "dist/index.html", "<h1>hi</h1>");

    let detection = make_static_detection("vite");
    let result = build_fixture(dir.path(), Some(&detection), true, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("STATIC auto-gen should produce a manifest");
    assert_eq!(manifest.layers.len(), 1);
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
    assert_eq!(manifest.routes.len(), 1);
    assert_eq!(manifest.routes[0].pattern, "^/.*$");
}

#[tokio::test]
async fn package_backed_static_html_prefers_build_artifact_over_root() {
    let dir = tempfile::tempdir().unwrap();
    write_build_file(dir.path(), "index.html", "<h1>source</h1>");
    write_build_file(
        dir.path(),
        "package.json",
        r#"{"scripts":{"build":"vite build"}}"#,
    );
    write_build_file(dir.path(), "dist/index.html", "<h1>built</h1>");

    let result = build_fixture(dir.path(), None, true, None).await.unwrap();

    assert_eq!(result.output_dir, dir.path().join("dist"));
    let manifest = result
        .manifest
        .expect("STATIC auto-gen should produce a manifest");
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
}

#[tokio::test]
async fn package_backed_static_html_without_artifact_does_not_deploy_root() {
    let dir = tempfile::tempdir().unwrap();
    write_build_file(dir.path(), "index.html", "<h1>source</h1>");
    write_build_file(
        dir.path(),
        "package.json",
        r#"{"scripts":{"build":"echo no output"}}"#,
    );
    std::fs::create_dir(dir.path().join("node_modules")).unwrap();

    let err = build_fixture(dir.path(), None, true, None)
        .await
        .expect_err("package-backed static HTML without an artifact dir must fail");

    let msg = err.to_string();
    assert!(
        msg.contains("no output directory found"),
        "unexpected error: {msg}"
    );
    let coded = err
        .chain()
        .find_map(|cause| cause.downcast_ref::<crate::output::CodedError>())
        .expect("missing-output error must carry a CodedError");
    assert_eq!(coded.code, "MISSING_BUILD_OUTPUT");
}

#[tokio::test]
async fn explicit_compute_controls_inferred_ssr_manifests_at_the_authored_output_root() {
    use crate::detect::types::ComputeType;

    for recipe in ["nuxt", "astro", "nextjs", "nextjs-adapter"] {
        for (configured_compute, explicit_compute, expected_static) in [
            ("static", None, true),
            ("process", None, false),
            ("process", Some(ComputeType::Static), true),
            ("static", Some(ComputeType::Process), false),
        ] {
            for skip_validation in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let framework = if recipe == "nextjs-adapter" {
                    "nextjs"
                } else {
                    recipe
                };
                let entry = match framework {
                    "nuxt" => "server/index.mjs",
                    "astro" => "server/entry.mjs",
                    _ => "server.js",
                };
                write_build_file(dir.path(), &format!("custom-out/{entry}"), "// server");
                write_build_file(dir.path(), "custom-out/index.html", "<h1>export</h1>");
                if framework == "nextjs" {
                    write_build_file(dir.path(), ".next/static/chunks/main.js", "// app");
                }
                if recipe == "nextjs-adapter" {
                    write_nextjs_adapter_output(dir.path(), nextjs_static_outputs(dir.path()));
                }
                let mut config = nrz::config::ProjectConfig::default();
                config.project.framework = Some(framework.into());
                config.build.output_directory = Some("custom-out".into());
                config.deploy.compute = Some(configured_compute.into());
                let effective = nrz::config::EffectiveProjectConfig::from_project_config(
                    dir.path().to_owned(),
                    config,
                );
                let detection = make_ssr_detection(framework, "SSR configuration");
                let result = super::run_with_effective_config(
                    BuildArgs {
                        dir: dir.path().to_string_lossy().into_owned(),
                        skip_validation,
                    },
                    true,
                    &effective,
                    Some(&detection),
                    false,
                    dir.path(),
                    explicit_compute,
                    &[],
                )
                .await
                .unwrap();
                assert_eq!(result.output_dir, dir.path().join("custom-out"));
                let manifest = result.manifest.unwrap();
                assert_eq!(
                    manifest
                        .layers
                        .iter()
                        .any(|layer| layer.target == super::manifest::LayerTarget::Compute),
                    !expected_static,
                    "{recipe}: configured={configured_compute}, explicit={explicit_compute:?}, skip_validation={skip_validation}",
                );
                if expected_static {
                    assert_eq!(manifest.layers.len(), 1);
                    assert_eq!(manifest.layers[0].directory, ".");
                    assert_eq!(
                        manifest.layers[0].target,
                        super::manifest::LayerTarget::Static
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn configured_vite_static_output_generates_static_manifest_even_with_server_dep() {
    let dir = tempfile::tempdir().unwrap();
    write_build_file(
        dir.path(),
        "package.json",
        r#"{
          "scripts": {"build": "vite build"},
          "dependencies": {"express": "^4.19.0", "react": "^18.3.0"},
          "devDependencies": {"vite": "^5.0.0", "@vitejs/plugin-react": "^4.0.0"}
        }"#,
    );
    std::fs::write(dir.path().join("vite.config.js"), "x".repeat(600)).unwrap();
    std::fs::create_dir_all(dir.path().join("dist/assets")).unwrap();
    write_build_file(dir.path(), "dist/index.html", "<div id=\"root\"></div>");
    write_build_file(dir.path(), "dist/assets/index.js", "console.log('app')");

    let mut config = nrz::config::ProjectConfig::default();
    config.project.framework = Some("vite".into());
    let args = BuildArgs {
        dir: dir.path().to_string_lossy().into_owned(),
        skip_validation: true,
    };

    let result = run_with_hint(
        args,
        true,
        &config,
        None,
        Some(output_hint("dist", BuildSettingSource::Preset)),
    )
    .await
    .unwrap();

    assert_eq!(result.output_dir, dir.path().join("dist"));
    let manifest = result
        .manifest
        .expect("Vite static output should auto-generate STATIC manifest");
    assert_eq!(manifest.layers.len(), 1);
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
    assert!(manifest.layers[0].entry.is_none());
}

#[tokio::test]
async fn process_project_without_adapter_returns_no_manifest_from_build() {
    let dir = tempfile::tempdir().unwrap();
    // Create a "dist" output dir — no .onreza/ subdir, non-static detection
    write_build_file(dir.path(), "dist/server.js", "console.log('ok')");

    let detection = make_detection("other", None); // suggested_compute == Process
    let result = build_fixture(dir.path(), Some(&detection), true, None)
        .await
        .unwrap();

    // PROCESS without adapter: build returns None, deploy step will auto-gen manifest later
    assert!(result.manifest.is_none());
}

// ── prepare_nextjs_standalone ────────────────────────────────

#[test]
fn nextjs_standalone_prepares_static_with_correct_nesting() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    // Create .next/static/chunks/main.js in project dir
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");

    // Create server.js in output dir
    write_build_file(output.path(), "server.js", "// server");

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    // CDN static: _static/_next/static/chunks/main.js
    assert!(
        output
            .path()
            .join("_static/_next/static/chunks/main.js")
            .is_file()
    );
}

#[test]
fn nextjs_standalone_copies_static_for_server() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    write_build_file(project.path(), ".next/static/css/style.css", "body{}");
    write_build_file(output.path(), "server.js", "// server");

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    // Server-side: .next/static/css/style.css
    assert!(output.path().join(".next/static/css/style.css").is_file());
}

#[test]
fn nextjs_standalone_copies_public() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    write_build_file(project.path(), "public/favicon.ico", "icon");
    write_build_file(output.path(), "server.js", "// server");

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    assert!(output.path().join("public/favicon.ico").is_file());
}

#[tokio::test]
async fn nextjs_public_merge_preserves_build_output_in_both_manifest_paths() {
    for adapter in [false, true] {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let server = root.join(".next/standalone");
        write_build_file(&server, "server.js", "// server");
        write_build_file(root, ".next/static/chunks/main.js", "// main");
        if adapter {
            write_nextjs_adapter_output(root, nextjs_static_outputs(root));
        }

        for (path, contents) in [
            ("public/images/logo.png", "built"),
            ("public/file", "built file"),
            ("public/dir/child", "built child"),
            (".next/server/app/robots.txt.body", "metadata"),
            (".next/server/app/og/icon.png.body", "metadata"),
        ] {
            write_build_file(&server, path, contents);
        }
        for path in [
            "images/logo.png",
            "images/new.png",
            "file/child",
            "og",
            "dir",
            "robots.txt",
        ] {
            write_build_file(root, &format!("public/{path}"), "source");
        }

        for _ in 0..2 {
            let result = build_nextjs_fixture(root, None).await;
            let manifest = result.manifest.unwrap();
            assert_eq!(manifest.meta.is_some(), adapter);
            assert!(
                manifest
                    .layers
                    .iter()
                    .any(|layer| layer.directory == "public")
            );
            for (path, expected) in [
                ("images/logo.png", "built"),
                ("images/new.png", "source"),
                ("file", "built file"),
                ("og", "source"),
                ("dir/child", "built child"),
                ("robots.txt", "source"),
            ] {
                let file = result.output_dir.join("public").join(path);
                assert_eq!(std::fs::read_to_string(file).unwrap(), expected, "{path}");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn nextjs_public_merge_allows_shared_workspace_assets_without_recursing_into_output() {
    let workspace = tempfile::tempdir().unwrap();
    let project = workspace.path().join("apps/site");
    let server = project.join(".next/standalone");
    write_build_file(&server, "public/partial", "built");
    write_build_file(workspace.path(), "shared/logo.png", "shared");
    let link = project.join("public");
    let prepare = || {
        super::prepare_nextjs_standalone_for_server(
            workspace.path(),
            &project,
            &server,
            &server,
            false,
            true,
        )
        .unwrap()
    };
    std::os::unix::fs::symlink("../../shared", &link).unwrap();
    prepare();
    assert_eq!(
        std::fs::read(server.join("public/logo.png")).unwrap(),
        b"shared"
    );

    let outside = tempfile::tempdir().unwrap();
    write_build_file(outside.path(), "private", "outside");
    for target in [outside.path(), project.as_path()] {
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(target, &link).unwrap();
        prepare();
        assert!(!server.join("public/private").exists());
        assert!(!server.join("public/.next").exists());
    }
}

#[tokio::test]
async fn nextjs_public_merge_never_shadows_next_index_or_base_path_routes() {
    for adapter in [false, true] {
        for (file, base_path) in [
            ("index.html", ""),
            ("about/index.html", ""),
            ("logo.png", "/docs"),
        ] {
            let project = tempfile::tempdir().unwrap();
            let root = project.path();
            let server = root.join(".next/standalone");
            write_build_file(&server, "server.js", "// server");
            write_build_file(&server, "public/traced.txt", "built");
            write_build_file(root, ".next/static/main.js", "// main");
            write_build_file(root, &format!("public/{file}"), "source");
            let config = serde_json::json!({"basePath":base_path});
            if adapter {
                let descriptor = serde_json::json!({
                    "version":1, "adapter":{"name":"@onreza/nrz-next-adapter"}, "config":config
                });
                write_build_file(
                    root,
                    ".onreza/next-adapter-output.json",
                    &descriptor.to_string(),
                );
            } else {
                write_build_file(&server, ".next/routes-manifest.json", &config.to_string());
            }
            let result = build_nextjs_fixture(root, None).await;
            assert!(result.output_dir.join("public").join(file).is_file());
            assert!(
                result
                    .manifest
                    .unwrap()
                    .layers
                    .iter()
                    .all(|l| l.directory != "public")
            );
        }
    }
}

#[tokio::test]
async fn legacy_static_layers_defer_to_next_for_pre_files_rules() {
    for (file, contents, safe) in [
        (
            "routes-manifest.json",
            r#"{"redirects":[{"internal":true}]}"#,
            true,
        ),
        (
            "routes-manifest.json",
            r#"{"redirects":[{"source":"/a"}]}"#,
            false,
        ),
        (
            "routes-manifest.json",
            r#"{"headers":[{"source":"/a"}]}"#,
            false,
        ),
        (
            "routes-manifest.json",
            r#"{"rewrites":{"beforeFiles":[{"source":"/a"}]}}"#,
            false,
        ),
        ("routes-manifest.json", r#"{"basePath":"/docs"}"#, false),
        ("routes-manifest.json", "invalid", false),
        (
            "server/middleware-manifest.json",
            r#"{"middleware":{"/":{}}}"#,
            false,
        ),
        (
            "server/functions-config-manifest.json",
            r#"{"functions":{"/_middleware":{}}}"#,
            false,
        ),
    ] {
        let project = tempfile::tempdir().unwrap();
        let server = project.path().join(".next/standalone");
        write_build_file(&server, "server.js", "// server");
        write_build_file(project.path(), ".next/static/main.js", "chunk");
        write_build_file(&server, "public/a", "asset");
        write_build_file(&server, &format!(".next/{file}"), contents);
        let result = build_nextjs_fixture(project.path(), None).await;
        assert!(server.join(".next/static/main.js").is_file());
        assert_eq!(
            result.manifest.unwrap().layers.len(),
            if safe { 3 } else { 1 },
            "{contents}"
        );
    }
}

#[cfg(unix)]
#[test]
fn nextjs_public_merge_rejects_destination_symlinks() {
    for link in ["public", "public/images", "public/images/logo.png"] {
        let project = tempfile::tempdir().unwrap();
        let output = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write_build_file(project.path(), "public/images/logo.png", "source");
        let dst = output.path().join(link);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        let target = if link.ends_with(".png") {
            outside.path().join("missing")
        } else {
            outside.path().to_owned()
        };
        std::os::unix::fs::symlink(target, dst).unwrap();

        let error = prepare_nextjs_standalone(project.path(), output.path(), true).unwrap_err();
        assert!(error.to_string().contains("symbolic link"), "{error}");
        assert_eq!(outside.path().read_dir().unwrap().count(), 0);
    }
}

#[tokio::test]
async fn nextjs_public_merge_respects_compute_routing_without_middleware() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    write_build_file(root, ".next/standalone/server.js", "// server");
    write_build_file(root, ".next/standalone/public/existing.txt", "built");
    write_build_file(root, "public/late.txt", "source");
    write_build_file(
        root,
        ".onreza/next-adapter-output.json",
        r#"{
        "version": 1,
        "adapter": {"name": "@onreza/nrz-next-adapter"},
        "routing": {"afterFiles": [{"source": "/late.txt", "destination": "/dynamic"}]},
        "outputs": {}
    }"#,
    );

    let result = build_nextjs_fixture(root, None).await;
    assert!(result.output_dir.join("public/late.txt").is_file());
    let manifest = result.manifest.unwrap();
    assert_eq!(manifest.layers.len(), 1);
    assert_eq!(manifest.layers[0].name, "server");
}

#[test]
fn nextjs_standalone_without_public_dir() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    // No public/ dir in project
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");
    write_build_file(output.path(), "server.js", "// server");

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    // public/ should not exist in output
    assert!(!output.path().join("public").is_dir());
    // _static/ should still be created
    assert!(
        output
            .path()
            .join("_static/_next/static/chunks/main.js")
            .is_file()
    );
}

#[test]
fn nextjs_standalone_does_not_overwrite_existing() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    write_build_file(project.path(), ".next/static/chunks/main.js", "// original");

    write_build_file(project.path(), ".next/static/chunks/lazy.js", "// missing");
    // Pre-create destination with different content — simulates a previous build
    // or an adapter that already prepared the output. prepare_nextjs_standalone
    // must not overwrite to avoid clobbering adapter-generated files.
    write_build_file(
        output.path(),
        "_static/_next/static/chunks/main.js",
        "// existing",
    );
    write_build_file(
        output.path(),
        ".next/static/chunks/main.js",
        "// existing-server",
    );

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    // Existing content should not be overwritten
    let cdn_content =
        std::fs::read_to_string(output.path().join("_static/_next/static/chunks/main.js")).unwrap();
    assert_eq!(cdn_content, "// existing");
    let server_content =
        std::fs::read_to_string(output.path().join(".next/static/chunks/main.js")).unwrap();
    assert_eq!(server_content, "// existing-server");
    for dir in [".next/static", "_static/_next/static"] {
        assert_eq!(
            std::fs::read_to_string(output.path().join(dir).join("chunks/lazy.js")).unwrap(),
            "// missing"
        );
    }
}

#[cfg(unix)]
#[test]
fn nextjs_standalone_prunes_broken_pnpm_hoist_symlinks() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    write_build_file(output.path(), "server.js", "// server");
    let pnpm_hoist = output.path().join("node_modules/.pnpm/node_modules");
    std::fs::create_dir_all(&pnpm_hoist).unwrap();
    std::fs::create_dir_all(
        output
            .path()
            .join("node_modules/.pnpm/left-pad@1.3.0/node_modules/left-pad"),
    )
    .unwrap();
    std::fs::create_dir_all(pnpm_hoist.join("@scope")).unwrap();
    std::fs::create_dir_all(
        output
            .path()
            .join("node_modules/.pnpm/@scope+valid@1.0.0/node_modules/@scope/valid"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        "../missing-semver@6.3.1/node_modules/semver",
        pnpm_hoist.join("semver"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        "../left-pad@1.3.0/node_modules/left-pad",
        pnpm_hoist.join("left-pad"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        "../../missing-scope@1.0.0/node_modules/@scope/pkg",
        pnpm_hoist.join("@scope/pkg"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        "../../@scope+valid@1.0.0/node_modules/@scope/valid",
        pnpm_hoist.join("@scope/valid"),
    )
    .unwrap();

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    assert!(!pnpm_hoist.join("semver").exists());
    assert!(pnpm_hoist.join("left-pad").exists());
    assert!(!pnpm_hoist.join("@scope/pkg").exists());
    assert!(pnpm_hoist.join("@scope/valid").exists());
}

#[cfg(unix)]
#[test]
fn nextjs_standalone_does_not_prune_symlinked_pnpm_hoist_directory() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write_build_file(output.path(), "server.js", "// server");
    std::os::unix::fs::symlink("missing", outside.path().join("victim")).unwrap();
    std::fs::create_dir_all(output.path().join("node_modules/.pnpm")).unwrap();
    std::os::unix::fs::symlink(
        outside.path(),
        output.path().join("node_modules/.pnpm/node_modules"),
    )
    .unwrap();

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    assert!(std::fs::symlink_metadata(outside.path().join("victim")).is_ok());
}

#[cfg(unix)]
#[test]
fn nextjs_static_merge_rejects_symlinked_parent() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write_build_file(output.path(), "server.js", "// server");
    write_build_file(project.path(), ".next/static/main.js", "chunk");
    std::os::unix::fs::symlink(outside.path(), output.path().join("_static")).unwrap();

    let error = prepare_nextjs_standalone(project.path(), output.path(), true).unwrap_err();

    assert!(
        error
            .to_string()
            .contains("destination directory must not be a symbolic link"),
        "{error}"
    );
    assert!(!outside.path().join("_next").exists());
}

#[tokio::test]
async fn nextjs_standalone_run_with_hint_generates_manifest() {
    let project = tempfile::tempdir().unwrap();

    // Create Next.js standalone output structure
    write_build_file(project.path(), ".next/standalone/server.js", "// server");
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");
    write_build_file(project.path(), "public/favicon.ico", "icon");

    let detection = make_ssr_detection("nextjs", "output: 'standalone'");
    let result = build_fixture(project.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("Next.js standalone should produce a manifest");
    assert_eq!(manifest.layers.len(), 3);
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
    assert_eq!(manifest.layers[0].directory, "_static");
    assert_eq!(
        manifest.layers[1].target,
        super::manifest::LayerTarget::Static
    );
    assert_eq!(manifest.layers[1].directory, "public");
    assert_eq!(
        manifest.layers[2].target,
        super::manifest::LayerTarget::Compute
    );
    assert_eq!(manifest.layers[2].entry.as_deref(), Some("server.js"));
    let runtime = manifest.layers[2]
        .runtime
        .as_ref()
        .expect("managed SSR build declaration");
    // Existing output has no measured build toolchain.
    assert_eq!(runtime.build_runtime_version.as_deref(), Some("node"));
    assert!(runtime.application_runtime.is_none());
    assert!(
        manifest.layers[..2]
            .iter()
            .all(|layer| layer.runtime.is_none())
    );
    assert_eq!(manifest.routes.len(), 3);

    // Verify files were copied correctly
    let output = &result.output_dir;
    assert!(output.join("_static/_next/static/chunks/main.js").is_file());
    assert!(output.join(".next/static/chunks/main.js").is_file());
    assert!(output.join("public/favicon.ico").is_file());
}

#[tokio::test]
async fn nextjs_adapter_descriptor_generates_manifest_before_legacy_standalone() {
    let project = tempfile::tempdir().unwrap();

    write_build_file(project.path(), ".next/standalone/server.js", "// server");
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");
    write_build_file(
        project.path(),
        ".next/server/app/index.html",
        "<main>Home</main>",
    );
    write_build_file(project.path(), "public/robots.txt", "User-agent: *");
    let mut outputs = nextjs_static_outputs(project.path());
    outputs["prerenders"] = serde_json::json!([
      {
        "type": "PRERENDER",
        "pathname": "/",
        "fallback": {
          "filePath": project.path().join(".next/server/app/index.html"),
          "initialHeaders": {
            "content-type": "text/html; charset=utf-8"
          },
          "initialRevalidate": false
        }
      }
    ]);
    write_nextjs_adapter_output(project.path(), outputs);

    let result = build_nextjs_fixture(project.path(), None).await;

    let manifest = result
        .manifest
        .expect("Next.js adapter descriptor should produce a manifest");
    assert_eq!(manifest.layers.len(), 4);
    assert_eq!(manifest.layers[0].directory, "_static");
    assert_eq!(manifest.routes[0].pattern, "^/.*$");
    assert_eq!(manifest.routes[0].fallthrough, Some(true));
    assert_eq!(manifest.layers[1].name, "prerendered");
    assert_eq!(manifest.layers[1].directory, "_prerender");
    assert_eq!(manifest.routes[1].fallthrough, Some(true));
    assert_eq!(manifest.layers[2].name, "public-assets");
    assert_eq!(manifest.layers[2].directory, "public");
    assert_eq!(manifest.routes[2].fallthrough, Some(true));
    assert_eq!(manifest.layers[3].entry.as_deref(), Some("server.js"));
    let prerender = manifest.prerender.as_ref().expect("prerender config");
    assert_eq!(prerender.layer, "prerendered");
    assert_eq!(prerender.pages["/"].html, "index.html");
    assert_eq!(
        manifest
            .meta
            .as_ref()
            .and_then(|meta| meta.pointer("/adapter/name"))
            .and_then(|value| value.as_str()),
        Some("@onreza/nrz-next-adapter")
    );
    assert_eq!(
        manifest
            .meta
            .as_ref()
            .and_then(|meta| meta.pointer("/framework/version"))
            .and_then(|value| value.as_str()),
        Some("16.2.9")
    );
    assert_eq!(
        manifest
            .meta
            .as_ref()
            .and_then(|meta| meta.pointer("/next/adapterCompatibility/outputs/staticFiles"))
            .and_then(|value| value.as_u64()),
        Some(1)
    );
    assert_eq!(
        manifest
            .meta
            .as_ref()
            .and_then(|meta| {
                meta.pointer("/next/adapterCompatibility/platform/prerenders/staticLayerCount")
            })
            .and_then(|value| value.as_u64()),
        Some(1)
    );
    assert!(
        result
            .output_dir
            .join("_static/_next/static/chunks/main.js")
            .is_file()
    );
    assert!(result.output_dir.join("_prerender/index.html").is_file());
    assert!(result.output_dir.join("public/robots.txt").is_file());
}

#[tokio::test]
async fn nextjs_adapter_manifest_meta_stays_compact_for_many_isr_routes() {
    let project = tempfile::tempdir().unwrap();

    write_build_file(project.path(), ".next/standalone/server.js", "// server");
    let prerenders = (0..300)
        .map(|index| {
            serde_json::json!({
                "type": "PRERENDER",
                "id": format!("/blog/post-{index}"),
                "pathname": format!("/blog/post-{index}"),
                "fallback": {
                    "filePath": format!("/tmp/next/.next/server/app/blog/post-{index}.html"),
                    "initialHeaders": { "content-type": "text/html; charset=utf-8" },
                    "initialRevalidate": 60,
                    "initialExpiration": 31_536_000
                }
            })
        })
        .collect::<Vec<_>>();
    write_nextjs_adapter_output(
        project.path(),
        serde_json::json!({ "prerenders": prerenders }),
    );

    let result = build_nextjs_fixture(project.path(), None).await;

    let manifest = result
        .manifest
        .expect("Next.js adapter descriptor should produce a manifest");
    let meta = manifest.meta.as_ref().expect("adapter metadata");
    let meta_size = serde_json::to_string(meta).unwrap().len();
    assert!(
        meta_size <= 16_384,
        "adapter metadata must stay within platform manifest limit, got {meta_size} bytes"
    );
    assert_eq!(
        meta.pointer("/next/adapterCompatibility/platform/prerenders/isrCount")
            .and_then(|value| value.as_u64()),
        Some(300)
    );
    assert!(
        meta.pointer("/next/adapterCompatibility/platform/prerenders/routes")
            .is_none()
    );
    assert!(
        meta.pointer("/next/adapterCompatibility/platform/nextCache/routes")
            .is_none()
    );
}

#[tokio::test]
async fn nextjs_adapter_descriptor_with_middleware_uses_compute_fallback() {
    let (project, outputs) = nextjs_middleware_project();
    write_nextjs_adapter_output(project.path(), outputs);

    let result = build_nextjs_fixture(project.path(), None).await;

    let manifest = result
        .manifest
        .expect("Next.js adapter descriptor should produce a manifest");
    assert_eq!(manifest.layers.len(), 1);
    assert_eq!(manifest.layers[0].name, "server");
    assert_eq!(manifest.layers[0].entry.as_deref(), Some("server.js"));
    assert_eq!(manifest.routes.len(), 1);
    assert_eq!(
        manifest
            .meta
            .as_ref()
            .and_then(|meta| meta.pointer("/next/adapterCompatibility/platform/staticFiles/status"))
            .and_then(|value| value.as_str()),
        Some("compute_fallback")
    );
    assert_eq!(
        manifest
            .meta
            .as_ref()
            .and_then(|meta| meta.pointer("/next/adapterCompatibility/platform/middleware/status"))
            .and_then(|value| value.as_str()),
        Some("compute_fallback_edge_runtime")
    );
    assert!(
        result
            .output_dir
            .join(".next/static/chunks/main.js")
            .is_file()
    );
    assert!(result.output_dir.join("public/robots.txt").is_file());
    assert!(
        !result
            .output_dir
            .join("_static/_next/static/chunks/main.js")
            .exists()
    );
}

#[tokio::test]
async fn nextjs_adapter_descriptor_with_disjoint_middleware_keeps_static_layers() {
    let (project, mut outputs) = nextjs_middleware_project();
    outputs["middleware"]["config"] = serde_json::json!({
      "matchers": [
        {
          "source": "/private/:path*",
          "sourceRegex": "^(?:\\\\/(_next\\\\/data\\\\/[^/]{1,}))?\\\\/private(?:\\\\/((?:[^\\\\/#\\\\?]+?)(?:\\\\/(?:[^\\\\/#\\\\?]+?))*))?(\\\\.json|\\\\.rsc)?[\\\\/#\\\\?]?$"
        }
      ]
    });
    write_nextjs_adapter_output(project.path(), outputs);

    let result = build_nextjs_fixture(project.path(), None).await;

    let manifest = result
        .manifest
        .expect("Next.js adapter descriptor should produce a manifest");
    assert_eq!(manifest.layers.len(), 3);
    assert_eq!(manifest.layers[0].name, "static-assets");
    assert_eq!(manifest.layers[1].name, "public-assets");
    assert_eq!(manifest.layers[2].name, "server");
    assert_eq!(
        manifest
            .meta
            .as_ref()
            .and_then(|meta| meta.pointer("/next/adapterCompatibility/platform/staticFiles/status"))
            .and_then(|value| value.as_str()),
        Some("guarded_static_split")
    );
    assert!(
        result
            .output_dir
            .join("_static/_next/static/chunks/main.js")
            .is_file()
    );
    assert!(result.output_dir.join("public/robots.txt").is_file());
}

#[tokio::test]
async fn nextjs_detected_monorepo_standalone_keeps_bundle_root_and_nested_entry() {
    let project = tempfile::tempdir().unwrap();

    let root = project.path().join(".next/standalone");
    let app = root.join("peerpulse");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("server.js"), "// server").unwrap();
    std::fs::create_dir_all(root.join("node_modules/shared")).unwrap();
    std::fs::write(root.join("node_modules/shared/index.js"), "// shared").unwrap();
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");

    let result = build_nextjs_fixture(
        project.path(),
        Some(output_hint(".next", BuildSettingSource::Detected)),
    )
    .await;

    assert!(result.output_dir.ends_with(".next/standalone"));
    assert!(
        result
            .output_dir
            .join("node_modules/shared/index.js")
            .is_file()
    );
    let manifest = result
        .manifest
        .expect("nested Next.js standalone output should produce a manifest");
    assert_eq!(
        manifest.layers.last().unwrap().entry.as_deref(),
        Some("peerpulse/server.js")
    );
    assert!(
        result
            .output_dir
            .join("peerpulse/_static/_next/static/chunks/main.js")
            .is_file()
    );
}

#[tokio::test]
async fn nextjs_nested_standalone_copies_prisma_to_bundle_root() {
    let project = tempfile::tempdir().unwrap();

    let root = project.path().join(".next/standalone");
    let app = root.join("peerpulse");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("server.js"), "// server").unwrap();
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");

    let prisma = project.path().join("node_modules/@prisma/client-root");
    std::fs::create_dir_all(&prisma).unwrap();
    std::fs::write(prisma.join("index.js"), "// prisma").unwrap();

    let result = build_nextjs_fixture(
        project.path(),
        Some(output_hint(".next", BuildSettingSource::Detected)),
    )
    .await;

    assert!(result.output_dir.ends_with(".next/standalone"));
    assert!(
        root.join("node_modules/@prisma/client-root/index.js")
            .is_file()
    );
    assert!(
        !app.join("node_modules/@prisma/client-root/index.js")
            .exists()
    );
}

#[tokio::test]
async fn nextjs_application_can_be_named_public() {
    let project = tempfile::tempdir().unwrap();
    let server = project.path().join(".next/standalone/apps/public");
    write_build_file(&server, "server.js", "// entry");
    write_build_file(&server, ".next/BUILD_ID", "build");
    write_build_file(&server, "public/server.js", "// asset");
    assert_nested_nextjs_entry(project.path(), "apps/public/server.js", "public app").await;
}

#[tokio::test]
async fn nextjs_nested_standalone_selects_app_entry_over_traced_files() {
    let generated_server = "process.env.__NEXT_PRIVATE_STANDALONE_CONFIG = '{}'; require('next/dist/server/lib/start-server');";
    for (label, app_server, traced_server) in [
        (
            "ignores traced server.js",
            generated_server,
            "// traced workspace helper",
        ),
        (
            "prefers app shape over generated traced file",
            "// app server",
            generated_server,
        ),
    ] {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(
            project
                .path()
                .join(".next/standalone/apps/web/.next/server"),
        )
        .unwrap();
        write_build_file(
            project.path(),
            ".next/standalone/apps/web/server.js",
            app_server,
        );
        write_build_file(
            project.path(),
            ".next/standalone/packages/api/server.js",
            traced_server,
        );
        write_build_file(project.path(), ".next/static/chunks/main.js", "// main");
        write_build_file(
            project.path(),
            ".next/standalone/server.js",
            "// traced root helper",
        );
        write_build_file(
            project.path(),
            ".next/standalone/public/server.js",
            generated_server,
        );
        assert_nested_nextjs_entry(project.path(), "apps/web/server.js", label).await;
    }
}

#[tokio::test]
async fn nextjs_monorepo_standalone_nested_server_generates_manifest() {
    let project = tempfile::tempdir().unwrap();

    write_build_file(
        project.path(),
        ".next/standalone/peerpulse/server.js",
        "// server",
    );
    std::fs::create_dir_all(
        project
            .path()
            .join(".next/standalone/peerpulse/node_modules/next/dist/server/typescript/rules"),
    )
    .unwrap();
    std::fs::write(
        project.path().join(
            ".next/standalone/peerpulse/node_modules/next/dist/server/typescript/rules/server.js",
        ),
        "// not the app entry",
    )
    .unwrap();
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");

    let result = build_nextjs_fixture(
        project.path(),
        Some(output_hint(".next", BuildSettingSource::Detected)),
    )
    .await;

    assert!(result.output_dir.ends_with(".next/standalone"));
    let manifest = result
        .manifest
        .expect("nested Next.js standalone output should produce a manifest");
    assert_eq!(
        manifest.layers.last().unwrap().entry.as_deref(),
        Some("peerpulse/server.js")
    );
    assert!(
        result
            .output_dir
            .join("peerpulse/_static/_next/static/chunks/main.js")
            .is_file()
    );
}

#[tokio::test]
async fn nextjs_user_standalone_output_dir_is_not_rewritten() {
    let project = tempfile::tempdir().unwrap();

    write_build_file(
        project.path(),
        ".next/standalone/peerpulse/server.js",
        "// server",
    );
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");

    let result = build_nextjs_fixture(
        project.path(),
        Some(output_hint(".next/standalone", BuildSettingSource::User)),
    )
    .await;

    assert_eq!(result.output_dir, project.path().join(".next/standalone"));
    let manifest = result
        .manifest
        .expect("USER standalone output should produce a manifest");
    assert_eq!(
        manifest.layers.last().unwrap().entry.as_deref(),
        Some("peerpulse/server.js")
    );
}

#[tokio::test]
async fn nextjs_user_root_run_with_hint_preserves_root_manifest() {
    let project = tempfile::tempdir().unwrap();

    write_build_file(
        project.path(),
        ".onreza/manifest.json",
        r#"{
    "version": 2,
    "layers": [
        {
            "name": "root-static",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "root-static"
        }
    ]
}"#,
    );
    write_build_file(project.path(), ".next/standalone/server.js", "// server");

    let detection = make_detection("nextjs", None);
    let result = build_fixture(
        project.path(),
        Some(&detection),
        true,
        Some(output_hint(".", BuildSettingSource::User)),
    )
    .await
    .unwrap();

    assert_eq!(
        result.output_dir,
        project.path().canonicalize().unwrap().join(".")
    );
    let manifest = result
        .manifest
        .expect("USER root output should preserve its explicit root manifest");
    assert_eq!(manifest.layers.len(), 1);
    assert_eq!(manifest.layers[0].name, "root-static");
}

#[tokio::test]
async fn nextjs_user_dot_next_run_with_hint_uses_standalone_artifact() {
    let project = tempfile::tempdir().unwrap();

    write_build_file(project.path(), ".next/standalone/server.js", "// server");
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");

    let result = build_nextjs_fixture(
        project.path(),
        Some(output_hint(".next", BuildSettingSource::User)),
    )
    .await;

    assert_eq!(result.output_dir, project.path().join(".next/standalone"));
    let manifest = result
        .manifest
        .expect("USER .next should use Next.js standalone artifact when present");
    assert_eq!(
        manifest.layers.last().unwrap().entry.as_deref(),
        Some("server.js")
    );
}

#[tokio::test]
async fn nextjs_standalone_run_with_hint_without_public_generates_2_layer_manifest() {
    let project = tempfile::tempdir().unwrap();

    // Create Next.js standalone without public/
    write_build_file(project.path(), ".next/standalone/server.js", "// server");
    write_build_file(project.path(), ".next/static/chunks/main.js", "// main");

    let detection = make_ssr_detection("nextjs", "output: 'standalone'");
    let result = build_fixture(project.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("Next.js standalone should produce a manifest");
    assert_eq!(manifest.layers.len(), 2, "no public/ → 2 layers");
    assert_eq!(manifest.routes.len(), 2, "no public/ → 2 routes");
    assert_eq!(manifest.layers[0].directory, "_static");
    assert_eq!(manifest.layers[1].directory, ".");
}

#[test]
fn nextjs_standalone_without_next_static_dir() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    // No .next/static/ at all — prepare should succeed but not create _static/
    write_build_file(output.path(), "server.js", "// server");

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    assert!(!output.path().join("_static").exists());
    assert!(!output.path().join(".next/static").exists());
}

#[tokio::test]
async fn nextjs_standalone_missing_server_js_is_error() {
    let project = tempfile::tempdir().unwrap();

    // Create standalone dir WITHOUT server.js
    std::fs::create_dir_all(project.path().join(".next/standalone")).unwrap();

    let detection = make_ssr_detection("nextjs", "output: 'standalone'");
    let err = build_fixture(project.path(), Some(&detection), false, None)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("server.js not found"),
        "expected server.js error, got: {err}"
    );
}

#[test]
fn copy_dir_recursive_skips_symlinks() {
    let src = tempfile::tempdir().unwrap();
    write_build_file(src.path(), "real.txt", "real content");
    std::os::unix::fs::symlink(src.path().join("real.txt"), src.path().join("link.txt")).unwrap();

    let dst = tempfile::tempdir().unwrap();
    let dst_sub = dst.path().join("out");
    copy_dir_recursive(src.path(), &dst_sub).unwrap();

    assert!(dst_sub.join("real.txt").is_file());
    assert!(
        !dst_sub.join("link.txt").exists(),
        "symlinks should be skipped"
    );
}

#[test]
fn copy_dir_recursive_empty_src_creates_dst() {
    let src = tempfile::tempdir().unwrap();
    // src is empty — no files at all
    let dst = tempfile::tempdir().unwrap();
    let dst_sub = dst.path().join("out");

    copy_dir_recursive(src.path(), &dst_sub).unwrap();

    assert!(dst_sub.is_dir(), "empty src should still create dst");
    assert_eq!(
        std::fs::read_dir(&dst_sub).unwrap().count(),
        0,
        "dst should be empty"
    );
}

#[test]
fn copy_dir_recursive_nested_directories() {
    let src = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(src.path().join("a/b/c")).unwrap();
    write_build_file(src.path(), "root.txt", "root");
    write_build_file(src.path(), "a/level1.txt", "l1");
    write_build_file(src.path(), "a/b/level2.txt", "l2");
    write_build_file(src.path(), "a/b/c/level3.txt", "l3");

    let dst = tempfile::tempdir().unwrap();
    let dst_sub = dst.path().join("out");
    copy_dir_recursive(src.path(), &dst_sub).unwrap();

    assert_eq!(
        std::fs::read_to_string(dst_sub.join("root.txt")).unwrap(),
        "root"
    );
    assert_eq!(
        std::fs::read_to_string(dst_sub.join("a/level1.txt")).unwrap(),
        "l1"
    );
    assert_eq!(
        std::fs::read_to_string(dst_sub.join("a/b/level2.txt")).unwrap(),
        "l2"
    );
    assert_eq!(
        std::fs::read_to_string(dst_sub.join("a/b/c/level3.txt")).unwrap(),
        "l3"
    );
}

#[tokio::test]
async fn standalone_without_static_files_keeps_route_bodies_in_compute() {
    for adapter in [false, true] {
        let project = tempfile::tempdir().unwrap();
        let server = project.path().join(".next/standalone");
        write_build_file(&server, "server.js", "// server");
        write_build_file(&server, ".next/server/app/feed.json.body", "response");
        if adapter {
            write_nextjs_adapter_output(project.path(), serde_json::json!({}));
        }
        let manifest = build_nextjs_fixture(project.path(), None)
            .await
            .manifest
            .unwrap();
        assert_eq!(manifest.layers.len(), 1);
        assert_eq!(manifest.layers[0].name, "server");
        assert!(!server.join("public").exists());
    }
}

#[tokio::test]
async fn nextjs_prerenders_do_not_shadow_public_indexes_or_app_routes() {
    for base in ["", "/docs"] {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write_build_file(root, ".next/standalone/server.js", "// server");
        write_build_file(root, "public/index.html", "public");
        write_build_file(root, "public/about/index.html", "about public");
        let mut pages = Vec::new();
        for (pathname, name, kind, status) in [
            ("/", "index.html", "page", 200),
            ("/about", "about.html", "page", 200),
            ("/feed", "feed.body", "route", 200),
            ("/old", "old.body", "unknown", 200),
            ("/custom", "custom.html", "route", 200),
            ("/error", "error.html", "page", 404),
            ("/other.html", "other.html", "page", 200),
            ("/name%20here", "name.html", "page", 200),
        ] {
            let file = format!(".next/server/app/{name}");
            write_build_file(root, &file, "html");
            let pathname = format!("{base}{pathname}");
            pages.push(serde_json::json!({
                "type":"PRERENDER","pathname":pathname,"routeType":kind,
                "fallback":{"filePath":root.join(file),"initialStatus":status,
                  "initialHeaders":{"content-type":"text/html"},"initialRevalidate":false}
            }));
        }
        let descriptor = serde_json::json!({
            "version":1,"adapter":{"name":"@onreza/nrz-next-adapter"},
            "config":{"basePath":base},
            "outputs":{"prerenders":pages,"appRoutes":[{"pathname":format!("{base}/about/index.html")}]}
        });
        write_build_file(
            root,
            ".onreza/next-adapter-output.json",
            &descriptor.to_string(),
        );
        let manifest = build_nextjs_fixture(root, None).await.manifest.unwrap();
        let compatibility = super::nextjs_adapter_compatibility(&manifest).unwrap();
        assert_eq!(
            compatibility["platform"]["prerenders"]["staticLayerCount"],
            2
        );
        assert_eq!(manifest.prerender.as_ref().unwrap().pages.len(), 2);
        for (url, layer) in [
            ("/", "prerendered"),
            ("/about", "prerendered"),
            ("/index.html", "server"),
            ("/about/index.html", "server"),
        ] {
            let path = format!("{base}{url}");
            let route = manifest
                .routes
                .iter()
                .find(|r| regex::Regex::new(&r.pattern).unwrap().is_match(&path))
                .unwrap();
            assert_eq!(route.layer, layer, "{path}");
        }
    }
}

#[tokio::test]
async fn nextjs_staging_never_republishes_unmapped_files() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    write_build_file(root, ".next/standalone/server.js", "// server");
    let mut outputs = serde_json::json!({"staticFiles": [], "prerenders": []});
    for name in ["keep", "remove"] {
        let html = format!(".next/server/app/{name}.html");
        let js = format!(".next/static/{name}.js");
        write_build_file(root, &html, "page");
        write_build_file(root, &js, "chunk");
        outputs["staticFiles"].as_array_mut().unwrap().push(serde_json::json!({
            "type":"STATIC_FILE", "pathname":format!("/_next/static/{name}.js"),"filePath":root.join(js)
        }));
        outputs["prerenders"].as_array_mut().unwrap().push(serde_json::json!({
            "type":"PRERENDER","pathname":format!("/{name}"),
            "fallback":{"filePath":root.join(html),"initialHeaders":{"content-type":"text/html"},"initialRevalidate":false}
        }));
    }
    write_nextjs_adapter_output(root, outputs.clone());
    let first = build_nextjs_fixture(root, None).await;
    assert_eq!(first.manifest.unwrap().layers.len(), 3);
    for key in ["staticFiles", "prerenders"] {
        outputs[key].as_array_mut().unwrap().pop();
    }
    write_nextjs_adapter_output(root, outputs);
    let next = build_nextjs_fixture(root, None).await.manifest.unwrap();
    assert_eq!(next.layers.len(), 1);
    assert_eq!(next.layers[0].name, "server");
    let compatibility = super::nextjs_adapter_compatibility(&next).unwrap();
    for key in ["staticFiles", "prerenders"] {
        assert_eq!(compatibility["platform"][key]["staticLayerCount"], 0);
        assert_eq!(compatibility["platform"][key]["status"], "compute_fallback");
    }
    assert!(
        first
            .output_dir
            .join("_static/_next/static/remove.js")
            .is_file()
    );
}

// ── SSR auto-manifest: Nuxt ─────────────────────────────────

#[tokio::test]
async fn nuxt_ssr_generates_manifest() {
    let dir = tempfile::tempdir().unwrap();

    // Create Nuxt .output/ structure
    write_build_file(dir.path(), ".output/public/_nuxt/entry.abc123.js", "// app");
    write_build_file(dir.path(), ".output/server/index.mjs", "// server");

    let detection = make_ssr_detection("nuxt", "server/api/ routes");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result.manifest.expect("Nuxt SSR should produce a manifest");
    assert_eq!(manifest.layers.len(), 2);
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
    assert_eq!(manifest.layers[0].directory, "public");
    assert_eq!(
        manifest.layers[1].target,
        super::manifest::LayerTarget::Compute
    );
    assert_eq!(manifest.layers[1].directory, "server");
    assert_eq!(manifest.layers[1].entry.as_deref(), Some("index.mjs"));
    assert_static_server_routes(&manifest, "^/_nuxt/.*$");
}

#[tokio::test]
async fn nuxt_static_falls_through_to_static_manifest() {
    let dir = tempfile::tempdir().unwrap();

    // Nuxt static: .output/public/ has the static site
    write_build_file(dir.path(), ".output/public/index.html", "<h1>hi</h1>");

    let ssr = crate::detect::types::SsrAnalysis {
        is_static_compatible: true,
        ssr_features: vec!["ssr: false (static)".into()],
    };
    let mut detection = make_detection("nuxt", Some(ssr));
    detection.suggested_compute = crate::detect::types::ComputeType::Static;

    let result = build_fixture(dir.path(), Some(&detection), true, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("static Nuxt should produce a STATIC manifest");
    assert_eq!(manifest.layers.len(), 1);
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
}

#[test]
fn nuxt_ssr_output_dirs_prefer_dot_output() {
    let detection = make_detection(
        "nuxt",
        Some(crate::detect::types::SsrAnalysis {
            is_static_compatible: false,
            ssr_features: vec!["server/api/ routes".into()],
        }),
    );
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec![".output"]);
}

#[test]
fn nuxt_static_output_dirs_prefer_public() {
    let detection = make_detection(
        "nuxt",
        Some(crate::detect::types::SsrAnalysis {
            is_static_compatible: true,
            ssr_features: vec!["ssr: false (static)".into()],
        }),
    );
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec![".output/public", ".output"]);
}

#[tokio::test]
async fn nuxt_ssr_without_public_generates_compute_only() {
    let dir = tempfile::tempdir().unwrap();

    // Nuxt .output/ with server but no public/
    write_build_file(dir.path(), ".output/server/index.mjs", "// server");

    let detection = make_ssr_detection("nuxt", "server/api/ routes");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("Nuxt SSR without public should produce a manifest");
    assert_eq!(manifest.layers.len(), 1, "no public/ → compute only");
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Compute
    );
    assert_eq!(manifest.layers[0].entry.as_deref(), Some("index.mjs"));
}

// ── SSR auto-manifest: SvelteKit ────────────────────────────

#[tokio::test]
async fn sveltekit_ssr_generates_manifest() {
    let dir = tempfile::tempdir().unwrap();

    // Create SvelteKit build/ structure (adapter-node)
    write_build_file(dir.path(), "build/client/_app/immutable.js", "// app");
    write_build_file(dir.path(), "build/index.js", "// server");

    let detection = make_ssr_detection("sveltekit", "adapter-node (runtime)");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("SvelteKit SSR should produce a manifest");
    assert_eq!(manifest.layers.len(), 2);
    assert_eq!(manifest.layers[0].directory, "client");
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
    assert_eq!(manifest.layers[1].directory, ".");
    assert_eq!(manifest.layers[1].entry.as_deref(), Some("index.js"));
    assert_static_server_routes(&manifest, "^/_app/.*$");
}

#[tokio::test]
async fn sveltekit_ssr_without_client_generates_compute_only() {
    let dir = tempfile::tempdir().unwrap();

    // SvelteKit build with no client/ dir
    write_build_file(dir.path(), "build/index.js", "// server");

    let detection = make_ssr_detection("sveltekit", "adapter-node (runtime)");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("SvelteKit SSR without client should produce a manifest");
    assert_eq!(manifest.layers.len(), 1, "no client/ → compute only");
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Compute
    );
    assert_eq!(manifest.routes.len(), 1);
}

// ── SSR auto-manifest: Remix ────────────────────────────────

#[tokio::test]
async fn remix_ssr_generates_manifest() {
    let dir = tempfile::tempdir().unwrap();

    // Create Remix build/ structure
    write_build_file(dir.path(), "build/client/assets/root-abc123.js", "// app");
    write_build_file(dir.path(), "build/server/index.js", "// server");

    let detection = make_ssr_detection("remix", "route loaders");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("Remix SSR should produce a manifest");
    assert_eq!(manifest.layers.len(), 2);
    assert_eq!(manifest.layers[0].directory, "client");
    assert_eq!(manifest.layers[1].directory, "server");
    assert_eq!(manifest.layers[1].entry.as_deref(), Some("index.js"));
    assert_static_server_routes(&manifest, "^/assets/.*$");
}

#[tokio::test]
async fn react_router_ssr_generates_manifest() {
    let dir = tempfile::tempdir().unwrap();

    // React Router v7 uses the same build/ structure as Remix
    write_build_file(dir.path(), "build/client/assets/root-abc123.js", "// app");
    write_build_file(dir.path(), "build/server/index.js", "// server");

    let detection = make_ssr_detection("react-router", "route loaders");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("React Router SSR should produce a manifest");
    assert_eq!(manifest.layers.len(), 2);
    assert_eq!(manifest.layers[0].directory, "client");
    assert_eq!(manifest.layers[1].directory, "server");
    assert_eq!(manifest.layers[1].entry.as_deref(), Some("index.js"));
    assert_static_server_routes(&manifest, "^/assets/.*$");
}

#[test]
fn remix_ssr_output_dirs_prefer_build_root() {
    let detection = make_detection(
        "remix",
        Some(crate::detect::types::SsrAnalysis {
            is_static_compatible: false,
            ssr_features: vec!["route loaders".into()],
        }),
    );
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec!["build"]);
}

#[test]
fn remix_static_output_dirs_prefer_build_client() {
    let detection = make_detection(
        "remix",
        Some(crate::detect::types::SsrAnalysis {
            is_static_compatible: true,
            ssr_features: vec!["ssr: false (SPA mode)".into()],
        }),
    );
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec!["build/client", "build"]);
}

#[tokio::test]
async fn remix_ssr_without_client_generates_compute_only() {
    let dir = tempfile::tempdir().unwrap();

    // Remix build with server but no client/
    write_build_file(dir.path(), "build/server/index.js", "// server");

    let detection = make_ssr_detection("remix", "route loaders");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("Remix SSR without client should produce a manifest");
    assert_eq!(manifest.layers.len(), 1, "no client/ → compute only");
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Compute
    );
    assert_eq!(manifest.routes.len(), 1);
}

#[test]
fn react_router_ssr_output_dirs_prefer_build_root() {
    let detection = make_detection(
        "react-router",
        Some(crate::detect::types::SsrAnalysis {
            is_static_compatible: false,
            ssr_features: vec!["route loaders".into()],
        }),
    );
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec!["build"]);
}

// ── SSR auto-manifest: Astro ────────────────────────────────

#[tokio::test]
async fn astro_ssr_generates_manifest() {
    let dir = tempfile::tempdir().unwrap();

    // Create Astro SSR dist/ structure
    write_build_file(dir.path(), "dist/client/_astro/index.abc123.js", "// app");
    write_build_file(dir.path(), "dist/server/entry.mjs", "// server");

    let detection = make_ssr_detection("astro", "output: 'server' (SSR)");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("Astro SSR should produce a manifest");
    assert_eq!(manifest.layers.len(), 2);
    assert_eq!(manifest.layers[0].directory, "client");
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Static
    );
    assert_eq!(manifest.layers[1].directory, "server");
    assert_eq!(manifest.layers[1].entry.as_deref(), Some("entry.mjs"));
    assert_static_server_routes(&manifest, "^/_astro/.*$");
}

#[tokio::test]
async fn astro_ssr_without_client_generates_compute_only() {
    let dir = tempfile::tempdir().unwrap();

    // Astro SSR with no client/ dir
    write_build_file(dir.path(), "dist/server/entry.mjs", "// server");

    let detection = make_ssr_detection("astro", "output: 'server' (SSR)");
    let result = build_fixture(dir.path(), Some(&detection), false, None)
        .await
        .unwrap();

    let manifest = result
        .manifest
        .expect("Astro SSR without client should produce a manifest");
    assert_eq!(manifest.layers.len(), 1, "no client/ → compute only");
    assert_eq!(
        manifest.layers[0].target,
        super::manifest::LayerTarget::Compute
    );
    assert_eq!(manifest.layers[0].entry.as_deref(), Some("entry.mjs"));
}

// ── SSR auto-manifest: edge cases ───────────────────────────

#[test]
fn try_generate_ssr_returns_none_for_static_compatible() {
    let dir = tempfile::tempdir().unwrap();
    write_build_file(dir.path(), "server/index.mjs", "// server");

    let ssr = crate::detect::types::SsrAnalysis {
        is_static_compatible: true,
        ssr_features: vec!["ssr: false (static)".into()],
    };
    let detection = make_detection("nuxt", Some(ssr));

    assert!(try_generate_ssr_manifest(&detection, dir.path()).is_none());
}

#[test]
fn try_generate_ssr_returns_none_for_missing_entry() {
    let dir = tempfile::tempdir().unwrap();
    // Create output dir but NOT the entry file
    std::fs::create_dir_all(dir.path().join("server")).unwrap();

    let detection = make_ssr_detection("nuxt", "server/api/ routes");

    assert!(try_generate_ssr_manifest(&detection, dir.path()).is_none());
}

#[test]
fn try_generate_ssr_returns_none_for_unknown_framework() {
    let dir = tempfile::tempdir().unwrap();

    let detection = make_ssr_detection("other", "some feature");

    assert!(try_generate_ssr_manifest(&detection, dir.path()).is_none());
}

#[test]
fn sveltekit_output_dirs_delegate_to_presets() {
    let detection = make_detection("sveltekit", None);
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec!["build"]);
}

#[test]
fn astro_output_dirs_delegate_to_presets() {
    let detection = make_detection("astro", None);
    let dirs = compute_aware_output_dirs(&detection);
    assert_eq!(dirs, vec!["dist"]);
}

#[test]
fn try_generate_ssr_returns_none_without_ssr_analysis() {
    let dir = tempfile::tempdir().unwrap();
    write_build_file(dir.path(), "server/index.mjs", "// server");

    let detection = make_detection("nuxt", None);

    assert!(try_generate_ssr_manifest(&detection, dir.path()).is_none());
}

// ── copy_missing_prisma_packages ────────────────────────────

#[test]
fn prisma_client_hash_packages_copied_to_standalone() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    // Create @prisma/client-<hash> in project node_modules
    let src = project
        .path()
        .join("node_modules/@prisma/client-2c3a283f134fdcb6");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("index.js"), "// prisma client").unwrap();
    std::fs::write(
        src.join("package.json"),
        r#"{"name":"@prisma/client-2c3a283f134fdcb6"}"#,
    )
    .unwrap();

    // Create standalone output with node_modules/@prisma/ but WITHOUT the hash package
    write_build_file(
        output.path(),
        "node_modules/@prisma/client/index.js",
        "// base client",
    );

    copy_missing_prisma_packages(project.path(), project.path(), output.path(), true).unwrap();

    // Hash package should now exist in output
    let dst = output
        .path()
        .join("node_modules/@prisma/client-2c3a283f134fdcb6");
    assert!(dst.is_dir());
    assert!(dst.join("index.js").is_file());
    assert!(dst.join("package.json").is_file());
}

#[test]
fn prisma_packages_not_copied_when_already_present() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    let hash = "client-abc123";
    let src = project.path().join(format!("node_modules/@prisma/{hash}"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("index.js"), "// src version").unwrap();

    // Already present in output
    let dst = output.path().join(format!("node_modules/@prisma/{hash}"));
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(dst.join("index.js"), "// dst version").unwrap();

    copy_missing_prisma_packages(project.path(), project.path(), output.path(), true).unwrap();

    // Should NOT overwrite — dst version should remain
    let content = std::fs::read_to_string(dst.join("index.js")).unwrap();
    assert_eq!(content, "// dst version");
}

#[test]
fn prisma_noop_when_no_prisma_in_project() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    // No node_modules/@prisma/ at all
    std::fs::create_dir_all(project.path().join("node_modules")).unwrap();

    copy_missing_prisma_packages(project.path(), project.path(), output.path(), true).unwrap();

    // Should not create anything in output
    assert!(!output.path().join("node_modules/@prisma").is_dir());
}

#[test]
fn prisma_skips_non_client_hash_packages() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    // Create @prisma/engines and @prisma/client (not client-<hash>)
    std::fs::create_dir_all(project.path().join("node_modules/@prisma/engines")).unwrap();
    std::fs::write(
        project
            .path()
            .join("node_modules/@prisma/engines/schema.js"),
        "// engine",
    )
    .unwrap();
    write_build_file(
        project.path(),
        "node_modules/@prisma/client/index.js",
        "// client",
    );

    std::fs::create_dir_all(output.path().join("node_modules/@prisma")).unwrap();

    copy_missing_prisma_packages(project.path(), project.path(), output.path(), true).unwrap();

    // Neither engines nor client should be copied (only client-<hash> pattern)
    assert!(!output.path().join("node_modules/@prisma/engines").exists());
    assert!(!output.path().join("node_modules/@prisma/client").exists());
}

#[test]
fn prisma_copies_multiple_hash_packages() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    for hash in ["client-aaa111", "client-bbb222"] {
        let src = project.path().join(format!("node_modules/@prisma/{hash}"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("index.js"), hash).unwrap();
    }

    copy_missing_prisma_packages(project.path(), project.path(), output.path(), true).unwrap();

    for hash in ["client-aaa111", "client-bbb222"] {
        let dst = output.path().join(format!("node_modules/@prisma/{hash}"));
        assert!(dst.is_dir(), "missing {hash}");
        assert_eq!(std::fs::read_to_string(dst.join("index.js")).unwrap(), hash);
    }
}

#[test]
fn prisma_standalone_integration_via_prepare() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    // Set up minimal standalone structure
    write_build_file(project.path(), ".next/static/chunks/main.js", "// js");
    write_build_file(output.path(), "server.js", "// server");

    // Add Prisma hash package
    let src = project.path().join("node_modules/@prisma/client-deadbeef");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("index.js"), "// prisma").unwrap();

    prepare_nextjs_standalone(project.path(), output.path(), true).unwrap();

    // Static should be copied
    assert!(
        output
            .path()
            .join("_static/_next/static/chunks/main.js")
            .is_file()
    );
    // Prisma package should also be copied
    assert!(
        output
            .path()
            .join("node_modules/@prisma/client-deadbeef/index.js")
            .is_file()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn direct_monorepo_build_copies_prisma_from_workspace_pnpm_store() {
    let workspace = tempfile::tempdir().unwrap();
    let project = workspace.path().join("apps/web");
    let output = project.join(".next/standalone");
    let real_pkg = workspace
        .path()
        .join("node_modules/.pnpm/@prisma+client@6.0.0/node_modules/@prisma/client-direct");

    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("server.js"), "// server").unwrap();
    write_build_file(
        workspace.path(),
        "pnpm-workspace.yaml",
        "packages:\n  - 'apps/*'\n",
    );
    write_build_file(workspace.path(), "package.json", r#"{"private":true}"#);
    std::fs::write(
        project.join("package.json"),
        r#"{"dependencies":{"next":"15.0.0"}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(&real_pkg).unwrap();
    std::fs::write(real_pkg.join("index.js"), "// workspace prisma").unwrap();
    let prisma_dir = project.join("node_modules/@prisma");
    std::fs::create_dir_all(&prisma_dir).unwrap();
    std::os::unix::fs::symlink(&real_pkg, prisma_dir.join("client-direct")).unwrap();

    run(
        BuildArgs {
            dir: project.to_string_lossy().into_owned(),
            skip_validation: true,
        },
        true,
        &nrz::config::ProjectConfig::default(),
    )
    .await
    .unwrap();

    assert_eq!(
        std::fs::read_to_string(output.join("node_modules/@prisma/client-direct/index.js"))
            .unwrap(),
        "// workspace prisma"
    );
}

#[cfg(unix)]
#[test]
fn prisma_skips_symlink_outside_project() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    // Simulate pnpm: real package lives elsewhere, symlink in node_modules
    let store = tempfile::tempdir().unwrap();
    let real_pkg = store.path().join("@prisma/client-sym123");
    std::fs::create_dir_all(&real_pkg).unwrap();
    std::fs::write(real_pkg.join("index.js"), "// from store").unwrap();

    let prisma_dir = project.path().join("node_modules/@prisma");
    std::fs::create_dir_all(&prisma_dir).unwrap();
    std::os::unix::fs::symlink(&real_pkg, prisma_dir.join("client-sym123")).unwrap();

    copy_missing_prisma_packages(project.path(), project.path(), output.path(), true).unwrap();

    let dst = output.path().join("node_modules/@prisma/client-sym123");
    assert!(!dst.exists());
}

#[cfg(unix)]
#[test]
fn prisma_copies_symlink_from_workspace_pnpm_store() {
    let workspace = tempfile::tempdir().unwrap();
    let project = workspace.path().join("apps/web");
    let output = tempfile::tempdir().unwrap();
    let real_pkg = workspace
        .path()
        .join("node_modules/.pnpm/@prisma+client@6.0.0/node_modules/@prisma/client-workspace");
    std::fs::create_dir_all(&real_pkg).unwrap();
    std::fs::write(real_pkg.join("index.js"), "// workspace store").unwrap();

    let prisma_dir = project.join("node_modules/@prisma");
    std::fs::create_dir_all(&prisma_dir).unwrap();
    std::os::unix::fs::symlink(&real_pkg, prisma_dir.join("client-workspace")).unwrap();

    copy_missing_prisma_packages(&project, workspace.path(), output.path(), true).unwrap();

    assert_eq!(
        std::fs::read_to_string(
            output
                .path()
                .join("node_modules/@prisma/client-workspace/index.js")
        )
        .unwrap(),
        "// workspace store"
    );
}

#[cfg(unix)]
#[test]
fn prisma_skips_symlink_to_workspace_pnpm_store_root() {
    let workspace = tempfile::tempdir().unwrap();
    let project = workspace.path().join("apps/web");
    let output = tempfile::tempdir().unwrap();
    let store = workspace.path().join("node_modules/.pnpm");
    let private_package = store.join("private-dep@1.0.0/node_modules/private-dep");
    std::fs::create_dir_all(&private_package).unwrap();
    std::fs::write(private_package.join("secret.txt"), "secret").unwrap();

    let prisma_dir = project.join("node_modules/@prisma");
    std::fs::create_dir_all(&prisma_dir).unwrap();
    std::os::unix::fs::symlink(&store, prisma_dir.join("client-leak")).unwrap();

    copy_missing_prisma_packages(&project, workspace.path(), output.path(), true).unwrap();

    assert!(
        !output
            .path()
            .join("node_modules/@prisma/client-leak")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn prisma_skips_symlink_to_non_store_workspace_directory() {
    let workspace = tempfile::tempdir().unwrap();
    let project = workspace.path().join("apps/web");
    let output = tempfile::tempdir().unwrap();
    let unrelated = workspace.path().join("packages/private");
    std::fs::create_dir_all(&unrelated).unwrap();
    std::fs::write(unrelated.join("secret.txt"), "secret").unwrap();

    let prisma_dir = project.join("node_modules/@prisma");
    std::fs::create_dir_all(&prisma_dir).unwrap();
    std::os::unix::fs::symlink(&unrelated, prisma_dir.join("client-private")).unwrap();

    copy_missing_prisma_packages(&project, workspace.path(), output.path(), true).unwrap();

    assert!(
        !output
            .path()
            .join("node_modules/@prisma/client-private")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn prisma_skips_dangling_symlink() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();

    let prisma_dir = project.path().join("node_modules/@prisma");
    std::fs::create_dir_all(&prisma_dir).unwrap();
    // Symlink pointing to nonexistent path
    std::os::unix::fs::symlink("/nonexistent/path", prisma_dir.join("client-dangling")).unwrap();

    // Should not panic or error — just skip with a warning
    copy_missing_prisma_packages(project.path(), project.path(), output.path(), true).unwrap();

    assert!(
        !output
            .path()
            .join("node_modules/@prisma/client-dangling")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn prisma_copy_rejects_symlinked_destination_parent() {
    let project = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();

    let src = project.path().join("node_modules/@prisma/client-deadbeef");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("index.js"), "// prisma").unwrap();
    std::fs::create_dir_all(output.path().join("node_modules")).unwrap();
    std::os::unix::fs::symlink(outside.path(), output.path().join("node_modules/@prisma")).unwrap();

    let error = copy_missing_prisma_packages(project.path(), project.path(), output.path(), true)
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("destination directory must not be a symbolic link"),
        "{error}"
    );
    assert!(!outside.path().join("client-deadbeef").exists());
}

#[tokio::test]
async fn standalone_authored_compute_binds_declared_node_without_fabricating_build_target() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".onreza")).unwrap();
    write_build_file(dir.path(), "server.js", "console.log('server')");
    write_build_file(
        dir.path(),
        ".onreza/manifest.json",
        &crate::network_fixture::manifest(
            r#"{
    "version": 2,
    "layers": [
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": ".",
            "entry": "server.js",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "server"
        }
    ]
}"#,
        ),
    );
    let config = toml::from_str("[build]\noutput_directory='.'\n[deploy]\nruntime='node'\nentry='server.js'\nargs=['literal argument']\n").unwrap();
    let result = run(
        BuildArgs {
            dir: dir.path().to_string_lossy().into_owned(),
            skip_validation: false,
        },
        true,
        &config,
    )
    .await
    .unwrap();
    let manifest = result.manifest.unwrap();
    let runtime = manifest.layers[0].runtime.as_ref().unwrap();
    assert_eq!(
        runtime.application_runtime.as_ref().unwrap().family,
        nrz_source_bundle::ApplicationRuntimeFamily::Node
    );
    assert_eq!(
        runtime.application_runtime.as_ref().unwrap().args,
        ["literal argument"]
    );
    assert_eq!(runtime.build_runtime_version.as_deref(), Some("node"));
}
