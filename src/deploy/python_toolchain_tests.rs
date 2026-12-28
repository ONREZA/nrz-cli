use std::ffi::OsString;

use super::python_toolchain::{
    ArchiveFormat, PythonInstallMode, artifact_for, install_command, install_commands,
};

#[path = "python_requirement_stage_tests.rs"]
mod requirement_stage_tests;

#[test]
fn managed_uv_requires_cache_root_before_downloading() {
    const CHILD: &str = "NRZ_TEST_UV_WITHOUT_CACHE_ROOT";
    if std::env::var_os(CHILD).is_some() {
        let error = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(super::python_toolchain::resolve())
            .unwrap_err();
        let expected = artifact_for(std::env::consts::OS, std::env::consts::ARCH)
            .err()
            .map_or_else(
                || {
                    "HOME or USERPROFILE is required to locate the nrz Python toolchain cache"
                        .to_string()
                },
                |error| error.to_string(),
            );
        assert_eq!(error.to_string(), expected);
        return;
    }

    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        "deploy::python_toolchain_tests::managed_uv_requires_cache_root_before_downloading",
    ]);
    for variable in ["HOME", "USERPROFILE", "LOCALAPPDATA", "XDG_CACHE_HOME"] {
        command.env_remove(variable);
    }
    let output = command.env(CHILD, "1").output().unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn pins_uv_artifacts_for_every_cli_release_platform() {
    let cases = [
        (
            "linux",
            "x86_64",
            "x86_64-unknown-linux-musl",
            ArchiveFormat::TarGz,
        ),
        (
            "macos",
            "x86_64",
            "x86_64-apple-darwin",
            ArchiveFormat::TarGz,
        ),
        (
            "macos",
            "aarch64",
            "aarch64-apple-darwin",
            ArchiveFormat::TarGz,
        ),
        (
            "windows",
            "x86_64",
            "x86_64-pc-windows-msvc",
            ArchiveFormat::Zip,
        ),
    ];

    for (os, arch, target, format) in cases {
        let artifact = artifact_for(os, arch).unwrap();
        assert_eq!(artifact.target, target);
        assert_eq!(artifact.format, format);
        assert_eq!(artifact.archive_sha256.len(), 64);
        assert_eq!(artifact.binary_sha256.len(), 64);
    }
    assert!(artifact_for("linux", "aarch64").is_err());
}

#[test]
fn requirements_install_uses_managed_python_and_copy_materialization() {
    assert_eq!(
        install_command(
            "requirements.txt",
            PythonInstallMode::ManagedLocal,
            "linux",
            "x86_64",
            nrz_source_bundle::PythonMinor::default(),
        )
        .unwrap()
        .arguments,
        [
            "pip",
            "install",
            "--python",
            "python3",
            "--no-python-downloads",
            "--link-mode",
            "copy",
            "--target",
            ".onreza/python/3.14/site-packages",
            "--python-platform",
            "x86_64-manylinux_2_39",
            "--only-binary",
            ":all:",
            "--no-editable",
            "--requirements",
            "requirements.txt",
        ]
        .map(OsString::from)
    );
    assert!(
        install_command(
            "requirements.txt",
            PythonInstallMode::ManagedLocal,
            "linux",
            "x86_64",
            nrz_source_bundle::PythonMinor::default(),
        )
        .unwrap()
        .display
        .contains("uv 0.13.17 / CPython 3.14")
    );
}

#[test]
fn project_manifest_install_resolves_only_runtime_compatible_wheels() {
    let arguments = install_command(
        "pyproject.toml",
        PythonInstallMode::ManagedLocal,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
    )
    .unwrap()
    .arguments;
    assert!(arguments.windows(2).any(|pair| {
        pair == [
            OsString::from("--python-platform"),
            OsString::from("x86_64-manylinux_2_39"),
        ]
    }));
    assert!(arguments.windows(2).any(|pair| {
        pair == [
            OsString::from("--requirements"),
            OsString::from("pyproject.toml"),
        ]
    }));
    assert_ne!(arguments.last(), Some(&OsString::from(".")));
}

#[test]
fn platform_runner_uses_the_pinned_rootfs_python() {
    let command = install_command(
        "requirements.txt",
        PythonInstallMode::PinnedPlatform,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
    )
    .unwrap();

    assert!(command.program.as_os_str().is_empty());
    assert_eq!(
        command.arguments,
        [
            "pip",
            "install",
            "--python",
            "/usr/local/bin/python3.14",
            "--no-managed-python",
            "--no-python-downloads",
            "--link-mode",
            "copy",
            "--target",
            ".onreza/python/3.14/site-packages",
            "--requirements",
            "requirements.txt",
        ]
        .map(OsString::from)
    );
    assert!(command.display.contains("uv 0.13.17 / CPython 3.14"));
    assert!(!command.arguments.contains(&OsString::from("--only-binary")));
}

#[test]
fn every_local_install_targets_linux_wheels_only() {
    let command = install_command(
        "pyproject.toml",
        PythonInstallMode::ManagedLocal,
        "macos",
        "aarch64",
        nrz_source_bundle::PythonMinor::default(),
    )
    .unwrap();

    assert!(command.arguments.windows(2).any(|pair| {
        pair == [
            OsString::from("--python-platform"),
            OsString::from("x86_64-manylinux_2_39"),
        ]
    }));
    assert!(
        command
            .arguments
            .windows(2)
            .any(|pair| { pair == [OsString::from("--only-binary"), OsString::from(":all:"),] })
    );
    assert!(command.arguments.windows(2).any(|pair| {
        pair == [
            OsString::from("--requirements"),
            OsString::from("pyproject.toml"),
        ]
    }));
    assert_ne!(command.arguments.last(), Some(&OsString::from(".")));
}

#[test]
fn every_local_setup_py_fails_before_host_native_build() {
    let error = install_command(
        "setup.py",
        PythonInstallMode::ManagedLocal,
        "windows",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
    )
    .unwrap_err();

    assert!(error.to_string().contains("cannot be qualified"));
    assert!(error.to_string().contains("Cloud Builder"));

    let linux_error = install_command(
        "setup.py",
        PythonInstallMode::ManagedLocal,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
    )
    .unwrap_err();
    assert!(linux_error.to_string().contains("Cloud Builder"));
}

