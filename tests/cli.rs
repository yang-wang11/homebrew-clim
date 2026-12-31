use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
use tempfile::tempdir;

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_clim"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}
fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn compact_commands_reject_removed_entries_without_creating_state() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    for args in [
        vec!["init"],
        vec!["check", "demo"],
        vec!["info", "demo"],
        vec!["doctor"],
    ] {
        let output = run(&root, &args);
        assert!(
            !output.status.success(),
            "removed command still accepted: {args:?}"
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("unrecognized subcommand"));
        assert!(!root.exists());
    }
}

#[test]
fn setup_creates_managed_directories_with_usable_permissions_under_restrictive_umask() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("nested/cli");
    let output = Command::new("/bin/sh")
        .args(["-c", "umask 077; exec \"$@\"", "clim-test"])
        .arg(env!("CARGO_BIN_EXE_clim"))
        .arg("--root")
        .arg(&root)
        .args(["setup", "binary"])
        .output()
        .unwrap();
    success(output);
    for name in [
        "", "bin", "tools", "state", "cache", "managers", "runtimes", "data",
    ] {
        assert_eq!(
            fs::metadata(root.join(name)).unwrap().permissions().mode() & 0o777,
            0o755,
            "directory {name}"
        );
    }
    fs::set_permissions(root.join("bin"), fs::Permissions::from_mode(0o700)).unwrap();
    success(run(&root, &["setup", "binary"]));
    assert_eq!(
        fs::metadata(root.join("bin")).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn herdr_registration_defaults_are_exact_and_explicit_options_win() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary"]));
    let hash = "a".repeat(64);
    success(run(
        &root,
        &[
            "register",
            "herdr",
            "--backend",
            "bash",
            "--url",
            "https://herdr.dev/install.sh",
            "--sha256",
            &hash,
            "--allow-script",
        ],
    ));
    let details: serde_json::Value =
        serde_json::from_str(&success(run(&root, &["list", "herdr", "--json"]))).unwrap();
    assert_eq!(
        details["registration"]["commands"]["herdr"],
        "payload/bin/herdr"
    );
    assert_eq!(
        details["registration"]["source"]["env"]["HERDR_INSTALL_DIR"],
        "{prefix}/bin"
    );
    success(run(
        &root,
        &[
            "register",
            "alias",
            "--backend",
            "bash",
            "--url",
            "https://herdr.dev/install.sh",
            "--sha256",
            &hash,
            "--allow-script",
            "--command",
            "alias=payload/custom/herdr",
            "--script-env",
            "HERDR_INSTALL_DIR={prefix}/custom",
        ],
    ));
    let details: serde_json::Value =
        serde_json::from_str(&success(run(&root, &["list", "alias", "--json"]))).unwrap();
    assert_eq!(
        details["registration"]["commands"],
        serde_json::json!({"alias":"payload/custom/herdr"})
    );
    assert_eq!(
        details["registration"]["source"]["env"]["HERDR_INSTALL_DIR"],
        "{prefix}/custom"
    );
    for url in [
        "https://herdr.dev.evil.example/install.sh",
        "https://herdr.dev/other.sh",
    ] {
        assert!(
            !run(
                &root,
                &[
                    "register",
                    "unknown",
                    "--backend",
                    "bash",
                    "--url",
                    url,
                    "--sha256",
                    &hash
                ]
            )
            .status
            .success()
        );
    }
}

#[test]
fn list_id_reports_redacted_registration_and_installed_receipt_without_writes() {
    let tmp = tempdir().unwrap();
    let layout = installed_binary(tmp.path());
    let mut config: clim::config::Config =
        clim::storage::read_yaml(&layout.path("tools.yaml")).unwrap();
    let Some(clim::config::Source::Url { url, .. }) =
        &mut config.tools.get_mut("demo").unwrap().source
    else {
        unreachable!()
    };
    *url = "https://example.org/demo?token=private".into();
    clim::storage::write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let original = fs::read(layout.path("tools.yaml")).unwrap();
    fs::remove_file(layout.path("state/change.lock")).unwrap();
    let output = success(run(tmp.path(), &["list", "demo", "--json"]));
    assert!(!output.contains("private"));
    let value: serde_json::Value = serde_json::from_str(&output).unwrap();
    assert_eq!(value["id"], "demo");
    assert_eq!(value["registration"]["backend"], "binary");
    assert_eq!(value["installation"]["installed_version"], "1.2.3");
    assert_eq!(fs::read(layout.path("tools.yaml")).unwrap(), original);
    assert!(!layout.path("state/change.lock").exists());
    for id in ["unknown", "../escape"] {
        assert!(!run(tmp.path(), &["list", id]).status.success());
    }
}

