use clim::{
    config::{Backend, Config},
    environment, lifecycle,
    network::Transport,
    storage::{Layout, write_yaml},
};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};
use tempfile::{TempDir, tempdir};
fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}
struct Metadata;
impl Transport for Metadata {
    fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
        Ok(br#"{"info":{"version":"1.2.3"},"version":"1.2.3","dist":{"integrity":"sha512-fixture"}}"#.to_vec())
    }
}
struct Fixture {
    tmp: TempDir,
    layout: Layout,
    config: Config,
    high: PathBuf,
    low: PathBuf,
    manager: PathBuf,
}
impl Fixture {
    fn new(backend: Backend, failure: &str) -> Self {
        let tmp = tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        let high = tmp.path().join("high");
        let low = tmp.path().join("low");
        let manager = tmp.path().join("manager");
        let (name, high_version, low_version, manager_version) = if backend == Backend::Uv {
            ("uv", "Python 3.15.1", "Python 3.13.1", "uv 0.14.0")
        } else {
            ("pnpm", "v26.1.0", "v22.1.0", "10.19.0")
        };
        script(&high, &format!("echo '{high_version}'"));
        script(&low, &format!("echo '{low_version}'"));
        script(
            &manager,
            &format!("if [ \"${{1:-}}\" = --version ]; then echo '{manager_version}'; exit 0; fi"),
        );
        environment::setup(&layout, backend, Some(&manager), Some(&high), false).unwrap();
        let yaml = format!(
            "schema_version: 1\ntools:\n  demo:\n    backend: {name}\n    package: demo\n    runtime: {{policy: latest-compatible, candidates: [{}, {}]}}\n    commands: {{demo: demo}}\n",
            low.display(),
            high.display()
        );
        let config: Config = yaml_serde::from_str(&yaml).unwrap();
        config.validate().unwrap();
        write_yaml(&layout.path("tools.yaml"), &config).unwrap();
        let fixture = Self {
            tmp,
            layout,
            config,
            high,
            low,
            manager,
        };
        fixture.installer(backend, failure);
        fixture
    }
    fn installer(&self, backend: Backend, failure: &str) {
        let log = self.tmp.path().join("attempts");
        let body = if backend == Backend::Uv {
            format!(
                "if [ \"${{1:-}}\" = --version ]; then echo 'uv 0.14.0'; exit 0; fi\ncase \" $* \" in *' --no-build '*) ;; *) exit 8;; esac\ntest \"$UV_PYTHON_DOWNLOADS\" = never || exit 9\ncase \" $* \" in *' {} '*) echo high >> '{}'; {};; *) echo low >> '{}';; esac\nmkdir -p \"$UV_TOOL_BIN_DIR\" \"$UV_TOOL_DIR/demo/lib/python3.13/site-packages/demo-1.2.3.dist-info\"\nprintf 'Name: demo\\nVersion: 1.2.3\\n' > \"$UV_TOOL_DIR/demo/lib/python3.13/site-packages/demo-1.2.3.dist-info/METADATA\"\nprintf '#!/bin/sh\\nexit 0\\n' > \"$UV_TOOL_BIN_DIR/demo\"\nchmod +x \"$UV_TOOL_BIN_DIR/demo\"",
                fs::canonicalize(&self.high).unwrap().display(),
                log.display(),
                failure,
                log.display()
            )
        } else {
            format!(
                "if [ \"${{1:-}}\" = --version ]; then echo '10.19.0'; exit 0; fi\ncase \" $* \" in *' --engine-strict '* ) ;; *) exit 8;; esac\nversion=$(node --version)\nif [ \"$version\" = v26.1.0 ]; then echo high >> '{}'; {}; else echo low >> '{}'; fi\nmkdir -p node_modules/demo node_modules/.bin\nprintf '{{\"version\":\"1.2.3\"}}' > node_modules/demo/package.json\nprintf 'packages:\\n  demo@1.2.3:\\n    resolution: {{integrity: sha512-fixture}}\\n' > pnpm-lock.yaml\nprintf '#!/bin/sh\\nexit 0\\n' > node_modules/.bin/demo\nchmod +x node_modules/.bin/demo",
                log.display(),
                failure,
                log.display()
            )
        };
        script(&self.manager, &body);
    }
    fn plan(&self) -> lifecycle::InstallPlan {
        lifecycle::make_plan(&self.layout, &self.config, "demo", &Metadata).unwrap()
    }
    fn attempts(&self) -> String {
        fs::read_to_string(self.tmp.path().join("attempts")).unwrap_or_default()
    }
}
#[test]
fn auto_python_selects_compatible_lower_runtime_and_records_actual_inputs() {
    let fixture = Fixture::new(
        Backend::Uv,
        "echo 'no usable wheels --no-build token=fixture-private-secret' >&2; exit 1",
    );
    let state = fs::read(fixture.layout.path("environments.yaml")).unwrap();
    let config = fs::read(fixture.layout.path("tools.yaml")).unwrap();
    let plan = fixture.plan();
    assert_eq!(plan.environment.as_ref().unwrap().runtime.version, "3.15.1");
    assert!(fixture.attempts().is_empty());
    let receipt = lifecycle::prepare(&fixture.layout, &plan, &Metadata).unwrap();
    assert_eq!(
        receipt.environment.as_ref().unwrap().runtime.version,
        "3.13.1"
    );
    assert_eq!(fixture.attempts(), "high\nlow\n");
    let mut selected = plan.clone();
    selected.environment = receipt.environment.clone();
    assert!(receipt.matches_plan(&selected).unwrap());
    assert!(!receipt.matches_plan(&plan).unwrap());
    assert_eq!(fs::read(fixture.layout.path("tools.yaml")).unwrap(), config);
    assert_eq!(
        fs::read(fixture.layout.path("environments.yaml")).unwrap(),
        state
    );
}
#[test]
fn auto_node_retries_only_initial_node_engine_incompatibility() {
    for (manager_version, diagnostic) in [
        (
            "10.19.0",
            "ERR_PNPM_UNSUPPORTED_ENGINE Your Node version is incompatible. Expected version: <=22 Got: 26.1.0",
        ),
        (
            "12.31.0",
            "ERR_PNPM_UNSUPPORTED_ENGINE\nUnsupported engine for demo:\nwanted: {\"node\":\"<=22\"} (current: {\"node\":\"26.1.0\"})",
        ),
    ] {
        for redirect in ["", " >&2"] {
            let fixture = Fixture::new(
                Backend::Pnpm,
                &format!(
                    "printf '%s\\n' '{diagnostic}' 'token=fixture-private-secret'{redirect}; exit 1"
                ),
            );
            let body = fs::read_to_string(&fixture.manager)
                .unwrap()
                .replace("10.19.0", manager_version);
            fs::write(&fixture.manager, body).unwrap();
            let receipt = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
            assert_eq!(receipt.environment.unwrap().runtime.version, "22.1.0");
            assert_eq!(fixture.attempts(), "high\nlow\n");
        }
    }
}

