use clim::environment::{Environments, Identity};
use clim::{config::Backend, storage::Layout};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};
use tempfile::tempdir;

fn program(path: &Path, version: &str) {
    fs::write(path, format!("#!/bin/sh\nprintf '%s\\n' '{version}'\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn setup_from_path(
    backend: Backend,
    runtime_name: &str,
    runtime_version: &str,
    manager_version: &str,
) {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("cli");
    let programs = tmp.path().join("programs");
    fs::create_dir(&programs).unwrap();
    let name = match backend {
        Backend::Uv => "uv",
        Backend::Pnpm => "pnpm",
        _ => unreachable!(),
    };
    program(&programs.join(runtime_name), runtime_version);
    program(&programs.join(name), manager_version);
    let initialized = Command::new(env!("CARGO_BIN_EXE_clim"))
        .arg("--root")
        .arg(&root)
        .args(["setup", "binary"])
        .output()
        .unwrap();
    assert!(
        initialized.status.success(),
        "{}",
        String::from_utf8_lossy(&initialized.stderr)
    );
    let output = Command::new(env!("CARGO_BIN_EXE_clim"))
        .arg("--root")
        .arg(&root)
        .args(["setup", name, "--json"])
        .arg("--manager")
        .arg(programs.join(name))
        .env("PATH", format!("{}:/usr/bin:/bin", programs.display()))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let layout = Layout::new(root).unwrap();
    let environment = Environments::load(&layout).unwrap().get(backend).unwrap();
    assert_eq!(
        environment.runtime.path,
        programs.join(runtime_name).canonicalize().unwrap()
    );
    assert_eq!(
        environment.manager.path,
        programs.join(name).canonicalize().unwrap()
    );
    assert!(!environment.runtime.managed);
    assert!(!environment.manager.managed);
    assert!(fs::read_dir(layout.path("tools")).unwrap().next().is_none());
}

#[test]
fn setup_uv_accepts_python_3_15_from_path_and_persists_a_verifiable_environment() {
    setup_from_path(Backend::Uv, "python3", "Python 3.15.3", "uv 0.14.0");
}

#[test]
fn setup_pnpm_accepts_node_26_and_pnpm_12_from_path() {
    setup_from_path(Backend::Pnpm, "node", "v26.15.1", "12.30.1");
}

#[test]
fn manager_checks_still_reject_unsupported_adapters_and_prereleases() {
    let tmp = tempdir().unwrap();
    let path = tmp.path().join("program");
    for (kind, version) in [
        ("pnpm", "10.18.0"),
        ("pnpm", "11.0.0"),
        ("pnpm", "12.22.0"),
        ("pnpm", "13.0.0"),
        ("pnpm", "12.30.1-rc.1"),
    ] {
        program(&path, version);
        assert!(
            Identity::capture(kind, &path, None, false).is_err(),
            "{kind} {version} must be rejected"
        );
    }
}

#[test]
fn runtime_versions_are_not_subject_to_a_release_whitelist() {
    for version in ["Python 3.10.9", "Python 3.16.0", "Python 4.0.0"] {
        setup_from_path(Backend::Uv, "python3", version, "uv 0.14.0");
    }
    for version in ["v25.0.0", "v28.0.0", "v42.7.1"] {
        setup_from_path(Backend::Pnpm, "node", version, "12.30.1");
    }
}

#[test]
fn runtime_prereleases_are_delegated_to_the_package_manager() {
    setup_from_path(Backend::Uv, "python3", "Python 3.16.0rc2", "uv 0.14.0");
    setup_from_path(Backend::Pnpm, "node", "v29.0.0-rc.1", "12.30.1");
}

#[test]
fn planning_refreshes_external_runtime_aliases_without_rewriting_state() {
    for (backend, kind, executable, before, after, manager_version) in [
        (
            Backend::Uv,
            "python",
            "python3",
            "Python 3.15.3",
            "Python 3.16.0",
            "uv 0.14.0",
        ),
        (
            Backend::Pnpm,
            "node",
            "node",
            "v26.15.1",
            "v28.0.0",
            "12.30.1",
        ),
    ] {
        let tmp = tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        let old = tmp.path().join("old-runtime");
        let new = tmp.path().join("new-runtime");
        let alias = tmp.path().join(executable);
        let manager_name = if backend == Backend::Uv { "uv" } else { "pnpm" };
        let manager = tmp.path().join(manager_name);
        program(&old, before);
        program(&new, after);
        program(&manager, manager_version);
        std::os::unix::fs::symlink(&old, &alias).unwrap();
        let setup = Command::new(env!("CARGO_BIN_EXE_clim"))
            .arg("--root")
            .arg(&layout.root)
            .args(["setup", manager_name, "--json"])
            .arg("--manager")
            .arg(&manager)
            .env("PATH", format!("{}:/usr/bin:/bin", tmp.path().display()))
            .output()
            .unwrap();
        assert!(
            setup.status.success(),
            "{}",
            String::from_utf8_lossy(&setup.stdout)
        );
        let stored = fs::read(layout.path("environments.yaml")).unwrap();
        let environments = Environments::load(&layout).unwrap();
        let previous = environments.get(backend).unwrap();
        fs::remove_file(&alias).unwrap();
        std::os::unix::fs::symlink(&new, &alias).unwrap();
        fs::remove_file(&old).unwrap();
        let refreshed = environments.get(backend).unwrap();
        assert_eq!(refreshed.runtime.kind, kind);
        assert_eq!(refreshed.runtime.path, new.canonicalize().unwrap());
        assert_eq!(
            refreshed.runtime.version,
            after.trim_start_matches("Python ").trim_start_matches('v')
        );
        assert_ne!(refreshed.runtime.sha256, previous.runtime.sha256);
        refreshed.verify(backend).unwrap();
        assert!(
            previous.runtime.verify().is_err(),
            "old receipts must still validate their own runtime snapshot"
        );
        assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), stored);
    }
}

#[test]
fn externally_updated_programs_are_recaptured_but_managed_copies_are_not() {
    let tmp = tempdir().unwrap();
    let runtime_path = tmp.path().join("python3");
    let manager_path = tmp.path().join("uv");
    program(&runtime_path, "Python 3.15.3");
    program(&manager_path, "uv 0.14.0");
    let runtime = Identity::capture("python", &runtime_path, None, false).unwrap();
    let manager = Identity::capture("uv", &manager_path, Some(&runtime), false).unwrap();
    let mut environments = Environments {
        uv: Some(clim::environment::Environment { manager, runtime }),
        pnpm: None,
        ..Environments::default()
    };
    program(&runtime_path, "Python 3.16.0");
    program(&manager_path, "uv 0.14.1");
    let updated = environments.get(Backend::Uv).unwrap();
    assert_eq!(updated.runtime.version, "3.16.0");
    assert_eq!(updated.manager.version, "0.14.1");
    environments.uv = Some(updated);
    environments.uv.as_mut().unwrap().runtime.managed = true;
    program(&runtime_path, "Python 3.17.0");
    assert!(
        environments.get(Backend::Uv).is_err(),
        "managed runtime integrity must not be bypassed"
    );
}
