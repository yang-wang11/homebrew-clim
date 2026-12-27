use super::*;
use crate::{artifact, lifecycle, network::Transport};
use std::{
    fs,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const BINARY: &[u8] = b"#!/bin/sh\necho batch fixture\n";
const SCRIPT: &[u8] = b"#!/bin/bash\nmkdir -p \"$CLIM_INSTALL_PREFIX/bin\"\nprintf '#!/bin/sh\\necho script fixture\\n' > \"$CLIM_INSTALL_PREFIX/bin/tool\"\nchmod +x \"$CLIM_INSTALL_PREFIX/bin/tool\"\n";

struct Downloads {
    active: AtomicUsize,
    peak: AtomicUsize,
    gate: (Mutex<bool>, Condvar),
    fail: Option<String>,
    panic: Option<String>,
    conflict: Option<PathBuf>,
}

impl Downloads {
    fn new(wait_for_ten: bool) -> Self {
        Self {
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            gate: (Mutex::new(!wait_for_ten), Condvar::new()),
            fail: None,
            panic: None,
            conflict: None,
        }
    }
}

impl Transport for Downloads {
    fn get(&self, url: &str, _: usize) -> Result<Vec<u8>> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(active, Ordering::SeqCst);
        let (lock, ready) = &self.gate;
        let mut open = lock.lock().unwrap();
        if active >= 10 {
            *open = true;
            ready.notify_all();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while !*open {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let (next, timeout) = ready.wait_timeout(open, remaining).unwrap();
            open = next;
            if timeout.timed_out() {
                *open = true;
                ready.notify_all();
            }
        }
        drop(open);
        self.active.fetch_sub(1, Ordering::SeqCst);
        if self.panic.as_deref() == Some(url) {
            panic!("fixture download panic");
        }
        ensure!(
            self.fail.as_deref() != Some(url),
            "fixture download failure"
        );
        if url.ends_with("tool-01")
            && let Some(path) = &self.conflict
        {
            fs::write(path, b"user-owned entry")?;
        }
        Ok(if url.ends_with(".sh") { SCRIPT } else { BINARY }.to_vec())
    }
}

fn registrations(layout: &Layout, count: usize) -> Config {
    let mut config = Config::default();
    for n in 0..count {
        let id = format!("tool-{n:02}");
        let url = format!("https://example.org/{id}");
        let command = format!("{id}=artifact");
        let digest = artifact::digest(BINARY);
        let cli = Cli::try_parse_from([
            "clim",
            "register",
            &id,
            "--backend",
            "binary",
            "--url",
            &url,
            "--sha256",
            &digest,
            "--command",
            &command,
        ])
        .unwrap();
        let Command::Register(register) = cli.command else {
            unreachable!()
        };
        config = register.configuration(&config).unwrap();
    }
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    config
}

fn install_all(layout: &Layout, config: &Config, transport: &Downloads) -> Value {
    batch_with_transport(
        layout,
        config,
        &Targets {
            id: None,
            all: true,
        },
        transport,
        false,
        false,
        None,
    )
    .unwrap()
}

#[test]
fn installs_more_than_ten_tools_with_ten_overlapping_downloads_and_complete_index() {
    // A serial loop or an unbounded worker per tool violates this observable limit.
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let config = registrations(&layout, 23);
    let downloads = Downloads::new(true);
    let result = install_all(&layout, &config, &downloads);
    assert_eq!(downloads.peak.load(Ordering::SeqCst), 10);
    assert_eq!(result["success"], true, "{result}");
    let results = result["results"].as_array().unwrap();
    assert_eq!(results.len(), 23);
    let index: BTreeMap<String, lifecycle::Receipt> =
        crate::storage::read_yaml(&layout.path("installed.yaml")).unwrap();
    assert_eq!(index.len(), 23);
    for (n, value) in results.iter().enumerate() {
        let id = format!("tool-{n:02}");
        assert_eq!(value["id"], id);
        assert_eq!(value["status"], "installed", "{value}");
        let receipt = lifecycle::current(&layout, &id).unwrap().unwrap();
        receipt.verify(&layout).unwrap();
        assert_eq!(index[&id].generation, receipt.generation);
        verify_command_links(&layout, &id, &receipt.exports).unwrap();
    }
    assert!(!layout.path("state/transaction.yaml").exists());
}

#[test]
fn failed_and_panicking_downloads_preserve_old_installation_and_finish_other_tools() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let config = registrations(&layout, 13);
    let plan = lifecycle::make_plan(&layout, &config, "tool-01", &Downloads::new(false)).unwrap();
    let old = lifecycle::prepare(&layout, &plan, &Downloads::new(false)).unwrap();
    lifecycle::activate(&layout, old.clone()).unwrap();
    let mut downloads = Downloads::new(true);
    downloads.fail = Some("https://example.org/tool-01".into());
    downloads.panic = Some("https://example.org/tool-02".into());
    let result = install_all(&layout, &config, &downloads);
    assert_eq!(result["success"], false);
    assert_eq!(result["results"].as_array().unwrap().len(), 13);
    for (n, value) in result["results"].as_array().unwrap().iter().enumerate() {
        assert_eq!(value["id"], format!("tool-{n:02}"));
        assert_eq!(
            value["status"],
            if n == 1 || n == 2 {
                "failed"
            } else {
                "installed"
            }
        );
    }
    assert_eq!(
        lifecycle::current(&layout, "tool-01")
            .unwrap()
            .unwrap()
            .generation,
        old.generation
    );
    old.verify(&layout).unwrap();
    assert!(lifecycle::current(&layout, "tool-02").unwrap().is_none());
    assert!(!layout.path("state/transaction.yaml").exists());
    let index: BTreeMap<String, lifecycle::Receipt> =
        crate::storage::read_yaml(&layout.path("installed.yaml")).unwrap();
    assert_eq!(index.len(), 12);
    assert!(fs::read_link(layout.path("bin/tool-01")).is_ok());
}

