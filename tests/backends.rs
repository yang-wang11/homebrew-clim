use clim::{
    backend,
    config::{Backend, Tool},
    environment::Identity,
    plan::Resolved,
    process::execute,
};
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};
use tempfile::tempdir;
fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn captures_supported_environments_and_detects_in_place_replacement() {
    let tmp = tempdir().unwrap();
    let uv = tmp.path().join("uv");
    script(&uv, "echo 'uv 0.14.0'");
    let identity = Identity::capture("uv", &uv, None, false).unwrap();
    identity.verify().unwrap();
    script(&uv, "echo 'uv 0.14.1'");
    assert!(identity.verify().is_err());
    script(&uv, "echo 'uv 9.0.0'");
    assert!(Identity::capture("uv", &uv, None, false).is_err());
}
#[test]
fn subprocess_does_not_inherit_configuration_or_secrets_and_has_a_timeout() {
    let tmp = tempdir().unwrap();
    let program = tmp.path().join("probe");
    script(
        &program,
        "test -z \"$HOME\" || exit 3; test -z \"$UV_CONFIG_FILE\" || exit 4; printf '%s' \"$CONTROL\"",
    );
    let output = execute(
        &program,
        &[],
        tmp.path(),
        &BTreeMap::from([("CONTROL".into(), "ok".into())]),
        Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(output, "ok");
    script(&program, "sleep 5");
    assert!(
        execute(
            &program,
            &[],
            tmp.path(),
            &BTreeMap::new(),
            Duration::from_millis(30)
        )
        .is_err()
    );
}
#[test]
fn pnpm_install_pins_version_enforces_engines_and_denies_scripts() {
    let tmp = tempdir().unwrap();
    let node = tmp.path().join("node");
    let pnpm = tmp.path().join("pnpm");
    script(&node, "echo v22.1.0");
    script(
        &pnpm,
        "if [ \"$1\" = --version ]; then echo 10.19.0; exit; fi\nexit 1",
    );
    let runtime = Identity::capture("node", &node, None, false).unwrap();
    let manager = Identity::capture("pnpm", &pnpm, Some(&runtime), false).unwrap();
    let generation = tmp.path().join("generation");
    fs::create_dir(&generation).unwrap();
    let tool = Tool {
        runtime: None,
        backend: Backend::Pnpm,
        version: "latest".into(),
        package: Some("example-tool".into()),
        source: None,
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![],
    };
    let resolved = Resolved {
        version: "1.2.3".into(),
        url: None,
        sha256: None,
        format: None,
        integrity: Some("sha512-example".into()),
    };
    assert!(backend::install(&tool, &resolved, &manager, &runtime, &generation).is_err());
    let package: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(generation.join("node/package.json")).unwrap())
            .unwrap();
    assert_eq!(package["dependencies"]["example-tool"], "1.2.3");
    let settings = fs::read_to_string(generation.join("node/.npmrc")).unwrap();
    assert!(settings.contains("engine-strict=true"));
    assert!(settings.contains("ignore-scripts=true"));
    assert!(settings.contains("registry=https://registry.npmjs.org/"));
}
#[test]
fn uv_install_disables_builds_downloads_and_uses_private_tool_paths() {
    let tmp = tempdir().unwrap();
    let python = tmp.path().join("python");
    let uv = tmp.path().join("uv");
    script(&python, "echo 'Python 3.13.1'");
    script(
        &uv,
        "if [ \"$1\" = --version ]; then echo 'uv 0.14.0'; exit; fi\ncase \" $* \" in *' --no-build '*) ;; *) exit 8;; esac\ncase \" $* \" in *' --no-python-downloads '*) ;; *) exit 8;; esac\ntest -n \"$UV_TOOL_DIR\" && test -n \"$UV_TOOL_BIN_DIR\" && test \"$UV_NO_BUILD\" = true || exit 9\nmkdir -p \"$UV_TOOL_BIN_DIR\" \"$UV_TOOL_DIR/ruff/lib/python3.13/site-packages/ruff-1.2.3.dist-info\"\nprintf 'Name: ruff\\nVersion: 1.2.3\\n' > \"$UV_TOOL_DIR/ruff/lib/python3.13/site-packages/ruff-1.2.3.dist-info/METADATA\"\nprintf '#!/bin/sh\\nexit 0\\n' > \"$UV_TOOL_BIN_DIR/ruff\"\nchmod +x \"$UV_TOOL_BIN_DIR/ruff\"",
    );
    let runtime = Identity::capture("python", &python, None, false).unwrap();
    let manager = Identity::capture("uv", &uv, None, false).unwrap();
    let generation = tmp.path().join("generation");
    fs::create_dir(&generation).unwrap();
    let tool = Tool {
        runtime: None,
        backend: Backend::Uv,
        version: "latest".into(),
        package: Some("ruff".into()),
        source: None,
        commands: BTreeMap::from([("ruff".into(), "ruff".into())]),
        allow_builds: vec![],
    };
    let resolved = Resolved {
        version: "1.2.3".into(),
        url: None,
        sha256: None,
        format: None,
        integrity: None,
    };
    backend::install(&tool, &resolved, &manager, &runtime, &generation).unwrap();
    assert!(generation.join("exports/ruff").exists());
    assert!(!tmp.path().join("bin/ruff").exists());
}

