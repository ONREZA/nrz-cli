use super::*;

const PROJECT: &str = "00000000-0000-0000-0000-000000000001";
const SERVICE: &str = "00000000-0000-0000-0000-000000000002";
const SOURCE: &str = "00000000-0000-0000-0000-000000000003";

fn configure_service(
    command: &str,
    flags: &[&str],
    expected_body: serde_json::Value,
    response: serde_json::Value,
) -> std::process::Output {
    let update = command == "update";
    let (name, source) = (
        expected_body.get("name").is_some(),
        expected_body.get("sourceId").is_some(),
    );
    let app = axum::Router::new().route(
        if update {
            "/v1/projects/{id}/services/{service_id}"
        } else {
            "/v1/projects/{id}/services"
        },
        axum::routing::any(
            move |method: axum::http::Method,
                  headers: axum::http::HeaderMap,
                  axum::Json(body): axum::Json<serde_json::Value>| {
                let expected_body = expected_body.clone();
                let response = response.clone();
                async move {
                    assert_eq!(method.as_str(), if update { "PATCH" } else { "POST" });
                    assert_eq!(headers["X-API-Key"], "test-token");
                    assert_eq!(body, expected_body);
                    axum::Json(response)
                }
            },
        ),
    );
    let api_url = support::api_mock::spawn(app);
    let temp = tempfile::tempdir().unwrap();
    let mut cli = nrz();
    cli.current_dir(temp.path())
        .env("NRZ_API_URL", api_url)
        .args(["--json", "--token", "test-token", "services", command]);
    if update {
        cli.arg(SERVICE);
    }
    cli.args(["--project-id", PROJECT]);
    if name {
        cli.args(["--name", "web"]);
    }
    if source {
        cli.args(["--source-id", SOURCE]);
    }
    cli.args(flags).output().unwrap()
}

fn service_response(source_ref: &str, root_directory: &str) -> serde_json::Value {
    json!({
        "serviceId": SERVICE,
        "name": "web",
        "sourceId": SOURCE,
        "sourceRef": source_ref,
        "rootDirectory": root_directory
    })
}

