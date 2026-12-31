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

fn success(output: Output) -> (String, String) {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn list_and_status_render_human_readable_default_output_while_preserving_json() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary", "--json"]));

    let (status_text, status_err) = success(run(&root, &["status", "--verify"]));
    assert!(
        !status_text.trim_start().starts_with('{'),
        "status default output should be human-readable, got: {status_text}"
    );
    assert!(status_text.contains(&root.join("tools.yaml").display().to_string()));
    assert!(status_text.contains("Initialized:"));
    assert!(status_text.contains("Backends:"));
    assert!(status_text.contains("Healthy:"));
    assert!(status_err.is_empty());

    let (status_json_text, _) = success(run(&root, &["status", "--verify", "--json"]));
    let status_json: serde_json::Value = serde_json::from_str(&status_json_text).unwrap();
    assert_eq!(status_json["initialized"], true);
    assert!(status_json["issues"].is_array());

    let hash = clim::artifact::digest(b"#!/bin/sh\necho hi\n");
    success(run(
        &root,
        &[
            "register",
            "demo",
            "--backend",
            "binary",
            "--url",
            "https://example.com/demo?token=secret",
            "--sha256",
            &hash,
            "--command",
            "demo=artifact",
            "--json",
        ],
    ));

    let (list_text, _) = success(run(&root, &["list"]));
    assert!(
        !list_text.trim_start().starts_with('{'),
        "list default output should be a table, got: {list_text}"
    );
    assert!(list_text.contains("ID"));
    assert!(list_text.contains("BACKEND"));
    assert!(list_text.contains("demo"));
    assert!(list_text.contains("registered"));

    let (list_json_text, _) = success(run(&root, &["list", "--json"]));
    let list_json: serde_json::Value = serde_json::from_str(&list_json_text).unwrap();
    assert_eq!(list_json["tools"][0]["id"], "demo");

    let (detail_text, _) = success(run(&root, &["list", "demo"]));
    assert!(
        !detail_text.trim_start().starts_with('{'),
        "list <id> default output should be human-readable, got: {detail_text}"
    );
    assert!(detail_text.contains("demo"));
    assert!(detail_text.contains("binary"));
    assert!(detail_text.contains("Source: url https://example.com/demo"));
    assert!(!detail_text.contains("token=secret"));
    assert!(detail_text.contains("artifact"));

    let (detail_json_text, _) = success(run(&root, &["list", "demo", "--json"]));
    let detail_json: serde_json::Value = serde_json::from_str(&detail_json_text).unwrap();
    assert_eq!(detail_json["id"], "demo");
}

#[test]
fn install_and_update_emit_human_summary_and_stderr_progress_but_keep_json_quiet() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary", "--json"]));

    let hash = clim::artifact::digest(b"#!/bin/sh\necho hi\n");
    success(run(
        &root,
        &[
            "register",
            "demo",
            "--backend",
            "binary",
            "--version",
            "1.0.0",
            "--url",
            "https://example.com/demo",
            "--sha256",
            &hash,
            "--command",
            "demo=artifact",
            "--json",
        ],
    ));

    let (plan_text, plan_err) = success(run(&root, &["install", "demo", "--dry-run"]));
    assert!(
        !plan_text.trim_start().starts_with('{'),
        "install default output should be human-readable, got: {plan_text}"
    );
    assert!(plan_text.contains("demo"));
    assert!(plan_text.contains("planned"));
    assert!(
        plan_err.contains("demo") && plan_err.contains("planned"),
        "expected progress line on stderr, got: {plan_err:?}"
    );

    let (plan_json_text, plan_json_err) =
        success(run(&root, &["install", "demo", "--dry-run", "--json"]));
    let plan_json: serde_json::Value = serde_json::from_str(&plan_json_text).unwrap();
    assert_eq!(plan_json["success"], true);
    assert_eq!(plan_json["results"][0]["status"], "planned");
    assert!(
        plan_json_err.is_empty(),
        "expected empty stderr in --json mode, got: {plan_json_err:?}"
    );

    let (update_text, update_err) = success(run(&root, &["update", "demo"]));
    assert!(!update_text.trim_start().starts_with('{'));
    assert!(update_text.contains("demo"));
    assert!(update_text.contains("not-installed"));
    assert!(update_err.contains("demo"));

    let (update_json_text, update_json_err) = success(run(&root, &["update", "demo", "--json"]));
    let update_json: serde_json::Value = serde_json::from_str(&update_json_text).unwrap();
    assert_eq!(update_json["results"][0]["status"], "not-installed");
    assert!(update_json_err.is_empty());

    // Keep root clean of stray files.
    assert!(fs::metadata(root.join("tools.yaml")).is_ok());
}