#[test]
fn uv_normalizes_repeated_and_mixed_package_name_separators() {
    for package in ["foo__bar", "FOO--BAR", "FoO-._.-bAr"] {
        let tmp = tempdir().unwrap();
        let python = tmp.path().join("python");
        let uv = tmp.path().join("uv");
        script(&python, "echo 'Python 3.13.1'");
        script(
            &uv,
            "if [ \"$1\" = --version ]; then echo 'uv 0.14.0'; exit; fi\nmkdir -p \"$UV_TOOL_BIN_DIR\" \"$UV_TOOL_DIR/foo-bar/lib/python3.13/site-packages/foo_bar-1.2.3.dist-info\"\nprintf 'Name: Foo._--Bar\nVersion: 1.2.3\n' > \"$UV_TOOL_DIR/foo-bar/lib/python3.13/site-packages/foo_bar-1.2.3.dist-info/METADATA\"\nprintf '#!/bin/sh\nexit 0\n' > \"$UV_TOOL_BIN_DIR/demo\"\nchmod +x \"$UV_TOOL_BIN_DIR/demo\"",
        );
        let runtime = Identity::capture("python", &python, None, false).unwrap();
        let manager = Identity::capture("uv", &uv, None, false).unwrap();
        let generation = tmp.path().join("generation");
        fs::create_dir(&generation).unwrap();
        let tool = Tool {
            runtime: None,
            backend: Backend::Uv,
            version: "latest".into(),
            package: Some(package.into()),
            source: None,
            commands: BTreeMap::from([("demo".into(), "demo".into())]),
            allow_builds: vec![],
        };
        let resolved = Resolved {
            version: "1.2.3".into(),
            url: None,
            sha256: None,
            format: None,
            integrity: None,
        };
        backend::install(&tool, &resolved, &manager, &runtime, &generation).unwrap();
        assert!(generation.join("exports/demo").is_file());
    }
}