#[test]
fn status_verify_reports_uninitialized_or_invalid_configuration_without_writes() {
    for initialized in [false, true] {
        let tmp = tempdir().unwrap();
        let root = tmp.path().join("cli");
        if initialized {
            success(run(&root, &["setup", "binary"]));
            fs::write(root.join("tools.yaml"), "invalid: true\n").unwrap();
            fs::remove_file(root.join("state/change.lock")).unwrap();
        }
        let output = Command::new(env!("CARGO_BIN_EXE_clim"))
            .arg("--root")
            .arg(&root)
            .args(["status", "--verify", "--json"])
            .env("HOME", tmp.path())
            .env("PATH", "/nonexistent")
            .output()
            .unwrap();
        let value: serde_json::Value = serde_json::from_str(&success(output)).unwrap();
        assert_eq!(value["healthy"], false);
        assert!(!value["issues"].as_array().unwrap().is_empty());
        assert_eq!(value["dependencies"]["bash"]["status"], "ready");
        assert_eq!(root.exists(), initialized);
        assert!(!root.join("state/change.lock").exists());
        if initialized {
            assert_eq!(
                fs::read_to_string(root.join("tools.yaml")).unwrap(),
                "invalid: true\n"
            );
        }
    }
}

#[test]
fn setup_binary_initializes_yaml_and_ignores_personal_state_without_overwriting() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary"]));
    let config = root.join("tools.yaml");
    let parsed: serde_json::Value =
        yaml_serde::from_str(&fs::read_to_string(&config).unwrap()).unwrap();
    assert_eq!(parsed["schema_version"], 1);
    fs::write(root.join(".gitignore"), "custom.txt\n").unwrap();
    success(run(&root, &["setup", "binary"]));
    let ignore = fs::read_to_string(root.join(".gitignore")).unwrap();
    assert!(ignore.contains("custom.txt"));
    assert!(ignore.contains("/tools.yaml"));
    assert!(ignore.contains("/installed.yaml"));
    assert_eq!(
        yaml_serde::from_str::<serde_json::Value>(&fs::read_to_string(config).unwrap()).unwrap(),
        parsed
    );
}

#[test]
fn dry_run_setup_binary_leaves_no_files() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary", "--dry-run"]));
    assert!(!root.exists());
}

#[test]
fn registers_pnpm_package_and_exports_in_yaml_without_installing() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "qmd",
            "--backend",
            "pnpm",
            "--package",
            "@tobilu/qmd",
            "--command",
            "qmd",
        ],
    ));
    let config: serde_json::Value =
        yaml_serde::from_str(&fs::read_to_string(root.join("tools.yaml")).unwrap()).unwrap();
    assert_eq!(config["tools"]["qmd"]["backend"], "pnpm");
    assert_eq!(config["tools"]["qmd"]["package"], "@tobilu/qmd");
    assert!(!root.join("bin/qmd").exists());
    let listed: serde_json::Value =
        serde_json::from_str(&success(run(root, &["list", "--json"]))).unwrap();
    assert_eq!(listed["tools"][0]["id"], "qmd");
    assert_eq!(listed["tools"][0]["status"], "registered");
}