#[test]
fn services_patch_only_requested_fields() {
    for (flags, body) in [
        (vec![], json!({"name":"web"})),
        (vec![], json!({"sourceId":SOURCE})),
        (
            vec!["--source-ref", "release"],
            json!({"sourceRef":"release"}),
        ),
    ] {
        let result = configure_service("update", &flags, body, service_response("release", "."));
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
#[test]
fn services_create_and_update_omit_unspecified_ref_and_root() {
    for (command, source_ref, root) in [("create", "trunk", "."), ("update", "release", "apps/web")]
    {
        let response = service_response(source_ref, root);
        let output = configure_service(
            command,
            &[],
            json!({ "name": "web", "sourceId": SOURCE }),
            response.clone(),
        );
        assert!(output.status.success(), "{output:?}");
        assert_eq!(stdout_json(&output), response);
    }
}

#[test]
fn services_create_and_update_send_only_explicit_ref_and_root() {
    for command in ["create", "update"] {
        for flags in [
            vec!["--source-ref", "feature/web"],
            vec!["--root-directory", "apps/web"],
            vec![
                "--source-ref",
                "feature/web",
                "--root-directory",
                "apps/web",
            ],
        ] {
            let mut expected = json!({ "name": "web", "sourceId": SOURCE });
            for flag in flags.as_chunks::<2>().0 {
                expected[if flag[0] == "--source-ref" {
                    "sourceRef"
                } else {
                    "rootDirectory"
                }] = json!(flag[1]);
            }
            let response = service_response("feature/web", "apps/web");
            let output = configure_service(command, &flags, expected, response.clone());
            assert!(output.status.success(), "{command} {flags:?}: {output:?}");
            assert_eq!(stdout_json(&output), response);
        }
    }
}

#[test]
fn services_reject_mismatched_ids_and_explicit_configuration() {
    for command in ["create", "update"] {
        for (field, value) in [
            ("sourceId", PROJECT),
            ("sourceRef", "unexpected"),
            ("rootDirectory", "unexpected"),
            ("serviceId", PROJECT),
        ] {
            if command == "create" && field == "serviceId" {
                continue;
            }
            let mut response = service_response("feature/web", "apps/web");
            response[field] = json!(value);
            let output = configure_service(
                command,
                &[
                    "--source-ref",
                    "feature/web",
                    "--root-directory",
                    "apps/web",
                ],
                json!({
                    "name": "web", "sourceId": SOURCE,
                    "sourceRef": "feature/web", "rootDirectory": "apps/web"
                }),
                response,
            );
            assert_eq!(
                output.status.code(),
                Some(1),
                "{command} {field}: {output:?}"
            );
            assert!(
                stdout_json(&output)["error"]
                    .as_str()
                    .unwrap()
                    .contains("platform returned a different Service or Source configuration")
            );
        }
    }
}

fn service_concurrency(
    mode: &str,
    allow: Option<bool>,
    confirmed: Option<bool>,
) -> std::process::Output {
    let path = format!("/v1/compute-config/{PROJECT}");
    let app = axum::Router::new().route(
        &path,
        axum::routing::any(
            move |method: axum::http::Method,
                  uri: axum::http::Uri,
                  headers: axum::http::HeaderMap,
                  body: axum::body::Bytes| async move {
                assert_eq!(headers["X-API-Key"], "test-token");
                let mut response = json!({
                    "enabled": true,
                    "config": {
                        "computeMode": "RUNTIME", "processCpuLimitMillis": 1000,
                        "idleTimeoutSeconds": 15, "healthCheckPath": "/health",
                        "concurrencyPolicyApplied": allow.is_none()
                    },
                    "cpuHardCapMillis": 9000, "effectiveCpuLimitMillis": 1000
                });
                if let Some(value) = confirmed {
                    response["config"]["allowConcurrentInstances"] = json!(value);
                }
                if let Some(value) = allow {
                    assert_eq!(method, axum::http::Method::PUT);
                    assert!(uri.query().is_none());
                    assert_eq!(
                        serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                        json!({"serviceId":SERVICE, "allowConcurrentInstances":value})
                    );
                } else {
                    assert_eq!(method, axum::http::Method::GET);
                    assert_eq!(uri.query().unwrap(), format!("serviceId={SERVICE}"));
                    assert!(body.is_empty());
                    response["hardCapMb"] = json!(1024);
                }
                axum::Json(response)
            },
        ),
    );
    let temp = tempfile::tempdir().unwrap();
    let mut cli = nrz();
    cli.current_dir(temp.path())
        .env("NRZ_API_URL", support::api_mock::spawn(app))
        .args([
            mode,
            "--token",
            "test-token",
            "services",
            "concurrency",
            SERVICE,
            "--project-id",
            PROJECT,
        ]);
    if let Some(value) = allow {
        cli.arg("--allow").arg(value.to_string());
    }
    cli.output().unwrap()
}

#[test]
fn services_concurrency_reads_or_changes_only_the_selected_service_policy() {
    for value in [true, false] {
        for allow in [None, Some(value)] {
            let output = service_concurrency("--json", allow, Some(value));
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                stdout_json(&output),
                json!({
                    "projectId":PROJECT,"serviceId":SERVICE,"allowConcurrentInstances":value,
                    "concurrencyPolicyApplied":allow.is_none()
                })
            );
        }
        let pending = service_concurrency("--human", Some(value), Some(value));
        assert!(pending.status.success(), "{pending:?}");
        assert!(String::from_utf8_lossy(&pending.stderr).contains("Policy applying."));
        let human = service_concurrency("--human", None, Some(value));
        assert!(String::from_utf8_lossy(&human.stderr).contains("Policy applied."));
        assert!(human.status.success(), "{human:?}");
        assert!(human.stdout.is_empty());
        let status = if value { "allowed" } else { "forbidden" };
        assert!(
            String::from_utf8_lossy(&human.stderr)
                .contains(&format!("concurrent instances {status}"))
        );
    }
}

#[test]
fn services_concurrency_rejects_missing_or_mismatched_confirmation() {
    for (allow, confirmed) in [
        (None, None),
        (Some(false), None),
        (Some(true), Some(false)),
        (Some(false), Some(true)),
    ] {
        let output = service_concurrency("--json", allow, confirmed);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let result = stdout_json(&output);
        assert!(result["error"].is_string());
        assert!(result.get("allowConcurrentInstances").is_none());
    }
}
