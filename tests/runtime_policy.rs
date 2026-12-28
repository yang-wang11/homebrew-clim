use clap::Parser;
use clim::{cli::Cli, config::Config};

#[test]
fn runtime_policy_mapping_and_fixed_path_keep_their_intent() {
    for backend in ["uv", "pnpm"] {
        let yaml = format!(
            "schema_version: 1\ntools:\n  demo:\n    backend: {backend}\n    package: demo\n    runtime: {{policy: latest-compatible, candidates: [/existing/runtime]}}\n    commands: {{demo: demo}}\n"
        );
        let config: Config = yaml_serde::from_str(&yaml).unwrap();
        config.validate().unwrap();
        let value = serde_json::to_value(config).unwrap();
        assert_eq!(
            value["tools"]["demo"]["runtime"]["policy"],
            "latest-compatible"
        );
        let fixed = yaml.replace(
            "{policy: latest-compatible, candidates: [/existing/runtime]}",
            "/existing/runtime",
        );
        let config: Config = yaml_serde::from_str(&fixed).unwrap();
        assert_eq!(
            serde_json::to_value(config).unwrap()["tools"]["demo"]["runtime"],
            "/existing/runtime"
        );
    }
}

#[test]
fn register_policy_is_explicit_and_conflicts_with_fixed_runtime() {
    assert!(
        Cli::try_parse_from([
            "clim",
            "register",
            "demo",
            "--backend",
            "uv",
            "--runtime-policy",
            "latest-compatible"
        ])
        .is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "clim",
            "register",
            "demo",
            "--backend",
            "pnpm",
            "--runtime-policy",
            "latest-compatible",
            "--runtime",
            "/existing/node"
        ])
        .is_err()
    );
}

#[test]
fn runtime_policy_rejects_unknown_policy_fields_and_relative_inventory() {
    for runtime in [
        "{policy: guess}",
        "{policy: latest-compatible, download: true}",
        "{policy: latest-compatible, candidates: [relative/python]}",
    ] {
        let yaml = format!(
            "schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: demo\n    runtime: {runtime}\n    commands: {{demo: demo}}\n"
        );
        assert!(
            yaml_serde::from_str::<Config>(&yaml).map_or(true, |config| config.validate().is_err())
        );
    }
}
