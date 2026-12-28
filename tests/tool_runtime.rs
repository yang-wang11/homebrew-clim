use clap::Parser;
use clim::{
    cli::{Cli, Command},
    config::{Backend, Config},
    environment::{self, Environments},
    lifecycle,
    network::Transport,
    storage::{Layout, write_yaml},
};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};
use tempfile::tempdir;

fn script(path: &Path, version: &str) {
    fs::write(path, format!("#!/bin/sh\nprintf '%s\\n' '{version}'\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

struct Metadata;
impl Transport for Metadata {
    fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
        Ok(br#"{"info":{"version":"1.2.3"},"version":"1.2.3","dist":{"integrity":"sha512-example"}}"#.to_vec())
    }
}

#[test]
fn register_accepts_runtime_override_without_installation() {
    let tmp = tempdir().unwrap();
    let runtime = tmp.path().join("python");
    script(&runtime, "Python 3.13.1");
    let root = tmp.path().join("cli");
    let layout = Layout::new(root.clone()).unwrap();
    layout.init().unwrap();
    let cli = Cli::try_parse_from([
        "clim",
        "--root",
        root.to_str().unwrap(),
        "register",
        "graphify",
        "--backend",
        "uv",
        "--package",
        "graphifyy",
        "--runtime",
        runtime.to_str().unwrap(),
    ])
    .unwrap();
    assert!(matches!(cli.command, Command::Register(_)));
    clim::cli::run(&cli).unwrap();
    let config = Config::load(&layout.path("tools.yaml")).unwrap();
    let value = serde_json::to_value(&config.tools["graphify"]).unwrap();
    assert_eq!(value["runtime"], runtime.to_str().unwrap());
    assert!(!layout.path("installed.yaml").exists());
}

#[test]
fn tool_overrides_select_existing_python_and_node_without_changing_defaults() {
    for (backend, kind, default_version, override_version, manager_version) in [
        (
            Backend::Uv,
            "python",
            "Python 3.15.1",
            "Python 3.13.1",
            "uv 0.14.0",
        ),
        (Backend::Pnpm, "node", "v26.1.0", "v22.1.0", "10.19.0"),
    ] {
        let tmp = tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        let manager = tmp.path().join("manager");
        let default = tmp.path().join("default");
        let selected = tmp.path().join("selected");
        script(&manager, manager_version);
        script(&default, default_version);
        script(&selected, override_version);
        environment::setup(&layout, backend, Some(&manager), Some(&default), false).unwrap();
        let state = fs::read(layout.path("environments.yaml")).unwrap();
        let yaml = format!(
            "schema_version: 1\ntools:\n  custom:\n    backend: {backend_name}\n    package: demo\n    runtime: {}\n    commands: {{custom: demo}}\n  default:\n    backend: {backend_name}\n    package: demo\n    commands: {{default: demo}}\n",
            selected.display(),
            backend_name = if backend == Backend::Uv { "uv" } else { "pnpm" }
        );
        let config: Config = yaml_serde::from_str(&yaml).unwrap();
        config.validate().unwrap();
        write_yaml(&layout.path("tools.yaml"), &config).unwrap();
        let custom = lifecycle::make_plan(&layout, &config, "custom", &Metadata).unwrap();
        let normal = lifecycle::make_plan(&layout, &config, "default", &Metadata).unwrap();
        assert_eq!(
            custom.environment.unwrap().runtime.version,
            override_version
                .trim_start_matches("Python ")
                .trim_start_matches('v')
        );
        assert_eq!(normal.environment.unwrap().runtime.kind, kind);
        assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), state);
        assert_eq!(
            Environments::load(&layout)
                .unwrap()
                .get(backend)
                .unwrap()
                .runtime
                .path,
            fs::canonicalize(default).unwrap()
        );
    }
}

#[test]
fn old_configuration_omits_runtime_and_invalid_runtime_backends_fail() {
    let original = "schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: demo\n    commands: {demo: demo}\n";
    let config: Config = yaml_serde::from_str(original).unwrap();
    config.validate().unwrap();
    let legacy = serde_json::json!({"schema_version":1,"tools":{"demo":{"backend":"uv","version":"latest","package":"demo","commands":{"demo":"demo"}}}});
    assert_eq!(serde_json::to_value(&config).unwrap(), legacy);
    assert!(
        !serde_json::to_value(&config).unwrap()["tools"]["demo"]
            .as_object()
            .unwrap()
            .contains_key("runtime")
    );
    for (backend, extra) in [
        ("uv", "package: demo"),
        ("pnpm", "package: demo"),
        (
            "bash",
            "source: {kind: script, url: 'https://example.org/install.sh', sha256: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', trusted: true}",
        ),
    ] {
        let yaml = format!(
            "schema_version: 1\ntools:\n  demo:\n    backend: {backend}\n    {extra}\n    runtime: relative/python\n    commands: {{demo: demo}}\n"
        );
        let config: Config = yaml_serde::from_str(&yaml).unwrap();
        assert!(config.validate().is_err());
    }
}

#[test]
fn explicit_override_works_without_default_runtime_and_missing_override_fails_early() {
    let tmp = tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let manager = tmp.path().join("uv");
    let runtime = tmp.path().join("python");
    script(&manager, "uv 0.14.0");
    script(&runtime, "Python 3.13.1");
    let identity = environment::Identity::capture("uv", &manager, None, false).unwrap();
    let environments = Environments {
        managers: std::collections::BTreeMap::from([("uv".into(), identity)]),
        runtime_paths: std::collections::BTreeMap::from([(
            "python".into(),
            tmp.path().join("missing-default"),
        )]),
        ..Environments::default()
    };
    write_yaml(&layout.path("environments.yaml"), &environments).unwrap();
    assert!(environments.get(Backend::Uv).is_err());
    assert_eq!(
        environments
            .get_with_runtime(Backend::Uv, Some(&runtime))
            .unwrap()
            .runtime
            .version,
        "3.13.1"
    );
    let missing = tmp.path().join("missing-override");
    assert!(
        environments
            .get_with_runtime(Backend::Uv, Some(&missing))
            .is_err()
    );
    let cli = Cli::try_parse_from([
        "clim",
        "--root",
        layout.root.to_str().unwrap(),
        "register",
        "demo",
        "--backend",
        "uv",
        "--runtime",
        runtime.to_str().unwrap(),
    ])
    .unwrap();
    clim::cli::run(&cli).unwrap();
    let before = fs::read(layout.path("tools.yaml")).unwrap();
    let config = Config::load(&layout.path("tools.yaml")).unwrap();
    let plan = lifecycle::make_plan(&layout, &config, "demo", &Metadata).unwrap();
    assert_eq!(plan.environment.unwrap().runtime.version, "3.13.1");
    assert_eq!(fs::read(layout.path("tools.yaml")).unwrap(), before);
    assert!(!layout.path("tools/demo/generations").exists());
}

#[test]
fn runtime_validation_rejects_wrong_backend_parent_and_control_paths() {
    for (backend, path) in [
        ("bash", "/usr/bin/python3"),
        ("binary", "/usr/bin/python3"),
        ("uv", "/usr/bin/../python3"),
        ("pnpm", "relative/node"),
        ("uv", "/usr/bin/python\\nprivate"),
    ] {
        let yaml = format!(
            "schema_version: 1\ntools:\n  demo:\n    backend: {backend}\n    package: demo\n    runtime: \"{path}\"\n    commands: {{demo: demo}}\n"
        );
        let config: Config = yaml_serde::from_str(&yaml).unwrap();
        assert!(
            config
                .validate()
                .unwrap_err()
                .to_string()
                .contains("runtime")
        );
    }
}

#[test]
fn failed_override_install_preserves_receipt_pointer_exports_and_index() {
    let tmp = tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let manager = tmp.path().join("uv");
    let compatible = tmp.path().join("compatible");
    let incompatible = tmp.path().join("incompatible");
    script(&compatible, "Python 3.13.1");
    script(&incompatible, "Python 3.15.1");
    fs::write(&manager, "#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'uv 0.14.0'; exit; fi\ncase \" $* \" in *incompatible*) echo 'no usable wheels fixture-private-secret' >&2; exit 1;; esac\nmkdir -p \"$UV_TOOL_BIN_DIR\" \"$UV_TOOL_DIR/demo/lib/python3.13/site-packages/demo-1.2.3.dist-info\"\nprintf 'Name: demo\\nVersion: 1.2.3\\n' > \"$UV_TOOL_DIR/demo/lib/python3.13/site-packages/demo-1.2.3.dist-info/METADATA\"\nprintf '#!/bin/sh\\nexit 0\\n' > \"$UV_TOOL_BIN_DIR/demo\"\nchmod +x \"$UV_TOOL_BIN_DIR/demo\"\n").unwrap();
    fs::set_permissions(&manager, fs::Permissions::from_mode(0o755)).unwrap();
    environment::setup(
        &layout,
        Backend::Uv,
        Some(&manager),
        Some(&incompatible),
        false,
    )
    .unwrap();
    let yaml = format!(
        "schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: demo\n    runtime: {}\n    commands: {{demo: demo}}\n",
        compatible.display()
    );
    let mut config: Config = yaml_serde::from_str(&yaml).unwrap();
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let plan = lifecycle::make_plan(&layout, &config, "demo", &Metadata).unwrap();
    let receipt = lifecycle::prepare(&layout, &plan, &Metadata).unwrap();
    assert_eq!(
        receipt.environment.as_ref().unwrap().runtime.version,
        "3.13.1"
    );
    lifecycle::activate(&layout, receipt.clone()).unwrap();
    let pointer = fs::read_link(layout.path("tools/demo/current")).unwrap();
    let export = fs::read_link(layout.path("bin/demo")).unwrap();
    let index = fs::read(layout.path("installed.yaml")).unwrap();
    config.tools.get_mut("demo").unwrap().runtime = Some(incompatible.into());
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let plan = lifecycle::make_plan(&layout, &config, "demo", &Metadata).unwrap();
    let error = lifecycle::prepare(&layout, &plan, &Metadata).unwrap_err();
    assert!(format!("{error:#}").contains("compatible wheels unavailable"));
    assert!(!format!("{error:#}").contains("fixture-private-secret"));
    assert_eq!(
        fs::read_link(layout.path("tools/demo/current")).unwrap(),
        pointer
    );
    assert_eq!(fs::read_link(layout.path("bin/demo")).unwrap(), export);
    assert_eq!(fs::read(layout.path("installed.yaml")).unwrap(), index);
    assert_eq!(
        lifecycle::current(&layout, "demo")
            .unwrap()
            .unwrap()
            .generation,
        receipt.generation
    );
}