#[test]
fn mixed_binary_and_bash_tools_share_the_ten_worker_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let mut config = registrations(&layout, 12);
    for (n, (id, tool)) in config.tools.iter_mut().enumerate() {
        if n % 2 == 1 {
            tool.backend = Backend::Bash;
            tool.source = Some(Source::Script {
                url: format!("https://example.org/{id}.sh"),
                sha256: artifact::digest(SCRIPT),
                trusted: true,
                args: vec![],
                env: BTreeMap::new(),
            });
            tool.commands = BTreeMap::from([(id.clone(), "payload/bin/tool".into())]);
        }
    }
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let downloads = Downloads::new(true);
    let result = install_all(&layout, &config, &downloads);
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(downloads.peak.load(Ordering::SeqCst), 10);
    for (n, id) in config.tools.keys().enumerate() {
        let receipt = lifecycle::current(&layout, id).unwrap().unwrap();
        receipt.verify(&layout).unwrap();
        verify_command_links(&layout, id, &receipt.exports).unwrap();
        let output = std::process::Command::new(layout.path(&format!("bin/{id}")))
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            output.stdout,
            if n % 2 == 1 {
                b"script fixture\n".as_slice()
            } else {
                b"batch fixture\n".as_slice()
            }
        );
    }
    assert!(!layout.path("state/transaction.yaml").exists());
}

#[test]
fn activation_conflict_preserves_user_entry_and_publishes_other_tools() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let config = registrations(&layout, 13);
    let mut downloads = Downloads::new(true);
    downloads.conflict = Some(layout.path("bin/tool-01"));
    let result = install_all(&layout, &config, &downloads);
    assert_eq!(result["success"], false, "{result}");
    for (n, value) in result["results"].as_array().unwrap().iter().enumerate() {
        assert_eq!(value["id"], format!("tool-{n:02}"));
        assert_eq!(
            value["status"],
            if n == 1 { "failed" } else { "installed" },
            "{value}"
        );
    }
    assert_eq!(
        fs::read(layout.path("bin/tool-01")).unwrap(),
        b"user-owned entry"
    );
    assert!(lifecycle::current(&layout, "tool-01").unwrap().is_none());
    let index: BTreeMap<String, lifecycle::Receipt> =
        crate::storage::read_yaml(&layout.path("installed.yaml")).unwrap();
    assert_eq!(index.len(), 12);
    assert!(!layout.path("state/transaction.yaml").exists());
}

#[test]
fn batch_previews_write_nothing_and_updates_skip_verified_generations() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let config = registrations(&layout, 13);
    let config_bytes = fs::read(layout.path("tools.yaml")).unwrap();
    let preview_downloads = Downloads::new(false);
    let preview = batch_with_transport(
        &layout,
        &config,
        &Targets {
            id: None,
            all: true,
        },
        &preview_downloads,
        false,
        true,
        None,
    )
    .unwrap();
    assert_eq!(preview["success"], true, "{preview}");
    assert!(
        preview["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|value| value["status"] == "planned")
    );
    assert_eq!(preview_downloads.peak.load(Ordering::SeqCst), 0);
    assert_eq!(fs::read(layout.path("tools.yaml")).unwrap(), config_bytes);
    assert_eq!(fs::read_dir(layout.path("tools")).unwrap().count(), 0);
    assert!(!layout.path("installed.yaml").exists());
    let installed = install_all(&layout, &config, &Downloads::new(true));
    assert_eq!(installed["success"], true, "{installed}");
    let update_downloads = Downloads::new(false);
    let updated = batch_with_transport(
        &layout,
        &config,
        &Targets {
            id: None,
            all: true,
        },
        &update_downloads,
        true,
        false,
        None,
    )
    .unwrap();
    assert_eq!(updated["success"], true, "{updated}");
    for (old, new) in installed["results"]
        .as_array()
        .unwrap()
        .iter()
        .zip(updated["results"].as_array().unwrap())
    {
        assert_eq!(new["id"], old["id"]);
        assert_eq!(new["status"], "up-to-date");
        let receipt = lifecycle::current(&layout, new["id"].as_str().unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(json!(receipt.generation), old["generation"]);
    }
    assert_eq!(update_downloads.peak.load(Ordering::SeqCst), 0);
    assert!(!layout.path("state/transaction.yaml").exists());
}

#[test]
fn empty_batch_has_no_downloads_or_installation_state() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let config = registrations(&layout, 0);
    let downloads = Downloads::new(false);
    assert_eq!(
        install_all(&layout, &config, &downloads),
        json!({"success":true,"results":[]})
    );
    assert_eq!(downloads.peak.load(Ordering::SeqCst), 0);
    assert!(!layout.path("installed.yaml").exists());
}

mod process_tests;
