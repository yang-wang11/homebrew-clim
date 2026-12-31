use clim::config::{
    Backend, BuildPermission, Config, Format, RuntimePolicy, RuntimeSelection, RuntimeStrategy,
    Source,
};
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
fn register_update_modifies_runtime_version_and_preserves_other_fields() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary"]));
    success(run(
        &root,
        &[
            "register",
            "demo",
            "--backend",
            "pnpm",
            "--package",
            "@scope/demo",
            "--command",
            "demo=demo-bin",
            "--runtime",
            "/existing/node22",
        ],
    ));

    // Seed allow_builds in tools.yaml to ensure --update preserves build permissions.
    let mut config = Config::load(&root.join("tools.yaml")).unwrap();
    config
        .tools
        .get_mut("demo")
        .unwrap()
        .allow_builds
        .push(BuildPermission {
            package: "esbuild".into(),
            version: "0.24.0".into(),
        });
    clim::storage::write_yaml(&root.join("tools.yaml"), &config).unwrap();

    // Switch to latest-compatible without repeating --backend, --package, or --command.
    let out: serde_json::Value = serde_json::from_str(&success(run(
        &root,
        &[
            "register",
            "demo",
            "--update",
            "--runtime-policy",
            "latest-compatible",
            "--json",
        ],
    )))
    .unwrap();
    assert_eq!(out["updated"], true);
    assert_eq!(out["runtime"]["policy"], "latest-compatible");

    let config = Config::load(&root.join("tools.yaml")).unwrap();
    let tool = &config.tools["demo"];
    assert_eq!(tool.backend, Backend::Pnpm);
    assert_eq!(tool.package.as_deref(), Some("@scope/demo"));
    assert_eq!(tool.version, "latest");
    assert_eq!(
        tool.commands.get("demo").map(String::as_str),
        Some("demo-bin")
    );
    assert!(tool.runtime.as_ref().and_then(|r| r.policy()).is_some());
    assert_eq!(tool.allow_builds.len(), 1);
    assert_eq!(tool.allow_builds[0].package, "esbuild");

    // Pin version in place without losing runtime policy.
    success(run(
        &root,
        &["register", "demo", "--update", "--version", "1.2.3"],
    ));
    let config = Config::load(&root.join("tools.yaml")).unwrap();
    let tool = &config.tools["demo"];
    assert_eq!(tool.version, "1.2.3");
    assert!(tool.runtime.as_ref().and_then(|r| r.policy()).is_some());

    // Dry-run update must not modify tools.yaml.
    let before = fs::read(root.join("tools.yaml")).unwrap();
    success(run(
        &root,
        &[
            "register",
            "demo",
            "--update",
            "--version",
            "latest",
            "--dry-run",
        ],
    ));
    assert_eq!(fs::read(root.join("tools.yaml")).unwrap(), before);

    // Clear runtime override back to backend default while keeping version pin.
    success(run(
        &root,
        &["register", "demo", "--update", "--clear-runtime"],
    ));
    let config = Config::load(&root.join("tools.yaml")).unwrap();
    let tool = &config.tools["demo"];
    assert!(tool.runtime.is_none());
    assert_eq!(tool.version, "1.2.3");
    assert_eq!(tool.allow_builds.len(), 1);
}

