use super::*;

fn build_json(temp: &tempfile::TempDir) -> serde_json::Value {
    let output = nrz()
        .current_dir(temp.path())
        .args(["build", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    stdout_json(&output)
}

#[test]
fn npm_build_preset_installs_tools_without_changing_production_env_or_authored_commands() {
    for authored_install in [None, Some("npm install --omit=dev")] {
        let temp = tempfile::tempdir().unwrap();
        let tool = temp.path().join("build-tool");
        let app = temp.path().join("app");
        fs::create_dir_all(&tool).unwrap();
        fs::create_dir_all(&app).unwrap();
        fs::write(
            tool.join("package.json"),
            r#"{"name":"vite","version":"0.0.0-fixture","bin":{"vite":"cli.js"}}"#,
        )
        .unwrap();
        fs::write(
            tool.join("cli.js"),
            "#!/usr/bin/env node\nconst fs = require('node:fs');\nif (process.env.NODE_ENV !== 'production') throw new Error('runtime environment changed');\nfs.mkdirSync('dist', {recursive: true});\nfs.writeFileSync('dist/index.html', '<h1>built with development tools</h1>');\n",
        )
        .unwrap();
        fs::write(
            app.join("package.json"),
            json!({
                "name": "npm-build-preset-fixture",
                "version": "1.0.0",
                "private": true,
                "scripts": {"build": "vite build"},
                "devDependencies": {"vite": format!("file:{}", tool.display())}
            })
            .to_string(),
        )
        .unwrap();
        let install = authored_install
            .map(|command| format!("install_command='{command}'\n"))
            .unwrap_or_default();
        fs::write(
            app.join("onreza.toml"),
            format!("[project]\nframework='vite'\n[build]\noutput_directory='dist'\n{install}"),
        )
        .unwrap();
        let user_config = temp.path().join("user-npmrc");
        let global_config = temp.path().join("global-npmrc");
        fs::write(&user_config, "").unwrap();
        fs::write(&global_config, "").unwrap();
        let mut command = nrz();
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.to_ascii_lowercase().starts_with("npm_config_") || name.starts_with("NRZ_") {
                command.env_remove(key);
            }
        }
        let output = command
            .current_dir(&app)
            .timeout(std::time::Duration::from_secs(30))
            .env("NODE_ENV", "production")
            .env("npm_config_offline", "true")
            .env("npm_config_ignore_scripts", "true")
            .env("npm_config_audit", "false")
            .env("npm_config_fund", "false")
            .env("npm_config_package_lock", "false")
            .env("npm_config_cache", temp.path().join("npm-cache"))
            .env("npm_config_userconfig", &user_config)
            .env("npm_config_globalconfig", &global_config)
            .env("NRZ_API_URL", "http://127.0.0.1:9")
            .args(["--token", "test-token", "deploy", "--dry", "--json"])
            .output()
            .unwrap();
        assert_eq!(
            output.status.success(),
            authored_install.is_none(),
            "install={authored_install:?}\nstdout:{}\nstderr:{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if authored_install.is_none() {
            assert!(app.join("dist/index.html").is_file());
            assert_eq!(stdout_json(&output)["compute"], "STATIC");
        } else {
            assert!(!app.join("dist/index.html").exists());
            assert!(
                String::from_utf8_lossy(&output.stderr)
                    .contains("Installing dependencies: npm install --omit=dev")
            );
        }
    }
}

#[test]
fn deploy_rejects_conflicting_environment_selectors_before_requests() {
    use axum::{Router, http::StatusCode};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "<h1>local</h1>").unwrap();
    fs::write(
        temp.path().join("onreza.toml"),
        format!("[project]\nid='{}'\n", uuid::Uuid::now_v7()),
    )
    .unwrap();
    let requests = Arc::new(AtomicUsize::new(0));
    let observed = requests.clone();
    let api = support::api_mock::spawn(Router::new().fallback(move || {
        observed.fetch_add(1, Ordering::Relaxed);
        async { StatusCode::FORBIDDEN }
    }));
    for dry in [false, true] {
        let mut command = nrz();
        let command = command
            .env_clear()
            .current_dir(temp.path())
            .env("HOME", temp.path())
            .env("NRZ_API_URL", &api)
            .args([
                "--json",
                "--token",
                "test-token",
                "deploy",
                "--skip-build",
                "--skip-install",
                "--prod",
                "--environment",
                "preview",
            ]);
        if dry {
            command.arg("--dry");
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(1), "dry={dry}: {output:?}");
        assert_eq!(
            stdout_json(&output)["error"],
            "--prod conflicts with --environment; select one exact environment",
            "dry={dry}"
        );
        assert_eq!(requests.load(Ordering::Relaxed), 0, "dry={dry}");
    }
}

