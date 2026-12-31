use clim::{
    artifact,
    config::{Backend, Config, Format, Source, Tool},
    lifecycle::{self, Journal},
    network::Transport,
    storage::{Layout, write_yaml},
};
use std::{collections::BTreeMap, fs, os::unix::fs::symlink};
struct Download(Vec<u8>);
impl Transport for Download {
    fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
        Ok(self.0.clone())
    }
}
fn root() -> (tempfile::TempDir, Layout) {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path().join("cli")).unwrap();
    layout.init().unwrap();
    (dir, layout)
}
fn config(version: &str, data: &[u8], commands: &[&str]) -> Config {
    let tool = Tool {
        runtime: None,
        backend: Backend::Binary,
        version: version.into(),
        package: None,
        source: Some(Source::Url {
            url: "https://example.org/tool".into(),
            sha256: artifact::digest(data),
            format: Format::Raw,
        }),
        commands: commands
            .iter()
            .map(|n| (n.to_string(), "artifact".into()))
            .collect(),
        allow_builds: vec![],
    };
    Config {
        schema_version: 1,
        trusted_hosts: vec![],
        tools: BTreeMap::from([("demo".into(), tool)]),
    }
}
fn install(layout: &Layout, version: &str, data: &[u8], commands: &[&str]) -> lifecycle::Receipt {
    let config = config(version, data, commands);
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let download = Download(data.to_vec());
    let plan = lifecycle::make_plan(layout, &config, "demo", &download).unwrap();
    let receipt = lifecycle::prepare(layout, &plan, &download).unwrap();
    lifecycle::activate(layout, receipt.clone()).unwrap();
    receipt
}
#[test]
fn activation_switches_all_exports_and_rollback_is_local() {
    let (_dir, l) = root();
    let first = install(
        &l,
        "1.0.0",
        b"#!/bin/sh\nprintf old",
        &["demo", "demo-other"],
    );
    let second = install(
        &l,
        "2.0.0",
        b"#!/bin/sh\nprintf new",
        &["demo", "demo-other"],
    );
    for name in ["demo", "demo-other"] {
        assert_eq!(
            fs::read(l.path(&format!("bin/{name}"))).unwrap(),
            b"#!/bin/sh\nprintf new"
        );
    }
    assert_ne!(first.generation, second.generation);
    let restored = lifecycle::rollback(&l, "demo").unwrap();
    assert_eq!(restored.generation, first.generation);
    assert_eq!(
        fs::read(l.path("bin/demo")).unwrap(),
        b"#!/bin/sh\nprintf old"
    );
}

#[test]
fn rollback_ignores_unrelated_entries_and_preserves_user_data() {
    let (_dir, layout) = root();
    let first = install(&layout, "1.0.0", b"#!/bin/sh\nexit 0\n", &["demo"]);
    install(&layout, "2.0.0", b"#!/bin/sh\nexit 1\n", &["demo"]);
    let generations = layout.path("tools/demo/generations");
    fs::write(generations.join("notes.txt"), b"user notes").unwrap();
    fs::write(generations.join(".DS_Store"), b"metadata").unwrap();
    fs::create_dir(generations.join("user notes")).unwrap();
    fs::write(generations.join("user notes/data"), b"user data").unwrap();
    symlink("/missing-user-directory", generations.join("user-link")).unwrap();
    let receipt = lifecycle::rollback(&layout, "demo").unwrap();
    assert_eq!(receipt.generation, first.generation);
    assert_eq!(
        fs::read(generations.join("notes.txt")).unwrap(),
        b"user notes"
    );
    assert_eq!(
        fs::read(generations.join(".DS_Store")).unwrap(),
        b"metadata"
    );
    assert_eq!(
        fs::read(generations.join("user notes/data")).unwrap(),
        b"user data"
    );
    assert_eq!(
        fs::read_link(generations.join("user-link")).unwrap(),
        std::path::Path::new("/missing-user-directory")
    );
}

