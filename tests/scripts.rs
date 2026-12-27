use clim::{
    artifact,
    config::{Config, Tool},
    lifecycle,
    network::Transport,
    storage::{Layout, write_yaml},
};
use std::{collections::BTreeMap, fs, process::Command};

struct Script(Vec<u8>);
impl Transport for Script {
    fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
        Ok(self.0.clone())
    }
}
fn root() -> (tempfile::TempDir, Layout) {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path().join("cli with ' spaces")).unwrap();
    layout.init().unwrap();
    (dir, layout)
}
fn config(script: &[u8], trusted: bool) -> Config {
    let tool: Tool = serde_json::from_value(serde_json::json!({
        "backend":"bash", "version":"latest", "commands":{"demo":"home/.local/bin/demo"},
        "source":{"kind":"script", "url":"https://example.org/install.sh",
          "sha256":artifact::digest(script), "trusted":trusted,
          "args":["{prefix}", "two words; not a command"],
          "env":{"DEMO_DATA":"{data}"}}
    }))
    .unwrap();
    Config {
        schema_version: 1,
        trusted_hosts: vec![],
        tools: BTreeMap::from([("demo".into(), tool)]),
    }
}
const INSTALLER: &[u8] = br#"#!/usr/bin/env bash
set -eu
[[ "${BASH_ENV-unset}" == unset ]]
[[ "$1" == "$CLIM_INSTALL_PREFIX" ]]
[[ "$2" == 'two words; not a command' ]]
mkdir -p "$HOME/.local/bin" "$DEMO_DATA"
printf installed > "$DEMO_DATA/settings"
cat > "$HOME/.local/bin/demo" <<'COMMAND'
#!/bin/sh
printf '%s:%s:%s' "$DEMO_DATA" "$1" "$2"
COMMAND
chmod +x "$HOME/.local/bin/demo"
"#;
fn prepare(layout: &Layout, cfg: &Config, bytes: &[u8]) -> anyhow::Result<lifecycle::Receipt> {
    write_yaml(&layout.path("tools.yaml"), cfg)?;
    let download = Script(bytes.to_vec());
    let plan = lifecycle::make_plan(layout, cfg, "demo", &download)?;
    lifecycle::prepare(layout, &plan, &download)
}
#[test]
fn verified_bash_installer_exports_commands_and_preserves_arguments() {
    let (_dir, l) = root();
    let cfg = config(INSTALLER, true);
    let receipt = prepare(&l, &cfg, INSTALLER).unwrap();
    lifecycle::activate(&l, receipt.clone()).unwrap();
    let result = Command::new(l.path("bin/demo"))
        .args(["two words", "tail"])
        .env("HOME", "/unused")
        .env("PATH", "/bin")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        format!("{}:two words:tail", l.path("data/demo").display())
    );
    assert_eq!(
        fs::read(l.path("data/demo/settings")).unwrap(),
        b"installed"
    );
    assert!(receipt.environment.is_none());
    assert!(receipt.installed_version.starts_with("script-"));
    assert!(
        l.path(&format!(
            "tools/demo/generations/{}/installer.sh",
            receipt.generation
        ))
        .is_file()
    );
}
#[test]
fn untrusted_bash_installer_is_not_executed() {
    let (_dir, l) = root();
    let cfg = config(INSTALLER, false);
    let error = prepare(&l, &cfg, INSTALLER).unwrap_err();
    assert!(format!("{error:#}").contains("explicit script authorization"));
    assert!(!l.path("data/demo").exists());
    assert!(!l.path("bin/demo").exists());
}
#[test]
fn script_digest_mismatch_prevents_execution() {
    let (_dir, l) = root();
    let cfg = config(INSTALLER, true);
    assert!(prepare(&l, &cfg, b"exit 0").is_err());
    assert!(!l.path("data/demo/settings").exists());
    assert!(lifecycle::current(&l, "demo").unwrap().is_none());
}
#[test]
fn failed_script_update_keeps_old_generation_active() {
    let (_dir, l) = root();
    let old = prepare(&l, &config(INSTALLER, true), INSTALLER).unwrap();
    lifecycle::activate(&l, old.clone()).unwrap();
    let failing = b"#!/bin/bash\nexit 9\n";
    assert!(prepare(&l, &config(failing, true), failing).is_err());
    assert_eq!(
        lifecycle::current(&l, "demo").unwrap().unwrap().generation,
        old.generation
    );
}
#[test]
fn script_cannot_export_a_command_outside_its_generation() {
    let (_dir, l) = root();
    let escape =
        b"#!/bin/bash\nmkdir -p \"$HOME/.local/bin\"\nln -s /bin/echo \"$HOME/.local/bin/demo\"\n";
    assert!(prepare(&l, &config(escape, true), escape).is_err());
    assert!(lifecycle::current(&l, "demo").unwrap().is_none());
}
#[test]
fn inspect_reports_bytes_and_hash_without_execution() {
    let result = clim::script::inspect(
        "https://example.org/install.sh?private=token",
        &Script(INSTALLER.to_vec()),
    )
    .unwrap();
    assert_eq!(result["sha256"], artifact::digest(INSTALLER));
    assert_eq!(result["script"], std::str::from_utf8(INSTALLER).unwrap());
    assert_eq!(result["url"], "https://example.org/install.sh");
    assert!(
        result["warning"]
            .as_str()
            .unwrap()
            .contains("not establish publisher identity")
    );
}