#[test]
fn registry_registration_defaults_package_and_command_to_id_without_network_or_installing() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    for (id, backend) in [("prettier", "pnpm"), ("ruff", "uv")] {
        success(run(root, &["register", id, "--backend", backend]));
    }
    let config: clim::config::Config = clim::storage::read_yaml(&root.join("tools.yaml")).unwrap();
    for id in ["prettier", "ruff"] {
        assert_eq!(config.tools[id].package.as_deref(), Some(id));
        assert_eq!(config.tools[id].commands[id], id);
        assert!(!root.join("bin").join(id).exists());
        assert!(!root.join("tools").join(id).exists());
    }
    assert!(!root.join("environments.yaml").exists());
    assert!(!root.join("installed.yaml").exists());
}

#[test]
fn registry_registration_preserves_alias_overrides_and_dry_run_defaults() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "formatter",
            "--backend",
            "pnpm",
            "--package",
            "@acme/formatter",
            "--command",
            "fmt",
        ],
    ));
    let before = fs::read(root.join("tools.yaml")).unwrap();
    fs::remove_file(root.join("state/change.lock")).unwrap();
    success(run(
        root,
        &["register", "ruff", "--backend", "uv", "--dry-run"],
    ));
    assert_eq!(fs::read(root.join("tools.yaml")).unwrap(), before);
    assert!(!root.join("state/change.lock").exists());
    let config: clim::config::Config = clim::storage::read_yaml(&root.join("tools.yaml")).unwrap();
    assert_eq!(
        config.tools["formatter"].package.as_deref(),
        Some("@acme/formatter")
    );
    assert_eq!(config.tools["formatter"].commands["fmt"], "fmt");
}

#[test]
fn rejects_path_traversal_and_duplicate_exports_without_changing_config() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    let args = [
        "register",
        "one",
        "--backend",
        "uv",
        "--package",
        "ruff",
        "--command",
        "shared",
    ];
    success(run(root, &args));
    let original = fs::read(root.join("tools.yaml")).unwrap();
    for id in ["../escape", "two"] {
        assert!(
            !run(
                root,
                &[
                    "register",
                    id,
                    "--backend",
                    "uv",
                    "--package",
                    "ruff",
                    "--command",
                    "shared"
                ]
            )
            .status
            .success()
        );
    }
    assert_eq!(fs::read(root.join("tools.yaml")).unwrap(), original);
}

#[test]
fn rejects_unknown_yaml_fields_and_duplicate_keys() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    for yaml in [
        "schema_version: 1\ntools: {}\nunknown: true\n",
        "schema_version: 1\nschema_version: 1\ntools: {}\n",
    ] {
        fs::write(root.join("tools.yaml"), yaml).unwrap();
        assert!(!run(root, &["list"]).status.success());
    }
}

