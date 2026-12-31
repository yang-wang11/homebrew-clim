use crate::{
    artifact,
    config::{Backend, Config, Tool, validate_digest, validate_name, validate_version},
    environment::{Environment, Environments},
    network::Transport,
    plan::Resolved,
    storage::{Layout, read_yaml, reject_symlink_ancestors, write_yaml},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[derive(Debug, Clone)]
pub struct InstallPlan {
    pub id: String,
    pub tool: Tool,
    pub resolved: Resolved,
    pub environment: Option<Environment>,
    pub runtime_candidates: Vec<Environment>,
    pub preview_runtimes: Vec<crate::environment::Identity>,
    pub config_digest: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub schema_version: u32,
    pub id: String,
    pub generation: String,
    pub backend: crate::config::Backend,
    pub installed_version: String,
    pub config_digest: String,
    pub source: Resolved,
    pub inputs_digest: String,
    pub environment: Option<Environment>,
    pub exports: std::collections::BTreeMap<String, String>,
    pub targets: BTreeMap<String, CommandTarget>,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandTarget {
    pub path: String,
    pub sha256: String,
}
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Journal {
    pub id: String,
    pub old: Option<Receipt>,
    pub new: Option<Receipt>,
}
pub fn config_digest(config: &Config) -> Result<String> {
    Ok(artifact::digest(yaml_serde::to_string(config)?.as_bytes()))
}
fn inputs_digest(tool: &Tool, environment: Option<&Environment>) -> Result<String> {
    Ok(artifact::digest(
        yaml_serde::to_string(&(tool, environment))?.as_bytes(),
    ))
}
fn generation_path(layout: &Layout, id: &str, generation: &str) -> Result<PathBuf> {
    validate_name(id)?;
    validate_name(generation)?;
    let path = layout.path(&format!("tools/{id}/generations/{generation}"));
    reject_symlink_ancestors(&path, &layout.root)?;
    Ok(path)
}
impl Receipt {
    pub fn matches_plan(&self, plan: &InstallPlan) -> Result<bool> {
        Ok(self.backend == plan.tool.backend
            && self.installed_version == plan.resolved.version
            && self.source.sha256 == plan.resolved.sha256
            && self.source.integrity == plan.resolved.integrity
            && self.source.format == plan.resolved.format
            && self.inputs_digest == inputs_digest(&plan.tool, plan.environment.as_ref())?)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema_version == 1, "unsupported receipt schema");
        validate_name(&self.id)?;
        validate_name(&self.generation)?;
        validate_version(&self.installed_version)?;
        validate_digest(&self.config_digest)?;
        validate_digest(&self.inputs_digest)?;
        ensure!(!self.exports.is_empty(), "receipt has no exports");
        for (name, digest) in &self.exports {
            validate_name(name)?;
            ensure!(name != "clim", "reserved command");
            validate_digest(digest)?;
        }
        ensure!(
            self.targets.keys().eq(self.exports.keys()),
            "receipt command targets mismatch"
        );
        for target in self.targets.values() {
            crate::config::validate_relative(&target.path)?;
            validate_digest(&target.sha256)?;
        }
        ensure!(
            self.source.version == self.installed_version,
            "receipt version mismatch"
        );
        match self.backend {
            Backend::Binary | Backend::Bash => {
                ensure!(self.environment.is_none(), "unexpected environment");
                validate_digest(
                    self.source
                        .sha256
                        .as_deref()
                        .context("missing artifact digest")?,
                )?;
            }
            _ => {
                let env = self
                    .environment
                    .as_ref()
                    .context("receipt has no runtime")?;
                ensure!(
                    env.manager.kind
                        == if self.backend == Backend::Uv {
                            "uv"
                        } else {
                            "pnpm"
                        }
                        && env.runtime.kind
                            == if self.backend == Backend::Uv {
                                "python"
                            } else {
                                "node"
                            },
                    "receipt environment mismatch"
                );
            }
        }
        Ok(())
    }
    pub fn verify(&self, layout: &Layout) -> Result<()> {
        self.validate()?;
        let path = generation_path(layout, &self.id, &self.generation)?;
        if let Some(env) = &self.environment {
            env.runtime.verify()?;
            let runtime_bin = path.join("runtime-bin");
            reject_symlink_ancestors(&runtime_bin, &layout.root)?;
            let runtime_link = runtime_bin.join(if self.backend == Backend::Pnpm {
                "node"
            } else {
                "python3"
            });
            ensure!(
                fs::read_link(&runtime_link)
                    .context("retained runtime link is missing or replaced")?
                    == env.runtime.path,
                "retained runtime link changed"
            );
        }
        for (name, digest) in &self.exports {
            let export = path.join("exports").join(name);
            crate::backend::executable_within(&export, &path)?;
            ensure!(
                artifact::file_digest(&export)? == *digest,
                "retained command changed"
            );
        }
        for target in self.targets.values() {
            let command = path.join(&target.path);
            crate::backend::executable_within(&command, &path)?;
            ensure!(
                artifact::file_digest(&command)? == target.sha256,
                "retained command target changed"
            );
        }
        Ok(())
    }
}
fn pointer(layout: &Layout, id: &str) -> Result<Option<String>> {
    validate_name(id)?;
    let path = layout.path(&format!("tools/{id}/current"));
    reject_symlink_ancestors(
        path.parent().context("missing tool directory")?,
        &layout.root,
    )?;
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(meta) => {
            ensure!(
                meta.file_type().is_symlink(),
                "current pointer is not an owned symbolic link"
            );
            let target = fs::read_link(path)?;
            let text = target.to_str().context("invalid current pointer")?;
            let generation = text
                .strip_prefix("generations/")
                .context("current pointer escapes tool directory")?;
            validate_name(generation)?;
            Ok(Some(generation.into()))
        }
    }
}
pub fn current(layout: &Layout, id: &str) -> Result<Option<Receipt>> {
    let Some(generation) = pointer(layout, id)? else {
        return Ok(None);
    };
    let path = generation_path(layout, id, &generation)?;
    let receipt: Receipt = read_yaml(&path.join("receipt.yaml"))?;
    receipt.validate()?;
    ensure!(
        receipt.id == id && receipt.generation == generation,
        "receipt does not match current pointer"
    );
    Ok(Some(receipt))
}
fn link_target(id: &str, name: &str) -> PathBuf {
    PathBuf::from(format!("../tools/{id}/current/exports/{name}"))
}
fn check_link(layout: &Layout, id: &str, name: &str, allow_owned: bool) -> Result<bool> {
    validate_name(id)?;
    validate_name(name)?;
    let path = layout.path(&format!("bin/{name}"));
    reject_symlink_ancestors(
        path.parent().context("missing bin directory")?,
        &layout.root,
    )?;
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
        Ok(meta) => {
            ensure!(
                allow_owned
                    && meta.file_type().is_symlink()
                    && fs::read_link(path)? == link_target(id, name),
                "command {name} belongs to another tool or was replaced by its owner"
            );
            Ok(true)
        }
    }
}
fn preflight(
    layout: &Layout,
    id: &str,
    new: &BTreeMap<String, String>,
    old: Option<&Receipt>,
) -> Result<()> {
    for name in new.keys() {
        check_link(
            layout,
            id,
            name,
            old.is_some_and(|r| r.exports.contains_key(name)),
        )?;
    }
    if let Some(old) = old {
        for name in old.exports.keys() {
            check_link(layout, id, name, true)?;
        }
    }
    Ok(())
}
pub fn make_plan(
    layout: &Layout,
    config: &Config,
    id: &str,
    transport: &dyn Transport,
) -> Result<InstallPlan> {
    make_plan_inner(layout, config, id, transport, false)
}
pub(crate) fn make_setup_preview(
    layout: &Layout,
    config: &Config,
    id: &str,
    transport: &dyn Transport,
) -> Result<InstallPlan> {
    make_plan_inner(layout, config, id, transport, true)
}
fn make_plan_inner(
    layout: &Layout,
    config: &Config,
    id: &str,
    transport: &dyn Transport,
    setup_preview: bool,
) -> Result<InstallPlan> {
    validate_name(id)?;
    config.validate()?;
    let tool = config
        .tools
        .get(id)
        .context("tool is not registered")?
        .clone();
    let old = current(layout, id)?;
    preflight(layout, id, &tool.commands, old.as_ref())?;
    let mut runtime_candidates = Vec::new();
    let mut preview_runtimes = Vec::new();
    let environment = if matches!(tool.backend, Backend::Binary | Backend::Bash) {
        None
    } else if let Some(policy) = tool.runtime.as_ref().and_then(|runtime| runtime.policy()) {
        let environments = Environments::load(layout)?;
        let runtimes = crate::runtime::discover(
            tool.backend,
            policy,
            &environments,
            old.as_ref()
                .and_then(|r| r.environment.as_ref())
                .map(|e| &e.runtime),
        )?;
        if setup_preview {
            preview_runtimes = runtimes;
            None
        } else {
            runtime_candidates =
                crate::runtime::environments(tool.backend, runtimes, &environments)?;
            runtime_candidates.first().cloned()
        }
    } else if setup_preview {
        // Validate the selected runtime, but never invent an identity for the
        // manager that setup has only planned. This plan is preview-only.
        if let Some(path) = tool.runtime.as_ref().and_then(|runtime| runtime.fixed()) {
            crate::environment::Identity::capture(
                if tool.backend == Backend::Uv {
                    "python"
                } else {
                    "node"
                },
                path,
                None,
                false,
            )?;
        } else {
            Environments::load(layout)?.setup_runtime(tool.backend)?;
        }
        None
    } else {
        Some(Environments::load(layout)?.get_with_runtime(
            tool.backend,
            tool.runtime.as_ref().and_then(|runtime| runtime.fixed()),
        )?)
    };
    let resolved = crate::plan::resolve(&tool, transport)?;
    if let Some(old) = old {
        if old.installed_version == resolved.version && old.backend == tool.backend {
            ensure!(
                old.source.sha256 == resolved.sha256 && old.source.integrity == resolved.integrity,
                "same version has changed integrity; inspect and uninstall explicitly before replacing"
            );
        } else if let (Ok(old), Ok(new)) = (
            semver::Version::parse(old.installed_version.trim_start_matches('v')),
            semver::Version::parse(resolved.version.trim_start_matches('v')),
        ) {
            ensure!(
                new >= old,
                "refusing implicit downgrade; use rollback or uninstall explicitly"
            );
        }
    }
    Ok(InstallPlan {
        id: id.into(),
        tool,
        resolved,
        environment,
        runtime_candidates,
        preview_runtimes,
        config_digest: config_digest(config)?,
    })
}
pub fn assert_config(layout: &Layout, expected: &str) -> Result<()> {
    ensure!(
        config_digest(&Config::load(&layout.path("tools.yaml"))?)? == expected,
        "configuration changed after planning; retry the command"
    );
    Ok(())
}
pub fn prepare(layout: &Layout, plan: &InstallPlan, transport: &dyn Transport) -> Result<Receipt> {
    prepare_candidates(layout, plan, transport, false)
}
pub fn prepare_for_update(
    layout: &Layout,
    plan: &InstallPlan,
    transport: &dyn Transport,
) -> Result<Receipt> {
    prepare_candidates(layout, plan, transport, true)
}
fn prepare_candidates(
    layout: &Layout,
    plan: &InstallPlan,
    transport: &dyn Transport,
    update: bool,
) -> Result<Receipt> {
    let deadline = Instant::now() + Duration::from_secs(300);
    ensure!(
        plan.preview_runtimes.is_empty(),
        "setup preview cannot be executed"
    );
    if plan.runtime_candidates.is_empty() {
        return prepare_once(layout, plan, transport, deadline);
    }
    assert_config(layout, &plan.config_digest)?;
    let old = if update {
        current(layout, &plan.id)?
    } else {
        None
    };
    let mut last_error = None;
    for environment in &plan.runtime_candidates {
        let mut selected = plan.clone();
        selected.environment = Some(environment.clone());
        if let Some(old) = &old
            && old.matches_plan(&selected)?
        {
            old.verify(layout)?;
            verify_command_links(layout, &plan.id, &old.exports)?;
            assert_config(layout, &plan.config_digest)?;
            return Ok(old.clone());
        }
        match prepare_once(layout, &selected, transport, deadline) {
            Ok(receipt) => return Ok(receipt),
            Err(error)
                if error
                    .downcast_ref::<crate::backend::RuntimeIncompatibility>()
                    .is_some() =>
            {
                last_error = Some(error)
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error.context("no runtime candidates")?).context(
        "no compatible runtime found among the frozen candidates; previous installation preserved",
    )
}
pub const RETAINED_GENERATIONS: usize = 3;
fn prepare_once(
    layout: &Layout,
    plan: &InstallPlan,
    transport: &dyn Transport,
    deadline: Instant,
) -> Result<Receipt> {
    if plan.tool.backend == Backend::Bash {
        ensure!(
            matches!(
                plan.tool.source,
                Some(crate::config::Source::Script { trusted: true, .. })
            ),
            "explicit script authorization is required; review the script and register with --allow-script"
        );
    }
    assert_config(layout, &plan.config_digest)?;
    let token = format!(
        "g{:032}-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        std::process::id()
    );
    let parent = layout.path(&format!("tools/{}/generations", plan.id));
    layout.directory(&parent)?;
    let path = generation_path(layout, &plan.id, &token)?;
    fs::create_dir(&path)?;
    match prepare_generation_contents(layout, plan, transport, deadline, token.clone(), &path) {
        Ok(receipt) => Ok(receipt),
        Err(error) => {
            remove_generation_dir(layout, &plan.id, &token);
            Err(error)
        }
    }
}
fn prepare_generation_contents(
    layout: &Layout,
    plan: &InstallPlan,
    transport: &dyn Transport,
    deadline: Instant,
    token: String,
    path: &Path,
) -> Result<Receipt> {
    layout.directory(&path.join("exports"))?;
    match plan.tool.backend {
        Backend::Binary => {
            let data = transport.get(
                plan.resolved
                    .url
                    .as_deref()
                    .context("missing artifact URL")?,
                artifact::DOWNLOAD_LIMIT,
            )?;
            artifact::verify(
                &data,
                plan.resolved.sha256.as_deref().context("missing digest")?,
            )?;
            artifact::unpack(
                &data,
                plan.resolved.format.context("missing artifact format")?,
                &path.join("payload"),
            )?;
            for (name, target) in &plan.tool.commands {
                let target = path.join("payload").join(target);
                crate::backend::executable_within(&target, path)?;
                symlink(target, path.join("exports").join(name))?;
            }
        }
        Backend::Bash => crate::script::install(
            layout,
            &plan.id,
            &plan.tool,
            &plan.resolved,
            path,
            transport,
        )?,
        _ => {
            let env = plan.environment.as_ref().context("missing environment")?;
            env.verify(plan.tool.backend)?;
            crate::backend::install_until(
                &plan.tool,
                &plan.resolved,
                &env.manager,
                &env.runtime,
                path,
                deadline,
            )?;
        }
    }
    let mut exports = BTreeMap::new();
    let mut targets = BTreeMap::new();
    for (name, original) in &plan.tool.commands {
        exports.insert(
            name.clone(),
            artifact::file_digest(&path.join("exports").join(name))?,
        );
        let relative = match plan.tool.backend {
            Backend::Binary => format!("payload/{original}"),
            Backend::Uv => format!("uv-bin/{original}"),
            Backend::Pnpm => format!("node/node_modules/.bin/{original}"),
            Backend::Bash => original.clone(),
        };
        crate::backend::executable_within(&path.join(&relative), path)?;
        targets.insert(
            name.clone(),
            CommandTarget {
                sha256: artifact::file_digest(&path.join(&relative))?,
                path: relative,
            },
        );
    }
    let mut source = plan.resolved.clone();
    source.url = source.url.map(|u| crate::network::redacted_url(&u));
    let receipt = Receipt {
        schema_version: 1,
        id: plan.id.clone(),
        generation: token,
        backend: plan.tool.backend,
        installed_version: plan.resolved.version.clone(),
        config_digest: plan.config_digest.clone(),
        inputs_digest: inputs_digest(&plan.tool, plan.environment.as_ref())?,
        source,
        environment: plan.environment.clone(),
        exports,
        targets,
    };
    receipt.verify(layout)?;
    assert_config(layout, &plan.config_digest)?;
    write_yaml(&path.join("receipt.yaml"), &receipt)?;
    Ok(receipt)
}
pub(crate) fn verify_command_links(
    layout: &Layout,
    id: &str,
    exports: &BTreeMap<String, String>,
) -> Result<()> {
    let bin = layout.path("bin");
    reject_symlink_ancestors(&bin, &layout.root)?;
    for name in exports.keys() {
        let link = bin.join(name);
        let expected = PathBuf::from(format!("../tools/{id}/current/exports/{name}"));
        ensure!(
            fs::read_link(&link).ok().as_ref() == Some(&expected) && link.is_file(),
            "command {name} is missing or replaced; restore the owned entry before retrying"
        );
    }
    Ok(())
}
fn sync_parent(path: &Path) -> Result<()> {
    File::open(path.parent().context("missing parent")?)?.sync_all()?;
    Ok(())
}
fn cleanup_pointer_scratch(layout: &Layout, journal: &Journal) -> Result<()> {
    let Some(new) = &journal.new else {
        return Ok(());
    };
    let path = layout.path(&format!("tools/{}/.current-{}", journal.id, new.generation));
    reject_symlink_ancestors(
        path.parent().context("missing tool directory")?,
        &layout.root,
    )?;
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
        Ok(meta) => {
            ensure!(
                meta.file_type().is_symlink()
                    && fs::read_link(&path)?.as_path()
                        == Path::new(&format!("generations/{}", new.generation)),
                "transaction pointer scratch was replaced; refusing recovery"
            );
            fs::remove_file(&path)?;
            sync_parent(&path)?;
        }
    }
    Ok(())
}
fn set_pointer(
    layout: &Layout,
    id: &str,
    old: Option<&Receipt>,
    new: Option<&Receipt>,
) -> Result<()> {
    let expected = old.map(|r| r.generation.as_str());
    ensure!(
        pointer(layout, id)?.as_deref() == expected,
        "current pointer changed during transaction"
    );
    let path = layout.path(&format!("tools/{id}/current"));
    if let Some(new) = new {
        let temp = layout.path(&format!("tools/{id}/.current-{}", new.generation));
        symlink(format!("generations/{}", new.generation), &temp)?;
        ensure!(
            pointer(layout, id)?.as_deref() == expected,
            "current pointer changed before replacement"
        );
        fs::rename(temp, &path)?;
    } else if old.is_some() {
        ensure!(
            pointer(layout, id)?.as_deref() == expected,
            "current pointer changed before removal"
        );
        fs::remove_file(&path)?;
    }
    sync_parent(&path)
}
fn reconcile(layout: &Layout, journal: &Journal, target: Option<&Receipt>) -> Result<()> {
    let names: BTreeSet<_> = journal
        .old
        .iter()
        .chain(journal.new.iter())
        .flat_map(|r| r.exports.keys())
        .collect();
    for name in &names {
        check_link(layout, &journal.id, name, true)?;
    }
    for name in names {
        let path = layout.path(&format!("bin/{name}"));
        let exists = check_link(layout, &journal.id, name, true)?;
        if target.is_some_and(|r| r.exports.contains_key(name)) {
            if !exists {
                symlink(link_target(&journal.id, name), &path)?;
                sync_parent(&path)?;
            }
        } else if exists {
            check_link(layout, &journal.id, name, true)?;
            fs::remove_file(&path)?;
            sync_parent(&path)?;
        }
    }
    Ok(())
}
pub fn rebuild_index(layout: &Layout) -> Result<()> {
    let mut installed = BTreeMap::new();
    let directory = layout.path("tools");
    reject_symlink_ancestors(&directory, &layout.root)?;
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        // User files and unrecognized directories are not installed facts.
        if !entry.file_type()?.is_dir() {
            continue;
        }
        match fs::symlink_metadata(entry.path().join("current")) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
            Ok(_) => (),
        }
        let id = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid tool directory"))?;
        validate_name(&id)?;
        if let Some(receipt) = current(layout, &id)? {
            installed.insert(id, receipt);
        }
    }
    write_yaml(&layout.path("installed.yaml"), &installed)
}
fn finish(layout: &Layout) -> Result<()> {
    rebuild_index(layout)?;
    let path = layout.path("state/transaction.yaml");
    crate::storage::regular_or_absent(&path)?;
    fs::remove_file(&path)?;
    sync_parent(&path)
}
/// Caller holds the global mutation lock; receipts and pointers, not the index, are authoritative.
pub fn activate(layout: &Layout, receipt: Receipt) -> Result<()> {
    receipt.verify(layout)?;
    let old = current(layout, &receipt.id)?;
    preflight(layout, &receipt.id, &receipt.exports, old.as_ref())?;
    ensure!(
        fs::symlink_metadata(layout.path("state/transaction.yaml"))
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
        "recover the pending transaction first"
    );
    let journal = Journal {
        id: receipt.id.clone(),
        old,
        new: Some(receipt),
    };
    write_yaml(&layout.path("state/transaction.yaml"), &journal)?;
    // Add new entries before switching, but defer removal of old names until afterwards.
    let mut retained = journal.new.clone().context("missing new receipt")?;
    if let Some(old) = &journal.old {
        for (name, digest) in &old.exports {
            retained
                .exports
                .entry(name.clone())
                .or_insert(digest.clone());
        }
    }
    reconcile(layout, &journal, Some(&retained))?;
    set_pointer(
        layout,
        &journal.id,
        journal.old.as_ref(),
        journal.new.as_ref(),
    )?;
    reconcile(layout, &journal, journal.new.as_ref())?;
    finish(layout)?;
    if let Some(active) = journal.new.as_ref() {
        prune_generations(layout, &journal.id, &active.generation);
    }
    Ok(())
}
fn is_managed_generation_name(name: &str) -> bool {
    let Some((timestamp, pid)) = name.strip_prefix('g').and_then(|rest| rest.split_once('-'))
    else {
        return false;
    };
    timestamp.len() == 32
        && timestamp.bytes().all(|byte| byte.is_ascii_digit())
        && !pid.is_empty()
        && pid.bytes().all(|byte| byte.is_ascii_digit())
}
fn prune_generations(layout: &Layout, id: &str, active: &str) {
    let directory = layout.path(&format!("tools/{id}/generations"));
    if reject_symlink_ancestors(&directory, &layout.root).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(&directory) else {
        return;
    };
    let mut older = Vec::new();
    let mut newer = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name == active || !is_managed_generation_name(&name) {
            continue;
        }
        if !fs::symlink_metadata(entry.path().join("receipt.yaml"))
            .is_ok_and(|meta| meta.file_type().is_file())
        {
            continue;
        }
        if name.as_str() < active {
            older.push(name);
        } else {
            newer.push(name);
        }
    }
    older.sort_by(|a, b| b.cmp(a));
    newer.sort_by(|a, b| b.cmp(a));
    let keep_other = RETAINED_GENERATIONS.saturating_sub(1);
    let kept_older = older.len().min(keep_other);
    let kept_newer = newer.len().min(keep_other - kept_older);
    for generation in older
        .into_iter()
        .skip(kept_older)
        .chain(newer.into_iter().skip(kept_newer))
    {
        remove_generation_dir(layout, id, &generation);
    }
}
fn remove_generation_dir(layout: &Layout, id: &str, generation: &str) {
    if let Ok(path) = generation_path(layout, id, generation)
        && fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_dir())
    {
        let _ = fs::remove_dir_all(&path);
    }
}
pub fn uninstall(layout: &Layout, id: &str) -> Result<()> {
    let old = current(layout, id)?.context("tool is not installed")?;
    preflight(layout, id, &BTreeMap::new(), Some(&old))?;
    ensure!(
        !layout.path("state/transaction.yaml").exists(),
        "recover the pending transaction first"
    );
    let journal = Journal {
        id: id.into(),
        old: Some(old),
        new: None,
    };
    write_yaml(&layout.path("state/transaction.yaml"), &journal)?;
    set_pointer(layout, id, journal.old.as_ref(), None)?;
    reconcile(layout, &journal, None)?;
    finish(layout)
}
pub fn recover(layout: &Layout) -> Result<()> {
    let path = layout.path("state/transaction.yaml");
    crate::storage::regular_or_absent(&path)?;
    if !path.exists() {
        return Ok(());
    }
    let journal: Journal = read_yaml(&path)?;
    validate_name(&journal.id)?;
    ensure!(
        journal.old.is_some() || journal.new.is_some(),
        "empty transaction"
    );
    for receipt in journal.old.iter().chain(journal.new.iter()) {
        receipt.validate()?;
        ensure!(receipt.id == journal.id, "transaction tool mismatch");
        let actual: Receipt = read_yaml(
            &generation_path(layout, &receipt.id, &receipt.generation)?.join("receipt.yaml"),
        )?;
        ensure!(
            yaml_serde::to_string(&actual)? == yaml_serde::to_string(receipt)?,
            "transaction receipt changed"
        );
    }
    let actual = pointer(layout, &journal.id)?;
    let new = journal.new.as_ref().map(|r| r.generation.clone());
    let old = journal.old.as_ref().map(|r| r.generation.clone());
    let target = if actual == new {
        journal.new.as_ref()
    } else if actual == old {
        journal.old.as_ref()
    } else {
        bail!("transaction pointer was replaced; refusing recovery")
    };
    if let Some(receipt) = target {
        receipt.verify(layout)?;
    }
    cleanup_pointer_scratch(layout, &journal)?;
    reconcile(layout, &journal, target)?;
    finish(layout)
}
pub fn rollback(layout: &Layout, id: &str) -> Result<Receipt> {
    let old = current(layout, id)?.context("tool is not installed")?;
    let directory = layout.path(&format!("tools/{id}/generations"));
    reject_symlink_ancestors(&directory, &layout.root)?;
    let mut candidates = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        match fs::symlink_metadata(entry.path().join("receipt.yaml")) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
            Ok(_) => (),
        }
        let generation = entry
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("invalid generation"))?;
        validate_name(&generation)?;
        if generation >= old.generation {
            continue;
        }
        generation_path(layout, id, &generation)?;
        candidates.push(generation);
    }
    candidates.sort_by(|a, b| b.cmp(a));
    let generation = candidates
        .into_iter()
        .next()
        .context("no earlier retained generation")?;
    let receipt: Receipt =
        read_yaml(&generation_path(layout, id, &generation)?.join("receipt.yaml"))?;
    ensure!(
        receipt.id == id && receipt.generation == generation,
        "retained receipt mismatch"
    );
    receipt.verify(layout)?;
    activate(layout, receipt.clone())?;
    Ok(receipt)
}
#[cfg(test)]
mod runtime_preview_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    struct Metadata;
    impl Transport for Metadata {
        fn get(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            Ok(br#"{"info":{"version":"1.2.3"}}"#.to_vec())
        }
    }
    #[test]
    fn setup_preview_lists_runtimes_without_manager_identity_or_install_writes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("absent");
        let runtime = temp.path().join("python");
        fs::write(&runtime, "#!/bin/sh\necho 'Python 3.15.1'\n").unwrap();
        fs::set_permissions(&runtime, fs::Permissions::from_mode(0o755)).unwrap();
        let layout = Layout::new(root.clone()).unwrap();
        let config:Config=yaml_serde::from_str(&format!("schema_version: 1\ntools:\n  demo:\n    backend: uv\n    package: demo\n    runtime: {{policy: latest-compatible, candidates: [{}]}}\n    commands: {{demo: demo}}\n",runtime.display())).unwrap();
        let plan = make_setup_preview(&layout, &config, "demo", &Metadata).unwrap();
        assert!(plan.environment.is_none());
        assert!(plan.runtime_candidates.is_empty());
        assert_eq!(plan.preview_runtimes[0].version, "3.15.1");
        assert!(!root.exists());
        assert!(prepare(&layout, &plan, &Metadata).is_err());
        assert!(!root.exists());
    }
}