#[test]
fn retained_pnpm_receipts_reject_missing_replaced_and_redirected_runtime_links() {
    use clim::{
        config::Config,
        environment::{Environment, Environments},
        lifecycle,
        storage::{Layout, write_yaml},
    };
    let tmp = tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let node = tmp.path().join("selected-node");
    let alternative = tmp.path().join("other-node");
    let pnpm = tmp.path().join("pnpm");
    script(&node, "echo v22.1.0");
    script(&alternative, "echo WRONG-RUNTIME");
    script(
        &pnpm,
        "if [ \"$1\" = --version ]; then echo 10.19.0; exit; fi\nmkdir -p node_modules/example-tool node_modules/.bin\nprintf '{\"version\":\"1.2.3\"}' > node_modules/example-tool/package.json\nprintf 'packages:\n  example-tool@1.2.3:\n    resolution:\n      integrity: sha512-example\n' > pnpm-lock.yaml\nprintf '#!/usr/bin/env node\nignored\n' > node_modules/.bin/demo\nchmod +x node_modules/.bin/demo",
    );
    let runtime = Identity::capture("node", &node, None, false).unwrap();
    let manager = Identity::capture("pnpm", &pnpm, Some(&runtime), false).unwrap();
    write_yaml(
        &layout.path("environments.yaml"),
        &Environments {
            pnpm: Some(Environment { manager, runtime }),
            ..Default::default()
        },
    )
    .unwrap();
    let tool = Tool {
        runtime: None,
        backend: Backend::Pnpm,
        version: "latest".into(),
        package: Some("example-tool".into()),
        source: None,
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![],
    };
    let cfg = Config {
        tools: BTreeMap::from([("demo".into(), tool)]),
        ..Default::default()
    };
    write_yaml(&layout.path("tools.yaml"), &cfg).unwrap();
    struct Metadata;
    impl clim::network::Transport for Metadata {
        fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
            Ok(br#"{"version":"1.2.3","dist":{"integrity":"sha512-example"}}"#.to_vec())
        }
    }
    let plan = lifecycle::make_plan(&layout, &cfg, "demo", &Metadata).unwrap();
    let old = lifecycle::prepare(&layout, &plan, &Metadata).unwrap();
    lifecycle::activate(&layout, old.clone()).unwrap();
    let new = lifecycle::prepare(&layout, &plan, &Metadata).unwrap();
    lifecycle::activate(&layout, new.clone()).unwrap();
    let link = layout.path(&format!(
        "tools/demo/generations/{}/runtime-bin/node",
        old.generation
    ));
    let expected = fs::read_link(&link).unwrap();
    for mutation in ["missing", "file", "redirect"] {
        fs::remove_file(&link).unwrap();
        match mutation {
            "missing" => (),
            "file" => script(&link, "echo WRONG-RUNTIME"),
            _ => std::os::unix::fs::symlink(&alternative, &link).unwrap(),
        }
        assert!(
            old.verify(&layout).is_err(),
            "{mutation} runtime link must be rejected"
        );
        assert!(lifecycle::rollback(&layout, "demo").is_err());
        assert_eq!(
            lifecycle::current(&layout, "demo")
                .unwrap()
                .unwrap()
                .generation,
            new.generation
        );
        if mutation != "missing" {
            fs::remove_file(&link).unwrap();
        }
        std::os::unix::fs::symlink(&expected, &link).unwrap();
        old.verify(&layout).unwrap();
    }
}
#[test]
fn pnpm_export_uses_selected_runtime_with_nonstandard_filename_and_preserves_arguments() {
    let tmp = tempdir().unwrap();
    let node = tmp.path().join("selected-runtime");
    let pnpm = tmp.path().join("pnpm");
    script(
        &node,
        "if [ \"$1\" = --version ]; then echo v24.1.0; else printf 'selected:%s:%s:%s\\n' \"$#\" \"$2\" \"$3\"; fi",
    );
    script(
        &pnpm,
        "if [ \"$1\" = --version ]; then echo 10.19.0; exit; fi\nmkdir -p node_modules/example-tool node_modules/.bin\nprintf '{\"version\":\"1.2.3\"}' > node_modules/example-tool/package.json\nprintf 'packages:\\n  example-tool@1.2.3:\\n    resolution:\\n      integrity: sha512-example\\n' > pnpm-lock.yaml\nprintf '#!/usr/bin/env node\\nignored\\n' > node_modules/.bin/demo\nchmod +x node_modules/.bin/demo",
    );
    let runtime = Identity::capture("node", &node, None, false).unwrap();
    let manager = Identity::capture("pnpm", &pnpm, Some(&runtime), false).unwrap();
    let generation = tmp.path().join("generation");
    fs::create_dir(&generation).unwrap();
    let tool = Tool {
        runtime: None,
        backend: Backend::Pnpm,
        version: "latest".into(),
        package: Some("example-tool".into()),
        source: None,
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![],
    };
    let resolved = Resolved {
        version: "1.2.3".into(),
        url: None,
        sha256: None,
        format: None,
        integrity: Some("sha512-example".into()),
    };
    backend::install(&tool, &resolved, &manager, &runtime, &generation).unwrap();
    let output = std::process::Command::new(generation.join("exports/demo"))
        .args(["two words", "tail"])
        .env("PATH", "/bin")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"selected:3:two words:tail\n");
}

