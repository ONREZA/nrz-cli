//! Unit tests for manifest parsing and validation (BUILD_OUTPUT_SPEC v2)

use std::path::Path;

use super::build_tests::assert_static_server_routes;

use super::manifest::{
    LayerTarget, NextjsAdapterPrerenderPage, RuntimeConfig, generate_astro_ssr_manifest,
    generate_compute_manifest, generate_nextjs_adapter_manifest_for_server,
    generate_nextjs_standalone_manifest_for_server, generate_nuxt_manifest,
    generate_remix_manifest, generate_static_manifest, generate_sveltekit_manifest,
    load_and_validate, nextjs_prerender_variant_fallthrough_conditions, primary_compute_target,
    validate, verify_files,
};

// ── Fixtures ─────────────────────────────────────────────────

const ASTRO_MANIFEST: &str = r#"{
    "version": 2,
    "layers": [
        {
            "name": "assets",
            "target": "STATIC",
            "directory": "client"
        },
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "entry.mjs",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/_astro/.*$",
            "layer": "assets",
            "priority": 100
        },
        {
            "pattern": "^/.*$",
            "layer": "server",
            "priority": 0
        }
    ]
}"#;

const NEXTJS_MANIFEST: &str = r#"{
    "version": 2,
    "layers": [
        {
            "name": "static",
            "target": "STATIC",
            "directory": "static"
        },
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "standalone",
            "entry": "server.js",
            "runtime": {
                "memoryMb": 512,
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/_next/static/.*$",
            "layer": "static",
            "priority": 100
        },
        {
            "pattern": "^/.*$",
            "layer": "server",
            "priority": 0
        }
    ],
    "meta": {
        "adapter": {
            "name": "@onreza/adapter-nextjs",
            "version": "1.0.0"
        },
        "framework": {
            "name": "nextjs",
            "version": "15.1.0"
        }
    }
}"#;

const STATIC_MANIFEST: &str = r#"{
    "version": 2,
    "layers": [
        {
            "name": "site",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "site"
        }
    ]
}"#;

const PRERENDER_MANIFEST: &str = r#"{
    "version": 2,
    "layers": [
        {
            "name": "prerendered",
            "target": "STATIC",
            "directory": "prerender"
        },
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "entry.mjs",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/about/?$",
            "layer": "prerendered",
            "priority": 50
        },
        {
            "pattern": "^/.*$",
            "layer": "server",
            "priority": 0
        }
    ],
    "prerender": {
        "layer": "prerendered",
        "pages": {
            "/about": {
                "html": "about/index.html"
            }
        }
    }
}"#;

fn mixed_compute_manifest(routes: serde_json::Value) -> String {
    serde_json::json!({
        "version": 2,
        "layers": [
            {"name": "pub", "target": "STATIC", "directory": "public"},
            {"name": "srv", "target": "COMPUTE", "directory": ".", "entry": "server.js",
             "runtime": {"network": crate::network_fixture::network()}}
        ],
        "routes": routes
    })
    .to_string()
}

fn numeric_runtime_manifest(field: &str, value: serde_json::Value) -> String {
    let mut runtime = serde_json::json!({"network": crate::network_fixture::network()});
    runtime[field] = value;
    serde_json::json!({
        "version": 2,
        "layers": [{"name": "s", "target": "COMPUTE", "directory": "dist",
                    "entry": "server.js", "runtime": runtime}],
        "routes": [{"pattern": "^/.*$", "layer": "s"}]
    })
    .to_string()
}

fn write_manifest(dir: &Path, content: &str) -> std::path::PathBuf {
    let path = dir.join("manifest.json");
    std::fs::write(&path, crate::network_fixture::manifest(content)).unwrap();
    path
}

// ── Parsing ───────────────────────────────────────────────────

#[test]
fn valid_astro_manifest_parses() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), ASTRO_MANIFEST);
    let m = load_and_validate(&path).unwrap();
    assert_eq!(m.version, 2);
    assert_eq!(m.layers.len(), 2);
    assert_eq!(m.layers[0].name, "assets");
    assert_eq!(m.layers[0].target, LayerTarget::Static);
    assert_eq!(m.layers[1].name, "server");
    assert_eq!(m.layers[1].target, LayerTarget::Compute);
    assert_eq!(m.layers[1].entry.as_deref(), Some("entry.mjs"));
    assert_eq!(m.routes.len(), 2);
    assert_eq!(m.routes[0].priority, Some(100));
}

#[test]
fn valid_nextjs_manifest_parses() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), NEXTJS_MANIFEST);
    let m = load_and_validate(&path).unwrap();
    assert_eq!(m.layers.len(), 2);
    assert_eq!(m.layers[1].target, LayerTarget::Compute);
    assert_eq!(m.layers[1].entry.as_deref(), Some("server.js"));
    assert!(m.layers[1].runtime.is_some());
    assert_eq!(m.layers[1].runtime.as_ref().unwrap().memory_mb, Some(512));
    assert!(m.meta.is_some());
}

#[test]
fn route_fallthrough_parses() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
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
            "layer": "server",
            "fallthrough": true
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let m = load_and_validate(&path).unwrap();
    assert_eq!(m.routes[0].fallthrough, Some(true));
}

#[test]
fn valid_pure_static_manifest_parses() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), STATIC_MANIFEST);
    let m = load_and_validate(&path).unwrap();
    assert_eq!(m.layers.len(), 1);
    assert_eq!(m.layers[0].target, LayerTarget::Static);
    assert!(m.layers[0].entry.is_none());
}

