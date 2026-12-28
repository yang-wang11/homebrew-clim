use clim::{
    backend,
    config::{Backend, Tool},
    environment::Identity,
    plan::Resolved,
    process,
};
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, time::Duration};
use tempfile::tempdir;

fn script(path: &std::path::Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn diagnostic_categories_never_reveal_child_output_or_accept_success_as_failure() {
    for (text, expected) in [
        (
            "error: No solution found when resolving dependencies",
            "dependency resolution failed",
        ),
        ("Failed to download package", "package download failed"),
        ("401 Unauthorized", "registry access rejected"),
        ("unrecognized arbitrary error", "failure cause unclassified"),
    ] {
        let tmp = tempdir().unwrap();
        let program = tmp.path().join("program");
        script(
            &program,
            &format!("printf '%s\\n' '{text}' 'fixture-private-secret' >&2; exit 1"),
        );
        let error = process::execute(
            &program,
            &[],
            tmp.path(),
            &BTreeMap::new(),
            Duration::from_secs(3),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains(expected));
        assert!(!format!("{error:?}").contains("fixture-private-secret"));
        assert!(error.downcast_ref::<process::ProgramFailure>().is_some());
        script(
            &program,
            "echo 'No compatible wheel' >&2; echo success; exit 0",
        );
        assert_eq!(
            process::execute(
                &program,
                &[],
                tmp.path(),
                &BTreeMap::new(),
                Duration::from_secs(3)
            )
            .unwrap()
            .trim(),
            "success"
        );
    }
}

#[test]
fn wheel_failure_exposes_only_static_diagnostic_and_selected_python() {
    let tmp = tempdir().unwrap();
    let manager = tmp.path().join("uv");
    let python = tmp.path().join("python");
    script(&python, "echo 'Python 3.15.1'");
    script(
        &manager,
        "if [ \"${1:-}\" = --version ]; then echo 'uv 0.14.0'; exit 0; fi\nprintf '%s\\n' 'error: No solution found when resolving dependencies' 'tree-sitter has no usable wheels; --no-build' 'password=fixture-private-secret https://user:fixture-private-secret@example.org' >&2\nexit 1",
    );
    let runtime = Identity::capture("python", &python, None, false).unwrap();
    let manager = Identity::capture("uv", &manager, Some(&runtime), false).unwrap();
    let tool = Tool {
        backend: Backend::Uv,
        version: "latest".into(),
        package: Some("graphifyy".into()),
        runtime: None,
        source: None,
        commands: BTreeMap::from([("graphify".into(), "graphify".into())]),
        allow_builds: vec![],
    };
    let resolved = Resolved {
        version: "0.9.134".into(),
        url: None,
        sha256: None,
        format: None,
        integrity: None,
    };
    let generation = tmp.path().join("generation");
    fs::create_dir(&generation).unwrap();
    let error = backend::install(&tool, &resolved, &manager, &runtime, &generation).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("Python 3.15.1"), "{message}");
    assert!(
        message.contains("compatible wheels unavailable"),
        "{message}"
    );
    assert!(message.contains("runtime"), "{message}");
    assert!(
        !message.contains("fixture-private-secret")
            && !message.contains("example.org")
            && !message.contains("tree-sitter"),
        "{message}"
    );
}

#[test]
fn unknown_subprocess_failure_keeps_stdout_and_stderr_hidden() {
    let tmp = tempdir().unwrap();
    let program = tmp.path().join("program");
    script(
        &program,
        "echo stdout-fixture-secret; echo stderr-fixture-secret >&2; exit 7",
    );
    let error = process::execute(
        &program,
        &[],
        tmp.path(),
        &BTreeMap::new(),
        Duration::from_secs(3),
    )
    .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("output omitted to protect credentials"));
    assert!(!message.contains("fixture-secret"));
}

#[test]
fn python_requirement_failure_is_classified_without_echoing_metadata() {
    let tmp = tempdir().unwrap();
    let program = tmp.path().join("uv");
    script(
        &program,
        "echo 'error: package requires Python <3.15; token=fixture-private-secret' >&2; exit 1",
    );
    let message = format!(
        "{:#}",
        process::execute(
            &program,
            &[],
            tmp.path(),
            &BTreeMap::new(),
            Duration::from_secs(3)
        )
        .unwrap_err()
    );
    assert!(
        message.contains("Python requirement incompatible"),
        "{message}"
    );
    assert!(!message.contains("fixture-private-secret") && !message.contains("<3.15"));
}