#[test]
fn uv_locked_plan_excludes_dev_and_installs_the_project_separately() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("pyproject.toml"), "[project]\nname='demo'\nversion='1.0'\nrequires-python='>=3.14,<3.15'\n[build-system]\nrequires=['setuptools']\nbuild-backend='setuptools.build_meta'\n").unwrap();
    std::fs::write(project.path().join("uv.lock"), "").unwrap();
    let commands = install_commands(
        project.path(),
        PythonInstallMode::ManagedLocal,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
        None,
    )
    .unwrap();
    assert_eq!(commands.len(), 5);
    let export = &commands[1].arguments;
    for flag in [
        "--locked",
        "--no-dev",
        "--no-default-groups",
        "--no-editable",
        "--no-emit-project",
    ] {
        assert!(export.contains(&OsString::from(flag)));
    }
    assert!(!export.contains(&OsString::from("--frozen")));
    assert!(commands[2].arguments.contains(&OsString::from("--no-deps")));
    assert!(commands[3].arguments.contains(&OsString::from("build")));
    assert!(commands[4].arguments.contains(&OsString::from("demo")));
    assert_eq!(
        commands[4].portable_wheel_directory.as_deref(),
        Some(std::path::Path::new(".onreza/python/build/wheels"))
    );
    assert!(
        commands[..4]
            .iter()
            .all(|command| command.portable_wheel_directory.is_none())
    );
}

#[test]
fn portable_application_wheel_checks_members_without_rejecting_python_or_java_resources() {
    use super::python_toolchain::qualify_portable_application_wheels;
    use std::io::Write as _;
    let project = tempfile::tempdir().unwrap();
    let directory = std::path::Path::new(".onreza/python/build/wheels");
    std::fs::create_dir_all(project.path().join(directory)).unwrap();
    let mut java = b"\xca\xfe\xba\xbe\0\0\0\x3d\0\x1b\x0a\0\x02\0\x03\x07".to_vec();
    java.resize(96, 0);
    let mut pe = vec![0; 8196];
    pe[..2].copy_from_slice(b"MZ");
    pe[60..64].copy_from_slice(&8192_u32.to_le_bytes());
    pe[8192..].copy_from_slice(b"PE\0\0");
    let cases: &[(&str, &[u8], bool)] = &[
        ("demo/pure.py", b"MZ = 42\nprint(MZ)\n", false),
        ("demo/NativeResource.class", &java, false),
        ("demo/native.so", b"native extension filename", true),
        ("demo/native.data", b"\xcf\xfa\xed\xfeMACH_O", true),
        ("demo/long-stub.data", &pe, true),
    ];
    for (name, payload, native) in cases {
        let wheel = project
            .path()
            .join(directory)
            .join("demo-1.0-py3-none-any.whl");
        let mut archive = zip::ZipWriter::new(std::fs::File::create(&wheel).unwrap());
        archive
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        archive.write_all(payload).unwrap();
        archive.finish().unwrap();
        let result = qualify_portable_application_wheels(project.path(), directory);
        assert_eq!(result.is_err(), *native, "{name}: {result:?}");
        if *native {
            let error = result.unwrap_err().to_string();
            assert!(
                error.contains(name) && error.contains("Cloud Builder"),
                "{error}"
            );
        }
        std::fs::remove_file(wheel).unwrap();
    }
    assert!(
        qualify_portable_application_wheels(project.path(), directory)
            .unwrap_err()
            .to_string()
            .contains("produced no wheel")
    );
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("foreign.whl"), b"outside").unwrap();
        std::os::unix::fs::symlink(
            outside.path().join("foreign.whl"),
            project.path().join(directory).join("linked.whl"),
        )
        .unwrap();
        assert!(
            qualify_portable_application_wheels(project.path(), directory)
                .unwrap_err()
                .to_string()
                .contains("escapes the project root")
        );
    }
}

#[test]
fn poetry_platform_plan_uses_frozen_tools_and_validates_both_python_constraints() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("pyproject.toml"), "[project]\nname='demo'\nversion='1.0'\nrequires-python='>=3.10'\n[tool.poetry]\npackage-mode=false\n[tool.poetry.dependencies]\npython='>=3.10,<3.14'\n").unwrap();
    std::fs::write(project.path().join("poetry.lock"), "").unwrap();
    let commands = install_commands(
        project.path(),
        PythonInstallMode::PinnedPlatform,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
        None,
    )
    .unwrap();
    assert_eq!(commands.len(), 6);
    assert!(
        commands
            .iter()
            .all(|command| command.portable_wheel_directory.is_none())
    );
    let commands = &commands[1..];
    for command in &commands[..2] {
        assert_eq!(
            command.program,
            std::path::PathBuf::from("/opt/onreza/poetry/bin/python")
        );
    }
    assert_eq!(
        commands[2].program,
        std::path::PathBuf::from("/opt/onreza/poetry/bin/poetry")
    );
    assert_eq!(
        commands[2].arguments,
        ["check", "--lock"].map(OsString::from)
    );
    assert!(
        commands[3]
            .arguments
            .windows(2)
            .any(|pair| pair == [OsString::from("--only"), OsString::from("main")])
    );
    assert!(commands[4].arguments.contains(&OsString::from("--no-deps")));
    assert!(
        commands
            .iter()
            .all(|command| !command.arguments.contains(&OsString::from("tool")))
    );
}

#[cfg(unix)]
#[test]
fn python_generated_directory_rejects_an_external_symlink_before_creating_children() {
    let project = tempfile::tempdir().unwrap();
    let external = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("requirements.txt"), "").unwrap();
    std::os::unix::fs::symlink(external.path(), project.path().join(".onreza")).unwrap();
    assert!(
        install_commands(
            project.path(),
            PythonInstallMode::ManagedLocal,
            "linux",
            "x86_64",
            nrz_source_bundle::PythonMinor::default(),
            None,
        )
        .unwrap_err()
        .to_string()
        .contains("escapes")
    );
    assert!(!external.path().join("python").exists());
}

