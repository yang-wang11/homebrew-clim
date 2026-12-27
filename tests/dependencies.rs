use clim::{
    artifact, config::Backend, dependencies, environment::Environments, network::Transport,
    storage::Layout,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, os::unix::fs::symlink, path::Path};

struct Releases(BTreeMap<String, Vec<u8>>);
impl Transport for Releases {
    fn get(&self, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
        let bytes = self
            .0
            .get(url)
            .ok_or_else(|| anyhow::anyhow!("unexpected fixture URL {url}"))?;
        anyhow::ensure!(bytes.len() <= limit, "fixture exceeds limit");
        Ok(bytes.clone())
    }
}
fn releases(uv_version: &str) -> Releases {
    let mut responses = BTreeMap::new();
    let arch = if std::env::consts::ARCH == "aarch64" {
        "aarch64"
    } else {
        "x86_64"
    };
    let pnpm_arch = if arch == "aarch64" { "arm64" } else { "x64" };
    for (repo, tag, asset, program, version) in [
        (
            "astral-sh/uv",
            uv_version.to_string(),
            format!("uv-{arch}-apple-darwin.tar.gz"),
            format!("uv-{arch}-apple-darwin/uv"),
            uv_version,
        ),
        (
            "pnpm/pnpm",
            "v12.31.0".into(),
            format!("pnpm-darwin-{pnpm_arch}.tar.gz"),
            "pnpm".into(),
            "12.31.0",
        ),
    ] {
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(encoder);
        for (path, contents) in [
            (
                program.as_str(),
                format!("#!/bin/sh\nprintf '%s\\n' '{version}'\n"),
            ),
            ("dist/data.txt", "adjacent manager files".into()),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_path(path).unwrap();
            header.set_mode(0o755);
            header.set_size(contents.len() as u64);
            header.set_cksum();
            tar.append(&header, contents.as_bytes()).unwrap();
        }
        let bytes = tar.into_inner().unwrap().finish().unwrap();
        let url = format!("https://github.com/{repo}/releases/download/{tag}/{asset}");
        let metadata = json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{"name":asset,"digest":format!("sha256:{}",artifact::digest(&bytes)),"browser_download_url":url}]});
        responses.insert(
            format!("https://api.github.com/repos/{repo}/releases/latest"),
            serde_json::to_vec(&metadata).unwrap(),
        );
        responses.insert(url, bytes);
    }
    Releases(responses)
}

#[test]
fn setup_creates_manager_directories_before_download_failures_and_preserves_permissions() {
    use std::os::unix::fs::PermissionsExt;
    struct Offline;
    impl Transport for Offline {
        fn get(&self, _: &str, _: usize) -> anyhow::Result<Vec<u8>> {
            anyhow::bail!("offline fixture")
        }
    }
    let (_tmp, layout, bin) = fixture();
    let setup =
        |dry_run| dependencies::setup_latest(&layout, None, None, &bin, &Offline, dry_run).unwrap();
    assert_eq!(setup(true)["success"], false);
    assert!(!bin.exists());
    assert_eq!(setup(false)["success"], false);
    for directory in [&bin, bin.parent().unwrap()] {
        assert!(directory.is_dir(), "missing {}", directory.display());
        assert_eq!(
            fs::metadata(directory).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o700)).unwrap();
    setup(false);
    assert_eq!(
        fs::metadata(&bin).unwrap().permissions().mode() & 0o777,
        0o700
    );
}
fn fixture() -> (tempfile::TempDir, Layout, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let bin = tmp.path().join(".local/bin");
    (tmp, layout, bin)
}
fn setup(layout: &Layout, bin: &Path, transport: &Releases, dry_run: bool) -> Value {
    dependencies::setup_latest(layout, None, None, bin, transport, dry_run).unwrap()
}