#[test]
fn register_update_rejects_missing_tool_backend_change_noop_and_invalid_flags() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary"]));

    // Missing tool cannot be updated.
    assert!(
        !run(
            &root,
            &["register", "missing", "--update", "--version", "1.0.0"]
        )
        .status
        .success()
    );

    success(run(&root, &["register", "demo", "--backend", "uv"]));
    success(run(
        &root,
        &[
            "register",
            "bin-tool",
            "--backend",
            "binary",
            "--url",
            "https://example.org/bin-tool",
            "--sha256",
            &"a".repeat(64),
            "--command",
            "bin-tool=artifact",
        ],
    ));

    // Duplicate registration without --update still fails.
    assert!(
        !run(&root, &["register", "demo", "--backend", "uv"])
            .status
            .success()
    );
    // No-op update fails.
    assert!(
        !run(&root, &["register", "demo", "--update"])
            .status
            .success()
    );
    // Backend change fails.
    assert!(
        !run(
            &root,
            &[
                "register",
                "demo",
                "--update",
                "--backend",
                "pnpm",
                "--version",
                "2.0.0",
            ],
        )
        .status
        .success()
    );
    // Matching --backend is allowed with a real change.
    success(run(
        &root,
        &[
            "register",
            "demo",
            "--update",
            "--backend",
            "uv",
            "--version",
            "2.0.0",
        ],
    ));
    assert_eq!(
        Config::load(&root.join("tools.yaml")).unwrap().tools["demo"].version,
        "2.0.0"
    );

    // Invalid --clear-runtime combinations fail.
    assert!(
        !run(
            &root,
            &["register", "demo", "--backend", "uv", "--clear-runtime"]
        )
        .status
        .success()
    );
    assert!(
        !run(
            &root,
            &[
                "register",
                "demo",
                "--update",
                "--clear-runtime",
                "--runtime",
                "/existing/python",
            ],
        )
        .status
        .success()
    );
    assert!(
        !run(
            &root,
            &[
                "register",
                "demo",
                "--update",
                "--clear-runtime",
                "--runtime-policy",
                "latest-compatible",
            ],
        )
        .status
        .success()
    );
    assert!(
        !run(
            &root,
            &["register", "bin-tool", "--update", "--clear-runtime"]
        )
        .status
        .success()
    );
}

#[test]
fn register_update_resets_bash_script_trust_when_url_or_digest_changes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary"]));

    let sha1 = "1".repeat(64);
    let sha2 = "2".repeat(64);
    let sha3 = "3".repeat(64);
    success(run(
        &root,
        &[
            "register",
            "script-tool",
            "--backend",
            "bash",
            "--url",
            "https://example.org/install.sh",
            "--sha256",
            &sha1,
            "--allow-script",
            "--command",
            "script-tool=payload/bin/script-tool",
        ],
    ));

    let read_script = || match Config::load(&root.join("tools.yaml")).unwrap().tools["script-tool"]
        .source
        .clone()
        .unwrap()
    {
        Source::Script {
            url,
            sha256,
            trusted,
            ..
        } => (url, sha256, trusted),
        other => panic!("unexpected source: {other:?}"),
    };
    assert_eq!(
        read_script(),
        ("https://example.org/install.sh".into(), sha1, true)
    );

    // Changing digest without --allow-script must revoke prior trust.
    success(run(
        &root,
        &["register", "script-tool", "--update", "--sha256", &sha2],
    ));
    assert_eq!(
        read_script(),
        ("https://example.org/install.sh".into(), sha2.clone(), false)
    );

    // Explicitly re-authorizing with --allow-script restores trust.
    success(run(
        &root,
        &["register", "script-tool", "--update", "--allow-script"],
    ));
    assert_eq!(
        read_script(),
        ("https://example.org/install.sh".into(), sha2, true)
    );

    // Changing URL without --allow-script must also revoke prior trust.
    success(run(
        &root,
        &[
            "register",
            "script-tool",
            "--update",
            "--url",
            "https://example.org/install-v2.sh",
            "--sha256",
            &sha3,
        ],
    ));
    assert_eq!(
        read_script(),
        ("https://example.org/install-v2.sh".into(), sha3, false)
    );
}