#[tokio::test]
#[ignore = "downloads pinned Python packaging tools and exercises real uv lock/build/install"]
async fn python_uv_real_lock_src_package_and_stale_lock_qualification() {
    let mode = qualification_mode();
    let uv = super::python_toolchain::resolve_for(mode).await.unwrap();
    for minor in nrz_source_bundle::PythonMinor::ALL {
        let project = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(project.path().join("src/demo")).unwrap();
        std::fs::write(
            project.path().join("src/demo/__init__.py"),
            "VALUE='installed-project'\n",
        )
        .unwrap();
        let manifest = "[project]\nname='nrz-python-demo'\nversion='1.0'\nrequires-python='>=3.14,<3.15'\ndependencies=['packaging==26.3']\n[dependency-groups]\ndev=['six==1.17.0']\n[build-system]\nrequires=['setuptools>=68']\nbuild-backend='setuptools.build_meta'\n";
        let manifest = manifest.replace(
            ">=3.14,<3.15",
            &format!(
                ">={},<3.{}",
                minor.version(),
                minor
                    .version()
                    .rsplit('.')
                    .next()
                    .unwrap()
                    .parse::<u8>()
                    .unwrap()
                    + 1
            ),
        );
        std::fs::write(project.path().join("pyproject.toml"), &manifest).unwrap();
        let python = qualification_interpreter(&uv, minor);
        let lock_arguments = [
            OsString::from("lock"),
            OsString::from("--python"),
            python.as_os_str().to_owned(),
            OsString::from("--no-python-downloads"),
        ];
        run(&uv, &lock_arguments, project.path());
        let lock = std::fs::read(project.path().join("uv.lock")).unwrap();
        std::fs::write(
            project.path().join("ambient-override.txt"),
            "packaging==26.2\n",
        )
        .unwrap();
        run_plan_with_environment(
            &uv,
            project.path(),
            &python,
            &[
                (
                    "UV_OVERRIDE".into(),
                    project
                        .path()
                        .join("ambient-override.txt")
                        .to_string_lossy()
                        .into_owned(),
                ),
                ("UV_PYTHON_VERSION".into(), "3.13".into()),
                ("UV_NO_DEPS".into(), "1".into()),
            ],
            minor,
        );
        assert_locked_package_runs(&python, project.path(), minor, "installed-project");
        assert_eq!(std::fs::read(project.path().join("uv.lock")).unwrap(), lock);
        qualification_artifact(project.path(), minor, "uv-package", "", &[], None).await;
        std::fs::write(
            project.path().join("pyproject.toml"),
            manifest.replace("packaging==26.3", "packaging==26.2"),
        )
        .unwrap();
        let commands = install_commands(
            project.path(),
            mode,
            "linux",
            "x86_64",
            minor,
            Some(&python),
        )
        .unwrap();
        let export = commands
            .iter()
            .find(|command| command.display.contains("validate and export uv.lock"))
            .unwrap();
        let output = export
            .process(&uv, &[])
            .current_dir(project.path())
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "stale uv.lock must fail before install: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("needs to be updated")
                && String::from_utf8_lossy(&output.stderr).contains("--locked"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(std::fs::read(project.path().join("uv.lock")).unwrap(), lock);
        std::fs::write(
            project.path().join("pyproject.toml"),
            manifest.replace(
                &format!(
                    ">={},<3.{}",
                    minor.version(),
                    minor
                        .version()
                        .rsplit('.')
                        .next()
                        .unwrap()
                        .parse::<u8>()
                        .unwrap()
                        + 1
                ),
                "<3.0",
            ),
        )
        .unwrap();
        let commands = install_commands(
            project.path(),
            mode,
            "linux",
            "x86_64",
            minor,
            Some(&python),
        )
        .unwrap();
        let validation = commands
            .iter()
            .find(|command| command.display.ends_with("validate requires-python"))
            .unwrap();
        let output = validation
            .process(&uv, &[])
            .current_dir(project.path())
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr)
                .contains("requires-python excludes selected CPython"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[tokio::test]
#[ignore = "downloads pinned Poetry/export tools and exercises real lock/build/install"]
async fn python_poetry_real_old_and_pep621_project_and_stale_lock_qualification() {
    let mode = qualification_mode();
    let uv = super::python_toolchain::resolve_for(mode).await.unwrap();
    for minor in nrz_source_bundle::PythonMinor::ALL {
        let python = qualification_interpreter(&uv, minor);
        for metadata in [
            "[tool.poetry]\nname='demo'\nversion='1.0'\ndescription='qualification'\nauthors=['Test <test@example.com>']\n[tool.poetry.dependencies]\npython='>=3.14,<3.15'\npackaging='26.3'\n",
            "[project]\nname='demo'\nversion='1.0'\nrequires-python='>=3.14,<3.15'\ndependencies=['packaging==26.3']\n",
        ] {
            let metadata = metadata.replace(
                ">=3.14,<3.15",
                &format!(
                    ">={},<3.{}",
                    minor.version(),
                    minor
                        .version()
                        .rsplit('.')
                        .next()
                        .unwrap()
                        .parse::<u8>()
                        .unwrap()
                        + 1
                ),
            );
            let project = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(project.path().join("src/demo")).unwrap();
            std::fs::write(
                project.path().join("src/demo/__init__.py"),
                "VALUE='poetry-installed-project'\n",
            )
            .unwrap();
            let manifest = format!(
                "{metadata}\n[tool.poetry.group.dev.dependencies]\nsix='1.17.0'\n[build-system]\nrequires=['poetry-core==2.5.0']\nbuild-backend='poetry.core.masonry.api'\n"
            );
            std::fs::write(project.path().join("pyproject.toml"), &manifest).unwrap();
            // Generate only this authored fixture's initial lock. The deployment plan
            // below must check/export it and cannot resolve or rewrite it.
            let mut lock_arguments = ["tool", "run", "--isolated", "--no-env-file"]
                .map(OsString::from)
                .to_vec();
            lock_arguments.extend([
                OsString::from("--python"),
                python.as_os_str().to_owned(),
                OsString::from("--no-python-downloads"),
            ]);
            lock_arguments.extend(
                [
                    "--from",
                    "poetry==2.5.3",
                    "--with",
                    "poetry-plugin-export==1.10.2",
                    "poetry",
                    "lock",
                ]
                .map(OsString::from),
            );
            run(&uv, &lock_arguments, project.path());
            let lock = std::fs::read(project.path().join("poetry.lock")).unwrap();
            let ambient = tempfile::tempdir().unwrap();
            std::fs::write(
                ambient.path().join("poetry.py"),
                "raise RuntimeError('ambient Poetry import override')\n",
            )
            .unwrap();
            run_plan_with_environment(
                &uv,
                project.path(),
                &python,
                &[(
                    "PYTHONPATH".into(),
                    ambient.path().to_string_lossy().into_owned(),
                )],
                minor,
            );
            assert_locked_package_runs(&python, project.path(), minor, "poetry-installed-project");
            assert_eq!(
                std::fs::read(project.path().join("poetry.lock")).unwrap(),
                lock
            );
            qualification_artifact(
                project.path(),
                minor,
                if metadata.starts_with("[project]") {
                    "poetry-pep621-package"
                } else {
                    "poetry-legacy-package"
                },
                "",
                &[],
                None,
            )
            .await;
            std::fs::write(
                project.path().join("pyproject.toml"),
                manifest.replace("26.3", "26.2"),
            )
            .unwrap();
            let commands = install_commands(
                project.path(),
                mode,
                "linux",
                "x86_64",
                minor,
                Some(&python),
            )
            .unwrap();
            let check = commands
                .iter()
                .find(|command| {
                    command
                        .arguments
                        .windows(2)
                        .any(|pair| pair == [OsString::from("check"), OsString::from("--lock")])
                })
                .unwrap();
            let result = check
                .process(&uv, &[])
                .current_dir(project.path())
                .output()
                .unwrap();
            assert!(
                !result.status.success(),
                "stale poetry.lock must fail before install: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(
                String::from_utf8_lossy(&result.stderr)
                    .contains("pyproject.toml changed significantly"),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert_eq!(
                std::fs::read(project.path().join("poetry.lock")).unwrap(),
                lock
            );
        }
    }
}

#[tokio::test]
#[ignore = "builds a real setuptools wheel with native package data to qualify local cross-target rejection"]
async fn python_local_rejects_native_payload_in_mislabeled_none_any_wheel() {
    let uv = super::python_toolchain::resolve().await.unwrap();
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(project.path().join("src/demo")).unwrap();
    std::fs::write(project.path().join("src/demo/__init__.py"), "").unwrap();
    std::fs::write(project.path().join("pyproject.toml"),"[project]\nname='demo'\nversion='1.0'\n[build-system]\nrequires=['setuptools>=68']\nbuild-backend='setuptools.build_meta'\n[tool.setuptools.package-data]\ndemo=['*.so']\n").unwrap();
    let interpreter = std::process::Command::new(&uv)
        .args(["python", "find", "3.14", "--managed-python"])
        .output()
        .unwrap();
    assert!(interpreter.status.success());
    let interpreter = String::from_utf8(interpreter.stdout).unwrap();
    let native = std::process::Command::new(interpreter.trim())
        .args(["-I", "-c", "import sys; print(sys.executable)"])
        .output()
        .unwrap();
    assert!(
        native.status.success(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    let native = String::from_utf8(native.stdout).unwrap();
    std::fs::copy(native.trim(), project.path().join("src/demo/native.so")).unwrap();
    let mut rejection = None;
    for command in install_commands(
        project.path(),
        PythonInstallMode::ManagedLocal,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
        None,
    )
    .unwrap()
    {
        if let Some(directory) = &command.portable_wheel_directory
            && let Err(error) = super::python_toolchain::qualify_portable_application_wheels(
                project.path(),
                directory,
            )
        {
            rejection = Some(error.to_string());
            break;
        }
        let result = command
            .process(&uv, &[])
            .current_dir(project.path())
            .output()
            .unwrap();
        if !result.status.success() {
            rejection = Some(String::from_utf8_lossy(&result.stderr).into_owned());
            break;
        }
    }
    let rejection = rejection.expect("a pure tag must not qualify native package data");
    assert!(
        rejection.contains("contains native payload demo/native.so"),
        "{rejection}"
    );
    assert!(rejection.contains("Cloud Builder"));
    assert!(
        project
            .path()
            .join(".onreza/python/build/wheels/demo-1.0-py3-none-any.whl")
            .exists()
    );
    assert!(
        !project
            .path()
            .join(nrz_source_bundle::PythonMinor::default().site_packages_root())
            .join("demo")
            .exists()
    );
}

fn assert_locked_package_runs(
    interpreter: &std::path::Path,
    project: &std::path::Path,
    minor: nrz_source_bundle::PythonMinor,
    expected_value: &str,
) {
    let output = std::process::Command::new(interpreter)
        .args([
            "-S",
            "-c",
            "import demo, packaging, importlib.util; print(demo.VALUE); print(packaging.__version__); assert importlib.util.find_spec('six') is None",
        ])
        .env("PYTHONPATH", project.join(minor.site_packages_root()))
        .current_dir(project)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{expected_value}\n26.3\n")
    );
}

fn run_plan_with_environment(
    uv: &std::path::Path,
    project: &std::path::Path,
    interpreter: &std::path::Path,
    environment: &[(String, String)],
    minor: nrz_source_bundle::PythonMinor,
) {
    for command in install_commands(
        project,
        qualification_mode(),
        "linux",
        "x86_64",
        minor,
        Some(interpreter),
    )
    .unwrap()
    {
        if let Some(directory) = &command.portable_wheel_directory {
            super::python_toolchain::qualify_portable_application_wheels(project, directory)
                .unwrap();
        }
        let result = command
            .process(uv, environment)
            .current_dir(project)
            .env("POETRY_VIRTUALENVS_CREATE", "false")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}: {}",
            command.display,
            String::from_utf8_lossy(&result.stderr)
        );
    }
}

fn run(program: &std::path::Path, arguments: &[OsString], project: &std::path::Path) {
    let result = std::process::Command::new(program)
        .args(arguments)
        .current_dir(project)
        .env("POETRY_VIRTUALENVS_CREATE", "false")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{program:?} {arguments:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[cfg(unix)]
#[test]
fn python_export_and_wheel_outputs_reject_external_symlinks() {
    for output in ["requirements.txt", "wheels"] {
        let project = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        std::fs::write(project.path().join("pyproject.toml"), "[project]\nname='demo'\nversion='1.0'\n[build-system]\nrequires=['setuptools']\nbuild-backend='setuptools.build_meta'\n").unwrap();
        std::fs::write(project.path().join("uv.lock"), "").unwrap();
        let generated = project.path().join(".onreza/python/build");
        std::fs::create_dir_all(&generated).unwrap();
        let target = external.path().join(output);
        if output == "wheels" {
            std::fs::create_dir(&target).unwrap();
        } else {
            std::fs::write(&target, "preserved").unwrap();
        }
        std::os::unix::fs::symlink(&target, generated.join(output)).unwrap();
        assert!(
            install_commands(
                project.path(),
                PythonInstallMode::ManagedLocal,
                "linux",
                "x86_64",
                nrz_source_bundle::PythonMinor::default(),
                None,
            )
            .is_err(),
            "{output} must be confined before any tool writes"
        );
    }
}

#[tokio::test]
#[ignore = "uses pinned uv to verify ambient project selection cannot replace the authored lock"]
async fn python_locked_install_ignores_ambient_project_selection() {
    let uv = super::python_toolchain::resolve().await.unwrap();
    let project = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    for (directory, name, dependency) in [
        (project.path(), "demo", "packaging==26.3"),
        (other.path(), "other", "six==1.17.0"),
    ] {
        std::fs::write(directory.join("pyproject.toml"), format!("[project]\nname='{name}'\nversion='1.0'\nrequires-python='>=3.14'\ndependencies=['{dependency}']\n")).unwrap();
        run(
            &uv,
            &["lock", "--python", "3.14", "--managed-python"].map(OsString::from),
            directory,
        );
    }
    let environment = [
        (
            "UV_PROJECT".into(),
            other.path().to_string_lossy().into_owned(),
        ),
        (
            "UV_WORKING_DIR".into(),
            other.path().to_string_lossy().into_owned(),
        ),
    ];
    run_plan_with_environment(
        &uv,
        project.path(),
        &qualification_interpreter(&uv, nrz_source_bundle::PythonMinor::default()),
        &environment,
        nrz_source_bundle::PythonMinor::default(),
    );
    let installed = project
        .path()
        .join(nrz_source_bundle::PythonMinor::default().site_packages_root());
    assert!(installed.join("packaging").is_dir());
    assert!(!installed.join("six.py").exists());
    assert!(!other.path().join(".onreza").exists());
}

#[test]
fn python_requirements_and_setup_package_use_one_authored_dependency_graph() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("requirements.txt"), "").unwrap();
    std::fs::write(
        project.path().join("setup.py"),
        "from setuptools import setup; setup(name='demo')",
    )
    .unwrap();
    assert!(
        install_commands(
            project.path(),
            PythonInstallMode::ManagedLocal,
            "linux",
            "x86_64",
            nrz_source_bundle::PythonMinor::default(),
            None,
        )
        .is_err()
    );
    let commands = install_commands(
        project.path(),
        PythonInstallMode::PinnedPlatform,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::default(),
        None,
    )
    .unwrap();
    assert_eq!(commands.len(), 3);
    let commands = &commands[1..];
    assert!(
        commands[0]
            .arguments
            .contains(&OsString::from("requirements.txt"))
    );
    assert!(commands[1].arguments.contains(&OsString::from("--no-deps")));
    assert!(commands[1].arguments.contains(&OsString::from(".")));
}

#[tokio::test]
#[ignore = "executes the generated validator with an independently pinned tools interpreter"]
async fn python_constraints_validate_the_application_patch_instead_of_the_tools_interpreter() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("pyproject.toml"),
        "[project]\nname='demo'\nversion='1.0'\nrequires-python='>=3.12,<3.13'\n",
    )
    .unwrap();
    let uv = super::python_toolchain::resolve_for(qualification_mode())
        .await
        .unwrap();
    let interpreter = qualification_interpreter(&uv, nrz_source_bundle::PythonMinor::Python312);
    let commands = install_commands(
        project.path(),
        PythonInstallMode::PinnedPlatform,
        "linux",
        "x86_64",
        nrz_source_bundle::PythonMinor::Python312,
        Some(&interpreter),
    )
    .unwrap();
    // Execute the generated validator on a different interpreter. The validator's
    // dependencies come from the tools environment; target identity remains argv.
    let validation = &commands[1];
    let execute = |arguments: &[OsString]| {
        if qualification_mode() == PythonInstallMode::PinnedPlatform {
            return std::process::Command::new(&validation.program)
                .args(arguments)
                .output()
                .unwrap();
        }
        let mut tool = ["tool", "run", "--isolated", "--from", "packaging==26.3"]
            .map(OsString::from)
            .to_vec();
        tool.extend(super::python_toolchain::python_arguments(
            PythonInstallMode::ManagedLocal,
            nrz_source_bundle::PythonMinor::Python314,
        ));
        tool.push(OsString::from("python"));
        std::process::Command::new(&uv)
            .args(tool)
            .args(arguments)
            .output()
            .unwrap()
    };
    let output = execute(&validation.arguments);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut wrong_target = validation.arguments.clone();
    *wrong_target.last_mut().unwrap() =
        qualification_interpreter(&uv, nrz_source_bundle::PythonMinor::Python314).into_os_string();
    let output = execute(&wrong_target);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("requires-python excludes selected CPython")
    );
}