#[test]
fn default_setup_installs_both_official_managers_and_retains_adjacent_files() {
    let (_tmp, layout, bin) = fixture();
    let result = setup(&layout, &bin, &releases("0.14.0"), false);
    assert_eq!(result["success"], true, "{result}");
    for kind in ["uv", "pnpm"] {
        assert!(
            fs::symlink_metadata(bin.join(kind))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
    let path = bin.join("pnpm").canonicalize().unwrap();
    assert_eq!(
        fs::read_to_string(path.parent().unwrap().join("dist/data.txt")).unwrap(),
        "adjacent manager files"
    );
    let status = dependencies::status(&layout, &bin).unwrap();
    assert_eq!(status["dependencies"]["uv"]["version"], "0.14.0");
    assert_eq!(status["dependencies"]["pnpm"]["managed"], true);
    assert_eq!(status["dependencies"]["pnpm"]["configured"], true);
}

#[test]
fn setup_prepares_both_manager_downloads_concurrently_before_publication() {
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    struct Overlapping<'a> {
        responses: Releases,
        layout: &'a Layout,
        before: Vec<u8>,
        downloads: Mutex<u8>,
        ready: Condvar,
    }
    impl Transport for Overlapping<'_> {
        fn get(&self, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
            if url.contains("/download/") {
                anyhow::ensure!(
                    fs::read(self.layout.path("environments.yaml"))? == self.before,
                    "published before both downloads started"
                );
                anyhow::ensure!(
                    !self.layout.path("state/manager-transaction.yaml").exists(),
                    "worker wrote shared journal"
                );
                let mut downloads = self.downloads.lock().unwrap();
                *downloads |= if url.contains("/uv/") { 1 } else { 2 };
                self.ready.notify_all();
                let (downloads, _) = self
                    .ready
                    .wait_timeout_while(downloads, Duration::from_secs(3), |started| *started != 3)
                    .unwrap();
                anyhow::ensure!(*downloads == 3, "manager downloads did not overlap");
            }
            self.responses.get(url, limit)
        }
    }
    let (tmp, layout, bin) = fixture();
    let python = tmp.path().join("python");
    let node = tmp.path().join("node");
    program(&python, "#!/bin/sh\nprintf 'Python 3.15.0\\n'");
    program(&node, "#!/bin/sh\nprintf 'v26.0.0\\n'");
    let initial = Environments {
        runtime_paths: BTreeMap::from([
            ("python".into(), python.clone()),
            ("node".into(), node.clone()),
            ("unrelated".into(), "/user/selection".into()),
        ]),
        ..Environments::default()
    };
    clim::storage::write_yaml(&layout.path("environments.yaml"), &initial).unwrap();
    let transport = Overlapping {
        responses: releases("0.14.0"),
        layout: &layout,
        before: fs::read(layout.path("environments.yaml")).unwrap(),
        downloads: Mutex::new(0),
        ready: Condvar::new(),
    };
    let result = dependencies::setup_latest(&layout, None, None, &bin, &transport, false).unwrap();
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(result["results"][0]["backend"], "uv");
    assert_eq!(result["results"][1]["backend"], "pnpm");
    let state = Environments::load(&layout).unwrap();
    assert_eq!(state.managers.len(), 2);
    assert_eq!(state.runtime_paths, initial.runtime_paths);
    assert_eq!(
        state.uv.as_ref().unwrap().runtime.path,
        python.canonicalize().unwrap()
    );
    assert_eq!(
        state.uv.as_ref().unwrap().runtime.requested_path.as_ref(),
        Some(&python)
    );
    assert_eq!(
        state.pnpm.as_ref().unwrap().runtime.path,
        node.canonicalize().unwrap()
    );
    assert_eq!(
        state.pnpm.as_ref().unwrap().runtime.requested_path.as_ref(),
        Some(&node)
    );
    for (kind, version) in [("uv", "0.14.0"), ("pnpm", "12.31.0")] {
        assert_eq!(state.managers[kind].version, version);
        state.managers[kind].verify().unwrap();
        assert_eq!(
            fs::read_link(bin.join(kind)).unwrap(),
            state.managers[kind].path
        );
    }
    assert!(!layout.path("state/manager-transaction.yaml").exists());
}

#[test]
fn concurrent_setup_isolates_download_digest_and_worker_failures() {
    struct FailedDownload {
        responses: Releases,
        backend: &'static str,
        failure: &'static str,
    }
    impl Transport for FailedDownload {
        fn get(&self, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
            if url.contains(&format!("/{}/", self.backend)) && url.contains("/download/") {
                match self.failure {
                    "download" => anyhow::bail!("fixture unavailable"),
                    "digest" => return Ok(b"tampered".to_vec()),
                    _ => panic!("fixture worker panic"),
                }
            }
            self.responses.get(url, limit)
        }
    }
    for backend in ["uv", "pnpm"] {
        for failure in ["download", "digest", "panic"] {
            let (_tmp, layout, bin) = fixture();
            assert_eq!(
                setup(&layout, &bin, &releases("0.14.0"), false)["success"],
                true
            );
            let before = Environments::load(&layout).unwrap();
            let old = fs::read_link(bin.join(backend)).unwrap();
            let transport = FailedDownload {
                responses: releases("0.14.1"),
                backend,
                failure,
            };
            let result =
                dependencies::setup_latest(&layout, None, None, &bin, &transport, false).unwrap();
            assert_eq!(result["success"], false, "{result}");
            let state = Environments::load(&layout).unwrap();
            assert_eq!(fs::read_link(bin.join(backend)).unwrap(), old);
            assert_eq!(
                serde_json::to_value(&state.managers[backend]).unwrap(),
                serde_json::to_value(&before.managers[backend]).unwrap()
            );
            for (index, kind) in ["uv", "pnpm"].into_iter().enumerate() {
                assert_eq!(result["results"][index]["backend"], kind);
                assert_eq!(
                    result["results"][index]["status"],
                    if kind == backend {
                        "failed"
                    } else {
                        "installed"
                    }
                );
                if kind != backend {
                    assert_ne!(state.managers[kind].path, before.managers[kind].path);
                    state.managers[kind].verify().unwrap();
                }
            }
            let index = usize::from(backend == "pnpm");
            let expected = match failure {
                "download" => "fixture unavailable",
                "digest" => "SHA-256",
                _ => "worker panicked",
            };
            assert!(
                result["results"][index]["error"]
                    .as_str()
                    .unwrap()
                    .contains(expected),
                "{result}"
            );
            assert_eq!(
                fs::read_dir(layout.path(&format!("managers/{backend}/generations")))
                    .unwrap()
                    .count(),
                1
            );
            assert!(!layout.path("state/manager-transaction.yaml").exists());
        }
    }
}

