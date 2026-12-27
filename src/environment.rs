use crate::{
    artifact,
    config::Backend,
    storage::{Layout, read_yaml, write_yaml},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    pub kind: String,
    pub path: PathBuf,
    pub version: String,
    pub sha256: String,
    pub managed: bool,
    #[serde(default)]
    pub requested_path: Option<PathBuf>,
}
impl Identity {
    pub fn capture(
        kind: &str,
        path: &Path,
        runtime: Option<&Identity>,
        managed: bool,
    ) -> Result<Self> {
        let identity = Self::inspect(kind, path, runtime, managed)?;
        supported(kind, &identity.version)?;
        Ok(identity)
    }
    pub(crate) fn inspect(
        kind: &str,
        path: &Path,
        runtime: Option<&Identity>,
        managed: bool,
    ) -> Result<Self> {
        let requested_path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()?.join(path)
        };
        let path = requested_path.canonicalize().with_context(|| {
            format!(
                "configured program {} does not exist",
                requested_path.display()
            )
        })?;
        let temp = tempfile::tempdir()?;
        let mut env = BTreeMap::from([("HOME".into(), temp.path().to_string_lossy().into_owned())]);
        if let Some(runtime) = runtime {
            runtime.verify()?;
            let directory = temp.path().join("runtime-bin");
            fs::create_dir(&directory)?;
            std::os::unix::fs::symlink(
                &runtime.path,
                directory.join(if runtime.kind == "node" {
                    "node"
                } else {
                    "python3"
                }),
            )?;
            env.insert(
                "PATH".into(),
                format!("{}:/usr/bin:/bin", directory.display()),
            );
        }
        let stdout = crate::process::execute(
            &path,
            &["--version".into()],
            temp.path(),
            &env,
            Duration::from_secs(15),
        )?;
        let version = stdout
            .split_whitespace()
            .find_map(|token| {
                if kind == "python" {
                    python_version(token).then(|| token.to_string())
                } else {
                    semver::Version::parse(token.trim_start_matches('v'))
                        .ok()
                        .map(|version| version.to_string())
                }
            })
            .context("program did not report a valid version")?;
        Ok(Self {
            kind: kind.into(),
            sha256: artifact::file_digest(&path)?,
            path,
            version,
            managed,
            requested_path: (!managed).then_some(requested_path),
        })
    }
    pub fn verify(&self) -> Result<()> {
        ensure!(
            self.path.is_absolute() && fs::symlink_metadata(&self.path)?.is_file(),
            "configured program is no longer a regular file"
        );
        supported(&self.kind, &self.version)?;
        ensure!(
            artifact::file_digest(&self.path)? == self.sha256,
            "configured program changed; run setup explicitly"
        );
        Ok(())
    }
    fn refresh(&self, runtime: Option<&Identity>) -> Result<Self> {
        if self.managed {
            self.verify()?;
            return Ok(self.clone());
        }
        let path = self.requested_path.as_deref().unwrap_or(&self.path);
        ensure!(
            path.is_absolute(),
            "configured source path must be absolute"
        );
        Self::capture(&self.kind, path, runtime, false)
    }
}
fn python_version(version: &str) -> bool {
    if version.len() > 128 || !version.is_ascii() {
        return false;
    }
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let mut parts = version.splitn(3, '.');
    if !parts.next().is_some_and(digits) || !parts.next().is_some_and(digits) {
        return false;
    }
    let Some(patch) = parts.next() else {
        return false;
    };
    let end = patch
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(patch.len());
    if !digits(&patch[..end]) {
        return false;
    }
    let suffix = &patch[end..];
    if suffix.is_empty() || semver::Version::parse(version).is_ok() {
        return true;
    }
    ["rc", "a", "b", ".dev", ".post", "+"].iter().any(|prefix| {
        suffix.strip_prefix(prefix).is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._+-".contains(&byte))
                && (*prefix == "+" || rest.as_bytes()[0].is_ascii_digit())
        })
    })
}
pub(crate) fn supported(kind: &str, version: &str) -> Result<()> {
    if kind == "python" {
        ensure!(python_version(version), "invalid Python version");
        return Ok(());
    }
    let v = semver::Version::parse(version)?;
    if kind == "node" {
        return Ok(());
    }
    ensure!(
        v.pre.is_empty(),
        "prerelease environments are not supported"
    );
    let (supported, range) = match kind {
        "uv" => (v.major == 0 && v.minor == 14, "0.14.x"),
        "pnpm" => (
            (v.major == 10 && v.minor >= 19) || (v.major == 12 && v.minor >= 23),
            ">=10.19 <11 or >=12.23 <13",
        ),
        _ => bail!("unknown program kind"),
    };
    ensure!(
        supported,
        "unsupported {kind} version {v}; supported {kind} versions: {range}"
    );
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub manager: Identity,
    pub runtime: Identity,
}
impl Environment {
    pub(crate) fn validate_kinds(&self, backend: Backend) -> Result<()> {
        let (manager, runtime) = match backend {
            Backend::Uv => ("uv", "python"),
            Backend::Pnpm => ("pnpm", "node"),
            Backend::Binary | Backend::Bash => bail!("backend needs no language environment"),
        };
        ensure!(
            self.manager.kind == manager && self.runtime.kind == runtime,
            "environment does not match backend"
        );
        Ok(())
    }
    pub fn verify(&self, backend: Backend) -> Result<()> {
        self.validate_kinds(backend)?;
        self.manager.verify()?;
        self.runtime.verify()?;
        Ok(())
    }
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Environments {
    #[serde(default)]
    pub managers: BTreeMap<String, Identity>,
    #[serde(default)]
    pub runtime_paths: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub uv: Option<Environment>,
    #[serde(default)]
    pub pnpm: Option<Environment>,
}
impl Environments {
    pub fn load(layout: &Layout) -> Result<Self> {
        if layout.path("environments.yaml").exists() {
            read_yaml(&layout.path("environments.yaml"))
        } else {
            Ok(Self::default())
        }
    }
    pub fn get(&self, backend: Backend) -> Result<Environment> {
        let env = match backend {
            Backend::Uv => &self.uv,
            Backend::Pnpm => &self.pnpm,
            Backend::Binary | Backend::Bash => bail!("backend needs no language environment"),
        };
        let env = if let Some(env) = env {
            env.clone()
        } else {
            let (kind, runtime_kind, command) = if backend == Backend::Uv {
                ("uv", "python", "python3")
            } else {
                ("pnpm", "node", "node")
            };
            let manager = self
                .managers
                .get(kind)
                .context("environment is not configured; run setup first")?
                .clone();
            ensure!(manager.kind == kind, "manager does not match backend");
            let path = self
                .runtime_paths
                .get(runtime_kind)
                .cloned()
                .map(Ok)
                .unwrap_or_else(|| discover(command))?;
            let runtime = Identity::capture(runtime_kind, &path, None, false)?;
            Environment { manager, runtime }
        };
        env.validate_kinds(backend)?;
        let runtime = env.runtime.refresh(None)?;
        let manager = env.manager.refresh(Some(&runtime))?;
        let refreshed = Environment { manager, runtime };
        refreshed.verify(backend)?;
        Ok(refreshed)
    }
    pub fn get_with_runtime(&self, backend: Backend, path: Option<&Path>) -> Result<Environment> {
        let Some(path) = path else {
            return self.get(backend);
        };
        let (selected, manager_kind, runtime_kind) = match backend {
            Backend::Uv => (&self.uv, "uv", "python"),
            Backend::Pnpm => (&self.pnpm, "pnpm", "node"),
            _ => bail!("runtime override requires uv or pnpm"),
        };
        let runtime = Identity::capture(runtime_kind, path, None, false)?;
        let manager = if let Some(environment) = selected {
            environment.validate_kinds(backend)?;
            &environment.manager
        } else {
            self.managers
                .get(manager_kind)
                .context("environment is not configured; run setup first")?
        };
        ensure!(
            manager.kind == manager_kind,
            "manager does not match backend"
        );
        let environment = Environment {
            manager: manager.refresh(Some(&runtime))?,
            runtime,
        };
        environment.verify(backend)?;
        Ok(environment)
    }
    pub(crate) fn setup_runtime(&self, backend: Backend) -> Result<Identity> {
        let (selected, kind, command) = match backend {
            Backend::Uv => (&self.uv, "python", "python3"),
            Backend::Pnpm => (&self.pnpm, "node", "node"),
            _ => bail!("backend needs no language environment"),
        };
        if let Some(environment) = selected {
            environment.validate_kinds(backend)?;
            let runtime = environment.runtime.refresh(None)?;
            runtime.verify()?;
            return Ok(runtime);
        }
        let path = self
            .runtime_paths
            .get(kind)
            .cloned()
            .map(Ok)
            .unwrap_or_else(|| discover(command))?;
        Identity::capture(kind, &path, None, false)
    }
}
pub fn discover(name: &str) -> Result<PathBuf> {
    for directory in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Ok(if candidate.is_absolute() {
                candidate
            } else {
                std::env::current_dir()?.join(candidate)
            });
        }
    }
    bail!("{name} is missing; supply explicit paths or a verified bootstrap manifest")
}
pub fn setup(
    layout: &Layout,
    backend: Backend,
    manager: Option<&Path>,
    runtime: Option<&Path>,
    dry_run: bool,
) -> Result<serde_json::Value> {
    if backend == Backend::Binary {
        return Ok(serde_json::json!({"backend":"binary","status":"ready","dry_run":dry_run}));
    }
    if backend == Backend::Bash {
        ensure!(
            manager.is_none() && runtime.is_none(),
            "bash uses /bin/bash, not a language environment"
        );
        ensure!(Path::new("/bin/bash").is_file(), "/bin/bash is missing");
        return Ok(
            serde_json::json!({"backend":"bash","status":"ready","dry_run":dry_run,"warning":"trusted installer scripts are not sandboxed"}),
        );
    }
    let (manager_kind, runtime_kind) = match backend {
        Backend::Uv => ("uv", "python"),
        Backend::Pnpm => ("pnpm", "node"),
        _ => unreachable!(),
    };
    let runtime_path = runtime.map(Path::to_path_buf).map(Ok).unwrap_or_else(|| {
        discover(if runtime_kind == "python" {
            "python3"
        } else {
            "node"
        })
    })?;
    let runtime = Identity::capture(runtime_kind, &runtime_path, None, false)?;
    let manager_path = manager
        .map(Path::to_path_buf)
        .map(Ok)
        .unwrap_or_else(|| discover(manager_kind))?;
    let manager = Identity::capture(manager_kind, &manager_path, Some(&runtime), false)?;
    let environment = Environment { manager, runtime };
    if !dry_run {
        let mut environments = Environments::load(layout)?;
        match backend {
            Backend::Uv => environments.uv = Some(environment.clone()),
            Backend::Pnpm => environments.pnpm = Some(environment.clone()),
            _ => unreachable!(),
        };
        write_yaml(&layout.path("environments.yaml"), &environments)?;
    }
    Ok(serde_json::json!({"backend":backend,"environment":environment,"dry_run":dry_run}))
}
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bootstrap {
    pub schema_version: u32,
    pub programs: BTreeMap<String, BootstrapProgram>,
}
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BootstrapProgram {
    pub source: crate::config::Source,
    pub command: String,
}
impl Bootstrap {
    pub fn load(path: &Path) -> Result<Self> {
        let manifest: Self = read_yaml(path)?;
        ensure!(manifest.schema_version == 1, "unsupported bootstrap schema");
        for (kind, program) in &manifest.programs {
            ensure!(
                matches!(kind.as_str(), "uv" | "pnpm" | "python" | "node"),
                "unknown bootstrap program"
            );
            program.source.validate()?;
            crate::config::validate_relative(&program.command)?;
        }
        Ok(manifest)
    }
    pub fn trusted_hosts(&self) -> Result<Vec<String>> {
        let mut hosts = Vec::new();
        for program in self.programs.values() {
            if let crate::config::Source::Url { url, .. }
            | crate::config::Source::Metadata { url } = &program.source
            {
                hosts.push(
                    reqwest::Url::parse(url)?
                        .host_str()
                        .context("missing bootstrap host")?
                        .into(),
                );
            }
        }
        Ok(hosts)
    }
}
pub fn setup_manifest(
    layout: &Layout,
    backend: Backend,
    path: &Path,
    transport: &dyn crate::network::Transport,
    dry_run: bool,
) -> Result<serde_json::Value> {
    ensure!(
        matches!(backend, Backend::Uv | Backend::Pnpm),
        "backend does not need a language bootstrap"
    );
    let manifest = Bootstrap::load(path)?;
    let (manager_kind, runtime_kind) = if backend == Backend::Uv {
        ("uv", "python")
    } else {
        ("pnpm", "node")
    };
    let mut plans = BTreeMap::new();
    for kind in [runtime_kind, manager_kind] {
        if let Some(program) = manifest.programs.get(kind) {
            let tool = crate::config::Tool {
                runtime: None,
                backend: Backend::Binary,
                version: "latest".into(),
                package: None,
                source: Some(program.source.clone()),
                commands: BTreeMap::from([(kind.into(), program.command.clone())]),
                allow_builds: vec![],
            };
            plans.insert(kind, crate::plan::resolve(&tool, transport)?);
        } else {
            discover(if kind == "python" { "python3" } else { kind })?;
        }
    }
    if dry_run {
        return Ok(
            serde_json::json!({"backend":backend,"status":"planned","programs":plans.keys().collect::<Vec<_>>(),"dry_run":true}),
        );
    }
    let install = |kind: &str, runtime: Option<&Identity>| -> Result<Identity> {
        if let Some(resolved) = plans.get(kind) {
            let directory = if kind == "python" || kind == "node" {
                "runtimes"
            } else {
                "managers"
            };
            let parent = layout.path(&format!("{directory}/{kind}/generations"));
            layout.directory(&parent)?;
            let token = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos();
            let generation = parent.join(format!("g{token}-{}", std::process::id()));
            fs::create_dir(&generation)?;
            let data = transport.get(
                resolved.url.as_deref().context("missing bootstrap URL")?,
                artifact::DOWNLOAD_LIMIT,
            )?;
            artifact::verify(
                &data,
                resolved
                    .sha256
                    .as_deref()
                    .context("missing bootstrap digest")?,
            )?;
            artifact::unpack(
                &data,
                resolved.format.context("missing bootstrap format")?,
                &generation.join("payload"),
            )?;
            let program = generation
                .join("payload")
                .join(&manifest.programs[kind].command);
            crate::backend::executable_within(&program, &generation)?;
            Identity::capture(kind, &program, runtime, true)
        } else {
            Identity::capture(
                kind,
                &discover(if kind == "python" { "python3" } else { kind })?,
                runtime,
                false,
            )
        }
    };
    let runtime = install(runtime_kind, None)?;
    let manager = install(manager_kind, Some(&runtime))?;
    let environment = Environment { manager, runtime };
    environment.verify(backend)?;
    let mut environments = Environments::load(layout)?;
    if backend == Backend::Uv {
        environments.uv = Some(environment.clone());
    } else {
        environments.pnpm = Some(environment.clone());
    }
    write_yaml(&layout.path("environments.yaml"), &environments)?;
    Ok(serde_json::json!({"backend":backend,"environment":environment,"dry_run":false}))
}