// ── Version ───────────────────────────────────────────────────

#[test]
fn wrong_version() {
    let dir = tempfile::tempdir().unwrap();
    let json = ASTRO_MANIFEST.replace(r#""version": 2"#, r#""version": 3"#);
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("unsupported manifest version: 3"),
        "unexpected error: {err}"
    );
}

// ── Layers ────────────────────────────────────────────────────

#[test]
fn empty_layers() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("at least one layer"), "{err}");
}

#[test]
fn duplicate_layer_names() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "server",
            "target": "STATIC",
            "directory": "a"
        },
        {
            "name": "server",
            "target": "STATIC",
            "directory": "b"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "server"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("duplicate layer name: 'server'"),
        "{err}"
    );
}

#[test]
fn directory_path_traversal() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "../secret"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn directory_absolute_path_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "/etc/passwd"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn directory_windows_absolute_path_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "C:\\secret"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn directory_path_traversal_url_encoded_dots() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "%2e%2e/secret"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn directory_path_traversal_double_encoded_dots() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "%252e%252e/secret"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn directory_path_traversal_encoded_slash_not_blocked() {
    let dir = tempfile::tempdir().unwrap();
    // %2f (encoded slash) alone is not flagged — only %2e (encoded dot) triggers the check.
    // A literal ".." segment is still required to form traversal, and that is caught separately.
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "foo%2fbar"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    load_and_validate(&path).unwrap();
}

#[test]
fn directory_path_traversal_null_byte() {
    let dir = tempfile::tempdir().unwrap();
    // JSON \u0000 is decoded by serde_json into a Rust string containing '\0'
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "server\u0000.js"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn entry_path_traversal_backslash() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "standalone",
            "entry": "..\\outside\\server.js",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn static_with_entry_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "dist",
            "entry": "index.html"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("STATIC layer 's' must not have 'entry'"),
        "{err}"
    );
}

#[test]
fn static_with_export_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "dist",
            "export": "fetch"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("STATIC layer 's' must not have 'export'"),
        "{err}"
    );
}

#[test]
fn compute_without_entry_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "standalone",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("(target=COMPUTE) requires 'entry'"),
        "{err}"
    );
}

#[test]
fn compute_with_export_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "standalone",
            "entry": "server.js",
            "export": "fetch",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("COMPUTE layer 's' must not have 'export'"),
        "{err}"
    );
}

#[test]
fn entry_path_traversal_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "standalone",
            "entry": "../outside/server.js",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

// ── Routes ────────────────────────────────────────────────────

#[test]
fn empty_routes() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": []
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("at least one route"), "{err}");
}

#[test]
fn route_pattern_without_anchor_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "/api/.*",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("must start with '^/'"), "{err}");
}

#[test]
fn route_unknown_layer_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "assets",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "ghost"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("route references unknown layer: 'ghost'"),
        "{err}"
    );
}

#[test]
fn revalidate_on_static_layer_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s",
            "revalidate": 60
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("ISR revalidate not applicable to STATIC layer"),
        "{err}"
    );
}

#[test]
fn revalidate_zero_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "e.mjs",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "server",
            "revalidate": 0
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("ISR revalidate must be positive"),
        "{err}"
    );
}

#[test]
fn revalidate_valid_parses() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "e.mjs",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/blog/.*$",
            "layer": "server",
            "revalidate": 60
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let m = load_and_validate(&path).unwrap();
    assert_eq!(m.routes[0].revalidate, Some(60));
}

// ── JSON / file errors ────────────────────────────────────────

#[test]
fn invalid_json() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), "not json");
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("failed to parse"), "{err}");
}

#[test]
fn missing_file() {
    let err = load_and_validate(Path::new("/nonexistent/manifest.json")).unwrap_err();
    assert!(err.to_string().contains("failed to read"), "{err}");
}

// ── Optional sections ─────────────────────────────────────────

#[test]
fn manifest_with_legacy_middleware_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "middleware": [
        {
            "name": "auth",
            "bundlePath": "middleware/auth.mjs",
            "codeHash": "sha256-abc",
            "matchers": [
                "^/dashboard/.*$"
            ]
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains(
            "manifest middleware is no longer supported; declare HTTP function wiring in onreza.rules.toml with a pipeline action"
        ),
        "{err}"
    );
}

#[test]
fn manifest_with_edge_rules_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "edgeRules": {
        "schemaVersion": "EDGE_RULE_SET_V1",
        "source": {
            "origin": "build"
        },
        "rules": []
    }
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains(
            "manifest edgeRules is no longer supported; declare user-authored Edge Rules in onreza.rules.toml"
        ),
        "{err}"
    );
}

#[test]
fn manifest_with_prerender_parses() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), PRERENDER_MANIFEST);
    let m = load_and_validate(&path).unwrap();
    let pr = m.prerender.unwrap();
    assert_eq!(pr.layer, "prerendered");
    assert!(pr.pages.contains_key("/about"));
}

// ── verify_files ──────────────────────────────────────────────

#[test]
fn verify_files_ok_astro() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), ASTRO_MANIFEST);
    let m = load_and_validate(&path).unwrap();

    std::fs::create_dir_all(dir.path().join("client")).unwrap();
    std::fs::create_dir_all(dir.path().join("server")).unwrap();
    std::fs::write(dir.path().join("server/entry.mjs"), "").unwrap();

    verify_files(dir.path(), &m).unwrap();
}

