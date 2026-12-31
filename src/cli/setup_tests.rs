use super::*;
use crate::{artifact, network::Transport, storage::Layout};
use std::{
    collections::BTreeMap,
    fs,
    sync::atomic::{AtomicBool, Ordering},
};

struct Fixture {
    tool_downloads: AtomicBool,
    fail_uv: bool,
}
impl Transport for Fixture {
    fn get(&self, url: &str, _: usize) -> Result<Vec<u8>> {
        if url == "https://example.org/demo" || url == "https://herdr.dev/install.sh" {
            ensure!(
                !self.tool_downloads.swap(true, Ordering::Relaxed),
                "unchanged tools were downloaded again"
            );
            return Ok(if url.contains("herdr") {
                INSTALLER.to_vec()
            } else {
                BINARY.to_vec()
            });
        }
        let uv = url.contains("/uv/");
        ensure!(!uv || !self.fail_uv, "uv fixture unavailable");
        let kind = if uv { "uv" } else { "pnpm" };
        let version = if uv { "0.14.0" } else { "12.31.0" };
        let bytes = format!("#!/bin/sh\necho {kind} {version}\n").into_bytes();
        let mut archive = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        let arch = if std::env::consts::ARCH == "aarch64" {
            "aarch64"
        } else {
            "x86_64"
        };
        let executable = if uv {
            format!("uv-{arch}-apple-darwin/uv")
        } else {
            "pnpm".into()
        };
        archive.append_data(&mut header, executable, bytes.as_slice())?;
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gzip, &archive.into_inner()?)?;
        let archive = gzip.finish()?;
        if url.contains("/latest") {
            let arch = if std::env::consts::ARCH == "aarch64" {
                "aarch64"
            } else {
                "x86_64"
            };
            let name = if uv {
                format!("uv-{arch}-apple-darwin.tar.gz")
            } else {
                format!(
                    "pnpm-darwin-{}.tar.gz",
                    if arch == "aarch64" { "arm64" } else { "x64" }
                )
            };
            return Ok(serde_json::to_vec(
                &json!({"tag_name":if uv { version.into() } else { format!("v{version}") },"draft":false,"prerelease":false,"assets":[{"name":name,"browser_download_url":format!("https://github.com/{}/{kind}/download/{name}",if uv { "astral-sh" } else { "pnpm" }),"digest":format!("sha256:{}",artifact::digest(&archive))}]}),
            )?);
        }
        Ok(archive)
    }
}
const BINARY: &[u8] = b"#!/bin/sh\necho demo 1.2.3\n";
const INSTALLER: &[u8] = b"#!/bin/bash\nmkdir -p \"$HERDR_INSTALL_DIR\"\nprintf '#!/bin/sh\\necho herdr\\n' > \"$HERDR_INSTALL_DIR/herdr\"\nchmod +x \"$HERDR_INSTALL_DIR/herdr\"\n";
fn config(script: bool, trusted: bool) -> Config {
    let cli = Cli::try_parse_from(
        [
            "clim",
            "register",
            if script { "herdr" } else { "demo" },
            "--backend",
            if script { "bash" } else { "binary" },
            "--url",
            if script {
                "https://herdr.dev/install.sh"
            } else {
                "https://example.org/demo"
            },
            "--sha256",
            &artifact::digest(if script { INSTALLER } else { BINARY }),
            "--version",
            if script { "latest" } else { "1.2.3" },
            "--command",
            if script {
                "herdr=payload/bin/herdr"
            } else {
                "demo=artifact"
            },
        ]
        .into_iter()
        .chain(trusted.then_some("--allow-script")),
    )
    .unwrap();
    let Command::Register(register) = cli.command else {
        unreachable!()
    };
    register.configuration(&Config::default()).unwrap()
}

#[test]
fn bare_setup_installs_registered_pins_and_skips_verified_tools() {
    for script in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        let config = config(script, script);
        write_yaml(&layout.path("tools.yaml"), &config).unwrap();
        let bin = tmp.path().join(".local/bin");
        let transport = Fixture {
            tool_downloads: AtomicBool::new(false),
            fail_uv: false,
        };
        let result = setup_registered(&layout, &config, &bin, &transport, false).unwrap();
        assert_eq!(result["success"], true, "{result}");
        assert_eq!(
            result["tools"]["results"][0]["status"], "installed",
            "{result}"
        );
        let id = if script { "herdr" } else { "demo" };
        assert!(layout.path(&format!("bin/{id}")).is_file());
        assert!(bin.join("uv").is_file());
        assert!(bin.join("pnpm").is_file());
        let result = setup_registered(&layout, &config, &bin, &transport, false).unwrap();
        assert_eq!(
            result["tools"]["results"][0]["status"], "up-to-date",
            "{result}"
        );
        fs::remove_file(layout.path(&format!("bin/{id}"))).unwrap();
        fs::write(layout.path(&format!("bin/{id}")), b"user entry").unwrap();
        let result = setup_registered(&layout, &config, &bin, &transport, false).unwrap();
        assert_eq!(result["success"], false);
        assert_eq!(
            fs::read(layout.path(&format!("bin/{id}"))).unwrap(),
            b"user entry"
        );
    }
}