#[test]
fn unselected_lower_runtime_does_not_probe_or_block_a_viable_manager() {
    let fixture = Fixture::new(Backend::Pnpm, ":");
    script(&fixture.low, "echo 'v16.1.0'");
    let probes = fixture.tmp.path().join("manager-probes");
    let body = fs::read_to_string(&fixture.manager).unwrap();
    script(
        &fixture.manager,
        &format!(
            "version=$(node --version)\nif [ \"${{1:-}}\" = --version ]; then echo \"$version\" >> '{}'; fi\nif [ \"$version\" = v16.1.0 ]; then echo 'manager cannot start under this Node' >&2; exit 1; fi\n{}",
            probes.display(),
            body.strip_prefix("#!/bin/sh\n").unwrap()
        ),
    );
    let plan = fixture.plan();
    assert_eq!(
        plan.runtime_candidates
            .iter()
            .map(|env| env.runtime.version.as_str())
            .collect::<Vec<_>>(),
        ["26.1.0", "16.1.0"]
    );
    assert_eq!(fs::read_to_string(probes).unwrap(), "v26.1.0\n");
    assert!(fixture.attempts().is_empty());
    let receipt = lifecycle::prepare(&fixture.layout, &plan, &Metadata).unwrap();
    assert_eq!(receipt.environment.unwrap().runtime.version, "26.1.0");
    assert_eq!(fixture.attempts(), "high\n");
}

