use crate::{
    artifact,
    config::{Backend, Source, Tool},
    environment::{Environment, Environments, Identity},
    network::Transport,
    storage::Layout,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
};
mod transaction;

pub fn recover_managers(layout: &Layout) -> Result<()> {
    transaction::recover(layout)
}

pub fn manager_publication_pending(layout: &Layout) -> Result<bool> {
    transaction::pending(layout)
}

pub fn default_bin() -> Result<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is missing")?);
    ensure!(home.is_absolute(), "HOME must be absolute");
    Ok(home.join(".local/bin"))
}

pub fn setup_latest(
    layout: &Layout,
    backend: Option<Backend>,
    runtime: Option<&Path>,
    bin: &Path,
    transport: &(dyn Transport + Sync),
    dry_run: bool,
) -> Result<Value> {
    setup_managers(
        layout,
        backend,
        runtime,
        bin,
        transport,
        SetupMode {
            dry_run,
            reuse_verified: false,
        },
    )
}

pub(crate) fn setup_latest_for_tools(
    layout: &Layout,
    bin: &Path,
    transport: &(dyn Transport + Sync),
    dry_run: bool,
) -> Result<Value> {
    setup_managers(
        layout,
        None,
        None,
        bin,
        transport,
        SetupMode {
            dry_run,
            reuse_verified: true,
        },
    )
}

#[derive(Clone, Copy)]
struct SetupMode {
    dry_run: bool,
    reuse_verified: bool,
}