#[test]
fn setup_waits_for_all_preparations_before_publishing() {
    struct SlowPnpm<'a> {
        responses: Releases,
        layout: &'a Layout,
        bin: &'a Path,
        uv_downloaded: std::sync::Mutex<bool>,
        ready: std::sync::Condvar,
    }
    impl Transport for SlowPnpm<'_> {
        fn get(&self, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
            let bytes = self.responses.get(url, limit)?;
            if url.contains("/uv/") && url.contains("/download/") {
                *self.uv_downloaded.lock().unwrap() = true;
                self.ready.notify_all();
            }
            if url.contains("/pnpm/") && url.contains("/latest") {
                let (seen, _) = self
                    .ready
                    .wait_timeout_while(
                        self.uv_downloaded.lock().unwrap(),
                        std::time::Duration::from_secs(3),
                        |seen| !*seen,
                    )
                    .unwrap();
                anyhow::ensure!(
                    *seen,
                    "uv download did not start while pnpm metadata was pending"
                );
                // Hold pnpm metadata open while the tiny uv fixture finishes preparation.
                let _ = self
                    .ready
                    .wait_timeout_while(seen, std::time::Duration::from_secs(1), |_| true)
                    .unwrap();
                anyhow::ensure!(
                    !self.layout.path("environments.yaml").exists()
                        && !self.bin.join("uv").exists()
                        && !self.layout.path("state/manager-transaction.yaml").exists(),
                    "uv was published before all preparations finished"
                );
            }
            Ok(bytes)
        }
    }
    let (_tmp, layout, bin) = fixture();
    let transport = SlowPnpm {
        responses: releases("0.14.0"),
        layout: &layout,
        bin: &bin,
        uv_downloaded: std::sync::Mutex::new(false),
        ready: std::sync::Condvar::new(),
    };
    let result = dependencies::setup_latest(&layout, None, None, &bin, &transport, false).unwrap();
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(Environments::load(&layout).unwrap().managers.len(), 2);
    assert!(!layout.path("state/manager-transaction.yaml").exists());
}

#[test]
fn concurrent_setup_preserves_selected_state_and_user_entry_changes() {
    struct Changed<'a> {
        responses: Releases,
        layout: &'a Layout,
        bin: &'a Path,
        mutation: &'static str,
    }
    impl Transport for Changed<'_> {
        fn get(&self, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
            if url.contains("/uv/") && url.contains("/download/") {
                if self.mutation == "state" {
                    let mut state = Environments::load(self.layout)?;
                    state
                        .runtime_paths
                        .insert("python".into(), "/user/new-python".into());
                    clim::storage::write_yaml(&self.layout.path("environments.yaml"), &state)?;
                } else {
                    fs::remove_file(self.bin.join("uv"))?;
                    fs::write(self.bin.join("uv"), "user entry")?;
                }
            }
            self.responses.get(url, limit)
        }
    }
    for mutation in ["state", "entry"] {
        let (_tmp, layout, bin) = fixture();
        assert_eq!(
            setup(&layout, &bin, &releases("0.14.0"), false)["success"],
            true
        );
        let before = Environments::load(&layout).unwrap();
        let transport = Changed {
            responses: releases("0.14.1"),
            layout: &layout,
            bin: &bin,
            mutation,
        };
        let result =
            dependencies::setup_latest(&layout, None, None, &bin, &transport, false).unwrap();
        assert_eq!(result["success"], false, "{result}");
        assert_eq!(result["results"][0]["status"], "failed", "{result}");
        assert_eq!(result["results"][1]["status"], "installed", "{result}");
        let state = Environments::load(&layout).unwrap();
        assert_eq!(
            serde_json::to_value(&state.managers["uv"]).unwrap(),
            serde_json::to_value(&before.managers["uv"]).unwrap()
        );
        assert_ne!(state.managers["pnpm"].path, before.managers["pnpm"].path);
        if mutation == "state" {
            assert_eq!(state.runtime_paths["python"], Path::new("/user/new-python"));
            assert_eq!(
                fs::read_link(bin.join("uv")).unwrap(),
                before.managers["uv"].path
            );
            assert!(
                result["results"][0]["error"]
                    .as_str()
                    .unwrap()
                    .contains("state changed")
            );
        } else {
            assert_eq!(fs::read_to_string(bin.join("uv")).unwrap(), "user entry");
            assert!(
                result["results"][0]["error"]
                    .as_str()
                    .unwrap()
                    .contains("refusing to replace user file")
            );
        }
        assert!(!layout.path("state/manager-transaction.yaml").exists());
    }
}

#[test]
fn setup_preview_resolves_latest_without_persistent_writes_or_artifact_downloads() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    let bin = tmp.path().join(".local/bin");
    let mut transport = releases("0.14.0");
    transport.0.retain(|url, _| url.ends_with("/latest"));
    let result = setup(&layout, &bin, &transport, true);
    assert_eq!(result["success"], true);
    assert_eq!(result["results"][0]["version"], "0.14.0");
    assert!(!layout.root.exists());
    assert!(!bin.parent().unwrap().exists());
}

#[test]
fn repeat_setup_replaces_only_recorded_links_and_preserves_old_generation() {
    let (_tmp, layout, bin) = fixture();
    assert_eq!(
        setup(&layout, &bin, &releases("0.14.0"), false)["success"],
        true
    );
    let old = bin.join("uv").canonicalize().unwrap();
    assert_eq!(
        setup(&layout, &bin, &releases("0.14.1"), false)["success"],
        true
    );
    assert_ne!(bin.join("uv").canonicalize().unwrap(), old);
    assert!(old.is_file());
    let status = dependencies::status(&layout, &bin).unwrap();
    assert_eq!(status["dependencies"]["uv"]["version"], "0.14.1");
}