#[test]
fn verify_files_ok_compute() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), NEXTJS_MANIFEST);
    let m = load_and_validate(&path).unwrap();

    std::fs::create_dir_all(dir.path().join("static")).unwrap();
    std::fs::create_dir_all(dir.path().join("standalone")).unwrap();
    std::fs::write(dir.path().join("standalone/server.js"), "").unwrap();

    verify_files(dir.path(), &m).unwrap();
}

#[test]
fn verify_files_missing_directory() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), ASTRO_MANIFEST);
    let m = load_and_validate(&path).unwrap();

    // Only create one of the two required dirs
    std::fs::create_dir_all(dir.path().join("server")).unwrap();
    std::fs::write(dir.path().join("server/entry.mjs"), "").unwrap();

    let err = verify_files(dir.path(), &m).unwrap_err();
    assert!(
        err.to_string()
            .contains("layer directory not found: 'client'"),
        "{err}"
    );
}

#[test]
fn verify_files_missing_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), ASTRO_MANIFEST);
    let m = load_and_validate(&path).unwrap();

    std::fs::create_dir_all(dir.path().join("client")).unwrap();
    std::fs::create_dir_all(dir.path().join("server")).unwrap();
    // entry.mjs deliberately not created

    let err = verify_files(dir.path(), &m).unwrap_err();
    assert!(
        err.to_string()
            .contains("entry not found: 'server/entry.mjs'"),
        "{err}"
    );
}

#[cfg(unix)]
#[test]
fn verify_files_rejects_layer_symlink_outside_output() {
    let output = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("server.js"), "export {}").unwrap();
    std::os::unix::fs::symlink(outside.path(), output.path().join("server")).unwrap();
    let manifest = generate_compute_manifest("server/server.js");

    let error = verify_files(output.path(), &manifest).unwrap_err();

    assert!(
        error.to_string().contains("resolves outside build output"),
        "{error}"
    );
}

#[test]
fn validate_prerender_unknown_layer_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "prerender": {
        "layer": "ghost",
        "pages": {}
    }
}"#;
    let path = write_manifest(dir.path(), json);
    // validate() now catches prerender→layer cross-reference
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("prerender references unknown layer: 'ghost'"),
        "{err}"
    );
}

#[test]
fn verify_files_prerender_pages_exist() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_manifest(dir.path(), PRERENDER_MANIFEST);
    let m = load_and_validate(&path).unwrap();

    std::fs::create_dir_all(dir.path().join("prerender/about")).unwrap();
    std::fs::write(dir.path().join("prerender/about/index.html"), "").unwrap();
    std::fs::create_dir_all(dir.path().join("server")).unwrap();
    std::fs::write(dir.path().join("server/entry.mjs"), "").unwrap();

    verify_files(dir.path(), &m).unwrap();
}

#[test]
fn verify_files_prerender_html_missing() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "prerendered",
            "target": "STATIC",
            "directory": "prerender"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "prerendered"
        }
    ],
    "prerender": {
        "layer": "prerendered",
        "pages": {
            "/about": {
                "html": "about/index.html"
            }
        }
    }
}"#;
    let path = write_manifest(dir.path(), json);
    let m = load_and_validate(&path).unwrap();

    // Create layer dir but not the html file
    std::fs::create_dir_all(dir.path().join("prerender")).unwrap();

    let err = verify_files(dir.path(), &m).unwrap_err();
    assert!(
        err.to_string()
            .contains("prerender page '/about' html not found"),
        "{err}"
    );
}

// ── primary_compute_target ────────────────────────────────────

fn make_manifest_with_targets(targets: &[(&str, &str)]) -> crate::build::manifest::Manifest {
    use serde_json::json;
    let layers_json: Vec<serde_json::Value> = targets
        .iter()
        .map(|(name, target)| {
            let mut obj = json!({ "name": name, "target": target, "directory": "." });
            if *target == "COMPUTE" {
                obj["entry"] = json!("server.js");
            }
            obj
        })
        .collect();
    let manifest_json = json!({
        "version": 1,
        "layers": layers_json,
        "routes": [{ "pattern": "^/.*$", "layer": targets[0].0 }]
    });
    serde_json::from_value(manifest_json).unwrap()
}

#[test]
fn primary_compute_target_returns_compute_when_present() {
    let m = make_manifest_with_targets(&[("assets", "STATIC"), ("server", "COMPUTE")]);
    assert_eq!(primary_compute_target(&m), LayerTarget::Compute);
}

#[test]
fn primary_compute_target_returns_static_when_only_static() {
    let m = make_manifest_with_targets(&[("site", "STATIC")]);
    assert_eq!(primary_compute_target(&m), LayerTarget::Static);
}

// ── Spec limits: layer count ───────────────────────────────────

