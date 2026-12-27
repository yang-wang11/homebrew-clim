use super::*;
use crate::environment::{Environment, Environments, Identity};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::mpsc,
};

fn script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
    assert!(
        std::process::Command::new("/bin/sh")
            .arg("-n")
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

struct Metadata {
    installer: Vec<u8>,
}

impl Transport for Metadata {
    fn get(&self, url: &str, _: usize) -> Result<Vec<u8>> {
        if url.starts_with("https://pypi.org/") {
            Ok(br#"{"info":{"version":"1.2.3"}}"#.to_vec())
        } else if url.starts_with("https://registry.npmjs.org/") {
            Ok(br#"{"version":"1.2.3","dist":{"integrity":"sha512-example"}}"#.to_vec())
        } else {
            Ok(self.installer.clone())
        }
    }
}

#[test]
fn uv_pnpm_and_bash_installers_overlap_in_one_ten_worker_pool() {
    // A serial batch or per-backend batches cannot reach ten blocked installers.
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::new(tmp.path().join("cli")).unwrap();
    layout.init().unwrap();
    let fixture = tmp.path().join("fixture tools");
    fs::create_dir(&fixture).unwrap();
    let arrivals_path = fixture.join("arrivals");
    let mut config = registrations(&layout, 15);
    let paths: Vec<_> = std::iter::once(arrivals_path.clone())
        .chain(config.tools.keys().map(|id| fixture.join(id)))
        .collect();
    assert!(
        std::process::Command::new("mkfifo")
            .args(&paths)
            .status()
            .unwrap()
            .success()
    );
    let open = |path: &Path| {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap()
    };
    let mut arrivals = open(&arrivals_path);
    let releases: BTreeMap<String, File> = config
        .tools
        .keys()
        .map(|id| (id.clone(), open(&fixture.join(id))))
        .collect();
    let barrier = format!(
        "printf '%s\\n' \"$id\" > {}\nIFS= read -r release < {}/\"$id\"",
        quote(&arrivals_path),
        quote(&fixture)
    );
    let uv = fixture.join("uv");
    script(
        &uv,
        &format!(
            r#"if [ "$1" = --version ]; then echo 'uv 0.14.0'; exit; fi
id=${{3%%==*}}
{barrier}
metadata="$UV_TOOL_DIR/$id/lib/python3.13/site-packages/$id-1.2.3.dist-info"
mkdir -p "$UV_TOOL_BIN_DIR" "$metadata"
printf 'Name: %s\nVersion: 1.2.3\n' "$id" > "$metadata/METADATA"
printf '#!/bin/sh\necho uv fixture\n' > "$UV_TOOL_BIN_DIR/$id"
chmod +x "$UV_TOOL_BIN_DIR/$id""#
        ),
    );
    let pnpm = fixture.join("pnpm");
    script(
        &pnpm,
        &format!(
            r#"if [ "$1" = --version ]; then echo 10.19.0; exit; fi
id=$(basename "$(dirname "$(dirname "$(dirname "$PWD")")")")
{barrier}
mkdir -p "node_modules/$id" node_modules/.bin
printf '{{"version":"1.2.3"}}' > "node_modules/$id/package.json"
printf 'packages:\n  %s@1.2.3:\n    resolution:\n      integrity: sha512-example\n' "$id" > pnpm-lock.yaml
printf '#!/bin/sh\necho pnpm fixture\n' > "node_modules/.bin/$id"
chmod +x "node_modules/.bin/$id""#
        ),
    );
    let installer = fixture.join("installer.sh");
    script(
        &installer,
        &format!(
            r#"id=$(basename "$(dirname "$(dirname "$PWD")")")
{barrier}
mkdir -p "$CLIM_INSTALL_PREFIX/bin"
printf '#!/bin/sh\necho bash fixture\n' > "$CLIM_INSTALL_PREFIX/bin/tool"
chmod +x "$CLIM_INSTALL_PREFIX/bin/tool""#
        ),
    );
    let transport = Metadata {
        installer: fs::read(&installer).unwrap(),
    };
    for (n, (id, tool)) in config.tools.iter_mut().enumerate() {
        tool.backend = [Backend::Uv, Backend::Pnpm, Backend::Bash][n % 3];
        tool.source = if tool.backend == Backend::Bash {
            tool.package = None;
            tool.commands = BTreeMap::from([(id.clone(), "payload/bin/tool".into())]);
            Some(Source::Script {
                url: format!("https://example.org/{id}.sh"),
                sha256: artifact::digest(&transport.installer),
                trusted: true,
                args: vec![],
                env: BTreeMap::new(),
            })
        } else {
            tool.package = Some(id.clone());
            tool.commands = BTreeMap::from([(id.clone(), id.clone())]);
            None
        };
    }
    write_yaml(&layout.path("tools.yaml"), &config).unwrap();
    let python = fixture.join("python");
    let node = fixture.join("node");
    script(&python, "echo 'Python 3.13.1'");
    script(&node, "echo v22.1.0");
    let python = Identity::capture("python", &python, None, false).unwrap();
    let node = Identity::capture("node", &node, None, false).unwrap();
    write_yaml(
        &layout.path("environments.yaml"),
        &Environments {
            uv: Some(Environment {
                manager: Identity::capture("uv", &uv, None, false).unwrap(),
                runtime: python,
            }),
            pnpm: Some(Environment {
                manager: Identity::capture("pnpm", &pnpm, Some(&node), false).unwrap(),
                runtime: node,
            }),
            ..Environments::default()
        },
    )
    .unwrap();
    let (result, first_wave) = std::thread::scope(|scope| {
        let (sender, receiver) = mpsc::channel();
        let input = arrivals.try_clone().unwrap();
        let reader = scope.spawn(move || {
            for line in BufReader::new(input).lines() {
                let id = line.unwrap();
                if id == "stop" {
                    break;
                }
                if sender.send(id).is_err() {
                    break;
                }
            }
        });
        let controller = scope.spawn(move || {
            let mut releases = releases;
            let mut first = vec![];
            for _ in 0..10 {
                match receiver.recv_timeout(Duration::from_secs(10)) {
                    Ok(id) => first.push(id),
                    Err(_) => break,
                }
            }
            for id in &first {
                writeln!(releases.get_mut(id).unwrap(), "go").unwrap();
            }
            for id in receiver {
                writeln!(releases.get_mut(&id).unwrap(), "go").unwrap();
            }
            first
        });
        let result = batch_with_transport(
            &layout,
            &config,
            &Targets {
                id: None,
                all: true,
            },
            &transport,
            false,
            false,
            None,
        );
        // Always release observer threads before asserting on the batch result.
        writeln!(arrivals, "stop").unwrap();
        reader.join().unwrap();
        (result, controller.join().unwrap())
    });
    let result = result.unwrap();
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(first_wave.len(), 10, "{first_wave:?}");
    for backend in [Backend::Uv, Backend::Pnpm, Backend::Bash] {
        assert!(
            first_wave
                .iter()
                .any(|id| config.tools[id].backend == backend)
        );
    }
    let index: BTreeMap<String, lifecycle::Receipt> =
        crate::storage::read_yaml(&layout.path("installed.yaml")).unwrap();
    assert_eq!(index.len(), 15);
    for (n, value) in result["results"].as_array().unwrap().iter().enumerate() {
        let id = format!("tool-{n:02}");
        assert_eq!(value["id"], id);
        assert_eq!(value["status"], "installed");
        let receipt = lifecycle::current(&layout, &id).unwrap().unwrap();
        receipt.verify(&layout).unwrap();
        verify_command_links(&layout, &id, &receipt.exports).unwrap();
        assert_eq!(index[&id].generation, receipt.generation);
        let output = std::process::Command::new(layout.path(&format!("bin/{id}")))
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(
            output.stdout,
            [
                b"uv fixture\n".as_slice(),
                b"pnpm fixture\n",
                b"bash fixture\n"
            ][n % 3]
        );
    }
    assert!(!layout.path("state/transaction.yaml").exists());
}