fn interrupted_publication(
    layout: &Layout,
    bin: &Path,
    switched: bool,
) -> (Environments, Environments, Value) {
    assert_eq!(
        setup(layout, bin, &releases("0.14.0"), false)["success"],
        true
    );
    let before = Environments::load(layout).unwrap();
    assert_eq!(
        dependencies::setup_latest(
            layout,
            Some(Backend::Uv),
            None,
            bin,
            &releases("0.14.1"),
            false
        )
        .unwrap()["success"],
        true
    );
    let after = Environments::load(layout).unwrap();
    clim::storage::write_yaml(&layout.path("environments.yaml"), &before).unwrap();
    if !switched {
        fs::remove_file(bin.join("uv")).unwrap();
        symlink(&before.managers["uv"].path, bin.join("uv")).unwrap();
    }
    let journal = json!({"schema_version":1,"kind":"uv","bin":bin,"previous":before.managers["uv"],"old_target":before.managers["uv"].path,"before":before,"after":after});
    clim::storage::write_yaml(&layout.path("state/manager-transaction.yaml"), &journal).unwrap();
    (before, after, journal)
}

#[test]
fn manager_setup_recovers_interrupted_publication_and_is_retryable() {
    for switched in [false, true] {
        let (_tmp, layout, bin) = fixture();
        interrupted_publication(&layout, &bin, switched);
        let result = setup(&layout, &bin, &releases("0.14.1"), false);
        assert_eq!(result["success"], true, "{result}");
        assert_eq!(
            Environments::load(&layout).unwrap().managers["uv"].version,
            "0.14.1"
        );
        assert!(!layout.path("state/manager-transaction.yaml").exists());
    }
}

#[test]
fn recovery_cancels_unpublished_first_manager_without_creating_an_entry() {
    for external in [false, true] {
        let (_tmp, layout, bin) = fixture();
        let (mut before, _, mut journal) = interrupted_publication(&layout, &bin, false);
        fs::remove_file(bin.join("uv")).unwrap();
        if external {
            let path = layout.path("external-uv");
            fs::copy(&before.managers["uv"].path, &path).unwrap();
            let identity = clim::environment::Identity::capture("uv", &path, None, false).unwrap();
            before.managers.insert("uv".into(), identity.clone());
            if let Some(env) = &mut before.uv {
                env.manager = identity.clone();
            }
            journal["previous"] = serde_json::to_value(identity).unwrap();
        } else {
            before.managers.remove("uv");
            before.uv = None;
            journal["previous"] = Value::Null;
        }
        journal["before"] = serde_json::to_value(&before).unwrap();
        journal["old_target"] = Value::Null;
        clim::storage::write_yaml(&layout.path("environments.yaml"), &before).unwrap();
        clim::storage::write_yaml(&layout.path("state/manager-transaction.yaml"), &journal)
            .unwrap();
        let state = fs::read(layout.path("environments.yaml")).unwrap();
        dependencies::recover_managers(&layout).unwrap();
        assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), state);
        assert!(fs::symlink_metadata(bin.join("uv")).is_err());
        assert!(!layout.path("state/manager-transaction.yaml").exists());
    }
}

#[test]
fn manager_setup_preview_never_repairs_a_pending_publication() {
    let (_tmp, layout, bin) = fixture();
    interrupted_publication(&layout, &bin, false);
    let journal = fs::read(layout.path("state/manager-transaction.yaml")).unwrap();
    let state = fs::read(layout.path("environments.yaml")).unwrap();
    let link = fs::read_link(bin.join("uv")).unwrap();
    let result = setup(&layout, &bin, &releases("0.14.1"), true);
    assert_eq!(
        result["success"], false,
        "pending publication must be reported: {result}"
    );
    assert_eq!(
        fs::read(layout.path("state/manager-transaction.yaml")).unwrap(),
        journal
    );
    assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), state);
    assert_eq!(fs::read_link(bin.join("uv")).unwrap(), link);
    assert!(
        result["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("pending manager publication")
    );
    let status = clim::cli::run(&clim::cli::Cli {
        root: Some(layout.root.clone()),
        dry_run: false,
        json: true,
        command: clim::cli::Command::Status { verify: true },
    })
    .unwrap();
    assert_eq!(status["healthy"], false);
    assert!(status["issues"].as_array().unwrap().iter().any(|issue| {
        issue
            .as_str()
            .unwrap()
            .contains("pending manager publication")
    }));
    assert_eq!(
        fs::read(layout.path("state/manager-transaction.yaml")).unwrap(),
        journal
    );
    assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), state);
    assert_eq!(fs::read_link(bin.join("uv")).unwrap(), link);
}

#[test]
fn recovery_finishes_already_written_state_and_is_idempotent() {
    let (_tmp, layout, bin) = fixture();
    let (_, after, _) = interrupted_publication(&layout, &bin, true);
    clim::storage::write_yaml(&layout.path("environments.yaml"), &after).unwrap();
    let before = fs::read(layout.path("environments.yaml")).unwrap();
    for _ in 0..2 {
        dependencies::recover_managers(&layout).unwrap();
    }
    assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), before);
    assert!(!layout.path("state/manager-transaction.yaml").exists());
    assert_eq!(
        fs::read_link(bin.join("uv")).unwrap(),
        after.managers["uv"].path
    );
}

