use clim::{
    config::{Backend, Source, Tool},
    network::Transport,
    plan::resolve,
};
use std::collections::BTreeMap;

struct Registry {
    responses: BTreeMap<String, Vec<u8>>,
    enforce_limit: bool,
}
impl Transport for Registry {
    fn get(&self, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
        let bytes = self
            .responses
            .get(url)
            .ok_or_else(|| anyhow::anyhow!("unexpected registry endpoint: {url}"))?;
        anyhow::ensure!(
            !self.enforce_limit || bytes.len() <= limit,
            "HTTPS response exceeds size limit"
        );
        Ok(bytes.clone())
    }
}
fn registry(url: &str, json: serde_json::Value, enforce_limit: bool) -> Registry {
    Registry {
        responses: BTreeMap::from([(url.into(), serde_json::to_vec(&json).unwrap())]),
        enforce_limit,
    }
}
fn package(backend: Backend, name: &str, version: &str) -> Tool {
    Tool {
        runtime: None,
        backend,
        version: version.into(),
        package: Some(name.into()),
        source: None,
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![],
    }
}

#[test]
fn latest_python_resolution_accepts_release_history_above_default_metadata_limit() {
    let json = serde_json::json!({
        "info": {"version": "0.17.8"},
        "releases": {"0.1.0": [{"history": "x".repeat(6 * 1024 * 1024)}]}
    });
    let transport = registry("https://pypi.org/pypi/ruff/json", json, true);
    let resolved = resolve(&package(Backend::Uv, "ruff", "latest"), &transport).unwrap();
    assert_eq!(resolved.version, "0.17.8");
}

#[test]
fn latest_python_resolution_remains_bounded() {
    for enforce_limit in [true, false] {
        let json = serde_json::json!({
            "info": {"version": "0.17.8"},
            "releases": {"padding": "x".repeat(16 * 1024 * 1024)}
        });
        let transport = registry("https://pypi.org/pypi/ruff/json", json, enforce_limit);
        let error = resolve(&package(Backend::Uv, "ruff", "latest"), &transport).unwrap_err();
        assert!(format!("{error:#}").contains("size limit"));
    }
}

#[test]
fn fixed_python_resolution_keeps_smaller_limit_and_exact_version() {
    let tool = package(Backend::Uv, "ruff", "0.17.8");
    for (json, succeeds) in [
        (serde_json::json!({"info": {"version": "0.17.8"}}), true),
        (serde_json::json!({"info": {"version": "0.17.7"}}), false),
        (serde_json::json!({"info": {"version": "../escape"}}), false),
        (serde_json::json!({"info": {}}), false),
        (
            serde_json::json!({"info": {"version": "0.17.8", "description": "x".repeat(2 * 1024 * 1024)}}),
            false,
        ),
    ] {
        let transport = registry("https://pypi.org/pypi/ruff/0.17.8/json", json, false);
        assert_eq!(resolve(&tool, &transport).is_ok(), succeeds);
    }
}

#[test]
fn non_python_metadata_does_not_inherit_project_history_budget() {
    let mut tool = package(Backend::Binary, "demo", "latest");
    tool.package = None;
    tool.source = Some(Source::Metadata {
        url: "https://example.org/latest.json".into(),
    });
    let transport = registry(
        "https://example.org/latest.json",
        serde_json::json!({"padding": "x".repeat(2 * 1024 * 1024)}),
        false,
    );
    let error = resolve(&tool, &transport).unwrap_err();
    assert!(format!("{error:#}").contains("size limit"));
}

#[test]
fn pnpm_resolves_single_version_manifests_for_latest_fixed_and_scoped_packages() {
    for (name, requested, url) in [
        (
            "prettier",
            "latest",
            "https://registry.npmjs.org/prettier/latest",
        ),
        (
            "prettier",
            "3.10.3",
            "https://registry.npmjs.org/prettier/3.10.3",
        ),
        (
            "@acme/demo",
            "latest",
            "https://registry.npmjs.org/@acme%2fdemo/latest",
        ),
    ] {
        let transport = registry(
            url,
            serde_json::json!({"name": name, "version": "3.10.3", "dist": {"integrity": "sha512-reviewed"}}),
            true,
        );
        let resolved = resolve(&package(Backend::Pnpm, name, requested), &transport).unwrap();
        assert_eq!(resolved.version, "3.10.3");
        assert_eq!(resolved.integrity.as_deref(), Some("sha512-reviewed"));
    }
}

#[test]
fn pnpm_rejects_mismatched_missing_or_malformed_versions_and_missing_integrity() {
    for json in [
        serde_json::json!({"version": "3.10.2", "dist": {"integrity": "sha512-reviewed"}}),
        serde_json::json!({"version": "../escape", "dist": {"integrity": "sha512-reviewed"}}),
        serde_json::json!({"dist": {"integrity": "sha512-reviewed"}}),
        serde_json::json!({"version": "3.10.3", "dist": {}}),
    ] {
        let transport = registry("https://registry.npmjs.org/prettier/3.10.3", json, true);
        assert!(resolve(&package(Backend::Pnpm, "prettier", "3.10.3"), &transport).is_err());
    }
}

#[test]
fn pnpm_version_manifest_remains_bounded() {
    let transport = registry(
        "https://registry.npmjs.org/prettier/latest",
        serde_json::json!({"version": "3.10.3", "dist": {"integrity": "sha512-reviewed"}, "padding": "x".repeat(2 * 1024 * 1024)}),
        false,
    );
    let error = resolve(&package(Backend::Pnpm, "prettier", "latest"), &transport).unwrap_err();
    assert!(format!("{error:#}").contains("size limit"));
}

#[test]
fn resolves_zip_assets_from_github_releases_and_metadata() {
    let binary = |source: Source| Tool {
        runtime: None,
        backend: Backend::Binary,
        version: "latest".into(),
        package: None,
        source: Some(source),
        commands: BTreeMap::from([("demo".into(), "demo".into())]),
        allow_builds: vec![],
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "amd64"
    };
    let name = format!("demo-v1.2.3-darwin-{arch}.zip");
    let digest = "b".repeat(64);
    let release = serde_json::json!({
        "tag_name": "v1.2.3",
        "draft": false,
        "prerelease": false,
        "assets": [{
            "name": name,
            "browser_download_url": "https://github.com/acme/demo/releases/download/v1.2.3/demo.zip",
            "digest": format!("sha256:{digest}")
        }]
    });
    let resolved = resolve(
        &binary(Source::GithubRelease {
            repo: "acme/demo".into(),
            asset_template: "demo-{tag}-{os}-{arch}.zip".into(),
            sha256: None,
        }),
        &registry(
            "https://api.github.com/repos/acme/demo/releases/latest",
            release,
            true,
        ),
    )
    .unwrap();
    assert_eq!(resolved.format, Some(clim::config::Format::Zip));

    let metadata = serde_json::json!({
        "version": "1.2.3",
        "artifacts": {
            format!("darwin-{arch}"): {
                "url": "https://example.org/demo.zip",
                "sha256": digest,
                "format": "zip"
            }
        }
    });
    let resolved = resolve(
        &binary(Source::Metadata {
            url: "https://example.org/latest.json".into(),
        }),
        &registry("https://example.org/latest.json", metadata, true),
    )
    .unwrap();
    assert_eq!(resolved.format, Some(clim::config::Format::Zip));
}