#[test]
fn too_many_layers_is_error() {
    let dir = tempfile::tempdir().unwrap();
    // Build 11 STATIC layers (MAX_LAYERS = 10)
    let layers: String = (0..=10)
        .map(|i| format!(r#"{{"name":"l{i}","target":"STATIC","directory":"d{i}"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        r#"{{"version":2,"layers":[{layers}],"routes":[{{"pattern":"^/.*$","layer":"l0"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("too many layers"), "{err}");
}

// ── Spec limits: route count ───────────────────────────────────

#[test]
fn too_many_routes_is_error() {
    let dir = tempfile::tempdir().unwrap();
    // Build 201 routes (MAX_ROUTES = 200)
    let routes: String = (0..=200)
        .map(|i| format!(r#"{{"pattern":"^/p{i}$","layer":"s"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"s","target":"STATIC","directory":"."}}],"routes":[{routes}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("too many routes"), "{err}");
}

// ── Field length limits ────────────────────────────────────────

#[test]
fn layer_name_too_long_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let long_name = "a".repeat(65); // MAX_NAME_LEN = 64
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"{long_name}","target":"STATIC","directory":"."}}],"routes":[{{"pattern":"^/.*$","layer":"{long_name}"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("layer name exceeds"), "{err}");
}

#[test]
fn layer_directory_too_long_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let long_dir = "a".repeat(257); // MAX_DIRECTORY_LEN = 256
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"s","target":"STATIC","directory":"{long_dir}"}}],"routes":[{{"pattern":"^/.*$","layer":"s"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("directory path exceeds"), "{err}");
}

#[test]
fn layer_entry_too_long_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let long_entry = "a".repeat(513); // MAX_ENTRY_LEN = 512
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"s","target":"COMPUTE","directory":"dist","entry":"{long_entry}","runtime":{{"network":{{"schemaVersion":"COMPUTE_NETWORK_V1","exposure":"PUBLIC","ports":[{{"name":"http","protocol":"http","port":3000,"binding":"primary"}}],"readiness":{{"protocol":"tcp","port":"http"}},"allowFrom":[]}}}}}}],"routes":[{{"pattern":"^/.*$","layer":"s"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("entry path exceeds"), "{err}");
}

// ── Routes: invalid regex ──────────────────────────────────────

#[test]
fn route_invalid_regex_is_error() {
    let dir = tempfile::tempdir().unwrap();
    // `[invalid` is an unclosed character class — invalid regex
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/[invalid$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("invalid regex in route pattern"),
        "{err}"
    );
}

// ── Routes: path %5c (encoded backslash) ──────────────────────

#[test]
fn directory_path_traversal_encoded_backslash_not_blocked() {
    let dir = tempfile::tempdir().unwrap();
    // %5c (encoded backslash) alone is not flagged — matches server behaviour.
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "foo%5cbar"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    load_and_validate(&path).unwrap();
}

// ── Prerender: layer must be STATIC ───────────────────────────

#[test]
fn prerender_layer_must_be_static() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "e.mjs",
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
    ],
    "prerender": {
        "layer": "server",
        "pages": {
            "/about": {
                "html": "about/index.html"
            }
        }
    }
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("prerender layer 'server' must be STATIC"),
        "{err}"
    );
}

// ── Prerender: path traversal in page html/data ────────────────

#[test]
fn prerender_html_traversal_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "prerender": {
        "layer": "s",
        "pages": {
            "/x": {
                "html": "../secret/index.html"
            }
        }
    }
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn prerender_data_traversal_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "prerender": {
        "layer": "s",
        "pages": {
            "/x": {
                "html": "x/index.html",
                "data": "../../etc/passwd"
            }
        }
    }
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

// ── verify_files: prerender data file missing ──────────────────

#[test]
fn verify_files_prerender_data_missing() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "pre"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "prerender": {
        "layer": "s",
        "pages": {
            "/blog": {
                "html": "blog/index.html",
                "data": "blog/data.json"
            }
        }
    }
}"#;
    let path = write_manifest(dir.path(), json);
    let m = load_and_validate(&path).unwrap();

    std::fs::create_dir_all(dir.path().join("pre/blog")).unwrap();
    std::fs::write(dir.path().join("pre/blog/index.html"), "").unwrap();
    // data.json deliberately missing

    let err = verify_files(dir.path(), &m).unwrap_err();
    assert!(
        err.to_string()
            .contains("prerender page '/blog' data not found"),
        "{err}"
    );
}

// ── Runtime config validation ──────────────────────────────────

#[test]
fn runtime_timeout_ms_zero_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "dist",
            "entry": "server.js",
            "runtime": {
                "timeoutMs": 0,
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("runtime.timeoutMs must be positive"),
        "{err}"
    );
}

#[test]
fn runtime_memory_mb_zero_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "dist",
            "entry": "server.js",
            "runtime": {
                "memoryMb": 0,
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("runtime.memoryMb must be positive"),
        "{err}"
    );
}

#[test]
fn runtime_max_concurrency_zero_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "e.mjs",
            "runtime": {
                "maxConcurrency": 0,
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("runtime.maxConcurrency must be positive"),
        "{err}"
    );
}

#[test]
fn runtime_max_concurrency_on_compute_is_allowed() {
    // Server schema permits maxConcurrency on any layer target — CLI matches.
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "dist",
            "entry": "server.js",
            "runtime": {
                "maxConcurrency": 4,
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    load_and_validate(&path).unwrap();
}

#[test]
fn runtime_valid_values_parse() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "e.mjs",
            "runtime": {
                "timeoutMs": 5000,
                "memoryMb": 256,
                "maxConcurrency": 10,
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let m = load_and_validate(&path).unwrap();
    let rt = m.layers[0].runtime.as_ref().unwrap();
    assert_eq!(rt.timeout_ms, Some(5000));
    assert_eq!(rt.memory_mb, Some(256));
    assert_eq!(rt.max_concurrency, Some(10));
}

// ── URL-encoded dot (%2e) ──────────────────────────────────────

#[test]
fn directory_path_traversal_single_encoded_dot() {
    let dir = tempfile::tempdir().unwrap();
    // Single %2e (encoded dot) is now flagged — matches server URL_ENCODED_TRAVERSAL_REGEX.
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "x",
            "target": "STATIC",
            "directory": "foo%2ebar"
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "x"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

// ── Duplicate route patterns ───────────────────────────────────

#[test]
fn duplicate_route_patterns_same_priority_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        },
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("duplicate route pattern+layer"), "{msg}");
    assert!(msg.contains("^/.*$") && msg.contains("s"), "{msg}");
}