#[test]
fn rollback_does_not_skip_a_corrupt_selected_receipt() {
    let (_dir, layout) = root();
    let first = install(&layout, "1.0.0", b"first", &["demo"]);
    let second = install(&layout, "2.0.0", b"second", &["demo"]);
    let current = install(&layout, "3.0.0", b"third", &["demo"]);
    fs::write(
        layout.path(&format!(
            "tools/demo/generations/{}/receipt.yaml",
            second.generation
        )),
        b"corrupt: true\n",
    )
    .unwrap();
    assert!(lifecycle::rollback(&layout, "demo").is_err());
    assert_eq!(
        lifecycle::current(&layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        current.generation
    );
    assert!(
        layout
            .path(&format!(
                "tools/demo/generations/{}/receipt.yaml",
                first.generation
            ))
            .is_file()
    );
}

#[test]
fn rollback_does_not_skip_a_selected_dangling_receipt_link() {
    let (_dir, layout) = root();
    install(&layout, "1.0.0", b"first", &["demo"]);
    let second = install(&layout, "2.0.0", b"second", &["demo"]);
    let third = install(&layout, "3.0.0", b"third", &["demo"]);
    let path = layout.path(&format!(
        "tools/demo/generations/{}/receipt.yaml",
        second.generation
    ));
    fs::remove_file(&path).unwrap();
    symlink("/missing-receipt-fixture", &path).unwrap();
    assert!(lifecycle::rollback(&layout, "demo").is_err());
    assert_eq!(
        lifecycle::current(&layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        third.generation
    );
    assert_eq!(
        fs::read_link(path).unwrap(),
        std::path::Path::new("/missing-receipt-fixture")
    );
}

#[test]
fn retained_owner_nonexecutable_targets_fail_update_and_rollback() {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let (_dir, layout) = root();
    let receipt = install(
        &layout,
        "latest",
        b"#!/bin/sh\nprintf installed\n",
        &["demo"],
    );
    let target = layout.path("tools/demo/current/payload/artifact");
    assert!(
        Command::new(layout.path("bin/demo"))
            .output()
            .unwrap()
            .status
            .success()
    );
    for mode in [0o644, 0o641, 0o654] {
        fs::set_permissions(&target, fs::Permissions::from_mode(mode)).unwrap();
        assert!(Command::new(layout.path("bin/demo")).output().is_err());
        assert!(
            receipt.verify(&layout).is_err(),
            "mode {mode:o} is not executable by owner"
        );
        let output = Command::new(env!("CARGO_BIN_EXE_clim"))
            .arg("--root")
            .arg(&layout.root)
            .args(["update", "--all", "--json"])
            .output()
            .unwrap();
        assert!(
            !output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
    receipt.verify(&layout).unwrap();
    let current = install(&layout, "latest", b"#!/bin/sh\nprintf new\n", &["demo"]);
    let retained = layout.path(&format!(
        "tools/demo/generations/{}/payload/artifact",
        receipt.generation
    ));
    fs::set_permissions(retained, fs::Permissions::from_mode(0o641)).unwrap();
    assert!(lifecycle::rollback(&layout, "demo").is_err());
    assert_eq!(
        lifecycle::current(&layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        current.generation
    );
}
#[test]
fn bad_download_leaves_old_version_active() {
    let (_dir, l) = root();
    let old = install(&l, "1.0.0", b"old", &["demo"]);
    let config = config("2.0.0", b"new", &["demo"]);
    write_yaml(&l.path("tools.yaml"), &config).unwrap();
    let download = Download(b"wrong".to_vec());
    let plan = lifecycle::make_plan(&l, &config, "demo", &download).unwrap();
    assert!(lifecycle::prepare(&l, &plan, &download).is_err());
    assert_eq!(
        lifecycle::current(&l, "demo").unwrap().unwrap().generation,
        old.generation
    );
    assert_eq!(fs::read(l.path("bin/demo")).unwrap(), b"old");
}
#[test]
fn unmanaged_commands_are_never_overwritten_or_deleted() {
    let (_dir, l) = root();
    fs::write(l.path("bin/demo"), b"user").unwrap();
    let cfg = config("1.0.0", b"new", &["demo"]);
    assert!(lifecycle::make_plan(&l, &cfg, "demo", &Download(vec![])).is_err());
    assert_eq!(fs::read(l.path("bin/demo")).unwrap(), b"user");
    fs::remove_file(l.path("bin/demo")).unwrap();
    install(&l, "1.0.0", b"old", &["demo"]);
    fs::remove_file(l.path("bin/demo")).unwrap();
    fs::write(l.path("bin/demo"), b"replacement").unwrap();
    assert!(lifecycle::uninstall(&l, "demo").is_err());
    assert_eq!(fs::read(l.path("bin/demo")).unwrap(), b"replacement");
    assert!(lifecycle::current(&l, "demo").unwrap().is_some());
}
#[test]
fn recovery_finishes_switched_pointer_and_rebuilds_corrupt_index() {
    let (_dir, l) = root();
    let old = install(&l, "1.0.0", b"old", &["demo"]);
    let cfg = config("2.0.0", b"new", &["demo"]);
    write_yaml(&l.path("tools.yaml"), &cfg).unwrap();
    let download = Download(b"new".to_vec());
    let plan = lifecycle::make_plan(&l, &cfg, "demo", &download).unwrap();
    let new = lifecycle::prepare(&l, &plan, &download).unwrap();
    write_yaml(
        &l.path("state/transaction.yaml"),
        &Journal {
            id: "demo".into(),
            old: Some(old),
            new: Some(new.clone()),
        },
    )
    .unwrap();
    fs::remove_file(l.path("tools/demo/current")).unwrap();
    symlink(
        format!("generations/{}", new.generation),
        l.path("tools/demo/current"),
    )
    .unwrap();
    fs::write(l.path("installed.yaml"), b"corrupt: [").unwrap();
    lifecycle::recover(&l).unwrap();
    assert_eq!(fs::read(l.path("bin/demo")).unwrap(), b"new");
    assert!(!l.path("state/transaction.yaml").exists());
    assert!(
        fs::read_to_string(l.path("installed.yaml"))
            .unwrap()
            .contains("2.0.0")
    );
}
#[test]
fn recovery_before_pointer_switch_preserves_old_generation() {
    let (_dir, l) = root();
    let old = install(&l, "1.0.0", b"old", &["demo"]);
    let cfg = config("2.0.0", b"new", &["demo", "new-name"]);
    write_yaml(&l.path("tools.yaml"), &cfg).unwrap();
    let download = Download(b"new".to_vec());
    let plan = lifecycle::make_plan(&l, &cfg, "demo", &download).unwrap();
    let new = lifecycle::prepare(&l, &plan, &download).unwrap();
    write_yaml(
        &l.path("state/transaction.yaml"),
        &Journal {
            id: "demo".into(),
            old: Some(old.clone()),
            new: Some(new),
        },
    )
    .unwrap();
    symlink(
        "../tools/demo/current/exports/new-name",
        l.path("bin/new-name"),
    )
    .unwrap();
    lifecycle::recover(&l).unwrap();
    assert_eq!(
        lifecycle::current(&l, "demo").unwrap().unwrap().generation,
        old.generation
    );
    assert!(!l.path("bin/new-name").exists());
    assert!(fs::symlink_metadata(l.path("bin/new-name")).is_err());
}
#[test]
fn changed_config_cannot_execute_stale_plan() {
    let (_dir, l) = root();
    let cfg = config("1.0.0", b"old", &["demo"]);
    write_yaml(&l.path("tools.yaml"), &cfg).unwrap();
    let download = Download(b"old".to_vec());
    let plan = lifecycle::make_plan(&l, &cfg, "demo", &download).unwrap();
    write_yaml(&l.path("tools.yaml"), &config("2.0.0", b"new", &["demo"])).unwrap();
    assert!(lifecycle::prepare(&l, &plan, &download).is_err());
    assert!(!l.path("bin/demo").exists());
}

#[test]
fn same_version_with_changed_command_target_is_not_up_to_date() {
    let (_dir, l) = root();
    let old = install(&l, "latest", b"old", &["demo"]);
    let mut cfg = config("latest", b"old", &["demo"]);
    cfg.tools
        .get_mut("demo")
        .unwrap()
        .commands
        .insert("demo".into(), "different-command".into());
    let plan = lifecycle::make_plan(&l, &cfg, "demo", &Download(b"old".to_vec())).unwrap();
    assert!(!old.matches_plan(&plan).unwrap());
}

#[test]
fn recovery_removes_only_owned_pointer_scratch_and_allows_reactivation() {
    let (_dir, l) = root();
    let old = install(&l, "1.0.0", b"old", &["demo"]);
    let cfg = config("2.0.0", b"new", &["demo"]);
    write_yaml(&l.path("tools.yaml"), &cfg).unwrap();
    let download = Download(b"new".to_vec());
    let plan = lifecycle::make_plan(&l, &cfg, "demo", &download).unwrap();
    let new = lifecycle::prepare(&l, &plan, &download).unwrap();
    let scratch = l.path(&format!("tools/demo/.current-{}", new.generation));
    symlink(format!("generations/{}", new.generation), &scratch).unwrap();
    write_yaml(
        &l.path("state/transaction.yaml"),
        &Journal {
            id: "demo".into(),
            old: Some(old),
            new: Some(new.clone()),
        },
    )
    .unwrap();
    lifecycle::recover(&l).unwrap();
    assert!(fs::symlink_metadata(&scratch).is_err());
    lifecycle::activate(&l, new.clone()).unwrap();
    assert_eq!(
        lifecycle::current(&l, "demo").unwrap().unwrap().generation,
        new.generation
    );
}

#[test]
fn recovery_preserves_user_replaced_pointer_scratch() {
    let (_dir, l) = root();
    let old = install(&l, "1.0.0", b"old", &["demo"]);
    let cfg = config("2.0.0", b"new", &["demo"]);
    write_yaml(&l.path("tools.yaml"), &cfg).unwrap();
    let download = Download(b"new".to_vec());
    let plan = lifecycle::make_plan(&l, &cfg, "demo", &download).unwrap();
    let new = lifecycle::prepare(&l, &plan, &download).unwrap();
    let scratch = l.path(&format!("tools/demo/.current-{}", new.generation));
    fs::write(&scratch, b"user replacement").unwrap();
    write_yaml(
        &l.path("state/transaction.yaml"),
        &Journal {
            id: "demo".into(),
            old: Some(old),
            new: Some(new),
        },
    )
    .unwrap();
    assert!(lifecycle::recover(&l).is_err());
    assert_eq!(fs::read(scratch).unwrap(), b"user replacement");
    assert!(l.path("state/transaction.yaml").is_file());
}

#[test]
fn rollback_does_not_verify_unselected_older_generations() {
    let (_dir, l) = root();
    let first = install(&l, "1.0.0", b"first", &["demo"]);
    let second = install(&l, "2.0.0", b"second", &["demo"]);
    install(&l, "3.0.0", b"third", &["demo"]);
    fs::write(
        l.path(&format!(
            "tools/demo/generations/{}/payload/artifact",
            first.generation
        )),
        b"changed",
    )
    .unwrap();
    assert_eq!(
        lifecycle::rollback(&l, "demo").unwrap().generation,
        second.generation
    );
}

#[test]
fn unrelated_tool_entries_do_not_block_activation_or_recovery() {
    let (_dir, layout) = root();
    fs::write(layout.path("tools/notes.txt"), b"user notes").unwrap();
    fs::create_dir(layout.path("tools/user notes")).unwrap();
    fs::write(layout.path("tools/user notes/data"), b"user data").unwrap();
    symlink("/missing-user-directory", layout.path("tools/user-link")).unwrap();
    let receipt = install(&layout, "1.0.0", b"installed", &["demo"]);
    write_yaml(
        &layout.path("state/transaction.yaml"),
        &Journal {
            id: "demo".into(),
            old: None,
            new: Some(receipt.clone()),
        },
    )
    .unwrap();
    lifecycle::recover(&layout).unwrap();
    assert_eq!(
        lifecycle::current(&layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        receipt.generation
    );
    assert!(!layout.path("state/transaction.yaml").exists());
    assert_eq!(
        fs::read(layout.path("tools/notes.txt")).unwrap(),
        b"user notes"
    );
    assert_eq!(
        fs::read(layout.path("tools/user notes/data")).unwrap(),
        b"user data"
    );
    assert_eq!(
        fs::read_link(layout.path("tools/user-link")).unwrap(),
        std::path::Path::new("/missing-user-directory")
    );
}
#[test]
fn index_rebuilding_still_rejects_corrupt_managed_current_pointers() {
    let (_dir, layout) = root();
    install(&layout, "1.0.0", b"installed", &["demo"]);
    fs::remove_file(layout.path("tools/demo/current")).unwrap();
    fs::write(layout.path("tools/demo/current"), b"user replacement").unwrap();
    assert!(lifecycle::rebuild_index(&layout).is_err());
    assert_eq!(
        fs::read(layout.path("tools/demo/current")).unwrap(),
        b"user replacement"
    );
}
#[test]
fn unknown_receipt_source_fields_are_rejected_in_receipts_and_journals() {
    let (_dir, layout) = root();
    let receipt = install(&layout, "1.0.0", b"installed", &["demo"]);
    for journal in [false, true] {
        let mut value = if journal {
            serde_json::to_value(Journal {
                id: "demo".into(),
                old: None,
                new: Some(receipt.clone()),
            })
            .unwrap()
        } else {
            serde_json::to_value(&receipt).unwrap()
        };
        let source = if journal {
            &mut value["new"]["source"]
        } else {
            &mut value["source"]
        };
        source["unexpected"] = true.into();
        let path = layout.path("invalid.yaml");
        write_yaml(&path, &value).unwrap();
        if journal {
            assert!(clim::storage::read_yaml::<Journal>(&path).is_err());
        } else {
            assert!(clim::storage::read_yaml::<lifecycle::Receipt>(&path).is_err());
        }
    }
}

#[test]
fn failed_prepare_cleans_up_its_partial_generation_directory() {
    let (_dir, layout) = root();
    let config = config("1.0.0", b"expected", &["demo"]);
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let transport = Download(b"wrong-content".to_vec());
    let plan = lifecycle::make_plan(&layout, &config, "demo", &transport).unwrap();
    assert!(lifecycle::prepare(&layout, &plan, &transport).is_err());
    let entries: Vec<_> = fs::read_dir(layout.path("tools/demo/generations"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert!(
        entries.is_empty(),
        "failed prepare left partial generations behind: {entries:?}"
    );
}

#[test]
fn activation_prunes_old_managed_generations_while_preserving_rollback_and_user_files() {
    let (_dir, layout) = root();
    let generations_dir = layout.path("tools/demo/generations");
    fs::create_dir_all(&generations_dir).unwrap();
    fs::write(generations_dir.join("notes.txt"), b"keep").unwrap();
    fs::create_dir(generations_dir.join("user notes")).unwrap();
    fs::write(generations_dir.join("user notes/data"), b"keep data").unwrap();
    symlink("/missing-user-target", generations_dir.join("user-link")).unwrap();

    let outside_target = layout.path("outside-user-dir");
    fs::create_dir(&outside_target).unwrap();
    fs::write(outside_target.join("precious.txt"), b"keep").unwrap();
    symlink(
        &outside_target,
        generations_dir.join("g00000000000000000000000000000001-1"),
    )
    .unwrap();
    fs::create_dir(generations_dir.join("g00000000000000000000000000000002-1")).unwrap();
    fs::write(
        generations_dir.join("g00000000000000000000000000000002-1/notes.txt"),
        b"no receipt",
    )
    .unwrap();

    let mut installed = Vec::new();
    for index in 1..=5 {
        installed.push(install(
            &layout,
            &format!("{index}.0.0"),
            format!("payload-{index}").as_bytes(),
            &["demo"],
        ));
    }

    assert!(!generations_dir.join(&installed[0].generation).exists());
    assert!(!generations_dir.join(&installed[1].generation).exists());
    assert!(generations_dir.join(&installed[2].generation).is_dir());
    assert!(generations_dir.join(&installed[3].generation).is_dir());
    assert!(generations_dir.join(&installed[4].generation).is_dir());
    assert_eq!(
        fs::read(outside_target.join("precious.txt")).unwrap(),
        b"keep"
    );
    assert!(
        generations_dir
            .join("g00000000000000000000000000000001-1")
            .symlink_metadata()
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        fs::read(generations_dir.join("g00000000000000000000000000000002-1/notes.txt")).unwrap(),
        b"no receipt"
    );
    assert_eq!(
        fs::read(generations_dir.join("notes.txt")).unwrap(),
        b"keep"
    );
    assert_eq!(
        fs::read(generations_dir.join("user notes/data")).unwrap(),
        b"keep data"
    );
    assert_eq!(
        fs::read_link(generations_dir.join("user-link")).unwrap(),
        std::path::Path::new("/missing-user-target")
    );

    assert_eq!(
        lifecycle::rollback(&layout, "demo").unwrap().generation,
        installed[3].generation
    );
    assert_eq!(
        lifecycle::rollback(&layout, "demo").unwrap().generation,
        installed[2].generation
    );
    assert!(lifecycle::rollback(&layout, "demo").is_err());

    // Uninstall retains historical generations on disk.
    lifecycle::uninstall(&layout, "demo").unwrap();
    assert!(generations_dir.join(&installed[2].generation).is_dir());
    assert!(generations_dir.join(&installed[3].generation).is_dir());
    assert!(generations_dir.join(&installed[4].generation).is_dir());
}