#[test]
fn dry_run_register_preserves_all_persistent_state() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    // Setup is itself locked; remove its baseline lock to detect any write by the preview.
    fs::remove_file(root.join("state/change.lock")).unwrap();
    let old = fs::read(root.join("tools.yaml")).unwrap();
    success(run(
        root,
        &[
            "register",
            "ruff",
            "--backend",
            "uv",
            "--package",
            "ruff",
            "--command",
            "ruff",
            "--dry-run",
        ],
    ));
    assert_eq!(fs::read(root.join("tools.yaml")).unwrap(), old);
    assert!(!root.join("state/change.lock").exists());
}
#[test]
fn dry_run_binary_install_has_no_state_or_network_side_effects() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "demo",
            "--backend",
            "binary",
            "--command",
            "demo=artifact",
            "--url",
            "https://example.org/demo",
            "--sha256",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ],
    ));
    let before = fs::read(root.join("tools.yaml")).unwrap();
    let result = success(run(root, &["install", "demo", "--dry-run", "--json"]));
    assert!(result.contains("planned"));
    assert_eq!(fs::read(root.join("tools.yaml")).unwrap(), before);
    assert!(!root.join("installed.yaml").exists());
    assert!(!root.join("tools/demo").exists());
    assert!(!root.join("bin/demo").exists());
}
#[test]
fn batch_failure_reports_every_tool_and_returns_nonzero() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    for id in ["one", "two"] {
        success(run(
            root,
            &[
                "register",
                id,
                "--backend",
                "uv",
                "--package",
                "ruff",
                "--command",
                id,
            ],
        ));
    }
    for action in ["install", "update"] {
        let result = run(root, &[action, "--all", "--json"]);
        assert!(
            !result.status.success(),
            "{action} silently skipped failures"
        );
        let parsed: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(parsed["success"], false);
        assert_eq!(parsed["results"].as_array().unwrap().len(), 2);
        for value in parsed["results"].as_array().unwrap() {
            assert_eq!(value["status"], "failed");
        }
    }
    assert!(!root.join("bin/one").exists());
}
#[test]
fn single_update_preserves_registered_missing_tool_behavior() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "one",
            "--backend",
            "uv",
            "--package",
            "ruff",
            "--command",
            "one",
        ],
    ));
    let result = success(run(root, &["update", "one", "--json"]));
    assert!(result.contains("not-installed"));
    assert!(!root.join("tools/one").exists());
}
#[test]
fn install_and_update_all_plan_uninstalled_latest_and_fixed_registrations_without_writes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    for (id, version) in [("latest-tool", "latest"), ("fixed-tool", "1.2.3")] {
        success(run(
            root,
            &[
                "register",
                id,
                "--backend",
                "binary",
                "--version",
                version,
                "--command",
                &format!("{id}=artifact"),
                "--url",
                "https://example.org/demo",
                "--sha256",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ],
        ));
    }
    let before = fs::read(root.join("tools.yaml")).unwrap();
    fs::remove_file(root.join("state/change.lock")).unwrap();
    for action in ["install", "update"] {
        let parsed: serde_json::Value = serde_json::from_str(&success(run(
            root,
            &[action, "--all", "--dry-run", "--json"],
        )))
        .unwrap();
        assert_eq!(parsed["success"], true);
        let results = parsed["results"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        for result in results {
            assert_eq!(result["status"], "planned");
            assert!(result["installed_version"].is_null());
            assert_eq!(result["dry_run"], true);
            assert_eq!(
                result["target_version"],
                if result["id"] == "fixed-tool" {
                    "1.2.3"
                } else {
                    "content-aaaaaaaaaaaa"
                }
            );
        }
    }
    assert_eq!(fs::read(root.join("tools.yaml")).unwrap(), before);
    assert!(!root.join("state/change.lock").exists());
    assert!(!root.join("installed.yaml").exists());
    for id in ["latest-tool", "fixed-tool"] {
        assert!(!root.join("tools").join(id).exists());
        assert!(!root.join("bin").join(id).exists());
    }
}

#[test]
fn install_preview_reports_pending_recovery_without_repairing_or_creating_state() {
    for journal in ["state/manager-transaction.yaml", "state/transaction.yaml"] {
        let tmp = tempdir().unwrap();
        let layout = installed_binary(tmp.path());
        fs::remove_file(layout.path("state/change.lock")).unwrap();
        fs::write(layout.path(journal), b"pending fixture\n").unwrap();
        let config = fs::read(layout.path("tools.yaml")).unwrap();
        let index = fs::read(layout.path("installed.yaml")).unwrap();
        let current = fs::read_link(layout.path("tools/demo/current")).unwrap();
        let entry = fs::read_link(layout.path("bin/demo")).unwrap();
        for target in ["demo", "--all"] {
            let output = run(tmp.path(), &["install", target, "--dry-run", "--json"]);
            assert!(!output.status.success(), "preview ignored {journal}");
            let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(value["success"], false);
            assert_eq!(value["results"][0]["status"], "failed");
            assert!(
                value["results"][0]["error"]
                    .as_str()
                    .unwrap()
                    .contains("pending")
            );
            assert_eq!(
                fs::read(layout.path(journal)).unwrap(),
                b"pending fixture\n"
            );
            assert_eq!(fs::read(layout.path("tools.yaml")).unwrap(), config);
            assert_eq!(fs::read(layout.path("installed.yaml")).unwrap(), index);
            assert_eq!(
                fs::read_link(layout.path("tools/demo/current")).unwrap(),
                current
            );
            assert_eq!(fs::read_link(layout.path("bin/demo")).unwrap(), entry);
            assert!(!layout.path("state/change.lock").exists());
        }
    }
}