#[test]
fn oversized_manager_journal_is_rejected_before_link_publication() {
    let (_tmp, layout, bin) = fixture();
    assert_eq!(
        setup(&layout, &bin, &releases("0.14.0"), false)["success"],
        true
    );
    let old = fs::read_link(bin.join("uv")).unwrap();
    let mut state = Environments::load(&layout).unwrap();
    for index in 0..12_000 {
        state.runtime_paths.insert(
            format!("unrelated-{index:05}"),
            format!("/user/{}", "x".repeat(90)).into(),
        );
    }
    clim::storage::write_yaml(&layout.path("environments.yaml"), &state).unwrap();
    Environments::load(&layout).unwrap();
    let before = fs::read(layout.path("environments.yaml")).unwrap();
    let result = dependencies::setup_latest(
        &layout,
        Some(Backend::Uv),
        None,
        &bin,
        &releases("0.14.1"),
        false,
    )
    .unwrap();
    assert_eq!(result["success"], false, "{result}");
    assert!(
        result["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("YAML size limit"),
        "{result}"
    );
    assert_eq!(fs::read_link(bin.join("uv")).unwrap(), old);
    assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), before);
    assert!(!layout.path("state/manager-transaction.yaml").exists());
}

#[test]
fn recovery_rejects_alias_expanded_state_before_writing_or_removing_journal() {
    let (_tmp, layout, bin) = fixture();
    let (before, _, mut journal) = interrupted_publication(&layout, &bin, true);
    let repeated = "x".repeat((clim::storage::YAML_LIMIT * 3 / 5) as usize);
    journal["after"]["managers"]["uv"]["requested_path"] = repeated.clone().into();
    let runtime = before
        .uv
        .as_ref()
        .map(|env| serde_json::to_value(&env.runtime).unwrap())
        .unwrap_or_else(|| {
            let mut runtime = serde_json::to_value(&before.managers["uv"]).unwrap();
            runtime["kind"] = "python".into();
            runtime["version"] = "3.15.0".into();
            runtime
        });
    journal["after"]["uv"] =
        json!({"manager": journal["after"]["managers"]["uv"].clone(), "runtime": runtime});
    let yaml = yaml_serde::to_string(&journal)
        .unwrap()
        .replacen(&repeated, "*repeated_path", 1)
        .replacen(&repeated, "*repeated_path", 1)
        .replacen("*repeated_path", &format!("&repeated_path {repeated}"), 1);
    assert!(yaml.len() as u64 <= clim::storage::YAML_LIMIT);
    let path = layout.path("state/manager-transaction.yaml");
    fs::write(&path, &yaml).unwrap();
    let original = fs::read(layout.path("environments.yaml")).unwrap();
    let link = fs::read_link(bin.join("uv")).unwrap();
    let result = dependencies::recover_managers(&layout);
    assert!(result.is_err(), "oversized state was accepted");
    assert!(format!("{:#}", result.unwrap_err()).contains("size limit"));
    assert_eq!(
        fs::read(layout.path("environments.yaml")).unwrap(),
        original
    );
    assert_eq!(fs::read_to_string(path).unwrap(), yaml);
    assert_eq!(fs::read_link(bin.join("uv")).unwrap(), link);
}

#[test]
fn recovery_preserves_user_replaced_manager_links_and_journal() {
    for replacement in ["file", "link", "missing"] {
        let (_tmp, layout, bin) = fixture();
        interrupted_publication(&layout, &bin, true);
        fs::remove_file(bin.join("uv")).unwrap();
        if replacement == "file" {
            fs::write(bin.join("uv"), "user file").unwrap();
        }
        if replacement == "link" {
            symlink("/missing-user-program", bin.join("uv")).unwrap();
        }
        let state = fs::read(layout.path("environments.yaml")).unwrap();
        let result = setup(&layout, &bin, &releases("0.14.1"), false);
        assert_eq!(result["success"], false);
        assert!(layout.path("state/manager-transaction.yaml").exists());
        assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), state);
        match replacement {
            "file" => assert_eq!(fs::read_to_string(bin.join("uv")).unwrap(), "user file"),
            "link" => assert_eq!(
                fs::read_link(bin.join("uv")).unwrap(),
                Path::new("/missing-user-program")
            ),
            _ => assert!(fs::symlink_metadata(bin.join("uv")).is_err()),
        }
    }
}

#[test]
fn manager_publication_recovery_rejects_unknown_fields_or_changed_inputs() {
    for mutation in ["unknown", "state", "program", "journal-link"] {
        let (_tmp, layout, bin) = fixture();
        let (_, after, mut journal) = interrupted_publication(&layout, &bin, true);
        match mutation {
            "unknown" => {
                journal["unexpected"] = true.into();
                clim::storage::write_yaml(&layout.path("state/manager-transaction.yaml"), &journal)
                    .unwrap();
            }
            "state" => {
                let mut unrelated = Environments::load(&layout).unwrap();
                unrelated
                    .runtime_paths
                    .insert("node".into(), "/user/runtime".into());
                clim::storage::write_yaml(&layout.path("environments.yaml"), &unrelated).unwrap();
            }
            "program" => {
                fs::write(&after.managers["uv"].path, "changed").unwrap();
            }
            _ => {
                let path = layout.path("state/manager-transaction.yaml");
                let outside = layout.path("user-journal.yaml");
                fs::rename(&path, &outside).unwrap();
                symlink(&outside, path).unwrap();
            }
        }
        let state = fs::read(layout.path("environments.yaml")).unwrap();
        let result = setup(&layout, &bin, &releases("0.14.1"), false);
        assert_eq!(result["success"], false, "{mutation}: {result}");
        assert_eq!(fs::read(layout.path("environments.yaml")).unwrap(), state);
        assert!(fs::symlink_metadata(layout.path("state/manager-transaction.yaml")).is_ok());
    }
}