#[test]
fn register_update_preserves_omitted_source_subfields_and_runtime_candidates() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary"]));

    let sha1 = "1".repeat(64);
    let sha2 = "2".repeat(64);

    // Binary Source::Url with tar-gz keeps format when --url is updated without --format.
    success(run(
        &root,
        &[
            "register",
            "archive-tool",
            "--backend",
            "binary",
            "--url",
            "https://example.org/tool-v1.tar.gz",
            "--sha256",
            &sha1,
            "--format",
            "tar-gz",
            "--command",
            "archive-tool=bin/tool",
        ],
    ));
    success(run(
        &root,
        &[
            "register",
            "archive-tool",
            "--update",
            "--url",
            "https://example.org/tool-v2.tar.gz",
            "--sha256",
            &sha2,
        ],
    ));
    match Config::load(&root.join("tools.yaml")).unwrap().tools["archive-tool"]
        .source
        .as_ref()
        .unwrap()
    {
        Source::Url {
            url,
            sha256,
            format,
        } => {
            assert_eq!(url, "https://example.org/tool-v2.tar.gz");
            assert_eq!(sha256, &sha2);
            assert_eq!(*format, Format::TarGz);
        }
        other => panic!("unexpected source: {other:?}"),
    }

    // Bash Source::Script keeps args and env when --url changes, while resetting trust.
    success(run(
        &root,
        &[
            "register",
            "bash-tool",
            "--backend",
            "bash",
            "--url",
            "https://example.org/v1.sh",
            "--sha256",
            &sha1,
            "--allow-script",
            "--script-arg=--quiet",
            "--script-env",
            "MODE=fast",
            "--command",
            "bash-tool=payload/bin/bash-tool",
        ],
    ));
    success(run(
        &root,
        &[
            "register",
            "bash-tool",
            "--update",
            "--url",
            "https://example.org/v2.sh",
            "--sha256",
            &sha2,
        ],
    ));
    match Config::load(&root.join("tools.yaml")).unwrap().tools["bash-tool"]
        .source
        .as_ref()
        .unwrap()
    {
        Source::Script {
            url,
            sha256,
            trusted,
            args,
            env,
        } => {
            assert_eq!(url, "https://example.org/v2.sh");
            assert_eq!(sha256, &sha2);
            assert!(!trusted);
            assert_eq!(args, &vec!["--quiet".to_string()]);
            assert_eq!(env.get("MODE").map(String::as_str), Some("fast"));
        }
        other => panic!("unexpected source: {other:?}"),
    }

    // Binary Source::GithubRelease keeps asset_template on --repo change, drops old sha256.
    success(run(
        &root,
        &[
            "register",
            "gh-tool",
            "--backend",
            "binary",
            "--repo",
            "org/old-repo",
            "--asset-template",
            "tool-{version}.tar.gz",
            "--sha256",
            &sha1,
            "--command",
            "gh-tool=bin/tool",
        ],
    ));
    success(run(
        &root,
        &["register", "gh-tool", "--update", "--repo", "org/new-repo"],
    ));
    match Config::load(&root.join("tools.yaml")).unwrap().tools["gh-tool"]
        .source
        .as_ref()
        .unwrap()
    {
        Source::GithubRelease {
            repo,
            asset_template,
            sha256,
        } => {
            assert_eq!(repo, "org/new-repo");
            assert_eq!(asset_template, "tool-{version}.tar.gz");
            assert!(sha256.is_none());
        }
        other => panic!("unexpected source: {other:?}"),
    }

    // Updating an unrelated field preserves explicit runtime policy candidates.
    success(run(&root, &["register", "py-tool", "--backend", "uv"]));
    let mut config = Config::load(&root.join("tools.yaml")).unwrap();
    config.tools.get_mut("py-tool").unwrap().runtime =
        Some(RuntimeSelection::Policy(RuntimePolicy {
            policy: RuntimeStrategy::LatestCompatible,
            candidates: Some(vec!["/existing/python3.13".into()]),
        }));
    clim::storage::write_yaml(&root.join("tools.yaml"), &config).unwrap();
    success(run(
        &root,
        &["register", "py-tool", "--update", "--version", "2.0.0"],
    ));
    let config = Config::load(&root.join("tools.yaml")).unwrap();
    let policy = config.tools["py-tool"]
        .runtime
        .as_ref()
        .and_then(|r| r.policy())
        .unwrap();
    assert_eq!(
        policy.candidates.as_deref(),
        Some(&[std::path::PathBuf::from("/existing/python3.13")][..])
    );
}

#[test]
fn register_rejects_unused_format_and_asset_template_flags() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    success(run(&root, &["setup", "binary"]));
    let sha = "a".repeat(64);
    for args in [
        vec!["register", "a", "--backend", "uv", "--format", "tar-gz"],
        vec![
            "register",
            "b",
            "--backend",
            "binary",
            "--url",
            "https://example.org/b",
            "--sha256",
            &sha,
            "--asset-template",
            "b.tar.gz",
            "--command",
            "b=artifact",
        ],
        vec![
            "register",
            "c",
            "--backend",
            "binary",
            "--metadata",
            "https://example.org/meta.json",
            "--format",
            "tar-gz",
            "--command",
            "c=artifact",
        ],
        vec![
            "register",
            "d",
            "--backend",
            "binary",
            "--repo",
            "org/d",
            "--asset-template",
            "d.tar.gz",
            "--format",
            "tar-gz",
            "--command",
            "d=artifact",
        ],
    ] {
        assert!(
            !run(&root, &args).status.success(),
            "unexpectedly accepted unused source flag: {args:?}"
        );
    }
}