#[test]
fn duplicate_route_patterns_different_priority_is_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let json = mixed_compute_manifest(
        serde_json::json!([{"pattern":"^/.*$","layer":"pub","priority":50},{"pattern":"^/.*$","layer":"srv","priority":0}]),
    );
    let path = write_manifest(dir.path(), &json);
    load_and_validate(&path).unwrap();
}

#[test]
fn static_fallthrough_catch_all_can_share_default_priority_with_terminal_route() {
    let dir = tempfile::tempdir().unwrap();
    let json = mixed_compute_manifest(
        serde_json::json!([{"pattern":"^/.*$","layer":"pub","fallthrough":true},{"pattern":"^/.*$","layer":"srv"}]),
    );
    let path = write_manifest(dir.path(), &json);
    load_and_validate(&path).unwrap();
}

#[test]
fn static_default_fallthrough_can_share_default_priority_with_terminal_route() {
    let dir = tempfile::tempdir().unwrap();
    let json = mixed_compute_manifest(
        serde_json::json!([{"pattern":"^/.*$","layer":"pub"},{"pattern":"^/.*$","layer":"srv"}]),
    );
    let path = write_manifest(dir.path(), &json);
    load_and_validate(&path).unwrap();
}

#[test]
fn duplicate_pattern_same_layer_different_priority_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "srv",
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
            "layer": "srv",
            "priority": 50
        },
        {
            "pattern": "^/.*$",
            "layer": "srv",
            "priority": 0
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("duplicate route pattern+layer"),
        "expected duplicate pattern+layer error, got: {err}"
    );
}

#[test]
fn duplicate_terminal_non_static_pattern_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "srv",
            "target": "COMPUTE",
            "directory": ".",
            "entry": "server.js",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        },
        {
            "name": "edge",
            "target": "COMPUTE",
            "directory": "edge",
            "entry": "worker.mjs",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "srv"
        },
        {
            "pattern": "^/.*$",
            "layer": "edge"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("multiple terminal (non-STATIC) layers"),
        "expected terminal route conflict, got: {err}"
    );
}

// ── Meta size limit ────────────────────────────────────────────

#[test]
fn meta_too_large_is_error() {
    let dir = tempfile::tempdir().unwrap();
    // Build a meta value that serialises to > 16 384 bytes
    let big_value = "x".repeat(20_000);
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"s","target":"STATIC","directory":"."}}],"routes":[{{"pattern":"^/.*$","layer":"s"}}],"meta":{{"big":"{big_value}"}}}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("meta exceeds"), "{err}");
}

#[test]
fn meta_within_limit_parses() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "meta": {
        "framework": "astro",
        "version": "5.0.0"
    }
}"#;
    let path = write_manifest(dir.path(), json);
    load_and_validate(&path).unwrap();
}

// ── Empty string checks ────────────────────────────────────────

#[test]
fn empty_layer_name_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": ""
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("layer name must not be empty"),
        "{err}"
    );
}

#[test]
fn empty_layer_directory_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": ""
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("directory must not be empty"),
        "{err}"
    );
}

#[test]
fn empty_layer_entry_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "COMPUTE",
            "directory": "dist",
            "entry": "",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("entry must not be empty"), "{err}");
}

// ── Prerender page key must start with '/' ─────────────────────

#[test]
fn prerender_page_key_without_leading_slash_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "prerender": {
        "layer": "s",
        "pages": {
            "about": {
                "html": "about/index.html"
            }
        }
    }
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("page key must start with '/'"),
        "{err}"
    );
}

#[test]
fn prerender_page_key_with_leading_slash_is_ok() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ],
    "prerender": {
        "layer": "s",
        "pages": {
            "/about": {
                "html": "about/index.html"
            }
        }
    }
}"#;
    let path = write_manifest(dir.path(), json);
    load_and_validate(&path).unwrap();
}

// ── Route pattern length limit ─────────────────────────────────

#[test]
fn route_pattern_exceeds_500_chars_is_error() {
    let dir = tempfile::tempdir().unwrap();
    // "^/" + 499 'a' chars = 501 bytes total
    let long_pattern = format!("^/{}", "a".repeat(499));
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"s","target":"STATIC","directory":"."}}],"routes":[{{"pattern":"{long_pattern}","layer":"s"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("route pattern exceeds 500 chars"),
        "{err}"
    );
}

#[test]
fn route_pattern_exactly_500_chars_is_ok() {
    let dir = tempfile::tempdir().unwrap();
    // "^/" + 498 'a' chars = 500 bytes — exactly at the limit
    let ok_pattern = format!("^/{}", "a".repeat(498));
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"s","target":"STATIC","directory":"."}}],"routes":[{{"pattern":"{ok_pattern}","layer":"s"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    load_and_validate(&path).unwrap();
}

// ── #1: STATIC layer must not have `runtime` ──────────────────

#[test]
fn static_with_runtime_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "dist",
            "runtime": {
                "timeoutMs": 5000
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string()
            .contains("STATIC layer 's' must not have 'runtime'"),
        "{err}"
    );
}

// ── #2: revalidate max 31_536_000 ─────────────────────────────

#[test]
fn revalidate_exceeds_max_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "e.mjs",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "server",
            "revalidate": 31536001
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("ISR revalidate exceeds maximum"),
        "{err}"
    );
}

