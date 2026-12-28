#![cfg(feature = "codegen")]

use assert_cmd::{Command, cargo::cargo_bin};
use std::fs;

#[test]
fn export_writes_the_versioned_contracts_and_check_rejects_drift() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("schemas");
    let export = || {
        let mut command = Command::new(cargo_bin!("export-artifact-schemas"));
        command.arg("--out").arg(&out);
        command
    };

    export().assert().success();
    let read =
        |path| serde_json::from_slice::<serde_json::Value>(&fs::read(path).unwrap()).unwrap();
    let checked_in = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schemas");
    for file in [
        "source-bundle-v2.schema.json",
        "application-package-v1.schema.json",
        "application-package-v2.schema.json",
        "runtime-artifact-graph-v3.schema.json",
    ] {
        assert_eq!(read(out.join(file)), read(checked_in.join(file)), "{file}");
    }

    export().arg("--check").assert().success();
    let changed = out.join("application-package-v2.schema.json");
    fs::write(&changed, b"{}").unwrap();
    export().arg("--check").assert().failure();
    assert_eq!(fs::read(changed).unwrap(), b"{}");
}
