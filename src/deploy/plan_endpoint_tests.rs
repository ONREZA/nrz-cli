use super::*;
use crate::deploy::test_support::{build_plan, deploy_context};

fn assert_registered_runtime(plan: &DeployPlan) -> anyhow::Result<()> {
    let body = crate::deploy::source_request_body(
        1,
        uuid::Uuid::from_u128(1),
        plan.manifest_raw.clone(),
        None,
    )?;
    let request = serde_json::to_value(body)?;
    assert_eq!(
        request["manifest"]["layers"][0]["runtime"],
        plan.manifest_raw["layers"][0]["runtime"],
    );
    let temp = tempfile::tempdir()?;
    let (_, bundle) = plan.freeze_source_bundle(
        RuntimeDependencyPackaging::Embedded,
        &temp.path().join("tree"),
    )?;
    let frozen = serde_json::to_value(bundle.wire().layers[0].runtime_config.as_ref().unwrap())?;
    for field in ["network", "idleTimeoutSeconds", "allowConcurrentInstances"] {
        assert_eq!(
            frozen[field], request["manifest"]["layers"][0]["runtime"][field],
            "{field}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn endpoint_declarations_retire_only_generated_routes_for_nonpublic_layers()
-> anyhow::Result<()> {
    for source in [BuildManifestSource::Generated, BuildManifestSource::File] {
        let project = tempfile::tempdir()?;
        let root = project.path();
        std::fs::write(root.join("server.js"), "console.log('server')")?;
        std::fs::write(root.join("package.json"), r#"{"type":"module"}"#)?;
        if source == BuildManifestSource::File {
            std::fs::create_dir(root.join(".onreza"))?;
            std::fs::write(
                root.join(".onreza/manifest.json"),
                serde_json::to_vec(&build_manifest::generate_compute_manifest("server.js"))?,
            )?;
        }
        let mut config: crate::config::ProjectConfig = toml::from_str(
            r#"
[build]
output_directory = "."

[deploy]
runtime = "node"
entry = "server.js"

[[services]]
name = "server"
exposure = "public"
ports = [{ name = "api", protocol = "http", port = 8080, binding = "primary" }]
readiness = { protocol = "http", port = "api", path = "/ready" }
idle_timeout_seconds = 42
allow_concurrent_instances = false
"#,
        )?;
        let (command, args) = deploy_context(root, &config, &["--skip-build", "--skip-install"]);
        let mut plan = build_plan(&args, &command, &[]).await?;
        assert_eq!(plan.manifest_source, source);
        let service = "00000000-0000-0000-0000-000000000001";
        plan.apply_endpoint_declarations(&config, service)?;
        assert_registered_runtime(&plan)?;
        let runtime = &plan.manifest_raw["layers"][0]["runtime"];
        assert_eq!(runtime["network"]["exposure"], "PUBLIC");
        assert_eq!(runtime["network"]["ports"][0]["port"], 8080);
        assert_eq!(runtime["network"]["readiness"]["path"], "/ready");
        assert_eq!(runtime["idleTimeoutSeconds"], 42);
        assert_eq!(runtime["allowConcurrentInstances"], false);
        assert_eq!(plan.manifest_raw["routes"][0]["layer"], "server");

        config.services.as_mut().unwrap()[0].exposure = "private".into();
        let change = plan.apply_endpoint_declarations(&config, service);
        if source == BuildManifestSource::File {
            let error = change.unwrap_err().to_string();
            assert!(error.contains("remove its public routes"), "{error}");
        } else {
            change?;
            assert_registered_runtime(&plan)?;
            assert_eq!(plan.manifest_raw["routes"], serde_json::json!([]));
            assert_eq!(
                plan.manifest_raw["layers"][0]["runtime"]["network"]["exposure"],
                "PRIVATE"
            );
            let worker = &mut config.services.as_mut().unwrap()[0];
            worker.exposure = "none".into();
            worker.ports.clear();
            worker.readiness = None;
            worker.idle_timeout_seconds = Some(0);
            plan.apply_endpoint_declarations(&config, service)?;
            assert_registered_runtime(&plan)?;
            let runtime = &plan.manifest_raw["layers"][0]["runtime"];
            assert_eq!(runtime["idleTimeoutSeconds"], 0);
            assert_eq!(runtime["network"]["exposure"], "NONE");
            config.services.as_mut().unwrap()[0].idle_timeout_seconds = None;
            let missing = plan
                .apply_endpoint_declarations(&config, service)
                .unwrap_err();
            assert!(
                missing.to_string().contains("idleTimeoutSeconds=0"),
                "{missing}"
            );
            assert_eq!(plan.manifest_raw["routes"], serde_json::json!([]));
        }
    }
    Ok(())
}

#[tokio::test]
async fn generated_react_router_manifest_cannot_publish_workers_as_process() -> anyhow::Result<()> {
    let project = tempfile::tempdir()?;
    let root = project.path();
    let server = root.join("build/server");
    std::fs::create_dir_all(&server)?;
    std::fs::write(
        root.join("package.json"),
        r#"{"dependencies":{"react-router":"7","@cloudflare/vite-plugin":"1"}}"#,
    )?;
    std::fs::write(server.join("index.js"), "export default { fetch() {} }")?;
    std::fs::write(server.join("wrangler.json"), "{}")?;
    let mut config = crate::config::ProjectConfig::default();
    config.project.framework = Some("react-router".into());
    config.build.output_directory = Some("build".into());
    let result = prebuilt_process_plan(root, &config).await;
    let error = result.err().expect("Workers must stop before publication");
    assert!(
        error.to_string().contains("server/wrangler.json"),
        "{error:#}"
    );
    Ok(())
}

async fn prebuilt_process_plan(
    root: &std::path::Path,
    config: &crate::config::ProjectConfig,
) -> anyhow::Result<DeployPlan> {
    let (command, args) = deploy_context(
        root,
        config,
        &["--compute", "process", "--skip-build", "--skip-install"],
    );
    build(DeployPlanRequest {
        args: &args,
        command: &command,
        explicit_compute: Some(ComputeType::Process),
        build_logs: None,
        execution_env: &[],
        target_production: None,
        platform_runner: false,
        admitted_local: false,
    })
    .await
}

#[tokio::test]
async fn generated_process_manifest_checks_only_the_selected_workers_entry() -> anyhow::Result<()> {
    let project = tempfile::tempdir()?;
    let root = project.path();
    std::fs::write(
        root.join("package.json"),
        r#"{"type":"module","devDependencies":{"@cloudflare/vite-plugin":"1"}}"#,
    )?;
    for directory in ["api", "edge", "server"] {
        std::fs::create_dir_all(root.join("dist").join(directory))?;
    }
    std::fs::write(
        root.join("dist/api/main.js"),
        "import http from 'node:http'; http.createServer().listen(8080)",
    )?;
    std::fs::write(
        root.join("dist/edge/index.js"),
        "export default { fetch() {} }",
    )?;
    std::fs::write(root.join("dist/edge/wrangler.json"), "{}")?;
    let mut config: crate::config::ProjectConfig = toml::from_str(
        r#"
[build]
output_directory="dist"
[deploy]
runtime="node"
entry="edge/index.js"
"#,
    )?;
    let error = prebuilt_process_plan(root, &config)
        .await
        .err()
        .expect("selected Worker must stop before publication");
    assert!(
        error.to_string().contains("edge/wrangler.json"),
        "{error:#}"
    );
    std::fs::write(root.join("dist/server/wrangler.json"), "{}")?;
    config.deploy.entry = Some("api/main.js".to_string());
    let valid = prebuilt_process_plan(root, &config).await?;
    assert_eq!(valid.manifest_source, BuildManifestSource::Generated);
    Ok(())
}

#[tokio::test]
async fn nested_worker_bundle_cannot_replace_the_stub_as_a_process() -> anyhow::Result<()> {
    let project = tempfile::tempdir()?;
    let root = project.path();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#)?;
    let server = root.join("dist/server");
    std::fs::create_dir_all(server.join("assets"))?;
    std::fs::write(
        server.join("index.js"),
        "export { default } from './assets/worker.js'",
    )?;
    std::fs::write(server.join("assets/worker.js"), "x".repeat(800))?;
    std::fs::write(server.join("wrangler.json"), "{}")?;
    let mut config: crate::config::ProjectConfig = toml::from_str(
        r#"
[project]
framework="other"
[build]
output_directory="dist"
[deploy]
runtime="node"
"#,
    )?;
    for entry in [None, Some("server/assets/worker.js".to_string())] {
        config.deploy.entry = entry;
        let error = prebuilt_process_plan(root, &config)
            .await
            .err()
            .expect("nested Worker");
        assert!(
            error.to_string().contains("server/wrangler.json"),
            "{error:#}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn project_workers_configuration_does_not_override_a_node_entry() -> anyhow::Result<()> {
    let project = tempfile::tempdir()?;
    let root = project.path();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#)?;
    std::fs::create_dir(root.join("api"))?;
    std::fs::create_dir(root.join("worker"))?;
    std::fs::write(
        root.join("worker/index.js"),
        "export default { fetch() {} }",
    )?;
    std::fs::write(root.join("wrangler.json"), r#"{"main":"worker/index.js"}"#)?;
    let mut config: crate::config::ProjectConfig = toml::from_str(
        r#"
[build]
output_directory="."
[deploy]
runtime="node"
"#,
    )?;
    for entry in ["api/main.js", "server.js"] {
        std::fs::write(
            root.join(entry),
            "import http from 'node:http'; http.createServer().listen(8080)",
        )?;
        config.deploy.entry = Some(entry.to_string());
        prebuilt_process_plan(root, &config).await?;
    }
    Ok(())
}