#[test]
fn pnpm_12_diagnostics_distinguish_node_requirements_from_manager_requirements() {
    for (diagnostic, expected) in [
        (
            "Error: ERR_PNPM_UNSUPPORTED_ENGINE\n\n  × installing dependencies\n  ╰─▶ Unsupported engine for engine-fixture@file:../dep: wanted: {\"node\":\"<1\"} (current: {\"node\":\"26.15.1\"})\n",
            process::FailureCategory::NodeRequirement,
        ),
        (
            "ERR_PNPM_UNSUPPORTED_ENGINE\nUnsupported engine for engine-fixture@file:../dep:\nwanted: {\"node\":\"<1\"} (current: {\"node\":\"26.15.1\"})",
            process::FailureCategory::NodeRequirement,
        ),
        (
            "ERR_PNPM_UNSUPPORTED_ENGINE\nUnsupported engine for demo:\nwanted: {\"pnpm\":\"<1\"} (current: {\"pnpm\":\"12.31.0\",\"node\":\"26.15.1\"})",
            process::FailureCategory::Unknown,
        ),
        (
            "ERR_PNPM_UNSUPPORTED_ENGINE\nUnsupported engine for demo:\nwanted: {\"node\":\"<1\",\"pnpm\":\"<1\"} (current: {\"node\":\"26.15.1\",\"pnpm\":\"12.31.0\"})",
            process::FailureCategory::Unknown,
        ),
        (
            "ERR_PNPM_UNSUPPORTED_ENGINE\nUnsupported engine for demo:\nwanted: malformed-node (current: malformed-node)",
            process::FailureCategory::Unknown,
        ),
    ] {
        let tmp = tempdir().unwrap();
        let program = tmp.path().join("pnpm");
        script(
            &program,
            &format!("printf '%s\\n' '{diagnostic}' 'fixture-private-secret' >&2; exit 1"),
        );
        let error = process::execute(
            &program,
            &[],
            tmp.path(),
            &BTreeMap::new(),
            Duration::from_secs(3),
        )
        .unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<process::ProgramFailure>()
                .unwrap()
                .category,
            expected
        );
        assert!(!format!("{error:?}").contains("fixture-private-secret"));
    }
}

#[test]
fn stdout_engine_errors_are_classified_without_overriding_non_retryable_stderr() {
    let diagnostic = "ERR_PNPM_UNSUPPORTED_ENGINE Your Node version is incompatible";
    for (stderr, expected) in [
        ("", process::FailureCategory::NodeRequirement),
        (
            "Failed to download a package",
            process::FailureCategory::Network,
        ),
        ("403 Forbidden", process::FailureCategory::Authentication),
        (
            "ERR_PNPM_UNSUPPORTED_ENGINE Your pnpm version is incompatible",
            process::FailureCategory::Unknown,
        ),
        (
            "ERR_PNPM_UNSUPPORTED_ENGINE\nUnsupported engine for demo:\nwanted: {\"pnpm\":\"<1\"} (current: {\"pnpm\":\"12.31.0\"})",
            process::FailureCategory::Unknown,
        ),
    ] {
        let tmp = tempdir().unwrap();
        let program = tmp.path().join("pnpm");
        script(
            &program,
            &format!(
                "printf '%s\\n' '{diagnostic}' 'stdout-fixture-private-secret'; printf '%s\\n' '{stderr}' 'stderr-fixture-private-secret' >&2; exit 1"
            ),
        );
        let error = process::execute(
            &program,
            &[],
            tmp.path(),
            &BTreeMap::new(),
            Duration::from_secs(3),
        )
        .unwrap_err();
        assert_eq!(
            error
                .downcast_ref::<process::ProgramFailure>()
                .unwrap()
                .category,
            expected
        );
        assert!(!format!("{error:?}").contains("fixture-private-secret"));
    }
}
