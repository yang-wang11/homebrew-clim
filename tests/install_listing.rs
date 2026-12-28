use std::{fs, process::Command};
use tempfile::tempdir;

fn run(root: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_clim"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn install_listing_works_before_initialization_without_creating_root() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("absent");
    let output = run(&root, &["install", "--list", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["tools"], serde_json::json!([]));
    assert!(!root.exists());
}

#[test]
fn install_listing_reports_registration_status_as_json_and_table_without_probes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("tools.yaml"),"schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: demo\n    runtime: /missing/python\n    commands: {demo: demo}\n").unwrap();
    let before = fs::read(root.join("tools.yaml")).unwrap();
    let output = run(&root, &["install", "--list", "demo", "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let row = &value["tools"][0];
    assert_eq!(row["id"], "demo");
    assert_eq!(row["installed"], false);
    assert!(row["installed_version"].is_null());
    assert_eq!(row["requested_version"], "latest");
    let table = run(&root, &["install", "--list"]);
    assert!(table.status.success());
    let text = String::from_utf8(table.stdout).unwrap();
    assert!(text.contains("INSTALLED") && text.contains("demo") && text.contains("registered"));
    assert!(text.contains("VERSION") && text.contains("no"));
    assert!(!text.starts_with('{'));
    assert_eq!(fs::read(root.join("tools.yaml")).unwrap(), before);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
}

#[test]
fn listing_rejects_install_all_and_unknown_id() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("absent");
    assert!(!run(&root, &["install", "--list", "--all"]).status.success());
    assert!(
        !run(&root, &["install", "--list", "unknown"])
            .status
            .success()
    );
    assert!(!root.exists());
}
