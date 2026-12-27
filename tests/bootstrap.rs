use clim::{artifact, config::Backend, environment, network::Transport, storage::Layout};
use std::{collections::BTreeMap, fs};
struct Download(BTreeMap<String, Vec<u8>>);
impl Transport for Download {
    fn get(&self, url: &str, _: usize) -> anyhow::Result<Vec<u8>> {
        self.0
            .get(url)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("unexpected URL"))
    }
}
fn fixture() -> (tempfile::TempDir, Layout, std::path::PathBuf, Download) {
    let temp = tempfile::tempdir().unwrap();
    let layout = Layout::new(temp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let node = b"#!/bin/sh\nprintf 'v24.1.0\\n'".to_vec();
    let pnpm = b"#!/bin/sh\nprintf '10.19.0\\n'".to_vec();
    let manifest = temp.path().join("bootstrap.yaml");
    fs::write(&manifest,format!("schema_version: 1\nprograms:\n  node:\n    source:\n      kind: url\n      url: https://example.org/node\n      sha256: {}\n      format: raw\n    command: artifact\n  pnpm:\n    source:\n      kind: url\n      url: https://example.org/pnpm\n      sha256: {}\n      format: raw\n    command: artifact\n",artifact::digest(&node),artifact::digest(&pnpm))).unwrap();
    (
        temp,
        layout,
        manifest,
        Download(BTreeMap::from([
            ("https://example.org/node".into(), node),
            ("https://example.org/pnpm".into(), pnpm),
        ])),
    )
}
#[test]
fn verified_bootstrap_prepares_immutable_private_programs() {
    let (_temp, l, path, download) = fixture();
    environment::setup_manifest(&l, Backend::Pnpm, &path, &download, false).unwrap();
    let env = environment::Environments::load(&l)
        .unwrap()
        .get(Backend::Pnpm)
        .unwrap();
    assert!(env.runtime.managed && env.manager.managed);
    assert!(env.runtime.path.starts_with(l.path("runtimes")));
    assert!(env.manager.path.starts_with(l.path("managers")));
    assert!(l.path("bin").read_dir().unwrap().next().is_none());
}
#[test]
fn bootstrap_preview_does_not_install_or_write_environment() {
    let (_temp, l, path, download) = fixture();
    environment::setup_manifest(&l, Backend::Pnpm, &path, &download, true).unwrap();
    assert!(!l.path("environments.yaml").exists());
    assert!(l.path("managers").read_dir().unwrap().next().is_none());
    assert!(l.path("runtimes").read_dir().unwrap().next().is_none());
}