#[test]
fn bare_setup_continues_tools_after_manager_failure_and_rejects_untrusted_scripts() {
    for script in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        let config = config(script, false);
        write_yaml(&layout.path("tools.yaml"), &config).unwrap();
        let transport = Fixture {
            tool_downloads: AtomicBool::new(false),
            fail_uv: true,
        };
        let result = setup_registered(
            &layout,
            &config,
            &tmp.path().join(".local/bin"),
            &transport,
            false,
        )
        .unwrap();
        assert_eq!(result["success"], false);
        assert_eq!(result["results"][0]["status"], "failed");
        assert_eq!(result["results"][1]["status"], "installed");
        assert_eq!(
            result["tools"]["results"][0]["status"],
            if script { "failed" } else { "installed" },
            "{result}"
        );
        assert_eq!(transport.tool_downloads.load(Ordering::Relaxed), !script);
    }
}

#[test]
fn bare_setup_preview_does_not_create_directories_or_download_tools() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    let bin = tmp.path().join(".local/bin");
    let transport = Fixture {
        tool_downloads: AtomicBool::new(false),
        fail_uv: false,
    };
    let result = setup_registered(&layout, &config(false, false), &bin, &transport, true).unwrap();
    assert_eq!(
        result["tools"]["results"][0]["status"], "planned",
        "{result}"
    );
    assert!(!layout.root.exists());
    assert!(!bin.exists());
    assert!(!transport.tool_downloads.load(Ordering::Relaxed));
}

#[test]
fn bare_setup_keeps_tools_independent_of_manager_directory_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let config = config(false, false);
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let bin = tmp.path().join(".local/bin");
    fs::create_dir_all(bin.parent().unwrap()).unwrap();
    fs::write(&bin, b"user directory conflict").unwrap();
    let transport = Fixture {
        tool_downloads: AtomicBool::new(false),
        fail_uv: false,
    };
    let result = setup_registered(&layout, &config, &bin, &transport, false).unwrap();
    assert_eq!(result["success"], false, "{result}");
    assert_eq!(result["results"][0]["status"], "failed", "{result}");
    assert_eq!(
        result["tools"]["results"][0]["status"], "installed",
        "{result}"
    );
    assert_eq!(fs::read(&bin).unwrap(), b"user directory conflict");

    fs::write(
        layout.path("state/manager-transaction.yaml"),
        b"invalid journal",
    )
    .unwrap();
    let result = setup_registered(&layout, &config, &bin, &transport, false);
    assert!(
        result.is_err(),
        "pending recovery must remain a global safety gate"
    );
    assert_eq!(
        fs::read(layout.path("state/manager-transaction.yaml")).unwrap(),
        b"invalid journal"
    );
}