#[test]
fn revalidate_exactly_max_is_ok() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "server",
            "target": "COMPUTE",
            "directory": "server",
            "entry": "e.mjs",
            "runtime": {
                "network": "$PUBLIC_NETWORK"
            }
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "server",
            "revalidate": 31536000
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let m = load_and_validate(&path).unwrap();
    assert_eq!(m.routes[0].revalidate, Some(31_536_000));
}

// ── #3: routes[].methods enum validation ──────────────────────

#[test]
fn route_lowercase_method_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s",
            "methods": [
                "get"
            ]
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("invalid HTTP method 'get'"),
        "{err}"
    );
}

#[test]
fn route_unknown_method_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s",
            "methods": [
                "INVALID"
            ]
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("invalid HTTP method 'INVALID'"),
        "{err}"
    );
}

#[test]
fn route_valid_methods_parse() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s",
            "methods": [
                "GET",
                "POST",
                "PUT",
                "DELETE",
                "PATCH",
                "HEAD",
                "OPTIONS"
            ]
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let m = load_and_validate(&path).unwrap();
    assert_eq!(m.routes[0].methods.as_deref().unwrap().len(), 7);
}

// ── #7: JS-only regex features rejected ───────────────────────

#[test]
fn route_pattern_lookahead_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/(?=login).*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("JS-only regex features"), "{err}");
}

#[test]
fn route_pattern_lookbehind_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/(?<=api/).*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("JS-only regex features"), "{err}");
}

#[test]
fn route_pattern_backreference_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "."
        }
    ],
    "routes": [
        {
            "pattern": "^/(\\w+)/\\1$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("JS-only regex features"), "{err}");
}

// ── #9: length limits count Unicode chars, not bytes ──────────

#[test]
fn layer_name_unicode_within_char_limit_is_ok() {
    let dir = tempfile::tempdir().unwrap();
    // 64 Cyrillic chars — each is 2 UTF-8 bytes (128 bytes total),
    // but only 64 Unicode chars → within the 64-char limit.
    let name = "а".repeat(64);
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"{name}","target":"STATIC","directory":"."}}],"routes":[{{"pattern":"^/.*$","layer":"{name}"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    load_and_validate(&path).unwrap();
}

#[test]
fn layer_name_unicode_exceeds_char_limit_is_error() {
    let dir = tempfile::tempdir().unwrap();
    // 65 Cyrillic chars — exceeds the 64-char limit.
    let name = "а".repeat(65);
    let json = format!(
        r#"{{"version":2,"layers":[{{"name":"{name}","target":"STATIC","directory":"."}}],"routes":[{{"pattern":"^/.*$","layer":"{name}"}}]}}"#
    );
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(err.to_string().contains("layer name exceeds"), "{err}");
}

// ── #10: fractional runtime values give a clear error ─────────

#[test]
fn runtime_fractional_timeout_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = numeric_runtime_manifest("timeoutMs", serde_json::json!(5000.5));
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("non-negative integer")
            || err.to_string().contains("failed to parse"),
        "{err}"
    );
}

#[test]
fn runtime_negative_memory_is_error() {
    let dir = tempfile::tempdir().unwrap();
    let json = numeric_runtime_manifest("memoryMb", serde_json::json!(-256));
    let path = write_manifest(dir.path(), &json);
    let err = load_and_validate(&path).unwrap_err();
    assert!(
        err.to_string().contains("non-negative integer")
            || err.to_string().contains("failed to parse"),
        "{err}"
    );
}

// ── Auto-generation ────────────────────────────────────────────

#[test]
fn generated_terminal_routes_preserve_the_wire_contract() {
    for (manifest, layer) in [
        (generate_static_manifest(), "site"),
        (generate_compute_manifest("server.js"), "server"),
        (
            generate_nextjs_standalone_manifest_for_server(true, true, "", "server.js"),
            "server",
        ),
        (
            generate_nextjs_adapter_manifest_for_server(
                true,
                true,
                "public",
                "server.js",
                Vec::new(),
            ),
            "server",
        ),
        (generate_nuxt_manifest(true), "server"),
    ] {
        assert_eq!(
            serde_json::to_value(manifest.routes.last().unwrap()).unwrap(),
            serde_json::json!({"pattern": "^/.*$", "layer": layer, "priority": 0}),
        );
    }
}

#[test]
fn generate_static_manifest_is_valid() {
    let m = generate_static_manifest();
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 1);
    assert_eq!(m.layers[0].target, LayerTarget::Static);
    assert_eq!(m.layers[0].directory, ".");
    assert!(m.layers[0].entry.is_none());
    assert_eq!(m.routes.len(), 1);
    assert_eq!(m.routes[0].pattern, "^/.*$");
    assert_eq!(m.routes[0].layer, "site");
}

#[test]
fn generate_compute_manifest_is_valid() {
    let m = generate_compute_manifest("server.js");
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 1);
    assert_eq!(m.layers[0].target, LayerTarget::Compute);
    assert_eq!(m.layers[0].entry.as_deref(), Some("server.js"));
    assert_eq!(m.layers[0].directory, ".");
    assert_eq!(m.routes.len(), 1);
    assert_eq!(m.routes[0].pattern, "^/.*$");
    assert_eq!(m.routes[0].layer, "server");
}

#[test]
fn generate_compute_manifest_empty_entry_fails_validation() {
    // Auto-gen with empty entry string must fail validate() — callers must pass a non-empty entry.
    let m = generate_compute_manifest("");
    let err = validate(&m).expect_err("empty entry should fail validation");
    assert!(
        err.to_string().contains("entry must not be empty"),
        "unexpected error: {err}"
    );
}