#[test]
fn unknown_files_and_dangling_links_are_not_taken_over() {
    for dangling in [false, true] {
        let (_tmp, layout, bin) = fixture();
        fs::create_dir_all(&bin).unwrap();
        if dangling {
            symlink("/missing-user-program", bin.join("uv")).unwrap();
        } else {
            fs::write(bin.join("uv"), "user data").unwrap();
        }
        let result = setup(&layout, &bin, &releases("0.14.0"), false);
        assert_eq!(result["success"], false);
        assert_eq!(result["results"][0]["status"], "failed");
        assert_eq!(result["results"][1]["status"], "installed");
        if dangling {
            assert_eq!(
                fs::read_link(bin.join("uv")).unwrap(),
                Path::new("/missing-user-program")
            );
        } else {
            assert_eq!(fs::read_to_string(bin.join("uv")).unwrap(), "user data");
        }
    }
}

#[test]
fn bad_artifact_digest_does_not_replace_the_working_manager() {
    let (_tmp, layout, bin) = fixture();
    setup(&layout, &bin, &releases("0.14.0"), false);
    let old = bin.join("uv").canonicalize().unwrap();
    let mut bad = releases("0.14.1");
    for (url, bytes) in &mut bad.0 {
        if url.contains("/download/0.14.1/") {
            bytes.push(1);
        }
    }
    let result = setup(&layout, &bin, &bad, false);
    assert_eq!(result["success"], false);
    assert_eq!(bin.join("uv").canonicalize().unwrap(), old);
    assert_eq!(
        dependencies::status(&layout, &bin).unwrap()["dependencies"]["uv"]["version"],
        "0.14.0"
    );
}

#[test]
fn absent_runtime_does_not_prevent_standalone_manager_installation() {
    let (_tmp, layout, bin) = fixture();
    let result = dependencies::setup_latest(
        &layout,
        Some(Backend::Uv),
        Some(Path::new("/missing-python")),
        &bin,
        &releases("0.14.0"),
        false,
    )
    .unwrap();
    assert_eq!(result["success"], true);
    assert_eq!(result["results"][0]["runtime"]["status"], "unavailable");
    assert!(bin.join("uv").is_file());
    assert!(Environments::load(&layout).unwrap().uv.is_none());
}

#[test]
fn modified_managed_program_is_reported_and_not_silently_replaced() {
    let (_tmp, layout, bin) = fixture();
    setup(&layout, &bin, &releases("0.14.0"), false);
    fs::write(bin.join("uv"), "#!/bin/sh\nprintf '0.14.1\\n'").unwrap();
    let status = dependencies::status(&layout, &bin).unwrap();
    assert_eq!(status["dependencies"]["uv"]["status"], "changed");
    assert_eq!(
        setup(&layout, &bin, &releases("0.14.1"), false)["success"],
        false
    );
}

#[test]
fn status_reports_malformed_state_without_creating_or_repairing_files() {
    let (_tmp, layout, bin) = fixture();
    fs::write(layout.path("environments.yaml"), "unknown: true\n").unwrap();
    let status = dependencies::status(&layout, &bin).unwrap();
    assert!(status["configuration_error"].is_string());
    assert!(status["dependencies"]["bash"]["version"].is_string());
    assert_eq!(
        fs::read_to_string(layout.path("environments.yaml")).unwrap(),
        "unknown: true\n"
    );
}

fn program(path: &Path, contents: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, contents).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn latest_setup_after_explicit_selection_keeps_link_ownership_and_selected_runtime() {
    let (tmp, layout, bin) = fixture();
    assert_eq!(
        setup(&layout, &bin, &releases("0.14.0"), false)["success"],
        true
    );
    let manager = tmp.path().join("external-uv");
    let python = tmp.path().join("selected-python");
    program(&manager, "#!/bin/sh\nprintf '0.14.0\\n'");
    program(&python, "#!/bin/sh\nprintf 'Python 3.15.0\\n'");
    clim::environment::setup(&layout, Backend::Uv, Some(&manager), Some(&python), false).unwrap();
    let result = dependencies::setup_latest(
        &layout,
        Some(Backend::Uv),
        None,
        &bin,
        &releases("0.14.1"),
        false,
    )
    .unwrap();
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(
        Environments::load(&layout)
            .unwrap()
            .get(Backend::Uv)
            .unwrap()
            .runtime
            .path,
        python.canonicalize().unwrap()
    );
}