fn setup_managers(
    layout: &Layout,
    backend: Option<Backend>,
    runtime: Option<&Path>,
    bin: &Path,
    transport: &(dyn Transport + Sync),
    mode: SetupMode,
) -> Result<Value> {
    let dry_run = mode.dry_run;
    ensure!(
        backend.is_none_or(|b| matches!(b, Backend::Uv | Backend::Pnpm)),
        "backend does not need manager installation"
    );
    ensure!(
        backend.is_some() || runtime.is_none(),
        "runtime path requires a backend"
    );
    check_bin(bin)?;
    let selected = backend
        .map(|b| vec![b])
        .unwrap_or_else(|| vec![Backend::Uv, Backend::Pnpm]);
    let recovery = if dry_run {
        transaction::pending(layout).and_then(|pending| {
            ensure!(
                !pending,
                "pending manager publication; run a real command to recover"
            );
            Ok(())
        })
    } else {
        recover_managers(layout)
    };
    if let Err(error) = recovery {
        let results: Vec<_> = selected
            .iter()
            .map(
                |backend| json!({"backend":backend,"status":"failed","error":format!("{error:#}")}),
            )
            .collect();
        return Ok(
            json!({"action":"setup","success":false,"manager_bin":bin,"results":results,"dry_run":dry_run}),
        );
    }
    if !dry_run {
        crate::storage::create_directory(bin)?;
        check_bin(bin)?;
        // Fail on an unwritable destination before doing any network work.
        let _probe = tempfile::tempfile_in(bin).context("manager bin is not writable")?;
    }
    let outcomes = if selected.len() == 1 {
        let backend = selected[0];
        vec![(
            backend,
            prepare_manager(layout, backend, runtime, bin, transport, mode)
                .and_then(|prepared| finish_manager(layout, bin, prepared)),
        )]
    } else {
        std::thread::scope(|scope| {
            // Only the fixed uv/pnpm pair can spawn workers. Shared publication is
            // performed by this coordinator, never by preparation workers.
            let workers: Vec<_> = selected
                .into_iter()
                .map(|backend| {
                    let worker = std::thread::Builder::new().spawn_scoped(scope, move || {
                        prepare_manager(layout, backend, runtime, bin, transport, mode)
                    });
                    (backend, worker)
                })
                .collect();
            let prepared = workers
                .into_iter()
                .map(|(backend, worker)| {
                    let result = worker
                        .context("could not start manager preparation worker")
                        .and_then(|worker| {
                            worker
                                .join()
                                .map_err(|_| anyhow::anyhow!("manager preparation worker panicked"))
                        })
                        .and_then(|prepared| prepared);
                    (backend, result)
                })
                .collect::<Vec<_>>();
            prepared
                .into_iter()
                .map(|(backend, result)| {
                    (
                        backend,
                        result.and_then(|prepared| finish_manager(layout, bin, prepared)),
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    let mut results = Vec::new();
    let mut success = true;
    for (backend, result) in outcomes {
        match result {
            Ok(result) => results.push(result),
            Err(error) => {
                success = false;
                results.push(
                    json!({"backend":backend,"status":"failed","error":format!("{error:#}")}),
                );
            }
        }
    }
    Ok(
        json!({"action":"setup","success":success,"manager_bin":bin,"results":results,"dry_run":dry_run,"path_hint":"export PATH=\"$HOME/.local/bin:$HOME/cli/bin:$PATH\""}),
    )
}

enum SetupPreparation {
    Preview(Value),
    Manager(Box<PreparedManager>),
}

struct PreparedManager {
    backend: Backend,
    before: Environments,
    generation: Option<tempfile::TempDir>,
    manager: Identity,
    environment: Option<Environment>,
    runtime_path: Option<PathBuf>,
    runtime_status: Value,
}

fn prepare_manager(
    layout: &Layout,
    backend: Backend,
    runtime: Option<&Path>,
    bin: &Path,
    transport: &dyn Transport,
    mode: SetupMode,
) -> Result<SetupPreparation> {
    let (kind, runtime_kind, runtime_command) = if backend == Backend::Uv {
        ("uv", "python", "python3")
    } else {
        ("pnpm", "node", "node")
    };
    let environments = Environments::load(layout)?;
    let existing = if backend == Backend::Uv {
        &environments.uv
    } else {
        &environments.pnpm
    };
    if let Some(env) = existing {
        env.validate_kinds(backend)?;
    }
    let previous = environments
        .managers
        .get(kind)
        .or_else(|| recorded(&environments, kind));
    let owned = owned_link(layout, bin, kind, previous)?;
    let (tool, command) = distribution(kind)?;
    let resolved = crate::plan::resolve(&tool, transport)?;
    let version = resolved.version.trim_start_matches('v');
    crate::environment::supported(kind, version)?;
    if mode.dry_run {
        return Ok(SetupPreparation::Preview(
            json!({"backend":backend,"status":"planned","version":version,"path":bin.join(kind),"dry_run":true}),
        ));
    }
    let runtime_path = runtime
        .map(Path::to_path_buf)
        .or_else(|| {
            existing.as_ref().map(|env| {
                env.runtime
                    .requested_path
                    .clone()
                    .unwrap_or_else(|| env.runtime.path.clone())
            })
        })
        .or_else(|| environments.runtime_paths.get(runtime_kind).cloned());
    let runtime_identity =
        if runtime.is_none() && existing.as_ref().is_some_and(|env| env.runtime.managed) {
            let identity = existing
                .as_ref()
                .context("missing runtime")?
                .runtime
                .clone();
            identity.verify().map(|()| identity)
        } else {
            runtime_path
                .clone()
                .map(Ok)
                .unwrap_or_else(|| crate::environment::discover(runtime_command))
                .and_then(|path| Identity::capture(runtime_kind, &path, None, false))
        };
    let runtime_status = match &runtime_identity {
        Ok(id) => json!({"status":"ready","path":id.path,"version":id.version}),
        Err(error) => {
            json!({"status":"unavailable","path":runtime_path,"error":format!("{error:#}")})
        }
    };
    if mode.reuse_verified
        && let Some(manager) = previous.filter(|manager| {
            manager.managed && manager.version == version && owned.as_ref() == Some(&manager.path)
        })
    {
        let unchanged_runtime = match (existing, &runtime_identity) {
            (Some(environment), Ok(runtime)) => {
                serde_json::to_value(&environment.manager)? == serde_json::to_value(manager)?
                    && serde_json::to_value(&environment.runtime)? == serde_json::to_value(runtime)?
            }
            (None, Err(_)) => true,
            _ => false,
        };
        if unchanged_runtime {
            return Ok(SetupPreparation::Manager(Box::new(PreparedManager {
                backend,
                before: environments.clone(),
                generation: None,
                manager: manager.clone(),
                environment: existing.clone(),
                runtime_path,
                runtime_status,
            })));
        }
    }
    let data = transport.get(
        resolved.url.as_deref().context("missing manager URL")?,
        artifact::DOWNLOAD_LIMIT,
    )?;
    artifact::verify(
        &data,
        resolved
            .sha256
            .as_deref()
            .context("missing manager digest")?,
    )?;
    let parent = layout.path(&format!("managers/{kind}/generations"));
    layout.directory(&parent)?;
    let generation = tempfile::Builder::new().prefix("g-").tempdir_in(&parent)?;
    artifact::unpack_manager(
        &data,
        resolved.format.context("missing manager format")?,
        &generation.path().join("payload"),
    )?;
    let program = generation.path().join("payload").join(command);
    crate::backend::executable_within(&program, generation.path())?;
    let manager = Identity::capture(kind, &program, runtime_identity.as_ref().ok(), true)?;
    ensure!(
        manager.version == version,
        "downloaded manager version differs from release metadata"
    );
    let runtime_path = runtime_path
        .map(|path| -> Result<PathBuf> {
            if path.is_absolute() {
                Ok(path)
            } else {
                Ok(std::env::current_dir()?.join(path))
            }
        })
        .transpose()?;
    // Failure must not downgrade a managed runtime into a trusted source path.
    let retained_runtime = runtime_identity.ok().or_else(|| {
        existing
            .as_ref()
            .filter(|env| runtime.is_none() && env.runtime.managed)
            .map(|env| env.runtime.clone())
    });
    let environment = retained_runtime.map(|runtime| Environment {
        manager: manager.clone(),
        runtime,
    });
    Ok(SetupPreparation::Manager(Box::new(PreparedManager {
        backend,
        before: environments,
        generation: Some(generation),
        manager,
        environment,
        runtime_path,
        runtime_status,
    })))
}

fn finish_manager(layout: &Layout, bin: &Path, prepared: SetupPreparation) -> Result<Value> {
    let prepared = match prepared {
        SetupPreparation::Preview(value) => return Ok(value),
        SetupPreparation::Manager(prepared) => prepared,
    };
    let PreparedManager {
        backend,
        before,
        generation,
        manager,
        environment,
        runtime_path,
        runtime_status,
    } = *prepared;
    let (kind, runtime_kind) = if backend == Backend::Uv {
        ("uv", "python")
    } else {
        ("pnpm", "node")
    };
    recover_managers(layout)?;
    let current = Environments::load(layout)?;
    let selected_state = |state: &Environments| {
        serde_json::to_value((
            state.managers.get(kind),
            if backend == Backend::Uv {
                &state.uv
            } else {
                &state.pnpm
            },
            state.runtime_paths.get(runtime_kind),
        ))
    };
    ensure!(
        selected_state(&current)? == selected_state(&before)?,
        "selected manager state changed during preparation"
    );
    let Some(generation) = generation else {
        ensure!(
            owned_link(layout, bin, kind, Some(&manager))?.is_some(),
            "manager entry changed during preparation"
        );
        if let Some(environment) = &environment {
            environment.runtime.verify()?;
        }
        return Ok(
            json!({"backend":backend,"status":"up-to-date","version":manager.version,"path":bin.join(kind),"runtime":runtime_status,"dry_run":false}),
        );
    };
    // Preserve other managers published while this worker prepared its generation.
    let mut next = current.clone();
    next.managers.insert(kind.into(), manager.clone());
    if let Some(path) = runtime_path {
        next.runtime_paths.insert(runtime_kind.into(), path);
    }
    if backend == Backend::Uv {
        next.uv = environment;
    } else {
        next.pnpm = environment;
    }
    // Keep verified files before journaling; interruption must never delete a
    // generation referenced by durable recovery state.
    let _retained = generation.keep();
    transaction::commit(layout, bin, kind, &current, &next)?;
    Ok(
        json!({"backend":backend,"status":"installed","version":manager.version,"path":bin.join(kind),"runtime":runtime_status,"dry_run":false}),
    )
}

fn distribution(kind: &str) -> Result<(Tool, String)> {
    crate::plan::platform()?;
    let arch = std::env::consts::ARCH;
    let (repo, asset, command) = if kind == "uv" {
        let stem = format!("uv-{arch}-apple-darwin");
        (
            "astral-sh/uv",
            format!("{stem}.tar.gz"),
            format!("{stem}/uv"),
        )
    } else {
        let arch = if arch == "aarch64" { "arm64" } else { "x64" };
        (
            "pnpm/pnpm",
            format!("pnpm-darwin-{arch}.tar.gz"),
            "pnpm".into(),
        )
    };
    Ok((
        Tool {
            runtime: None,
            backend: Backend::Binary,
            version: "latest".into(),
            package: None,
            source: Some(Source::GithubRelease {
                repo: repo.into(),
                asset_template: asset,
                sha256: None,
            }),
            commands: BTreeMap::from([(kind.into(), command.clone())]),
            allow_builds: vec![],
        },
        command,
    ))
}

fn recorded<'a>(environments: &'a Environments, kind: &str) -> Option<&'a Identity> {
    // Explicit-path and bootstrap setup override previously installed managers.
    let environment = if kind == "uv" {
        &environments.uv
    } else {
        &environments.pnpm
    };
    environment
        .as_ref()
        .map(|env| &env.manager)
        .or_else(|| environments.managers.get(kind))
}

fn check_bin(bin: &Path) -> Result<()> {
    ensure!(
        bin.is_absolute()
            && !bin
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir)),
        "manager bin must be an absolute path without .."
    );
    // An existing HOME may be an OS alias; reject links in the .local/bin suffix.
    let local = bin.parent().context("missing manager bin parent")?;
    crate::storage::reject_symlink_ancestors(bin, local)
}

fn owned_link(
    layout: &Layout,
    bin: &Path,
    kind: &str,
    identity: Option<&Identity>,
) -> Result<Option<PathBuf>> {
    check_bin(bin)?;
    let link = bin.join(kind);
    match fs::symlink_metadata(&link) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(meta) => {
            ensure!(
                meta.file_type().is_symlink(),
                "refusing to replace user file {}",
                link.display()
            );
            let target = fs::read_link(&link)?;
            let identity = identity.context(
                "refusing unrecorded manager link; use --manager for an existing program",
            )?;
            ensure!(
                identity.managed
                    && identity.kind == kind
                    && target == identity.path
                    && target.starts_with(layout.path(&format!("managers/{kind}/generations"))),
                "refusing manager link not owned by this root"
            );
            identity.verify()?;
            Ok(Some(target))
        }
    }
}

fn publish(
    layout: &Layout,
    bin: &Path,
    kind: &str,
    target: &Path,
    previous: Option<&Identity>,
) -> Result<()> {
    check_bin(bin)?;
    crate::storage::create_directory(bin)?;
    let old = owned_link(layout, bin, kind, previous)?;
    if old.is_none() {
        // symlink creation never overwrites a concurrently created user file.
        symlink(target, bin.join(kind))?;
    } else {
        let temp = tempfile::Builder::new()
            .prefix(".clim-link-")
            .tempdir_in(bin)?;
        symlink(target, temp.path().join("link"))?;
        owned_link(layout, bin, kind, previous)?;
        fs::rename(temp.path().join("link"), bin.join(kind))?;
    }
    Ok(())
}

pub fn status(layout: &Layout, bin: &Path) -> Result<Value> {
    let (environments, error) = match Environments::load(layout) {
        Ok(env) => (env, None),
        Err(error) => (Environments::default(), Some(format!("{error:#}"))),
    };
    let mut dependencies = BTreeMap::new();
    for (kind, command) in [
        ("uv", "uv"),
        ("pnpm", "pnpm"),
        ("python", "python3"),
        ("node", "node"),
        ("bash", "bash"),
    ] {
        let environment = if kind == "uv" || kind == "python" {
            &environments.uv
        } else {
            &environments.pnpm
        };
        let configured = if kind == "bash" {
            None
        } else if kind == "python" || kind == "node" {
            environment.as_ref().map(|env| &env.runtime)
        } else {
            recorded(&environments, kind)
        };
        let selection = environments.runtime_paths.get(kind);
        let path = configured
            .map(|id| id.requested_path.clone().unwrap_or_else(|| id.path.clone()))
            .or_else(|| selection.cloned())
            .or_else(|| (kind == "bash").then(|| PathBuf::from("/bin/bash")))
            .or_else(|| {
                fs::symlink_metadata(bin.join(command))
                    .is_ok()
                    .then(|| bin.join(command))
            })
            .or_else(|| crate::environment::discover(command).ok());
        let Some(path) = path else {
            dependencies.insert(kind, json!({"status":"missing","path":null,"version":null,"configured":false,"managed":false}));
            continue;
        };
        let managed = configured.is_some_and(|id| id.managed);
        let mut value = json!({"path":path,"version":null,"configured":configured.is_some() || selection.is_some(),"managed":managed});
        let kinds = (|| -> Result<()> {
            if let Some(identity) = configured {
                ensure!(
                    identity.kind == kind,
                    "configured program does not match dependency"
                );
            }
            if kind != "bash"
                && let Some(env) = environment
            {
                env.validate_kinds(if matches!(kind, "uv" | "python") {
                    Backend::Uv
                } else {
                    Backend::Pnpm
                })?;
            }
            Ok(())
        })();
        if let Err(error) = kinds {
            value["status"] = "unavailable".into();
            value["error"] = format!("{error:#}").into();
            dependencies.insert(kind, value);
            continue;
        }
        if let Some(identity) = configured.filter(|id| id.managed)
            && let Err(error) = identity.verify()
        {
            value["status"] = "changed".into();
            value["version"] = identity.version.clone().into();
            value["error"] = format!("{error:#}").into();
            dependencies.insert(kind, value);
            continue;
        }
        let runtime = environment
            .as_ref()
            .and_then(|env| {
                if env.runtime.managed {
                    return env.runtime.verify().ok().map(|()| env.runtime.clone());
                }
                let path = env
                    .runtime
                    .requested_path
                    .as_deref()
                    .unwrap_or(&env.runtime.path);
                Identity::capture(&env.runtime.kind, path, None, env.runtime.managed).ok()
            })
            .or_else(|| {
                if environment.is_some() || !matches!(kind, "uv" | "pnpm") {
                    return None;
                }
                let (runtime_kind, command) = if kind == "uv" {
                    ("python", "python3")
                } else {
                    ("node", "node")
                };
                environments
                    .runtime_paths
                    .get(runtime_kind)
                    .cloned()
                    .map(Ok)
                    .unwrap_or_else(|| crate::environment::discover(command))
                    .and_then(|path| Identity::capture(runtime_kind, &path, None, false))
                    .ok()
            });
        let result = if kind == "bash" {
            bash_version(&path)
        } else {
            Identity::inspect(kind, &path, runtime.as_ref(), managed).map(|id| id.version)
        };
        match result {
            Ok(version) => {
                value["version"] = version.clone().into();
                if kind != "bash"
                    && let Err(error) = crate::environment::supported(kind, &version)
                {
                    value["status"] = "unsupported".into();
                    value["error"] = format!("{error:#}").into();
                } else {
                    value["status"] = "ready".into();
                }
            }
            Err(error) => {
                value["status"] = if path.exists() {
                    "unavailable"
                } else {
                    "missing"
                }
                .into();
                value["error"] = format!("{error:#}").into();
            }
        }
        dependencies.insert(kind, value);
    }
    let ready = |k: &str| dependencies.get(k).is_some_and(|v| v["status"] == "ready");
    let backends = json!({"binary":{"ready":true},"bash":{"ready":ready("bash")},"uv":{"ready":ready("uv") && ready("python"),"configured":environments.uv.is_some() || environments.managers.contains_key("uv")},"pnpm":{"ready":ready("pnpm") && ready("node"),"configured":environments.pnpm.is_some() || environments.managers.contains_key("pnpm")}});
    Ok(
        json!({"root":layout.root,"config_file":layout.path("tools.yaml"),"initialized":layout.path("tools.yaml").is_file(),"manager_bin":bin,"configuration_error":error,"dependencies":dependencies,"backends":backends}),
    )
}

fn bash_version(path: &Path) -> Result<String> {
    let temp = tempfile::tempdir()?;
    let output = crate::process::execute(
        path,
        &["--version".into()],
        temp.path(),
        &BTreeMap::from([("HOME".into(), temp.path().to_string_lossy().into_owned())]),
        std::time::Duration::from_secs(15),
    )?;
    Ok(output
        .split_whitespace()
        .find(|token| token.as_bytes().first().is_some_and(u8::is_ascii_digit))
        .context("Bash did not report a version")?
        .into())
}