// ── SSR auto-generation ────────────────────────────────────────

#[test]
fn generate_nuxt_manifest_with_public_is_valid() {
    let m = generate_nuxt_manifest(true);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 2);
    assert_eq!(m.layers[0].target, LayerTarget::Static);
    assert_eq!(m.layers[0].directory, "public");
    assert_eq!(m.layers[1].target, LayerTarget::Compute);
    assert_static_server_routes(&m, "^/_nuxt/.*$");
    assert_eq!(m.routes[0].layer, "static-assets");
}

#[test]
fn generate_nuxt_manifest_without_public_is_valid() {
    let m = generate_nuxt_manifest(false);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 1);
    assert_eq!(m.layers[0].target, LayerTarget::Compute);
}

#[test]
fn generate_sveltekit_manifest_with_client_is_valid() {
    let m = generate_sveltekit_manifest(true);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 2);
    assert_static_server_routes(&m, "^/_app/.*$");
}

#[test]
fn generate_sveltekit_manifest_without_client_is_valid() {
    let m = generate_sveltekit_manifest(false);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 1);
}

#[test]
fn generate_remix_manifest_with_client_is_valid() {
    let m = generate_remix_manifest(true);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 2);
    assert_static_server_routes(&m, "^/assets/.*$");
}

#[test]
fn generate_remix_manifest_without_client_is_valid() {
    let m = generate_remix_manifest(false);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 1);
}

#[test]
fn generate_astro_ssr_manifest_with_client_is_valid() {
    let m = generate_astro_ssr_manifest(true);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 2);
    assert_static_server_routes(&m, "^/_astro/.*$");
}

#[test]
fn generate_astro_ssr_manifest_without_client_is_valid() {
    let m = generate_astro_ssr_manifest(false);
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 1);
}

// ── removed legacy layer fields ───────────────────────────────

#[test]
fn legacy_is_precompressed_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let json = r#"{
    "version": 2,
    "layers": [
        {
            "name": "s",
            "target": "STATIC",
            "directory": "dist",
            "isPrecompressed": true
        }
    ],
    "routes": [
        {
            "pattern": "^/.*$",
            "layer": "s"
        }
    ]
}"#;
    let path = write_manifest(dir.path(), json);
    let err = load_and_validate(&path).unwrap_err();
    let details = format!("{err:#}");
    assert!(
        details.contains("unknown field") && details.contains("isPrecompressed"),
        "legacy isPrecompressed must be rejected by the strict layer schema: {details}"
    );
}

// ── Next.js standalone manifest generation ─────────────────────

#[test]
fn nextjs_standalone_manifest_with_public_is_valid() {
    let m = generate_nextjs_standalone_manifest_for_server(true, true, "", "server.js");
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 3);
    assert_eq!(m.routes.len(), 3);
    assert_eq!(m.layers[0].name, "static-assets");
    assert_eq!(m.layers[0].target, LayerTarget::Static);
    assert_eq!(m.layers[1].name, "public-assets");
    assert_eq!(m.layers[1].target, LayerTarget::Static);
    assert_eq!(m.layers[2].name, "server");
    assert_eq!(m.layers[2].target, LayerTarget::Compute);
}

#[test]
fn nextjs_standalone_manifest_without_public_is_valid() {
    let m = generate_nextjs_standalone_manifest_for_server(true, false, "", "server.js");
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 2);
    assert_eq!(m.routes.len(), 2);
    assert_eq!(m.layers[0].name, "static-assets");
    assert_eq!(m.layers[1].name, "server");
}

#[test]
fn nextjs_standalone_manifest_directories() {
    let m = generate_nextjs_standalone_manifest_for_server(true, true, "", "server.js");
    assert_eq!(m.layers[0].directory, "_static");
    assert_eq!(m.layers[1].directory, "public");
    assert_eq!(m.layers[2].directory, ".");
    assert_eq!(m.layers[2].entry.as_deref(), Some("server.js"));
}

#[test]
fn nextjs_standalone_manifest_nested_server_keeps_compute_root() {
    let m = generate_nextjs_standalone_manifest_for_server(
        true,
        true,
        "peerpulse",
        "peerpulse/server.js",
    );
    validate(&m).unwrap();

    assert_eq!(m.layers[0].directory, "peerpulse/_static");
    assert_eq!(m.layers[1].directory, "peerpulse/public");
    assert_eq!(m.layers[2].directory, ".");
    assert_eq!(m.layers[2].entry.as_deref(), Some("peerpulse/server.js"));
}

#[test]
fn nextjs_standalone_manifest_route_priorities() {
    let m = generate_nextjs_standalone_manifest_for_server(true, true, "", "server.js");
    assert_eq!(m.routes[0].priority, Some(100));
    assert_eq!(m.routes[0].pattern, "^/_next/static/.*$");
    assert_eq!(m.routes[1].priority, Some(50));
    assert_eq!(m.routes[1].pattern, "^/.*$");
    assert_eq!(m.routes[2].priority, Some(0));
    assert_eq!(m.routes[2].pattern, "^/.*$");

    let serialized = serde_json::to_value(&m).unwrap();
    let contract: nrz_contract::manifest::OnrezaBuildOutputManifest =
        serde_json::from_value(serialized.clone()).unwrap();
    let frozen: nrz_api::MetadatumRequestBodyManifest =
        serde_json::from_value(serde_json::to_value(contract).unwrap()).unwrap();
    for manifest in [serialized, serde_json::to_value(frozen).unwrap()] {
        assert_eq!(manifest["routes"][1]["fallthrough"], true);
        for route in &manifest["routes"].as_array().unwrap()[..2] {
            assert_eq!(route["methods"], serde_json::json!(["GET", "HEAD"]));
        }
        assert!(manifest["routes"][2]["methods"].is_null());
        assert!(manifest["routes"][0].get("fallthrough").is_none());
        assert!(manifest["routes"][2].get("fallthrough").is_none());
    }
}