#[test]
fn deploy_app_in_non_monorepo_fails() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("package.json"),
        r#"{"name": "simple-app", "dependencies": {"next": "14.0.0"}}"#,
    )
    .unwrap();

    let mut cmd = nrz();
    cmd.current_dir(&temp).args(["deploy", "--app", "web"]);
    // Terminal outcome envelope goes to stdout (the CLI/automation contract).
    cmd.assert()
        .failure()
        .stdout(contains("no monorepo detected"));
}

#[test]
fn deploy_app_not_found_lists_available() {
    let temp = tempfile::tempdir().unwrap();
    // Create a monorepo with npm workspaces
    fs::write(
        temp.path().join("package.json"),
        r#"{"name": "root", "workspaces": ["apps/*"]}"#,
    )
    .unwrap();
    let apps_web = temp.path().join("apps").join("web");
    fs::create_dir_all(&apps_web).unwrap();
    fs::write(apps_web.join("package.json"), r#"{"name": "@my/web"}"#).unwrap();

    let mut cmd = nrz();
    cmd.current_dir(&temp)
        .args(["deploy", "--app", "nonexistent"]);
    cmd.assert()
        .failure()
        .stdout(contains("not found"))
        .stdout(contains("@my/web"));
}

#[test]
fn deploy_cli_static_overrides_configured_process_and_inferred_ssr_manifest() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("package.json"),
        r#"{"dependencies":{"nuxt":"3.0.0"}}"#,
    )
    .unwrap();
    fs::write(
        temp.path().join("nuxt.config.ts"),
        "export default { ssr: true }",
    )
    .unwrap();
    fs::write(
        temp.path().join("onreza.toml"),
        "[build]\noutput_directory='custom-out'\n[deploy]\ncompute='process'\n",
    )
    .unwrap();
    fs::create_dir_all(temp.path().join("custom-out/server")).unwrap();
    fs::write(temp.path().join("custom-out/server/index.mjs"), "// server").unwrap();
    fs::write(temp.path().join("custom-out/index.html"), "<h1>export</h1>").unwrap();

    let output = nrz()
        .current_dir(temp.path())
        .args([
            "--token",
            "test-token",
            "deploy",
            "--compute",
            "static",
            "--dry",
            "--skip-build",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let plan = stdout_json(&output);
    assert_eq!(plan["compute"], "STATIC");
    assert_eq!(plan["build"]["outputManifestSource"], "generated");
    assert_eq!(plan["files"]["deployableFiles"], 2);
}

#[test]
fn deploy_dry_json_outputs_plan_without_creating_deployment() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), "<h1>hello</h1>").unwrap();

    let output = nrz()
        .current_dir(&temp)
        .args([
            "--token",
            "test-token",
            "--json",
            "deploy",
            "--dry",
            "--skip-build",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let json = stdout_json(&output);
    assert_eq!(json["schemaVersion"], "DEPLOY_PLAN_V2");
    assert_eq!(json["framework"]["slug"], "static-html");
    assert_eq!(json["compute"], "STATIC");
    assert_eq!(json["target"]["environment"], "default");
    assert_eq!(json["build"]["outputManifestSource"], "generated");
    assert_eq!(
        json["runtimeArtifact"]["uploadStrategy"],
        "source_bundle_v2"
    );
    let source = &json["sourceBundle"];
    assert_eq!(source["format"], "SOURCE_BUNDLE_V2");
    assert_eq!(
        source["packageProfile"],
        nrz_contract::application_package_v1::APPLICATION_EROFS_PROFILE_V1
    );
    let digest = source["manifestBlake3"].as_str().unwrap();
    assert_eq!(digest.len(), 64);
    assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(source["manifestSizeBytes"].as_u64().unwrap() > 0);
    assert_eq!(
        source["summary"],
        json!({
            "fileCount": 1,
            "logicalStaticBytes": 14,
            "artifactSizeBytes": 0,
            "maxStaticFileSizeBytes": 14,
        })
    );
    assert!(source.get("sourceSizeBytes").is_none());
    assert!(source.get("multipart").is_none());
    assert_eq!(json["files"]["deployableFiles"], 1);
}

// ── nrz config ───────────────────────────────────────────────

#[test]
fn init_local_creates_scaffold_without_platform_link() {
    let temp = tempfile::tempdir().unwrap();

    let mut cmd = nrz();
    cmd.current_dir(&temp).args(["init", "--local", "--json"]);
    cmd.assert()
        .success()
        .stdout(contains("\"projectId\":null"));

    assert!(temp.path().join("onreza.toml").exists());
    assert!(temp.path().join(".onreza").is_dir());
}

#[test]
fn build_uses_onreza_toml_from_dir_argument() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir_all(app.join("dist")).unwrap();
    fs::write(app.join("onreza.toml"), "[project]\nframework = \"vite\"\n").unwrap();
    fs::write(
        app.join("package.json"),
        r#"{
          "scripts": {"build": "vite build"},
          "dependencies": {"express": "^4.19.0", "react": "^18.3.0"},
          "devDependencies": {"vite": "^5.0.0", "@vitejs/plugin-react": "^4.0.0"}
        }"#,
    )
    .unwrap();
    fs::write(app.join("vite.config.js"), "x".repeat(600)).unwrap();
    fs::write(app.join("dist/index.html"), "<div id=\"root\"></div>").unwrap();
    fs::write(app.join("dist/app.js"), "console.log('app')").unwrap();

    let mut cmd = nrz();
    cmd.current_dir(&temp).args(["build", "app", "--json"]);
    let output = cmd.output().unwrap();

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines = stdout.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 1, "expected one JSON object, got: {stdout}");
    let value: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(value["framework"], "vite");
    assert_eq!(value["layers"][0]["target"], "STATIC");

    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains("Auto-generated STATIC manifest"),
        "expected build progress in stderr, got: {stderr}"
    );
}