#[test]
fn attempted_manager_failures_and_frozen_manager_changes_remain_fatal() {
    for rejected in ["v26.1.0", "v22.1.0"] {
        let mut fixture = Fixture::new(
            Backend::Pnpm,
            "echo 'ERR_PNPM_UNSUPPORTED_ENGINE Your Node version is incompatible' >&2; exit 1",
        );
        let third = fixture.tmp.path().join("third");
        script(&third, "echo 'v20.1.0'");
        let Some(clim::config::RuntimeSelection::Policy(policy)) = fixture
            .config
            .tools
            .get_mut("demo")
            .unwrap()
            .runtime
            .as_mut()
        else {
            panic!("expected policy")
        };
        policy.candidates.as_mut().unwrap().push(third);
        write_yaml(&fixture.layout.path("tools.yaml"), &fixture.config).unwrap();
        let body = fs::read_to_string(&fixture.manager).unwrap();
        script(
            &fixture.manager,
            &format!(
                "if [ \"$(node --version)\" = {rejected} ]; then echo 'manager cannot start fixture-private-secret' >&2; exit 1; fi\n{}",
                body.strip_prefix("#!/bin/sh\n").unwrap()
            ),
        );
        let plan = lifecycle::make_plan(&fixture.layout, &fixture.config, "demo", &Metadata);
        let error = if rejected == "v26.1.0" {
            assert!(fixture.attempts().is_empty());
            plan.unwrap_err()
        } else {
            let error = lifecycle::prepare(&fixture.layout, &plan.unwrap(), &Metadata).unwrap_err();
            assert_eq!(fixture.attempts(), "high\n");
            error
        };
        assert!(
            error
                .downcast_ref::<clim::backend::RuntimeIncompatibility>()
                .is_none()
        );
        assert!(!format!("{error:#}").contains("fixture-private-secret"));
        assert!(
            lifecycle::current(&fixture.layout, "demo")
                .unwrap()
                .is_none()
        );
    }
    let fixture = Fixture::new(Backend::Pnpm, ":");
    let plan = fixture.plan();
    script(&fixture.manager, "echo 'changed manager'; exit 1");
    assert!(lifecycle::prepare(&fixture.layout, &plan, &Metadata).is_err());
    assert!(fixture.attempts().is_empty());
}
#[test]
fn network_unknown_manager_engine_and_export_failures_never_fall_back() {
    for (backend, failure) in [
        (
            Backend::Uv,
            "echo 'Failed to download no usable wheels secret=fixture-private-secret' >&2; exit 1",
        ),
        (
            Backend::Uv,
            "echo 'unknown fixture-private-secret' >&2; exit 1",
        ),
        (
            Backend::Pnpm,
            "echo 'ERR_PNPM_UNSUPPORTED_ENGINE Your pnpm version is incompatible' >&2; exit 1",
        ),
        (Backend::Uv, "exit 0"),
    ] {
        let fixture = Fixture::new(backend, failure);
        let error = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap_err();
        assert_eq!(fixture.attempts(), "high\n");
        assert!(!format!("{error:#}").contains("fixture-private-secret"));
        assert!(
            lifecycle::current(&fixture.layout, "demo")
                .unwrap()
                .is_none()
        );
    }
}
#[test]
fn auto_update_reuses_verified_lower_runtime_after_higher_candidate_fails() {
    let fixture = Fixture::new(Backend::Uv, "echo 'no usable wheels' >&2; exit 1");
    let receipt = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    lifecycle::activate(&fixture.layout, receipt.clone()).unwrap();
    let index = fs::read(fixture.layout.path("installed.yaml")).unwrap();
    let second =
        lifecycle::prepare_for_update(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    assert_eq!(second.generation, receipt.generation);
    assert_eq!(fixture.attempts(), "high\nlow\nhigh\n");
    assert_eq!(
        fs::read(fixture.layout.path("installed.yaml")).unwrap(),
        index
    );
}
#[test]
fn candidate_discovery_orders_numerically_deduplicates_aliases_and_freezes_identity() {
    let mut fixture = Fixture::new(Backend::Uv, "echo 'no usable wheels' >&2; exit 1");
    let alias = fixture.tmp.path().join("alias");
    symlink(&fixture.low, &alias).unwrap();
    let newest = fixture.tmp.path().join("newest");
    script(&newest, "echo 'Python 3.20.1'");
    let yaml = format!(
        "schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: demo\n    runtime: {{policy: latest-compatible, candidates: [{}, {}, {}, {}]}}\n    commands: {{demo: demo}}\n",
        alias.display(),
        fixture.high.display(),
        fixture.low.display(),
        newest.display()
    );
    fixture.config = yaml_serde::from_str(&yaml).unwrap();
    write_yaml(&fixture.layout.path("tools.yaml"), &fixture.config).unwrap();
    let plan = fixture.plan();
    assert_eq!(
        plan.runtime_candidates
            .iter()
            .map(|e| e.runtime.version.as_str())
            .collect::<Vec<_>>(),
        ["3.20.1", "3.15.1", "3.13.1"]
    );
    script(&newest, "echo 'Python 3.20.2'");
    assert!(lifecycle::prepare(&fixture.layout, &plan, &Metadata).is_err());
    assert!(fixture.attempts().is_empty());
}
#[test]
fn automatic_updates_move_to_newly_compatible_runtime_without_changing_intent_and_can_roll_back() {
    let fixture = Fixture::new(Backend::Uv, "");
    let enabled = fixture.tmp.path().join("enabled");
    fixture.installer(
        Backend::Uv,
        &format!(
            "if [ ! -f '{}' ]; then echo 'no usable wheels' >&2; exit 1; fi",
            enabled.display()
        ),
    );
    let intent = fs::read(fixture.layout.path("tools.yaml")).unwrap();
    let old = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    lifecycle::activate(&fixture.layout, old.clone()).unwrap();
    fs::write(enabled, b"allow high").unwrap();
    let new = lifecycle::prepare_for_update(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    assert_eq!(new.environment.as_ref().unwrap().runtime.version, "3.15.1");
    assert_ne!(new.generation, old.generation);
    lifecycle::activate(&fixture.layout, new).unwrap();
    assert_eq!(fs::read(fixture.layout.path("tools.yaml")).unwrap(), intent);
    lifecycle::rollback(&fixture.layout, "demo").unwrap();
    let restored = lifecycle::current(&fixture.layout, "demo")
        .unwrap()
        .unwrap();
    assert_eq!(restored.generation, old.generation);
    assert_eq!(restored.environment.unwrap().runtime.version, "3.13.1");
}
#[test]
fn failed_auto_update_preserves_receipt_pointer_exports_and_index() {
    let fixture = Fixture::new(Backend::Uv, "");
    let failed = fixture.tmp.path().join("failed");
    fixture.installer(
        Backend::Uv,
        &format!(
            "if [ -f '{}' ]; then echo 'no usable wheels' >&2; exit 1; fi",
            failed.display()
        ),
    );
    // Both candidates fail after the switch; the fixture's high-only failure
    // otherwise correctly permits a successful lower-runtime installation.
    let body = fs::read_to_string(&fixture.manager).unwrap().replace(
        "mkdir -p",
        &format!(
            "if [ -f '{}' ]; then echo 'no usable wheels' >&2; exit 1; fi\nmkdir -p",
            failed.display()
        ),
    );
    fs::write(&fixture.manager, body).unwrap();
    let old = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    lifecycle::activate(&fixture.layout, old.clone()).unwrap();
    fs::write(failed, b"fail").unwrap();
    let index = fs::read(fixture.layout.path("installed.yaml")).unwrap();
    let pointer = fs::read_link(fixture.layout.path("tools/demo/current")).unwrap();
    let command = fs::read(fixture.layout.path("bin/demo")).unwrap();
    assert!(lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).is_err());
    assert_eq!(
        lifecycle::current(&fixture.layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        old.generation
    );
    assert_eq!(
        fs::read_link(fixture.layout.path("tools/demo/current")).unwrap(),
        pointer
    );
    assert_eq!(
        fs::read(fixture.layout.path("installed.yaml")).unwrap(),
        index
    );
    assert_eq!(fs::read(fixture.layout.path("bin/demo")).unwrap(), command);
    old.verify(&fixture.layout).unwrap();
}
#[test]
fn explicit_inventory_is_bounded_and_never_uses_unlisted_default() {
    let mut fixture = Fixture::new(Backend::Uv, "");
    let configure = |paths: Vec<PathBuf>| -> Config {
        yaml_serde::from_str(&format!("schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: demo\n    runtime: {{policy: latest-compatible, candidates: [{}]}}\n    commands: {{demo: demo}}\n",paths.iter().map(|p|p.display().to_string()).collect::<Vec<_>>().join(","))).unwrap()
    };
    fixture.config = configure(vec![fixture.low.clone()]);
    assert_eq!(
        fixture.plan().environment.unwrap().runtime.version,
        "3.13.1"
    );
    let mut paths = Vec::new();
    for minor in 10..20 {
        let path = fixture.tmp.path().join(format!("python3.{minor}"));
        script(&path, &format!("echo 'Python 3.{minor}.1'"));
        paths.push(path);
    }
    fixture.config = configure(paths);
    let plan = fixture.plan();
    assert_eq!(plan.runtime_candidates.len(), 8);
    assert_eq!(plan.environment.unwrap().runtime.version, "3.19.1");
}
#[test]
fn installed_listing_returns_receipt_runtime_and_version_even_with_pending_mutation() {
    let fixture = Fixture::new(Backend::Uv, "");
    let receipt = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    lifecycle::activate(&fixture.layout, receipt.clone()).unwrap();
    fs::write(
        fixture.layout.path("state/transaction.yaml"),
        "pending-invalid-fixture",
    )
    .unwrap();
    let _lock = fixture.layout.lock().unwrap();
    let value = clim::listing::installed(&fixture.layout, None).unwrap();
    assert_eq!(value["tools"][0]["installed"], true);
    assert_eq!(value["tools"][0]["installed_version"], "1.2.3");
    assert_eq!(value["tools"][0]["runtime"]["version"], "3.15.1");
    let table = clim::listing::table(&value);
    let mut lines = table.lines();
    let header = lines.next().unwrap();
    let row = lines.next().unwrap();
    for (name, expected) in [
        ("INSTALLED", "yes"),
        ("VERSION", "1.2.3"),
        ("RUNTIME", "python 3.15.1"),
    ] {
        assert!(row[header.find(name).unwrap()..].starts_with(expected));
    }
    assert_eq!(
        fs::read_to_string(fixture.layout.path("state/transaction.yaml")).unwrap(),
        "pending-invalid-fixture"
    );
}

#[test]
fn package_upgrade_rechecks_runtime_compatibility_and_freezes_target_version() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Release {
        version: &'static str,
        calls: AtomicUsize,
    }
    impl Transport for Release {
        fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Ok(format!("{{\"info\":{{\"version\":\"{}\"}}}}", self.version).into_bytes())
        }
    }
    let fixture = Fixture::new(Backend::Uv, "");
    script(
        &fixture.manager,
        &format!(
            r#"
if [ "${{1:-}}" = --version ]; then echo 'uv 0.14.0'; exit 0; fi
for arg in "$@"; do case "$arg" in demo==*) version="${{arg#demo==}}";; esac; done
case " $* " in *' {} '*) echo high >> '{}'; if [ "$version" = 1.2.3 ]; then echo 'requires a different Python' >&2; exit 1; fi;; *) echo low >> '{}';; esac
mkdir -p "$UV_TOOL_BIN_DIR" "$UV_TOOL_DIR/demo/lib/python3.13/site-packages/demo-$version.dist-info"
printf 'Name: demo\nVersion: %s\n' "$version" > "$UV_TOOL_DIR/demo/lib/python3.13/site-packages/demo-$version.dist-info/METADATA"
printf '#!/bin/sh\nexit 0\n' > "$UV_TOOL_BIN_DIR/demo"
chmod +x "$UV_TOOL_BIN_DIR/demo"
"#,
            fs::canonicalize(&fixture.high).unwrap().display(),
            fixture.tmp.path().join("attempts").display(),
            fixture.tmp.path().join("attempts").display()
        ),
    );
    let intent = fs::read(fixture.layout.path("tools.yaml")).unwrap();
    let first = Release {
        version: "1.2.3",
        calls: AtomicUsize::new(0),
    };
    let plan = lifecycle::make_plan(&fixture.layout, &fixture.config, "demo", &first).unwrap();
    let old = lifecycle::prepare(&fixture.layout, &plan, &first).unwrap();
    assert_eq!(first.calls.load(Ordering::Relaxed), 1);
    assert_eq!(old.environment.as_ref().unwrap().runtime.version, "3.13.1");
    lifecycle::activate(&fixture.layout, old).unwrap();
    let next = Release {
        version: "1.2.4",
        calls: AtomicUsize::new(0),
    };
    let plan = lifecycle::make_plan(&fixture.layout, &fixture.config, "demo", &next).unwrap();
    let new = lifecycle::prepare_for_update(&fixture.layout, &plan, &next).unwrap();
    assert_eq!(next.calls.load(Ordering::Relaxed), 1);
    assert_eq!(new.installed_version, "1.2.4");
    assert_eq!(new.environment.unwrap().runtime.version, "3.15.1");
    assert_eq!(fixture.attempts(), "high\nlow\nhigh\n");
    assert_eq!(fs::read(fixture.layout.path("tools.yaml")).unwrap(), intent);
}