#[test]
fn nextjs_adapter_manifest_with_static_files_is_valid() {
    let m = generate_nextjs_adapter_manifest_for_server(
        true,
        true,
        "public",
        "server.js",
        vec![NextjsAdapterPrerenderPage {
            pathname: "/about".to_string(),
            html: "about/index.html".to_string(),
        }],
    );
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 4);
    assert_eq!(m.layers[0].name, "static-assets");
    assert_eq!(m.layers[0].directory, "_static");
    assert!(
        m.routes[..3]
            .iter()
            .all(|route| route.methods.as_ref().unwrap() == &["GET", "HEAD"])
    );
    assert!(m.routes[3].methods.is_none());
    assert_eq!(m.layers[1].name, "prerendered");
    assert_eq!(m.layers[1].directory, "_prerender");
    assert_eq!(m.layers[2].name, "public-assets");
    assert_eq!(m.layers[2].directory, "public");
    assert_eq!(m.layers[3].name, "server");
    assert_eq!(m.routes[0].pattern, "^/.*$");
    assert_eq!(m.routes[0].priority, Some(100));
    assert_eq!(m.routes[0].fallthrough, Some(true));
    let pattern = regex::Regex::new(&m.routes[1].pattern).unwrap();
    for path in ["/", "/about", "/docs/about", "/docs/about/"] {
        assert!(pattern.is_match(path), "{path}");
    }
    for path in [
        "/index.html",
        "/docs/about/index.html",
        "/about/index%2Ehtml",
        "/api.json",
    ] {
        assert!(!pattern.is_match(path), "{path}");
    }
    assert_eq!(m.routes[1].priority, Some(75));
    assert_eq!(m.routes[1].fallthrough, Some(true));
    assert_eq!(
        m.routes[1].fallthrough_when,
        Some(nextjs_prerender_variant_fallthrough_conditions())
    );
    assert_eq!(m.routes[2].pattern, "^/.*$");
    assert_eq!(m.routes[2].priority, Some(50));
    assert_eq!(m.routes[2].fallthrough, Some(true));
    assert_eq!(m.routes[3].priority, Some(0));
    let prerender = m.prerender.as_ref().expect("prerender config");
    assert_eq!(prerender.layer, "prerendered");
    assert_eq!(
        prerender.pages["/about"].html,
        "about/index.html".to_string()
    );
}

#[test]
fn nextjs_adapter_manifest_without_static_files_is_valid() {
    let m = generate_nextjs_adapter_manifest_for_server(
        false,
        false,
        "public",
        "server.js",
        Vec::new(),
    );
    validate(&m).unwrap();
    assert_eq!(m.layers.len(), 1);
    assert_eq!(m.layers[0].name, "server");
    assert_eq!(m.routes.len(), 1);
    assert_eq!(m.routes[0].layer, "server");
}

#[test]
fn modern_layer_names_accept_codepoints_and_reject_controls() {
    let mut manifest = generate_compute_manifest("server.js");
    manifest.layers[0]
        .runtime
        .as_mut()
        .unwrap()
        .network
        .as_mut()
        .unwrap()
        .exposure = "PRIVATE".into();
    manifest.routes.clear();
    manifest.layers[0].name = "😀".repeat(40);
    assert!(validate(&manifest).is_ok());
    for name in ["api\n".into(), "api\u{85}".into(), "😀".repeat(65)] {
        manifest.layers[0].name = name;
        assert!(validate(&manifest).is_err());
    }
}

#[test]
fn authored_worker_omits_listener_and_requires_no_sleep() {
    let mut m = generate_compute_manifest("job.js");
    let config: crate::config::ProjectConfig = toml::from_str(
        r#"
[[services]]
name = "server"
exposure = "none"
idle_timeout_seconds = 0
allow_concurrent_instances = false
"#,
    )
    .unwrap();
    let endpoint = &config.services.unwrap()[0];
    let runtime = m.layers[0].runtime.as_mut().unwrap();
    runtime.network = Some(endpoint.resolve("unused").unwrap());
    runtime.allow_concurrent_instances = endpoint.allow_concurrent_instances;
    assert!(validate(&m).is_err());
    m.routes.clear();
    assert!(validate(&m).is_err());
    m.layers[0].runtime.as_mut().unwrap().idle_timeout_seconds = endpoint.idle_timeout_seconds;
    validate(&m).unwrap();
}

#[test]
fn explicit_process_policy_is_rejected_even_when_disabled_on_static_layers() {
    for runtime in [
        RuntimeConfig {
            idle_timeout_seconds: Some(0),
            ..Default::default()
        },
        RuntimeConfig {
            allow_concurrent_instances: Some(false),
            ..Default::default()
        },
    ] {
        let mut manifest = generate_static_manifest();
        manifest.layers[0].runtime = Some(runtime);
        let error = validate(&manifest).unwrap_err().to_string();
        assert!(
            error.contains("PROCESS policy requires a COMPUTE layer"),
            "{error}"
        );
    }
}
