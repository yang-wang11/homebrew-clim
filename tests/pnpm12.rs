use clim::{
    backend,
    config::{Backend, BuildPermission, Tool},
    environment::Identity,
    plan::Resolved,
};
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::PathBuf};
use tempfile::{TempDir, tempdir};

struct Fixture {
    _tmp: TempDir,
    generation: PathBuf,
    manager: Identity,
    runtime: Identity,
    tool: Tool,
    resolved: Resolved,
}

impl Fixture {
    fn new(allow_build: bool, integrity: &str) -> Self {
        let tmp = tempdir().unwrap();
        let node = tmp.path().join("node");
        let pnpm = tmp.path().join("pnpm");
        fs::write(&node, "#!/bin/sh\necho v26.15.1\n").unwrap();
        let installer = r#"#!/bin/sh
if [ "$1" = --version ]; then echo 12.30.1; exit; fi
case " $* " in
  *' install '*)
    case " $* " in *' --ignore-scripts '*) ;; *) exit 9;; esac
    case " $* " in *' --engine-strict '*) ;; *) exit 10;; esac
    printf '%s' "$PNPM_CONFIG_HOME" > ../pnpm-config-home
    mkdir -p node_modules/example-tool node_modules/.bin
    printf '{"version":"1.2.3"}' > node_modules/example-tool/package.json
    printf 'packages:\n  example-tool@1.2.3:\n    resolution:\n      integrity: sha512-installed\n' > pnpm-lock.yaml
    printf '#!/bin/sh\nexit 0\n' > node_modules/.bin/demo
    chmod +x node_modules/.bin/demo
    printf 'install\n' > ../stages
    ;;
  *' rebuild '*)
    case " $* " in *' --pending '*) ;; *) exit 11;; esac
    grep -q 'ignoreScripts: false' pnpm-workspace.yaml || exit 12
    grep -q 'allowBuilds:' pnpm-workspace.yaml || exit 13
    grep -q 'example-tool@1.2.3:' pnpm-workspace.yaml || exit 14
    printf 'rebuild\n' >> ../stages
    ;;
  *) exit 15;;
esac
"#;
        fs::write(&pnpm, installer.replace("sha512-installed", integrity)).unwrap();
        for path in [&node, &pnpm] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let runtime = Identity::capture("node", &node, None, false).unwrap();
        let manager = Identity::capture("pnpm", &pnpm, Some(&runtime), false).unwrap();
        let generation = tmp.path().join("generation");
        fs::create_dir(&generation).unwrap();
        let tool = Tool {
            runtime: None,
            backend: Backend::Pnpm,
            version: "latest".into(),
            package: Some("example-tool".into()),
            source: None,
            commands: BTreeMap::from([("demo".into(), "demo".into())]),
            allow_builds: if allow_build {
                vec![BuildPermission {
                    package: "example-tool".into(),
                    version: "1.2.3".into(),
                }]
            } else {
                vec![]
            },
        };
        let resolved = Resolved {
            version: "1.2.3".into(),
            url: None,
            sha256: None,
            format: None,
            integrity: Some("sha512-planned".into()),
        };
        Self {
            _tmp: tmp,
            generation,
            manager,
            runtime,
            tool,
            resolved,
        }
    }

    fn install(&self) -> anyhow::Result<()> {
        backend::install(
            &self.tool,
            &self.resolved,
            &self.manager,
            &self.runtime,
            &self.generation,
        )
    }

    fn workspace(&self) -> serde_json::Value {
        yaml_serde::from_str(
            &fs::read_to_string(self.generation.join("node/pnpm-workspace.yaml")).unwrap(),
        )
        .unwrap()
    }
}

#[test]
fn pnpm_12_uses_yaml_settings_and_private_config_with_node_26() {
    let fixture = Fixture::new(false, "sha512-planned");
    fixture.install().unwrap();
    let settings = fixture.workspace();
    assert_eq!(settings["engineStrict"], true);
    assert_eq!(settings["nodeVersion"], "26.15.1");
    assert_eq!(settings["ignoreScripts"], true);
    assert_eq!(settings["sideEffectsCache"], false);
    assert_eq!(settings["pmOnFail"], "error");
    assert_eq!(settings["allowBuilds"], serde_json::json!({}));
    assert!(settings.get("onlyBuiltDependencies").is_none());
    let config = fixture.generation.join("config/pnpm");
    assert_eq!(
        fs::read_to_string(fixture.generation.join("pnpm-config-home")).unwrap(),
        config.to_string_lossy()
    );
    assert!(config.join("config.yaml").is_file());
    assert_eq!(fs::read(config.join("auth.ini")).unwrap(), b"");
    assert_eq!(
        fs::read_to_string(fixture.generation.join("node/.npmrc")).unwrap(),
        "registry=https://registry.npmjs.org/\n"
    );
    assert!(fixture.generation.join("exports/demo").is_file());
}

#[test]
fn pnpm_12_rebuilds_only_exactly_authorized_packages_after_verification() {
    let fixture = Fixture::new(true, "sha512-planned");
    fixture.install().unwrap();
    let settings = fixture.workspace();
    assert_eq!(
        settings["allowBuilds"],
        serde_json::json!({"example-tool@1.2.3":true})
    );
    assert_eq!(settings["ignoreScripts"], false);
    assert!(settings.get("onlyBuiltDependencies").is_none());
    assert_eq!(
        fs::read_to_string(fixture.generation.join("stages")).unwrap(),
        "install\nrebuild\n"
    );
}

#[test]
fn pnpm_12_integrity_mismatch_prevents_authorized_rebuild() {
    let fixture = Fixture::new(true, "sha512-wrong");
    let error = fixture.install().unwrap_err().to_string();
    assert!(error.contains("integrity differs from plan"), "{error}");
    assert_eq!(
        fs::read_to_string(fixture.generation.join("stages")).unwrap(),
        "install\n"
    );
    assert!(!fixture.generation.join("exports/demo").exists());
}

#[test]
fn pnpm_receives_the_selected_runtime_version_without_a_clim_ceiling() {
    let mut fixture = Fixture::new(false, "sha512-planned");
    fs::write(&fixture.runtime.path, "#!/bin/sh\necho v42.7.1\n").unwrap();
    fixture.runtime = Identity::capture("node", &fixture.runtime.path, None, false).unwrap();
    fixture.install().unwrap();
    let settings = fixture.workspace();
    assert_eq!(settings["nodeVersion"], "42.7.1");
    assert_eq!(
        settings["engineStrict"], true,
        "pnpm must still check real package compatibility"
    );
}