#[test]
fn authorized_build_failure_with_engine_text_does_not_trigger_candidate_retry() {
    let mut fixture = Fixture::new(Backend::Pnpm, ":");
    fixture
        .config
        .tools
        .get_mut("demo")
        .unwrap()
        .allow_builds
        .push(clim::config::BuildPermission {
            package: "demo".into(),
            version: "1.2.3".into(),
        });
    write_yaml(&fixture.layout.path("tools.yaml"), &fixture.config).unwrap();
    let body=fs::read_to_string(&fixture.manager).unwrap().replacen("case \" $* \" in", "case \" $* \" in *' rebuild '*) echo 'ERR_PNPM_UNSUPPORTED_ENGINE Your Node version is incompatible' >&2; exit 1;; esac\ncase \" $* \" in",1);
    fs::write(&fixture.manager, body).unwrap();
    let syntax = std::process::Command::new("/bin/sh")
        .arg("-n")
        .arg(&fixture.manager)
        .output()
        .unwrap();
    assert!(
        syntax.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&syntax.stderr),
        fs::read_to_string(&fixture.manager).unwrap()
    );
    let error = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap_err();
    assert!(
        error
            .downcast_ref::<clim::backend::RuntimeIncompatibility>()
            .is_none()
    );
    assert_eq!(fixture.attempts(), "high\n", "{error:#}");
    assert!(
        lifecycle::current(&fixture.layout, "demo")
            .unwrap()
            .is_none()
    );
}

#[test]
fn auto_runtime_failed_candidates_do_not_leave_orphaned_generations() {
    let fixture = Fixture::new(Backend::Uv, "echo 'no usable wheels' >&2; exit 1");
    let receipt = lifecycle::prepare(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    lifecycle::activate(&fixture.layout, receipt.clone()).unwrap();
    let names = || -> Vec<String> {
        fs::read_dir(fixture.layout.path("tools/demo/generations"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    };
    assert_eq!(names(), vec![receipt.generation.clone()]);

    let reused =
        lifecycle::prepare_for_update(&fixture.layout, &fixture.plan(), &Metadata).unwrap();
    assert_eq!(reused.generation, receipt.generation);
    assert_eq!(names(), vec![receipt.generation]);
}