#[test]
fn status_verify_checks_intact_and_tampered_receipts_without_writes() {
    let tmp = tempdir().unwrap();
    let layout = installed_binary(tmp.path());
    fs::remove_file(layout.path("state/change.lock")).unwrap();
    let config = fs::read(layout.path("tools.yaml")).unwrap();
    let index = fs::read(layout.path("installed.yaml")).unwrap();
    let receipt = fs::read(layout.path("tools/demo/current/receipt.yaml")).unwrap();
    let entry = fs::read_link(layout.path("bin/demo")).unwrap();
    for tampered in [false, true] {
        if tampered {
            fs::write(
                layout.path("tools/demo/current/payload/artifact"),
                b"changed",
            )
            .unwrap();
        }
        let output = Command::new(env!("CARGO_BIN_EXE_clim"))
            .arg("--root")
            .arg(tmp.path())
            .args(["status", "--verify", "--json"])
            .env("HOME", tmp.path())
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", layout.path("bin").display()),
            )
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["healthy"], !tampered, "{value}");
        if tampered {
            assert!(
                value["issues"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|issue| issue.as_str().unwrap().contains("changed"))
            );
            assert_eq!(
                fs::read(layout.path("tools/demo/current/payload/artifact")).unwrap(),
                b"changed"
            );
        } else {
            assert_eq!(value["issues"], serde_json::json!([]));
        }
        assert_eq!(fs::read(layout.path("tools.yaml")).unwrap(), config);
        assert_eq!(fs::read(layout.path("installed.yaml")).unwrap(), index);
        assert_eq!(
            fs::read(layout.path("tools/demo/current/receipt.yaml")).unwrap(),
            receipt
        );
        assert_eq!(fs::read_link(layout.path("bin/demo")).unwrap(), entry);
        assert!(!layout.path("state/change.lock").exists());
    }
}
#[test]
fn update_all_verifies_installed_fixed_version_instead_of_skipping() {
    struct Download;
    const DATA: &[u8] = b"#!/bin/sh\nprintf fixture";
    impl clim::network::Transport for Download {
        fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
            Ok(DATA.to_vec())
        }
    }
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "fixed-tool",
            "--backend",
            "binary",
            "--version",
            "1.2.3",
            "--command",
            "fixed-tool=artifact",
            "--url",
            "https://example.org/demo",
            "--sha256",
            &clim::artifact::digest(DATA),
        ],
    ));
    let layout = clim::storage::Layout::new(root.into()).unwrap();
    let config = clim::storage::read_yaml(&layout.path("tools.yaml")).unwrap();
    let plan = clim::lifecycle::make_plan(&layout, &config, "fixed-tool", &Download).unwrap();
    let receipt = clim::lifecycle::prepare(&layout, &plan, &Download).unwrap();
    clim::lifecycle::activate(&layout, receipt.clone()).unwrap();
    let single: serde_json::Value =
        serde_json::from_str(&success(run(root, &["update", "fixed-tool", "--json"]))).unwrap();
    assert_eq!(single["results"][0]["status"], "pinned");
    let parsed: serde_json::Value =
        serde_json::from_str(&success(run(root, &["update", "--all", "--json"]))).unwrap();
    assert_eq!(parsed["results"][0]["status"], "up-to-date");
    assert_eq!(parsed["results"][0]["version"], "1.2.3");
    assert_eq!(
        clim::lifecycle::current(&layout, "fixed-tool")
            .unwrap()
            .unwrap()
            .generation,
        receipt.generation
    );
    fs::write(
        root.join("tools/fixed-tool/current/payload/artifact"),
        b"changed",
    )
    .unwrap();
    let output = run(root, &["update", "--all", "--json"]);
    assert!(!output.status.success());
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(parsed["success"], false);
    assert_eq!(parsed["results"][0]["status"], "failed");
    assert!(
        parsed["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("changed")
    );
}
fn installed_binary(root: &Path) -> clim::storage::Layout {
    struct Download;
    const DATA: &[u8] = b"#!/bin/sh\nprintf fixture";
    impl clim::network::Transport for Download {
        fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
            Ok(DATA.to_vec())
        }
    }
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "demo",
            "--backend",
            "binary",
            "--version",
            "1.2.3",
            "--command",
            "demo=artifact",
            "--url",
            "https://example.org/demo",
            "--sha256",
            &clim::artifact::digest(DATA),
        ],
    ));
    let layout = clim::storage::Layout::new(root.into()).unwrap();
    let config = clim::storage::read_yaml(&layout.path("tools.yaml")).unwrap();
    let plan = clim::lifecycle::make_plan(&layout, &config, "demo", &Download).unwrap();
    let receipt = clim::lifecycle::prepare(&layout, &plan, &Download).unwrap();
    clim::lifecycle::activate(&layout, receipt).unwrap();
    layout
}
#[test]
fn update_all_does_not_report_up_to_date_when_command_link_is_missing() {
    let tmp = tempdir().unwrap();
    let layout = installed_binary(tmp.path());
    fs::remove_file(layout.path("bin/demo")).unwrap();
    let output = run(tmp.path(), &["update", "--all", "--json"]);
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!output.status.success(), "{value}");
    assert_eq!(value["results"][0]["status"], "failed");
    assert!(
        value["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("demo")
    );
}
#[test]
fn status_verify_detects_missing_and_user_replaced_command_links_without_modifying_them() {
    for replacement in ["missing", "file", "link"] {
        let tmp = tempdir().unwrap();
        let layout = installed_binary(tmp.path());
        let command = layout.path("bin/demo");
        fs::remove_file(&command).unwrap();
        if replacement == "file" {
            fs::write(&command, "user file").unwrap();
        } else if replacement == "link" {
            std::os::unix::fs::symlink("/bin/sh", &command).unwrap();
        }
        let output = Command::new(env!("CARGO_BIN_EXE_clim"))
            .arg("--root")
            .arg(tmp.path())
            .args(["status", "--verify", "--json"])
            .env("PATH", layout.path("bin"))
            .output()
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["healthy"], false, "{replacement}: {value}");
        assert!(
            value["issues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|issue| issue.as_str().unwrap().contains("demo"))
        );
        match replacement {
            "file" => assert_eq!(fs::read_to_string(&command).unwrap(), "user file"),
            "link" => assert_eq!(fs::read_link(&command).unwrap(), Path::new("/bin/sh")),
            _ => assert!(fs::symlink_metadata(command).is_err()),
        }
    }
}
#[test]
fn install_preview_does_not_create_a_persistent_lock() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "demo",
            "--backend",
            "binary",
            "--command",
            "demo=artifact",
            "--url",
            "https://example.org/demo",
            "--sha256",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ],
    ));
    fs::remove_file(root.join("state/change.lock")).unwrap();
    success(run(root, &["install", "demo", "--dry-run", "--json"]));
    assert!(!root.join("state/change.lock").exists());
    assert!(!root.join("installed.yaml").exists());
}
#[test]
fn numeric_looking_versions_must_remain_strings() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    let template = "schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: ruff\n    version: VERSION\n    commands: {demo: ruff}\n";
    fs::write(root.join("tools.yaml"), template.replace("VERSION", "1.2")).unwrap();
    assert!(!run(root, &["list"]).status.success());
    fs::write(
        root.join("tools.yaml"),
        template.replace("VERSION", "\"1.2\""),
    )
    .unwrap();
    success(run(root, &["list"]));
}
#[test]
fn registers_script_arguments_and_explicit_trust_without_execution() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    success(run(
        root,
        &[
            "register",
            "hermes",
            "--backend",
            "bash",
            "--url",
            "https://example.org/install.sh",
            "--sha256",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--allow-script",
            "--script-arg=--dir",
            "--script-arg={prefix}/hermes-agent",
            "--script-env=HERMES_HOME={data}",
            "--command",
            "hermes=home/.local/bin/hermes",
        ],
    ));
    let yaml: serde_json::Value =
        yaml_serde::from_str(&fs::read_to_string(root.join("tools.yaml")).unwrap()).unwrap();
    assert_eq!(yaml["tools"]["hermes"]["source"]["kind"], "script");
    assert_eq!(yaml["tools"]["hermes"]["source"]["trusted"], true);
    assert_eq!(yaml["tools"]["hermes"]["source"]["args"][0], "--dir");
    assert!(!root.join("bin/hermes").exists());
    let plan = success(run(root, &["install", "hermes", "--dry-run", "--json"]));
    assert!(plan.contains("script-"));
    assert!(!root.join("data/hermes").exists());
}
#[test]
fn bash_setup_uses_system_bash_without_an_ecosystem() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    success(run(root, &["setup", "binary"]));
    let output = success(run(root, &["setup", "bash", "--json"]));
    assert!(output.contains("ready"));
    assert!(!root.join("environments.yaml").exists());
}