#[test]
fn status_never_executes_a_modified_managed_runtime() {
    let (tmp, layout, bin) = fixture();
    assert_eq!(
        setup(&layout, &bin, &releases("0.14.0"), false)["success"],
        true
    );
    let node = tmp.path().join("managed-node");
    let marker = tmp.path().join("executed");
    program(&node, "#!/bin/sh\nprintf 'v26.0.0\\n'");
    let runtime = clim::environment::Identity::capture("node", &node, None, true).unwrap();
    let mut environments = Environments::load(&layout).unwrap();
    environments.pnpm = Some(clim::environment::Environment {
        manager: environments.managers["pnpm"].clone(),
        runtime,
    });
    clim::storage::write_yaml(&layout.path("environments.yaml"), &environments).unwrap();
    program(
        &node,
        &format!(
            "#!/bin/sh\nprintf bad > '{}'\nprintf 'v26.0.1\\n'",
            marker.display()
        ),
    );
    let status = dependencies::status(&layout, &bin).unwrap();
    assert_eq!(status["dependencies"]["node"]["status"], "changed");
    assert!(
        !marker.exists(),
        "status executed a changed managed runtime"
    );
}

#[test]
fn changed_state_is_rejected_before_publishing_a_new_link() {
    struct FailingState<'a> {
        responses: Releases,
        path: &'a Path,
    }
    impl Transport for FailingState<'_> {
        fn get(&self, url: &str, limit: usize) -> anyhow::Result<Vec<u8>> {
            if url.contains("/download/") {
                fs::remove_file(self.path)?;
                fs::create_dir(self.path)?;
            }
            self.responses.get(url, limit)
        }
    }
    let (_tmp, layout, bin) = fixture();
    assert_eq!(
        setup(&layout, &bin, &releases("0.14.0"), false)["success"],
        true
    );
    let old = fs::read_link(bin.join("uv")).unwrap();
    let path = layout.path("environments.yaml");
    let transport = FailingState {
        responses: releases("0.14.1"),
        path: &path,
    };
    let result =
        dependencies::setup_latest(&layout, Some(Backend::Uv), None, &bin, &transport, false)
            .unwrap();
    assert_eq!(result["success"], false);
    assert!(
        result["results"][0]["error"]
            .as_str()
            .unwrap()
            .contains("refusing non-regular state file")
    );
    assert_eq!(fs::read_link(bin.join("uv")).unwrap(), old);
    assert!(old.is_file());
    assert!(!layout.path("state/manager-transaction.yaml").exists());
}

#[test]
fn linked_manager_bin_is_rejected_without_touching_its_target() {
    let (tmp, layout, bin) = fixture();
    let target = tmp.path().join("user-bin");
    fs::create_dir_all(&target).unwrap();
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    symlink(&target, &bin).unwrap();
    assert!(
        dependencies::setup_latest(&layout, None, None, &bin, &releases("0.14.0"), false).is_err()
    );
    assert_eq!(fs::read_dir(target).unwrap().count(), 0);
}

#[test]
fn standalone_manager_does_not_substitute_a_missing_selected_runtime() {
    let (_tmp, layout, bin) = fixture();
    dependencies::setup_latest(
        &layout,
        Some(Backend::Uv),
        Some(Path::new("/missing-python")),
        &bin,
        &releases("0.14.0"),
        false,
    )
    .unwrap();
    let error = Environments::load(&layout)
        .unwrap()
        .get(Backend::Uv)
        .unwrap_err();
    assert!(format!("{error:#}").contains("/missing-python"));
}

fn pnpm_with_link(target: &str, symbolic: bool) -> Releases {
    let mut responses = releases("0.14.0");
    let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(encoder);
    for (path, contents) in [
        ("pnpm", "#!/bin/sh\nprintf '12.31.0\\n'"),
        ("dist/data.txt", "adjacent manager files"),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_path(path).unwrap();
        header.set_mode(0o755);
        header.set_size(contents.len() as u64);
        header.set_cksum();
        tar.append(&header, contents.as_bytes()).unwrap();
    }
    let mut header = tar::Header::new_gnu();
    header.set_path("dist/copy.txt").unwrap();
    header.set_entry_type(if symbolic {
        tar::EntryType::Symlink
    } else {
        tar::EntryType::Link
    });
    header.set_link_name(target).unwrap();
    header.set_mode(0o644);
    header.set_size(0);
    header.set_cksum();
    tar.append(&header, &[][..]).unwrap();
    let bytes = tar.into_inner().unwrap().finish().unwrap();
    let url = responses
        .0
        .keys()
        .find(|url| url.contains("pnpm/pnpm/releases/download/"))
        .unwrap()
        .clone();
    let metadata_url = "https://api.github.com/repos/pnpm/pnpm/releases/latest";
    let mut metadata: Value = serde_json::from_slice(&responses.0[metadata_url]).unwrap();
    metadata["assets"][0]["digest"] = format!("sha256:{}", artifact::digest(&bytes)).into();
    responses
        .0
        .insert(metadata_url.into(), serde_json::to_vec(&metadata).unwrap());
    responses.0.insert(url, bytes);
    responses
}