struct LanguageMetadata(Fixture);
impl Transport for LanguageMetadata {
    fn get(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        if url.starts_with("https://pypi.org/") {
            return Ok(br#"{"info":{"version":"1.2.3"}}"#.to_vec());
        }
        if url.starts_with("https://registry.npmjs.org/") {
            return Ok(br#"{"version":"1.2.3","dist":{"integrity":"sha512-example"}}"#.to_vec());
        }
        self.0.get(url, limit)
    }
}
fn language_config(backend: Backend) -> Config {
    let kind = if backend == Backend::Uv { "uv" } else { "pnpm" };
    let cli = Cli::try_parse_from([
        "clim",
        "register",
        "ruff",
        "--backend",
        kind,
        "--version",
        "1.2.3",
    ])
    .unwrap();
    let Command::Register(register) = cli.command else {
        unreachable!()
    };
    register.configuration(&Config::default()).unwrap()
}
fn language_runtime(layout: &Layout, backend: Backend) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let (kind, version) = if backend == Backend::Uv {
        ("python", "Python 3.13.1")
    } else {
        ("node", "v22.1.0")
    };
    let program = layout.path(&format!("selected-{kind}"));
    fs::write(&program, format!("#!/bin/sh\necho '{version}'\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    write_yaml(
        &layout.path("environments.yaml"),
        &crate::environment::Environments {
            runtime_paths: BTreeMap::from([(kind.into(), program.clone())]),
            ..Default::default()
        },
    )
    .unwrap();
    program
}

#[test]
fn bare_setup_plans_language_tools_before_managers_exist_without_writes() {
    for backend in [Backend::Uv, Backend::Pnpm] {
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        let runtime = language_runtime(&layout, backend);
        let config = language_config(backend);
        write_yaml(&layout.path("tools.yaml"), &config).unwrap();
        let original = fs::read(layout.path("environments.yaml")).unwrap();
        let transport = LanguageMetadata(Fixture {
            tool_downloads: AtomicBool::new(false),
            fail_uv: false,
        });
        let bin = tmp.path().join(".local/bin");
        let result = setup_registered(&layout, &config, &bin, &transport, true).unwrap();
        assert_eq!(result["success"], true, "{backend:?}: {result}");
        assert_eq!(
            result["tools"]["results"][0]["status"], "planned",
            "{result}"
        );
        assert_eq!(result["tools"]["results"][0]["target_version"], "1.2.3");
        assert_eq!(
            fs::read(layout.path("environments.yaml")).unwrap(),
            original
        );
        assert!(!bin.exists());
        assert_eq!(fs::read_dir(layout.path("tools")).unwrap().count(), 0);
        fs::remove_file(runtime).unwrap();
        let result = setup_registered(&layout, &config, &bin, &transport, true).unwrap();
        assert_eq!(
            result["success"], false,
            "missing runtime accepted: {result}"
        );
        assert_eq!(result["tools"]["results"][0]["status"], "failed");
        assert_eq!(
            fs::read(layout.path("environments.yaml")).unwrap(),
            original
        );
    }
}

struct UvInstallFixture {
    metadata: LanguageMetadata,
    downloads: std::sync::atomic::AtomicUsize,
}
impl Transport for UvInstallFixture {
    fn get(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        if !url.contains("/uv/") {
            return self.metadata.get(url, limit);
        }
        let bytes = b"#!/bin/sh\nif [ \"$1\" = --version ]; then echo 'uv 0.14.0'; exit; fi\nmkdir -p \"$UV_TOOL_BIN_DIR\" \"$UV_TOOL_DIR/ruff/lib/python3.13/site-packages/ruff-1.2.3.dist-info\"\nprintf 'Name: ruff\\nVersion: 1.2.3\\n' > \"$UV_TOOL_DIR/ruff/lib/python3.13/site-packages/ruff-1.2.3.dist-info/METADATA\"\nprintf '#!/bin/sh\\nexit 0\\n' > \"$UV_TOOL_BIN_DIR/ruff\"\nchmod +x \"$UV_TOOL_BIN_DIR/ruff\"";
        let mut archive = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        let arch = std::env::consts::ARCH;
        archive.append_data(
            &mut header,
            format!("uv-{arch}-apple-darwin/uv"),
            bytes.as_slice(),
        )?;
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gzip, &archive.into_inner()?)?;
        let archive = gzip.finish()?;
        if url.ends_with("/latest") {
            let mut metadata: Value = serde_json::from_slice(&self.metadata.get(url, limit)?)?;
            metadata["assets"][0]["digest"] =
                format!("sha256:{}", artifact::digest(&archive)).into();
            Ok(serde_json::to_vec(&metadata)?)
        } else {
            self.downloads.fetch_add(1, Ordering::Relaxed);
            Ok(archive)
        }
    }
}

#[test]
fn bare_setup_reuses_verified_language_managers_and_tool_generations() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    language_runtime(&layout, Backend::Uv);
    let config = language_config(Backend::Uv);
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let transport = UvInstallFixture {
        metadata: LanguageMetadata(Fixture {
            tool_downloads: AtomicBool::new(false),
            fail_uv: false,
        }),
        downloads: std::sync::atomic::AtomicUsize::new(0),
    };
    let bin = tmp.path().join(".local/bin");
    let first = setup_registered(&layout, &config, &bin, &transport, false).unwrap();
    assert_eq!(first["success"], true, "{first}");
    let manager_links: Vec<_> = ["uv", "pnpm"]
        .into_iter()
        .map(|kind| fs::read_link(bin.join(kind)).unwrap())
        .collect();
    let receipt = crate::lifecycle::current(&layout, "ruff").unwrap().unwrap();
    let second = setup_registered(&layout, &config, &bin, &transport, false).unwrap();
    assert_eq!(second["success"], true, "{second}");
    assert_eq!(
        second["tools"]["results"][0]["status"], "up-to-date",
        "{second}"
    );
    assert_eq!(transport.downloads.load(Ordering::Relaxed), 1);
    assert_eq!(
        crate::lifecycle::current(&layout, "ruff")
            .unwrap()
            .unwrap()
            .generation,
        receipt.generation
    );
    for (kind, target) in ["uv", "pnpm"].into_iter().zip(manager_links) {
        assert_eq!(fs::read_link(bin.join(kind)).unwrap(), target);
    }
    fs::write(
        &receipt.environment.unwrap().manager.path,
        b"changed manager",
    )
    .unwrap();
    let third = setup_registered(&layout, &config, &bin, &transport, false).unwrap();
    assert_eq!(third["success"], false, "{third}");
    assert_eq!(third["results"][0]["status"], "failed");
    assert_eq!(third["tools"]["results"][0]["status"], "failed");
    assert_eq!(transport.downloads.load(Ordering::Relaxed), 1);
}