pub(super) fn qualification_mode() -> PythonInstallMode {
    if std::env::var("ONREZA_BUILDER_QUALIFICATION").as_deref() == Ok("1") {
        PythonInstallMode::PinnedPlatform
    } else {
        PythonInstallMode::ManagedLocal
    }
}

pub(super) fn qualification_interpreter(
    uv: &std::path::Path,
    minor: nrz_source_bundle::PythonMinor,
) -> std::path::PathBuf {
    if qualification_mode() == PythonInstallMode::PinnedPlatform {
        return minor.platform_interpreter().into();
    }
    let output = std::process::Command::new(uv)
        .args(["python", "find", minor.exact_version(), "--managed-python"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

pub(super) async fn qualification_artifact(
    project: &std::path::Path,
    minor: nrz_source_bundle::PythonMinor,
    name: &str,
    entry: &str,
    args: &[String],
    expected_body: Option<serde_json::Value>,
) {
    if qualification_mode() != PythonInstallMode::PinnedPlatform {
        return;
    }
    let destination = std::path::Path::new("/qualification/output")
        .join(minor.version())
        .join(name);
    export_qualification_artifact(
        project,
        minor,
        name,
        entry,
        args,
        expected_body,
        &destination,
    )
    .await;
}

async fn export_qualification_artifact(
    project: &std::path::Path,
    minor: nrz_source_bundle::PythonMinor,
    name: &str,
    entry: &str,
    args: &[String],
    expected_body: Option<serde_json::Value>,
    destination: &std::path::Path,
) {
    // Runtime fixtures must have artifact permissions, including the generated
    // bootstrap's canonical 0644 mode rather than its private build-time 0600.
    let source_entry = if entry.is_empty() {
        "src/demo/__init__.py"
    } else {
        entry
    };
    let mut manifest = crate::build::manifest::generate_compute_manifest(source_entry);
    let declaration = nrz_source_bundle::ApplicationRuntimeDeclaration {
        family: nrz_source_bundle::ApplicationRuntimeFamily::Python,
        python_version: Some(minor.version()),
        entry: Some(source_entry.into()),
        args: args.to_vec(),
    };
    crate::deploy::apply_application_runtime_manifest(
        &mut manifest,
        Some(&declaration),
        Some(&minor.target()),
        "other",
    )
    .unwrap();
    let plan = crate::artifact::source_bundle_v1::build_source_bundle_plan_with_scan(
        project,
        &manifest,
        &crate::deploy::scan_dir(project).unwrap(),
        &crate::artifact::RuntimeArtifactScan::PythonRuntimeRoot(Some(minor)),
        crate::artifact::source_bundle_v1::RuntimeDependencyPackaging::TrustedMaterialization,
        None,
    )
    .unwrap();
    let logical: nrz_source_bundle::SourceLogicalManifest =
        serde_json::from_value(serde_json::to_value(&plan.logical_manifest).unwrap()).unwrap();
    let input = crate::test_support::source_bundle_verification_input(&plan, &logical);
    let compressed = std::fs::read(plan.source_path()).unwrap();
    let verified = nrz_source_bundle::verify_source_bundle_bytes(input, compressed.clone().into())
        .await
        .unwrap();
    let logical: nrz_source_bundle::SourceLogicalManifest =
        serde_json::from_value(verified.logical_manifest).unwrap();
    let launch = nrz_runtime_artifact::source_layer_launch_for_target(
        logical.layers[0].runtime_config.as_ref(),
        Some(&minor.target()),
    )
    .unwrap();
    assert_eq!(
        nrz_runtime_artifact::python_minor_for_profile(launch.profile),
        Some(minor)
    );
    std::fs::create_dir_all(destination).unwrap();
    let decoded = zstd::stream::read::Decoder::new(std::io::Cursor::new(compressed)).unwrap();
    tar::Archive::new(decoded).unpack(destination).unwrap();
    let smoke = entry.is_empty().then(|| serde_json::json!({"module":"demo", "expectedValue":if name.starts_with("poetry") {"poetry-installed-project"} else {"installed-project"}, "dependency":"packaging", "dependencyVersion":"26.3", "absent":"six"}));
    std::fs::write(destination.join("launch.json"), serde_json::to_vec(&serde_json::json!({"family":"python", "pythonMinor":minor.version(), "framework":name, "entry":entry, "args":launch.args, "cwd":launch.cwd, "expectedBody":expected_body,"smoke":smoke})).unwrap()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fn normalize_directories(path: &std::path::Path) {
            if !std::fs::symlink_metadata(path).unwrap().is_dir() {
                return;
            }
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
            for child in std::fs::read_dir(path).unwrap() {
                normalize_directories(&child.unwrap().path());
            }
        }
        normalize_directories(destination);
        std::fs::set_permissions(
            destination.join("launch.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
    }
}

#[cfg(unix)]
#[tokio::test]
async fn python_qualification_export_uses_canonical_artifact_permissions() {
    use std::os::unix::fs::PermissionsExt as _;
    const CHILD: &str = "NRZ_PYTHON_QUALIFICATION_PERMISSIONS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "deploy::python_toolchain_tests::python_qualification_export_uses_canonical_artifact_permissions",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    // SAFETY: This isolated one-test child owns its process-wide umask.
    unsafe { libc::umask(0o077) };
    let project = tempfile::tempdir().unwrap();
    std::fs::set_permissions(project.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let entry = ".onreza/python/launch.py";
    std::fs::create_dir_all(project.path().join(".onreza/python")).unwrap();
    std::fs::write(project.path().join(entry), "print('qualification')\n").unwrap();
    std::fs::set_permissions(
        project.path().join(entry),
        std::fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let executable = ".onreza/python/tool";
    std::fs::write(project.path().join(executable), "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(
        project.path().join(executable),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    std::os::unix::fs::symlink("launch.py", project.path().join(".onreza/python/alias.py"))
        .unwrap();
    let output = tempfile::tempdir().unwrap();
    let destination = output.path().join("application");
    export_qualification_artifact(
        project.path(),
        nrz_source_bundle::PythonMinor::Python312,
        "permission-regression",
        entry,
        &[],
        None,
        &destination,
    )
    .await;
    assert_eq!(
        std::fs::metadata(&destination)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        std::fs::metadata(destination.join(".onreza/python"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        std::fs::metadata(destination.join(entry))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o644
    );
    assert_eq!(
        std::fs::metadata(destination.join(executable))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        std::fs::metadata(destination.join("launch.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o644
    );
    assert!(
        std::fs::symlink_metadata(destination.join(".onreza/python/alias.py"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read_link(destination.join(".onreza/python/alias.py")).unwrap(),
        std::path::Path::new("launch.py")
    );
}

#[tokio::test]
#[ignore = "installs pinned MkDocs and executes real STATIC builds on every qualified Python minor"]
async fn real_mkdocs_static_builds_publish_without_process_runtime() {
    use clap::Parser as _;
    const CASE: &str = "ONREZA_MKDOCS_QUALIFICATION_MINOR";
    let Ok(selected) = std::env::var(CASE) else {
        for minor in nrz_source_bundle::PythonMinor::ALL {
            let mut child = tokio::process::Command::new(std::env::current_exe().unwrap());
            if qualification_mode() == PythonInstallMode::ManagedLocal {
                // Exercise each pinned local interpreter through the normal PATH lookup.
                let uv = super::python_toolchain::resolve().await.unwrap();
                let python = qualification_interpreter(&uv, minor);
                let path = std::env::var_os("PATH").unwrap_or_default();
                let paths = std::iter::once(python.parent().unwrap().to_path_buf())
                    .chain(std::env::split_paths(&path));
                child.env("PATH", std::env::join_paths(paths).unwrap());
            }
            let output = child
                .args(["--exact", "deploy::python_toolchain_tests::real_mkdocs_static_builds_publish_without_process_runtime", "--ignored", "--nocapture"])
                .env(CASE, minor.version())
                .env("ONREZA_BUILD_RUNTIME_FAMILY", "python")
                .env("ONREZA_BUILD_RUNTIME_VERSION", minor.target())
                .env("ONREZA_RUNTIME_VERSION", minor.target())
                .env_remove("ONREZA_BUILD_NODE_MAJOR")
                .output().await.unwrap();
            assert!(
                output.status.success(),
                "CPython {}: {}\n{}",
                minor.version(),
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return;
    };
    let minor = nrz_source_bundle::PythonMinor::from_version(&selected).unwrap();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("requirements.txt"), "mkdocs==1.6.1\n").unwrap();
    std::fs::write(
        project.path().join("mkdocs.yml"),
        "site_name: Python STATIC qualification\n",
    )
    .unwrap();
    std::fs::create_dir(project.path().join("docs")).unwrap();
    std::fs::write(
        project.path().join("docs/index.md"),
        format!("# Built with CPython {}\n", minor.version()),
    )
    .unwrap();
    let mut config = nrz::config::ProjectConfig::default();
    config.build.toolchain = Some(nrz_source_bundle::BuildToolchainFamily::Python);
    config.build.python_version = Some(minor.version());
    config.build.command = Some(format!(
        "python -c \"import sys; assert '.'.join(map(str, sys.version_info[:3])) == '{}'\" && mkdocs build --strict",
        minor.exact_version()
    ));
    config.build.output_directory = Some("site".into());
    config.deploy.compute = Some("static".into());
    crate::deploy::test_support::write_project_config(project.path(), &config);
    let mut command =
        crate::context::CommandContext::resolve_platform_root(project.path(), &config, true)
            .unwrap();
    let platform_runner = qualification_mode() == PythonInstallMode::PinnedPlatform;
    if platform_runner {
        let mut detection = crate::detect::detect_with_framework_override(project.path(), None);
        let context = crate::detect::application_runtime::resolve_and_bind_source_build_context(
            &crate::detect::fs::LocalFs::new(project.path()),
            &mut detection,
            &config,
            None,
            None,
        )
        .unwrap();
        command
            .effective
            .apply_platform_runner_settings(&nrz::config::ProjectBuildSettings {
                source_build_context: Some(context),
                build_command: config.build.command.clone(),
                build_command_source: Some(nrz::config::BuildSettingSource::User),
                output_directory: config.build.output_directory.clone(),
                output_directory_source: Some(nrz::config::BuildSettingSource::User),
                ..Default::default()
            });
    }
    let args = crate::cli::DeployArgs::try_parse_from([
        "deploy",
        project.path().to_str().unwrap(),
        "--dry",
    ])
    .unwrap();
    let plan = super::plan::build(super::plan::DeployPlanRequest {
        args: &args,
        command: &command,
        explicit_compute: None,
        build_logs: None,
        execution_env: &[],
        target_production: None,
        platform_runner,
        admitted_local: false,
    })
    .await
    .unwrap();
    assert_eq!(plan.compute, crate::detect::types::ComputeType::Static);
    assert!(!plan.has_compute_layer);
    assert!(!plan.build_skipped);
    assert!(
        plan.artifact
            .build
            .detection
            .metadata
            .source_build_context
            .as_ref()
            .unwrap()
            .application_runtime
            .is_none()
    );
    assert!(!project.path().join(".onreza/python/launch.py").exists());
    let source = plan
        .materialize_source_bundle(
            true,
            crate::artifact::source_bundle_v1::RuntimeDependencyPackaging::TrustedMaterialization,
        )
        .unwrap();
    let logical: nrz_source_bundle::SourceLogicalManifest =
        serde_json::from_value(serde_json::to_value(&source.logical_manifest).unwrap()).unwrap();
    assert!(
        logical
            .layers
            .iter()
            .all(|layer| layer.runtime_config.is_none())
    );
    assert!(logical.files.iter().all(|file| file.role != "dependency"));
    let input = crate::test_support::source_bundle_verification_input(&source, &logical);
    nrz_source_bundle::verify_source_bundle_bytes(
        input,
        std::fs::read(source.source_path()).unwrap().into(),
    )
    .await
    .unwrap();
    assert!(
        std::fs::read_to_string(project.path().join("site/index.html"))
            .unwrap()
            .contains(&format!("Built with CPython {}", minor.version()))
    );
}

#[tokio::test]
async fn python_published_nonroot_output_keeps_project_owned_bootstrap() {
    for mode in ["MODULE", "CALLABLE", "AUTHORED", "SCRIPT"] {
        let project = tempfile::tempdir().unwrap();
        let minor = nrz_source_bundle::PythonMinor::default();
        std::fs::create_dir_all(project.path().join("dist")).unwrap();
        std::fs::create_dir_all(project.path().join("src")).unwrap();
        std::fs::create_dir_all(project.path().join(minor.site_packages_root())).unwrap();
        std::fs::write(project.path().join("requirements.txt"), "").unwrap();
        std::fs::write(project.path().join("dist/asset.txt"), "build asset").unwrap();
        std::fs::write(
        project.path().join("src/demo.py"),
        "import dependency, sys\ndef main():\n print(dependency.VALUE, sys.argv[1])\nif __name__ == '__main__':\n main()\n",
    )
    .unwrap();
        std::fs::write(
            project
                .path()
                .join(minor.site_packages_root())
                .join("dependency.py"),
            "VALUE = 'PUBLISHED_DEPENDENCY'\n",
        )
        .unwrap();
        let mut config = nrz::config::ProjectConfig::default();
        config.project.framework = Some("python".into());
        config.build.output_directory = Some("dist".into());
        if mode == "CALLABLE" {
            config.deploy.application = Some("demo:main".into());
        } else if mode == "SCRIPT" {
            config.deploy.entry = Some("main.py".into());
            std::fs::copy(
                project.path().join("src/demo.py"),
                project.path().join("dist/main.py"),
            )
            .unwrap();
        } else {
            config.deploy.module = Some("demo".into());
        }
        if mode == "AUTHORED" {
            std::fs::create_dir_all(project.path().join("dist/.onreza/python")).unwrap();
            std::fs::write(
                project.path().join("dist/.onreza/python/launch.py"),
                "print('AUTHORED_DIST')\n",
            )
            .unwrap();
            let manifest: crate::build::manifest::Manifest = serde_json::from_value(serde_json::json!({
            "version": 2,
            "layers": [{"name":"compute", "target":"COMPUTE", "directory":".", "entry":crate::detect::python_launch::PYTHON_BOOTSTRAP_ENTRY,
                "runtime":{"network":{"schemaVersion":"COMPUTE_NETWORK_V1","exposure":"PUBLIC","ports":[{"name":"http","protocol":"http","port":3000,"binding":"primary"}],"readiness":{"protocol":"tcp","port":"http"},"allowFrom":[]},"applicationRuntime":{"family":"PYTHON", "args":["MODULE","demo","literal argument"]}, "buildRuntimeVersion":minor.target()}}],
            "routes": [{"pattern":"^/.*$", "layer":"compute"}]
        })).unwrap();
            std::fs::write(
                project.path().join("dist/.onreza/manifest.json"),
                serde_json::to_vec(&manifest).unwrap(),
            )
            .unwrap();
        }
        config.deploy.args = Some(vec!["literal argument".into()]);
        let (command, args) = crate::deploy::test_support::deploy_context(
            project.path(),
            &config,
            &["--skip-install", "--skip-build"],
        );
        let plan = crate::deploy::test_support::build_plan(&args, &command, &[])
            .await
            .unwrap();
        assert_eq!(plan.artifact.build.output_dir, project.path().join("dist"));
        assert_eq!(plan.artifact.runtime.root_dir, project.path());
        let source = plan
        .materialize_source_bundle(
            true,
            crate::artifact::source_bundle_v1::RuntimeDependencyPackaging::TrustedMaterialization,
        )
        .unwrap();
        let entry = match mode {
            "AUTHORED" => "dist/.onreza/python/launch.py",
            "SCRIPT" => "dist/main.py",
            _ => crate::detect::python_launch::PYTHON_BOOTSTRAP_ENTRY,
        };
        assert_eq!(source.logical_manifest.entrypoints, [entry]);
        let bootstrap = source
            .logical_manifest
            .files
            .iter()
            .find(|file| file.path == entry)
            .unwrap();
        assert_eq!(
            bootstrap.role,
            crate::artifact::source_bundle_v1::SourceLogicalManifestFileRole::Compute
        );
        assert_eq!(
            bootstrap.layer_name.as_deref(),
            Some(plan.artifact.runtime.manifest.layers[0].name.as_str())
        );
        let logical: nrz_source_bundle::SourceLogicalManifest =
            serde_json::from_value(serde_json::to_value(&source.logical_manifest).unwrap())
                .unwrap();
        crate::test_support::verify_source_bundle(&source, &logical).await;
        let unpacked = crate::test_support::unpack_source_bundle(&source);
        std::fs::remove_dir_all(project.path()).unwrap();
        let launch_args = &plan.artifact.runtime.manifest.layers[0]
            .runtime
            .as_ref()
            .unwrap()
            .application_runtime
            .as_ref()
            .unwrap()
            .args;
        let output = std::process::Command::new("python3")
            .args([if mode == "SCRIPT" { "-S" } else { "-I" }, entry])
            .args(launch_args)
            .env(
                "PYTHONPATH",
                unpacked.path().join(minor.site_packages_root()),
            )
            .current_dir(unpacked.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            if mode == "AUTHORED" {
                "AUTHORED_DIST"
            } else {
                "PUBLISHED_DEPENDENCY literal argument"
            }
        );
    }
}

#[tokio::test]
async fn typed_python_layers_preserve_actual_owned_dependency_targets() {
    use nrz_source_bundle::{BuildToolchainFamily, PythonMinor};

    for hint in ["3.14", "4.x"] {
        let unlisted = PythonMinor::from_version("3.11").unwrap();
        for (target, python_dependencies, javascript_dependencies, node_layer, accepted) in [
            (unlisted, None, false, false, true),
            (unlisted, Some(unlisted), false, false, true),
            (PythonMinor::Python312, None, false, false, true),
            (PythonMinor::Python312, None, false, true, true),
            (
                PythonMinor::Python312,
                Some(PythonMinor::Python312),
                false,
                false,
                true,
            ),
            (
                PythonMinor::Python312,
                Some(PythonMinor::Python314),
                false,
                false,
                false,
            ),
            (
                PythonMinor::Python314,
                Some(PythonMinor::Python314),
                false,
                true,
                true,
            ),
            (
                PythonMinor::Python314,
                Some(PythonMinor::Python314),
                true,
                true,
                false,
            ),
        ] {
            let target_version = format!("{}.9", target.target());
            let project = tempfile::tempdir().unwrap();
            std::fs::write(project.path().join("main.py"), "print('ready')\n").unwrap();
            std::fs::create_dir_all(project.path().join("node")).unwrap();
            std::fs::write(project.path().join("node/server.js"), "require('demo')\n").unwrap();
            std::fs::write(project.path().join("index.html"), "<h1>ready</h1>").unwrap();
            let mut config = nrz::config::ProjectConfig::default();
            config.project.framework = Some("static-html".into());
            config.build.toolchain = Some(BuildToolchainFamily::Python);
            config.build.python_version = Some(hint.to_owned());
            config.build.output_directory = Some(".".into());
            crate::deploy::test_support::write_project_config(project.path(), &config);
            if let Some(stage_minor) = python_dependencies {
                let dependencies = project.path().join(stage_minor.site_packages_root());
                if stage_minor != target {
                    std::fs::write(project.path().join("requirements.txt"), "demo==1.0\n").unwrap();
                }
                std::fs::create_dir_all(&dependencies).unwrap();
                std::fs::write(dependencies.join("demo.py"), "VALUE = 42\n").unwrap();
            }
            if javascript_dependencies {
                let dependencies = project.path().join("node_modules/demo");
                std::fs::create_dir_all(&dependencies).unwrap();
                std::fs::write(dependencies.join("index.js"), "module.exports = 42\n").unwrap();
            }
            let mut layers = vec![serde_json::json!({
                "name":"api", "target":"COMPUTE", "directory":".", "entry":"main.py",
                "runtime":{"network":{"schemaVersion":"COMPUTE_NETWORK_V1","exposure":"PUBLIC","ports":[{"name":"http","protocol":"http","port":3000,"binding":"primary"}],"readiness":{"protocol":"tcp","port":"http"},"allowFrom":[]},"applicationRuntime":{"family":"PYTHON","args":[]},
                    "buildRuntimeVersion":target_version}
            })];
            if node_layer {
                layers.push(serde_json::json!({
            "name":"node", "target":"COMPUTE", "directory":"node", "entry":"server.js",
            "runtime":{"network":{"schemaVersion":"COMPUTE_NETWORK_V1","exposure":"PRIVATE","ports":[{"name":"http","protocol":"http","port":3000,"binding":"primary"}],"readiness":{"protocol":"tcp","port":"http"},"allowFrom":[]},"applicationRuntime":{"family":"NODE","args":[]},"buildRuntimeVersion":"node-24"}
        }));
            }
            std::fs::create_dir_all(project.path().join(".onreza")).unwrap();
            std::fs::write(
                project.path().join(".onreza/manifest.json"),
                serde_json::to_vec(&serde_json::json!({
                    "version":2, "layers":layers, "routes":[{"pattern":"^/.*$","layer":"api"}]
                }))
                .unwrap(),
            )
            .unwrap();
            let (command, args) = crate::deploy::test_support::deploy_context(
                project.path(),
                &config,
                &["--skip-install", "--skip-build"],
            );
            let result = crate::deploy::test_support::build_plan(&args, &command, &[]).await;
            if accepted {
                let plan = result.unwrap();
                assert!(
                    plan.artifact
                        .build
                        .detection
                        .metadata
                        .source_build_context
                        .as_ref()
                        .unwrap()
                        .application_runtime
                        .is_none()
                );
                let source = plan.materialize_source_bundle(true, crate::artifact::source_bundle_v1::RuntimeDependencyPackaging::TrustedMaterialization).unwrap();
                let logical: nrz_source_bundle::SourceLogicalManifest =
                    serde_json::from_value(serde_json::to_value(&source.logical_manifest).unwrap())
                        .unwrap();
                nrz_runtime_artifact::validate_source_bundle_application_graph(
                    &source.logical_manifest_sha256,
                    &source.source_sha256,
                    source.source_size_bytes,
                    &logical,
                )
                .unwrap();
                crate::test_support::assert_compute_layer_entrypoints(&logical);
                assert_eq!(source.logical_manifest.files.iter().filter(|file| file.role == crate::artifact::source_bundle_v1::SourceLogicalManifestFileRole::Dependency).count(), usize::from(python_dependencies.is_some()));
                assert_eq!(
                    source.logical_manifest.layers[0]
                        .runtime_config
                        .as_ref()
                        .unwrap()["buildRuntimeVersion"],
                    target_version
                );
                if node_layer {
                    assert_eq!(
                        source.logical_manifest.layers[1]
                            .runtime_config
                            .as_ref()
                            .unwrap()["buildRuntimeVersion"],
                        "node-24"
                    );
                }
                if python_dependencies.is_some() {
                    let dependency = source.logical_manifest.files.iter().find(|file| file.role == crate::artifact::source_bundle_v1::SourceLogicalManifestFileRole::Dependency).unwrap();
                    assert_eq!(dependency.layer_name.as_deref(), Some("api"));
                }
            } else {
                let error = result
                    .err()
                    .expect("missing owned Python stage or mixed dependency closures must fail");
                assert!(
                    error
                        .chain()
                        .filter_map(|cause| cause.downcast_ref::<crate::output::CodedError>())
                        .any(|error| error.code
                            == if python_dependencies.is_some_and(|stage| stage != target) {
                                "MISSING_RUNTIME_DEPENDENCIES"
                            } else {
                                "APPLICATION_RUNTIME_INVALID"
                            }),
                    "{error:#}"
                );
            }
        }
    }
}

#[test]
fn python_install_uses_the_observed_executable_without_catalog_lookup() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("requirements.txt"), "demo==1.0\n").unwrap();
    let actual = nrz_source_bundle::PythonMinor::from_version("3.11").unwrap();
    let selected = std::path::Path::new("/selected/bin/python3");
    let commands = install_commands(
        project.path(),
        PythonInstallMode::ManagedLocal,
        "linux",
        "x86_64",
        actual,
        Some(selected),
    )
    .unwrap();
    assert_eq!(commands.len(), 1);
    let arguments = &commands[0].arguments;
    assert!(
        arguments
            .windows(2)
            .any(|pair| pair == [OsString::from("--python"), selected.as_os_str().to_owned()])
    );
    assert!(arguments.contains(&OsString::from("--no-python-downloads")));
    assert!(arguments.contains(&OsString::from(".onreza/python/3.11/site-packages")));
}