#[test]
fn official_manager_hard_links_are_materialized_as_independent_regular_files() {
    let (_tmp, layout, bin) = fixture();
    let responses = pnpm_with_link("dist/data.txt", false);
    let result =
        dependencies::setup_latest(&layout, Some(Backend::Pnpm), None, &bin, &responses, false)
            .unwrap();
    assert_eq!(result["success"], true, "{result}");
    let payload = bin
        .join("pnpm")
        .canonicalize()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let copy = payload.join("dist/copy.txt");
    assert!(fs::symlink_metadata(&copy).unwrap().is_file());
    assert_eq!(fs::read_to_string(&copy).unwrap(), "adjacent manager files");
    fs::write(payload.join("dist/data.txt"), "changed original").unwrap();
    assert_eq!(fs::read_to_string(&copy).unwrap(), "adjacent manager files");
    let url = responses
        .0
        .keys()
        .find(|url| url.contains("/download/") && url.contains("pnpm/pnpm"))
        .unwrap();
    assert!(
        artifact::unpack(
            &responses.0[url],
            clim::config::Format::TarGz,
            &layout.path("ordinary-payload")
        )
        .is_err()
    );
}

#[test]
fn manager_hard_link_policy_rejects_escape_missing_targets_and_symbolic_links() {
    for (target, symbolic) in [
        ("../../outside", false),
        ("/etc/passwd", false),
        ("dist/missing", false),
        ("dist/copy.txt", false),
        ("dist/data.txt", true),
    ] {
        let (_tmp, layout, bin) = fixture();
        let result = dependencies::setup_latest(
            &layout,
            Some(Backend::Pnpm),
            None,
            &bin,
            &pnpm_with_link(target, symbolic),
            false,
        )
        .unwrap();
        assert_eq!(result["success"], false, "{target}: {result}");
        assert!(!bin.join("pnpm").exists());
    }
}

#[test]
fn latest_setup_preserves_failed_managed_runtime_identity_without_executing_it() {
    let (tmp, layout, bin) = fixture();
    setup(&layout, &bin, &releases("0.14.0"), false);
    let node = tmp.path().join("managed-node");
    let marker = tmp.path().join("executed");
    program(&node, "#!/bin/sh\nprintf 'v26.0.0\\n'");
    let runtime = clim::environment::Identity::capture("node", &node, None, true).unwrap();
    let mut environments = Environments::load(&layout).unwrap();
    environments.pnpm = Some(clim::environment::Environment {
        manager: environments.managers["pnpm"].clone(),
        runtime,
    });
    clim::storage::write_yaml(&layout.path("environments.yaml"), &environments).unwrap();
    program(
        &node,
        &format!(
            "#!/bin/sh\nprintf bad > '{}'\nprintf 'v26.0.1\\n'",
            marker.display()
        ),
    );
    let result = dependencies::setup_latest(
        &layout,
        Some(Backend::Pnpm),
        None,
        &bin,
        &releases("0.14.0"),
        false,
    )
    .unwrap();
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(result["results"][0]["runtime"]["status"], "unavailable");
    let saved = Environments::load(&layout).unwrap();
    assert!(
        saved.get(Backend::Pnpm).is_err(),
        "changed managed runtime became trusted external input"
    );
    let status = dependencies::status(&layout, &bin).unwrap();
    assert_eq!(status["dependencies"]["node"]["status"], "changed");
    assert!(
        !marker.exists(),
        "changed managed runtime was executed after setup"
    );
}

#[test]
fn status_before_init_probes_discovered_pnpm_with_discovered_node() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("cli");
    let path = tmp.path().join("custom-path");
    fs::create_dir(&path).unwrap();
    program(&path.join("node"), "#!/bin/sh\nprintf 'v26.0.0\\n'");
    program(
        &path.join("pnpm"),
        "#!/bin/sh\nnode --version >/dev/null || exit $?\nprintf '12.31.0\\n'",
    );
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_clim"))
        .args(["--root", root.to_str().unwrap(), "status", "--json"])
        .env("PATH", &path)
        .env("HOME", tmp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let status: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(status["dependencies"]["node"]["status"], "ready");
    assert_eq!(
        status["dependencies"]["pnpm"]["status"], "ready",
        "{status}"
    );
    assert!(!root.exists());
}

#[test]
fn mismatched_runtime_kinds_are_rejected_before_execution_or_setup_publication() {
    let (tmp, layout, bin) = fixture();
    setup(&layout, &bin, &releases("0.14.0"), false);
    let wrong = tmp.path().join("wrong-runtime");
    let marker = tmp.path().join("executed");
    program(
        &wrong,
        &format!(
            "#!/bin/sh\nprintf bad > '{}'\nprintf 'v26.0.0\\n'",
            marker.display()
        ),
    );
    let runtime = clim::environment::Identity::capture("node", &wrong, None, true).unwrap();
    fs::remove_file(&marker).unwrap();
    let mut environments = Environments::load(&layout).unwrap();
    environments.uv = Some(clim::environment::Environment {
        manager: environments.managers["uv"].clone(),
        runtime,
    });
    clim::storage::write_yaml(&layout.path("environments.yaml"), &environments).unwrap();
    let before = fs::read_link(bin.join("uv")).unwrap();
    let status = dependencies::status(&layout, &bin).unwrap();
    assert_eq!(
        status["dependencies"]["python"]["status"], "unavailable",
        "{status}"
    );
    assert_eq!(status["backends"]["uv"]["ready"], false);
    assert!(environments.get(Backend::Uv).is_err());
    assert!(!marker.exists(), "mismatched runtime was executed");
    let result = dependencies::setup_latest(
        &layout,
        Some(Backend::Uv),
        None,
        &bin,
        &releases("0.14.1"),
        false,
    )
    .unwrap();
    assert_eq!(result["success"], false, "{result}");
    assert_eq!(fs::read_link(bin.join("uv")).unwrap(), before);
    assert!(!marker.exists());
}