#[test]
fn subprocess_waits_for_background_descendants_after_parent_exits() {
    let tmp = tempdir().unwrap();
    let program = tmp.path().join("probe");
    script(&program, "(sleep 0.2; printf done > \"$1\") &\nexit 0");
    let marker = tmp.path().join("done");
    execute(
        &program,
        &[marker.to_string_lossy().into_owned()],
        tmp.path(),
        &BTreeMap::new(),
        Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(fs::read(marker).unwrap(), b"done");
}

#[test]
fn subprocess_deadline_covers_background_descendants() {
    let tmp = tempdir().unwrap();
    let program = tmp.path().join("probe");
    script(&program, "(sleep 5; printf delayed) &\nexit 0");
    let result = execute(
        &program,
        &[],
        tmp.path(),
        &BTreeMap::new(),
        Duration::from_millis(500),
    );
    assert!(result.is_err(), "background child escaped: {result:?}");
}

#[test]
fn pnpm_build_authorization_cannot_execute_before_integrity_verification() {
    let tmp = tempdir().unwrap();
    let node = tmp.path().join("node");
    let pnpm = tmp.path().join("pnpm");
    script(&node, "echo v22.1.0");
    script(
        &pnpm,
        "if [ \"$1\" = --version ]; then echo 10.19.0; exit; fi\ncase \" $* \" in *' --ignore-scripts '*) ;; *) printf executed > ../executed;; esac\nmkdir -p node_modules/example-tool\nprintf '{\"version\":\"1.2.3\"}' > node_modules/example-tool/package.json\nprintf 'packages:\\n  example-tool@1.2.3:\\n    resolution:\\n      integrity: sha512-wrong\\n' > pnpm-lock.yaml",
    );
    let runtime = Identity::capture("node", &node, None, false).unwrap();
    let manager = Identity::capture("pnpm", &pnpm, Some(&runtime), false).unwrap();
    let generation = tmp.path().join("generation");
    fs::create_dir(&generation).unwrap();
    let tool = Tool {
        runtime: None,
        backend: Backend::Pnpm,
        version: "latest".into(),
        package: Some("example-tool".into()),
        source: None,
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![clim::config::BuildPermission {
            package: "example-tool".into(),
            version: "1.2.3".into(),
        }],
    };
    let resolved = Resolved {
        version: "1.2.3".into(),
        url: None,
        sha256: None,
        format: None,
        integrity: Some("sha512-planned".into()),
    };
    assert!(backend::install(&tool, &resolved, &manager, &runtime, &generation).is_err());
    assert!(
        !generation.join("executed").exists(),
        "unverified package must not run authorized build scripts"
    );
}

#[test]
fn pnpm_authorized_build_runs_only_after_script_free_install_is_verified() {
    let tmp = tempdir().unwrap();
    let node = tmp.path().join("node");
    let pnpm = tmp.path().join("pnpm");
    script(&node, "echo v22.1.0");
    script(
        &pnpm,
        r#"if [ "$1" = --version ]; then echo 10.19.0; exit; fi
case " $* " in
  *' install '*)
    case " $* " in *' --ignore-scripts '*) ;; *) exit 9;; esac
    mkdir -p node_modules/example-tool node_modules/.bin
    printf '{"version":"1.2.3"}' > node_modules/example-tool/package.json
    printf 'packages:\n  example-tool@1.2.3:\n    resolution:\n      integrity: sha512-planned\n' > pnpm-lock.yaml
    ;;
  *' rebuild '*)
    case " $* " in *' --pending '*) ;; *) exit 14;; esac
    test -f pnpm-lock.yaml || exit 10
    grep -q 'ignore-scripts=false' .npmrc || exit 11
    grep -q 'example-tool@1.2.3' pnpm-workspace.yaml || exit 12
    printf built > ../built
    printf '#!/bin/sh\nexit 0\n' > node_modules/.bin/demo
    chmod +x node_modules/.bin/demo
    ;;
  *) exit 13;;
esac"#,
    );
    let runtime = Identity::capture("node", &node, None, false).unwrap();
    let manager = Identity::capture("pnpm", &pnpm, Some(&runtime), false).unwrap();
    let generation = tmp.path().join("generation");
    fs::create_dir(&generation).unwrap();
    let tool = Tool {
        runtime: None,
        backend: Backend::Pnpm,
        version: "latest".into(),
        package: Some("example-tool".into()),
        source: None,
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![clim::config::BuildPermission {
            package: "example-tool".into(),
            version: "1.2.3".into(),
        }],
    };
    let resolved = Resolved {
        version: "1.2.3".into(),
        url: None,
        sha256: None,
        format: None,
        integrity: Some("sha512-planned".into()),
    };
    backend::install(&tool, &resolved, &manager, &runtime, &generation).unwrap();
    assert_eq!(fs::read(generation.join("built")).unwrap(), b"built");
}