#[test]
fn status_before_init_reports_dependencies_without_creating_state() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    let output = Command::new(env!("CARGO_BIN_EXE_clim"))
        .arg("--root")
        .arg(&root)
        .args(["status", "--json"])
        .env("HOME", tmp.path())
        .env("PATH", "/nonexistent")
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&success(output)).unwrap();
    assert_eq!(value["initialized"], false);
    for kind in ["uv", "pnpm", "python", "node"] {
        assert_eq!(value["dependencies"][kind]["status"], "missing");
    }
    assert_eq!(value["dependencies"]["bash"]["status"], "ready");
    assert!(!root.exists());
    assert!(!tmp.path().join(".local").exists());
}

#[test]
fn status_displays_full_config_path_for_default_and_relative_roots() {
    for custom_root in [false, true] {
        for initialized in [false, true] {
            let tmp = tempdir().unwrap();
            let root_name = if custom_root { "custom" } else { "cli" };
            let root = tmp.path().canonicalize().unwrap().join(root_name);
            let config = root.join("tools.yaml");
            if initialized {
                success(run(&root, &["setup", "binary"]));
            }
            let original = fs::read(&config).ok();
            for json in [false, true] {
                let mut command = Command::new(env!("CARGO_BIN_EXE_clim"));
                command
                    .current_dir(tmp.path())
                    .env("HOME", tmp.path())
                    .env("PATH", "/nonexistent");
                if custom_root {
                    command.args(["--root", root_name]);
                }
                command.arg("status");
                if json {
                    command.arg("--json");
                }
                let stdout = success(command.output().unwrap());
                if json {
                    let value: serde_json::Value = serde_json::from_str(&stdout).unwrap();
                    assert_eq!(value["config_file"].as_str(), config.to_str());
                    assert_eq!(value["initialized"], initialized);
                } else {
                    assert!(!stdout.trim_start().starts_with('{'));
                    assert!(stdout.contains(config.to_str().unwrap()));
                    assert!(stdout.contains(if initialized {
                        "Initialized: yes"
                    } else {
                        "Initialized: no"
                    }));
                }
                assert_eq!(fs::read(&config).ok(), original);
                assert_eq!(root.exists(), initialized);
                assert!(!tmp.path().join(".local").exists());
            }
        }
    }
}

#[test]
fn bare_setup_is_accepted_but_backend_options_require_selection() {
    use clap::Parser;
    assert!(clim::cli::Cli::try_parse_from(["clim", "setup"]).is_ok());
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    let output = run(&root, &["setup", "--manager", "/does/not/exist", "--json"]);
    assert!(!output.status.success());
    assert!(!root.exists(), "invalid setup must not initialize or lock");
}

#[test]
fn non_language_setup_rejects_program_options_before_initialization() {
    for backend in ["bash", "binary"] {
        for option in ["--manager", "--runtime", "--bootstrap"] {
            let tmp = tempdir().unwrap();
            let root = tmp.path().join("cli");
            let output = run(
                &root,
                &["setup", backend, option, "/does/not/exist", "--json"],
            );
            assert!(!output.status.success(), "{backend} accepted {option}");
            assert!(
                !root.exists(),
                "{backend} {option} initialized before rejection"
            );
        }
    }
}