#[test]
fn receipt_and_rollback_reject_missing_or_changed_script_targets() {
    for mutation in ["missing", "changed", "external"] {
        let (_dir, l) = root();
        let cfg = config(INSTALLER, true);
        let old = prepare(&l, &cfg, INSTALLER).unwrap();
        lifecycle::activate(&l, old.clone()).unwrap();
        let new = prepare(&l, &cfg, INSTALLER).unwrap();
        lifecycle::activate(&l, new.clone()).unwrap();
        let target = l.path(&format!(
            "tools/demo/generations/{}/home/.local/bin/demo",
            old.generation
        ));
        match mutation {
            "missing" => fs::remove_file(&target).unwrap(),
            "changed" => fs::write(&target, b"#!/bin/sh\nexit 2\n").unwrap(),
            _ => {
                fs::remove_file(&target).unwrap();
                std::os::unix::fs::symlink("/bin/echo", &target).unwrap();
            }
        }
        assert!(
            old.verify(&l).is_err(),
            "{mutation} target must fail receipt verification"
        );
        assert!(lifecycle::rollback(&l, "demo").is_err());
        assert_eq!(
            lifecycle::current(&l, "demo").unwrap().unwrap().generation,
            new.generation
        );
    }
}

fn update(layout: &Layout, all: bool) -> serde_json::Value {
    clim::cli::run(&clim::cli::Cli {
        root: Some(layout.root.clone()),
        dry_run: false,
        json: true,
        command: clim::cli::Command::Update(clim::cli::Targets {
            id: (!all).then(|| "demo".into()),
            all,
        }),
    })
    .unwrap()
}
fn installed_offline_script(layout: &Layout) -> (Config, lifecycle::Receipt) {
    let mut cfg = config(INSTALLER, true);
    let clim::config::Source::Script { url, .. } =
        cfg.tools.get_mut("demo").unwrap().source.as_mut().unwrap()
    else {
        unreachable!()
    };
    *url = "https://127.0.0.1:9/install.sh".into();
    let receipt = prepare(layout, &cfg, INSTALLER).unwrap();
    lifecycle::activate(layout, receipt.clone()).unwrap();
    (cfg, receipt)
}
#[test]
fn unchanged_script_updates_verify_and_skip_without_downloading_or_execution() {
    let (_dir, layout) = root();
    let (_cfg, receipt) = installed_offline_script(&layout);
    fs::write(layout.path("data/demo/settings"), b"must remain unchanged").unwrap();
    for all in [false, true] {
        let value = update(&layout, all);
        assert_eq!(value["success"], true, "{value}");
        assert_eq!(value["results"][0]["status"], "up-to-date");
        assert_eq!(
            lifecycle::current(&layout, "demo")
                .unwrap()
                .unwrap()
                .generation,
            receipt.generation
        );
        assert_eq!(
            fs::read(layout.path("data/demo/settings")).unwrap(),
            b"must remain unchanged"
        );
    }
}
#[test]
fn unchanged_script_digest_does_not_hide_a_changed_installed_target() {
    let (_dir, layout) = root();
    let (_cfg, receipt) = installed_offline_script(&layout);
    fs::write(
        layout.path("tools/demo/current/home/.local/bin/demo"),
        b"#!/bin/sh\nexit 1\n",
    )
    .unwrap();
    let value = update(&layout, true);
    assert_eq!(value["success"], false);
    assert!(
        value["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("retained command target changed"),
        "{value}"
    );
    assert_eq!(
        lifecycle::current(&layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        receipt.generation
    );
}
#[test]
fn unchanged_script_digest_does_not_skip_revoked_authorization() {
    let (_dir, layout) = root();
    let (mut cfg, receipt) = installed_offline_script(&layout);
    let clim::config::Source::Script { trusted, .. } =
        cfg.tools.get_mut("demo").unwrap().source.as_mut().unwrap()
    else {
        unreachable!()
    };
    *trusted = false;
    write_yaml(&layout.path("tools.yaml"), &cfg).unwrap();
    let value = update(&layout, true);
    assert_eq!(value["success"], false);
    assert!(
        value["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("explicit script authorization"),
        "{value}"
    );
    assert_eq!(
        lifecycle::current(&layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        receipt.generation
    );
}