#[test]
fn standalone_build_preserves_declared_node_in_authored_compute_manifest() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join(".onreza")).unwrap();
    fs::write(temp.path().join("onreza.toml"), "[build]\noutput_directory='.'\n[deploy]\nruntime='node'\nentry='server.js'\nargs=['literal argument']\n").unwrap();
    fs::write(temp.path().join("server.js"), "console.log('server')").unwrap();
    fs::write(temp.path().join(".onreza/manifest.json"), crate::network_fixture::manifest(r#"{"version":2,"layers":[{"name":"server","target":"COMPUTE","directory":".","entry":"server.js","runtime":{"network":"$PUBLIC_NETWORK"}}],"routes":[{"pattern":"^/.*$","layer":"server"}]}"#)).unwrap();
    let result = build_json(&temp);
    assert_eq!(result["layers"][0]["target"], "COMPUTE");
    assert_eq!(result["manifestSource"], "file");
}

#[test]
fn standalone_build_runtime_failure_emits_only_one_error_object() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join(".onreza")).unwrap();
    fs::write(
        temp.path().join("onreza.toml"),
        "[build]\noutput_directory='.'\n[deploy]\nruntime='bun'\nentry='server.js'\nargs=[]\n",
    )
    .unwrap();
    fs::write(temp.path().join("server.js"), "console.log('server')").unwrap();
    fs::write(temp.path().join(".onreza/manifest.json"), crate::network_fixture::manifest(r#"{"version":2,"layers":[{"name":"server","target":"COMPUTE","directory":".","entry":"server.js","runtime":{"applicationRuntime":{"family":"NODE","args":[]},"network":"$PUBLIC_NETWORK"}}],"routes":[{"pattern":"^/.*$","layer":"server"}]}"#)).unwrap();
    let output = nrz()
        .current_dir(temp.path())
        .args(["build", "--json"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let result = stdout_json(&output);
    assert_eq!(result["code"], "APPLICATION_RUNTIME_INVALID");
    assert!(result.get("layers").is_none());
}

#[test]
fn standalone_process_build_without_manifest_emits_one_json_summary() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("dist")).unwrap();
    fs::write(
        temp.path().join("onreza.toml"),
        "[build]\noutput_directory='dist'\n",
    )
    .unwrap();
    fs::write(
        temp.path().join("package.json"),
        r#"{"scripts":{"start":"npm run serve"}}"#,
    )
    .unwrap();
    fs::write(temp.path().join("dist/server.js"), "console.log('server')").unwrap();
    let output = nrz()
        .current_dir(temp.path())
        .args(["build", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let result = stdout_json(&output);
    assert_eq!(result["manifestSource"], "absent");
    assert_eq!(result["layers"], json!([]));
    assert_eq!(result["routes"], 0);
}

#[test]
fn standalone_build_static_separates_build_toolchain_from_process_launch() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("onreza.toml"), "[build]\noutput_directory='.'\n[deploy]\ncompute='static'\nruntime='node'\nentry='server.js'\nargs=[]\n").unwrap();
    fs::write(temp.path().join("index.html"), "<h1>static export</h1>").unwrap();
    fs::write(temp.path().join("server.js"), "console.log('server')").unwrap();
    let output = nrz()
        .current_dir(temp.path())
        .args(["build", "--json"])
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let result = stdout_json(&output);
    assert_eq!(result["code"], "APPLICATION_RUNTIME_INVALID");

    fs::write(
        temp.path().join("onreza.toml"),
        "[build]\ntoolchain='node'\noutput_directory='.'\n[deploy]\ncompute='static'\n",
    )
    .unwrap();
    let result = build_json(&temp);
    assert_eq!(result["layers"][0]["target"], "STATIC");
    assert_eq!(result["manifestSource"], "generated");
}

#[test]
fn python_minor_is_observable_in_detection_config_and_inherited_dry_plan() {
    let config = tempfile::tempdir().unwrap();
    for version in nrz_source_bundle::PythonMinor::ALL
        .into_iter()
        .map(|minor| minor.version())
        .chain(["2.7", "3.11", "3.14.9", "4.x"].map(str::to_string))
    {
        let temp = tempfile::tempdir().unwrap();
        fs::write(
            temp.path().join("package.json"),
            r#"{"name":"root","workspaces":["apps/*"]}"#,
        )
        .unwrap();
        let configuration = format!(
            "[project]\nframework='python'\n[build]\noutput_dirs=['.']\n[deploy]\nruntime='python'\npython_version='{}'\n",
            version
        );
        fs::write(temp.path().join("onreza.toml"), &configuration).unwrap();
        let app = temp.path().join("apps/api");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("package.json"), r#"{"name":"api"}"#).unwrap();
        fs::write(app.join("main.py"), "print('ready')").unwrap();
        fs::write(app.join("onreza.toml"), "[build]\noutput_dirs=['.']\n").unwrap();
        let mut commands = [nrz(), nrz(), nrz()];
        for command in &mut commands {
            for (key, _) in std::env::vars_os() {
                if key.to_string_lossy().starts_with("NRZ_") {
                    command.env_remove(key);
                }
            }
            command
                .env("HOME", config.path())
                .env("USERPROFILE", config.path())
                .env("XDG_CONFIG_HOME", config.path())
                .env("APPDATA", config.path())
                .env("NRZ_API_URL", "http://127.0.0.1:9");
        }
        let [mut explain_command, mut plan_command, mut detect_command] = commands;
        let explained = explain_command
            .current_dir(&temp)
            .args(["--json", "config", "explain", "--app", "api", "--local"])
            .output()
            .unwrap();
        assert!(
            explained.status.success(),
            "{}",
            String::from_utf8_lossy(&explained.stdout)
        );
        let explained = stdout_json(&explained);
        assert_eq!(
            explained["effective"]["deployPythonVersion"]["value"],
            version
        );
        let plan = plan_command
            .current_dir(&temp)
            .args([
                "--token",
                "test-token",
                "--json",
                "deploy",
                "--app",
                "api",
                "--dry",
                "--skip-build",
                "--skip-install",
            ])
            .output()
            .unwrap();
        assert!(
            plan.status.success(),
            "stdout:{} stderr:{}",
            String::from_utf8_lossy(&plan.stdout),
            String::from_utf8_lossy(&plan.stderr)
        );
        let plan = stdout_json(&plan);
        assert_eq!(plan["framework"]["runtimeVersion"], version);
        assert!(plan["framework"]["pythonPatchVersion"].is_null());
        // Local detection reads the selected project's declaration directly.
        fs::write(app.join("onreza.toml"), &configuration).unwrap();
        let detected = detect_command
            .current_dir(&app)
            .args(["--json", "detect"])
            .output()
            .unwrap();
        assert!(detected.status.success());
        let detected = stdout_json(&detected);
        assert_eq!(detected["metadata"]["runtime"]["version"], version);
        assert_eq!(
            detected["metadata"]["sourceBuildContext"]["applicationRuntime"]["pythonVersion"],
            version
        );
    }
}

#[test]
fn deploy_saved_service_reaches_dry_resolution_and_admission_with_explicit_override() {
    use axum::{
        Json, Router,
        extract::Query,
        http::StatusCode,
        routing::{get, post},
    };
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use uuid::Uuid;

    for dry in [false, true] {
        for explicit in [false, true] {
            let temp = tempfile::tempdir().unwrap();
            let project = Uuid::now_v7();
            let environment = Uuid::now_v7();
            let saved_service = Uuid::now_v7();
            let explicit_service = Uuid::now_v7();
            let selected = if explicit {
                explicit_service
            } else {
                saved_service
            };
            fs::write(temp.path().join("index.html"), "<h1>local</h1>").unwrap();
            for dir in ["saved-output", "explicit-output"] {
                fs::create_dir(temp.path().join(dir)).unwrap();
                fs::write(temp.path().join(dir).join("index.html"), dir).unwrap();
            }
            fs::write(
                temp.path().join("onreza.toml"),
                format!("[project]\nid='{project}'\n"),
            )
            .unwrap();
            let calls = Arc::new(Mutex::new(Vec::<(String, serde_json::Value)>::new()));
            let resolutions = calls.clone();
            let settings_reads = calls.clone();
            let admissions = calls.clone();
            let unexpected = calls.clone();
            let app = Router::new()
                .route("/v1/projects/{id}/execution-context/resolve", post(move |Json(body): Json<serde_json::Value>| {
                    resolutions.lock().unwrap().push(("resolve".into(), body.clone()));
                    async move {
                        let service = &body["serviceId"];
                        let (environment_name, environment_type) = if service == &json!(explicit_service) {
                            ("Preview", "PREVIEW")
                        } else {
                            ("Production", "PRODUCTION")
                        };
                        let context = json!({
                            "workspaceId": project, "workspaceSlug": "workspace", "productId": project,
                            "productEnvironmentId": environment, "workspaceEnvironmentId": environment,
                            "workspaceBindingGeneration": "1", "serviceId": service, "sourceId": project,
                            "projectId": project, "projectName": "project", "environmentId": environment,
                            "environmentName": environment_name, "environmentType": environment_type,
                            "sourceRef": "main", "selectionSource": body["selectionSource"]
                        });
                        Json(json!({"protocolVersion": "execution-context-v3", "context": context}))
                    }
                }))
                .route(
                    &format!("/v1/projects/{project}"),
                    get(move |Query(query): Query<HashMap<String, String>>| {
                        let service = query.get("serviceId").and_then(|id| id.parse::<Uuid>().ok());
                        settings_reads.lock().unwrap().push(("settings".into(), json!(service)));
                        async move {
                            let output = match service {
                                Some(id) if id == saved_service => "saved-output",
                                Some(id) if id == explicit_service => "explicit-output",
                                _ => "unexpected-output",
                            };
                            Json(nrz_api::Project200Response3 {
                                id: project,
                                name: "project".into(),
                                application: Some(nrz_api::Project200Response3Application {
                                    service_id: service.unwrap_or_default(),
                                    source_id: project,
                                    ..Default::default()
                                }),
                                node_version: Some("NODE_22".into()),
                                package_manager: Some(nrz_api::ServiceRequestBodyPackageManager::Npm),
                                root_directory: Some(".".into()),
                                output_directory: Some(output.into()),
                                output_directory_source: Some(nrz_api::ServiceRequestBodyInstallCommandSource::User),
                                ..Default::default()
                            })
                        }
                    }),
                )
                .route("/v1/projects/{id}/deployments/admit", post(move |Json(body): Json<serde_json::Value>| {
                    admissions.lock().unwrap().push(("admit".into(), body));
                    // Observe admission without starting a build or publishing artifacts.
                    async { (StatusCode::FORBIDDEN, Json(json!({"code": "FORBIDDEN", "message": "admission observed"}))) }
                }))
                .fallback(move || {
                    unexpected.lock().unwrap().push(("unexpected".into(), json!(null)));
                    async { (StatusCode::FORBIDDEN, Json(json!({"code": "FORBIDDEN", "message": "unexpected default Service path"}))) }
                });
            let api = support::api_mock::spawn(app);
            let command = || {
                let mut command = nrz();
                for (key, _) in std::env::vars_os() {
                    if key.to_string_lossy().starts_with("NRZ_") {
                        command.env_remove(key);
                    }
                }
                command
                    .current_dir(temp.path())
                    .env("NRZ_API_URL", &api)
                    .env_remove("ONREZA_OUTPUT_DIR")
                    .args(["--json", "--token", "test-token"]);
                command
            };
            let output = command()
                .args([
                    "context",
                    "use",
                    &environment.to_string(),
                    "--service",
                    &saved_service.to_string(),
                ])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            let mut deploy = command();
            deploy.args(["deploy", "--skip-build", "--skip-install"]);
            if dry {
                deploy.arg("--dry");
            }
            if explicit {
                deploy.args(["--service-id", &explicit_service.to_string()]);
            }
            let output = deploy.output().unwrap();
            assert_eq!(output.status.success(), dry, "{output:?}");
            let terminal = stdout_json(&output);
            if dry {
                assert_eq!(terminal["schemaVersion"], "DEPLOY_PLAN_V2");
                let expected_environment = if explicit { "preview" } else { "production" };
                assert_eq!(terminal["target"]["environment"], expected_environment);
                assert_eq!(terminal["target"]["production"], !explicit);
                let expected_dir = if explicit {
                    "explicit-output"
                } else {
                    "saved-output"
                };
                let output_dir =
                    std::path::Path::new(terminal["build"]["outputDir"].as_str().unwrap());
                assert_eq!(output_dir.file_name().unwrap(), expected_dir);
            } else {
                assert_eq!(terminal["code"], "FORBIDDEN");
                assert!(
                    terminal["error"]
                        .as_str()
                        .unwrap()
                        .contains("admission observed")
                );
            }
            let calls = calls.lock().unwrap();
            assert_eq!(calls.len(), 3, "{calls:?}");
            assert_eq!(calls[0].0, "resolve");
            assert_eq!(calls[0].1["serviceId"], saved_service.to_string());
            assert_eq!(calls[1].0, "resolve");
            assert_eq!(calls[1].1["serviceId"], selected.to_string());
            assert_eq!(calls[1].1["selectionSource"], "REPOSITORY");
            if dry {
                assert_eq!(calls[2].0, "settings");
                assert_eq!(calls[2].1, json!(selected));
            } else {
                assert_eq!(calls[2].0, "admit");
                assert_eq!(calls[2].1["serviceId"], selected.to_string());
                assert_eq!(
                    calls[2].1["expectedContext"]["serviceId"],
                    selected.to_string()
                );
                assert_eq!(calls[2].1["environmentId"], environment.to_string());
            }
        }
    }
}
