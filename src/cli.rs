use crate::{
    config::{Backend, Config, Format, Source, Tool},
    lifecycle::verify_command_links,
    storage::{Layout, write_yaml},
};
use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Parser, Subcommand};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

#[derive(Debug, Parser)]
#[command(version, about = "Isolated personal CLI management")]
pub struct Cli {
    #[arg(long, global = true)]
    pub root: Option<PathBuf>,
    #[arg(long, global = true)]
    pub dry_run: bool,
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Register a tool without installing it.
    Register(Box<Register>),
    /// Remove a registration after uninstalling.
    Unregister {
        id: String,
    },
    /// List registrations, or show one tool's registration and installation.
    List {
        id: Option<String>,
    },
    /// Prepare uv/pnpm and install registered tools; setup binary only initializes.
    Setup {
        #[arg(value_enum)]
        backend: Option<Backend>,
        #[arg(long)]
        manager: Option<PathBuf>,
        #[arg(long)]
        runtime: Option<PathBuf>,
        #[arg(long)]
        bootstrap: Option<PathBuf>,
    },
    /// Install tools, or preview their target versions with --dry-run.
    Install(InstallTargets),
    /// Update installed latest tools; --all also installs missing and applies fixed versions.
    Update(Targets),
    Rollback {
        id: String,
    },
    Uninstall {
        id: String,
    },
    /// Report dependencies; --verify also checks installed tools without changing state.
    Status {
        #[arg(long)]
        verify: bool,
    },
    /// Download a script for inspection and hashing without executing it.
    InspectScript {
        url: String,
    },
}
#[derive(Debug, Args)]
pub struct Targets {
    pub id: Option<String>,
    #[arg(long)]
    pub all: bool,
}
#[derive(Debug, Args)]
pub struct InstallTargets {
    #[command(flatten)]
    pub targets: Targets,
    /// Display registered tools and installed versions without installing or probing.
    #[arg(long, conflicts_with = "all")]
    pub list: bool,
}
#[derive(Debug, Args)]
pub struct Register {
    pub id: String,
    #[arg(long, value_enum)]
    pub backend: Backend,
    /// Registry package; defaults to ID for uv/pnpm. Override for aliases or scoped names.
    #[arg(long)]
    pub package: Option<String>,
    /// Existing Python/Node path for this uv/pnpm tool only; no runtime download or fallback.
    #[arg(long)]
    pub runtime: Option<PathBuf>,
    /// Select the newest compatible existing runtime; opt-in only, no downloads.
    #[arg(long, value_enum, conflicts_with = "runtime")]
    pub runtime_policy: Option<crate::config::RuntimeStrategy>,
    #[arg(long, default_value = "latest")]
    pub version: String,
    /// Export NAME or NAME=PAYLOAD_PATH/ORIGINAL_COMMAND. Repeat for multiple commands.
    /// Defaults to ID for uv/pnpm; official Herdr script has a managed-path preset.
    #[arg(long)]
    pub command: Vec<String>,
    #[arg(long)]
    pub url: Option<String>,
    /// Optional publisher SHA-256; URL registrations calculate and pin it when omitted.
    #[arg(long)]
    pub sha256: Option<String>,
    #[arg(long, default_value = "raw")]
    pub format: String,
    #[arg(long)]
    pub metadata: Option<String>,
    #[arg(long)]
    pub repo: Option<String>,
    #[arg(long)]
    pub asset_template: Option<String>,
    /// Authorize the reviewed installer and its child processes; this is not a sandbox.
    #[arg(long)]
    pub allow_script: bool,
    /// A literal installer argument. Use --script-arg=--option for flags.
    #[arg(long)]
    pub script_arg: Vec<String>,
    /// An installer and launcher environment entry, KEY=VALUE. Never store secrets here.
    #[arg(long)]
    pub script_env: Vec<String>,
}
impl Register {
    fn tool(&self) -> Result<Tool> {
        let mut commands = BTreeMap::new();
        for entry in &self.command {
            let (name, target) = entry.split_once('=').unwrap_or((entry, entry));
            ensure!(
                commands
                    .insert(name.to_string(), target.to_string())
                    .is_none(),
                "duplicate command declaration"
            );
        }
        let registry = matches!(self.backend, Backend::Uv | Backend::Pnpm);
        if commands.is_empty() && registry {
            commands.insert(self.id.clone(), self.id.clone());
        }
        let herdr = self.backend == Backend::Bash
            && self.url.as_deref() == Some("https://herdr.dev/install.sh");
        if herdr && commands.is_empty() {
            commands.insert(self.id.clone(), "payload/bin/herdr".into());
        }
        let sources = usize::from(self.url.is_some())
            + usize::from(self.metadata.is_some())
            + usize::from(self.repo.is_some());
        ensure!(sources <= 1, "choose exactly one source");
        let source = if let Some(url) = &self.url {
            // Validate the complete registration before fetching its automatic digest.
            let sha256 = self.sha256.clone().unwrap_or_else(|| "0".repeat(64));
            if self.backend == Backend::Bash {
                ensure!(self.format == "raw", "bash requires a raw script URL");
                let mut env = BTreeMap::new();
                for entry in &self.script_env {
                    let (key, value) = entry
                        .split_once('=')
                        .context("script env must be KEY=VALUE")?;
                    ensure!(
                        env.insert(key.into(), value.into()).is_none(),
                        "duplicate script environment entry"
                    );
                }
                if herdr {
                    env.entry("HERDR_INSTALL_DIR".into())
                        .or_insert_with(|| "{prefix}/bin".into());
                }
                Some(Source::Script {
                    url: url.clone(),
                    sha256,
                    trusted: self.allow_script,
                    args: self.script_arg.clone(),
                    env,
                })
            } else {
                Some(Source::Url {
                    url: url.clone(),
                    sha256,
                    format: parse_format(&self.format)?,
                })
            }
        } else if let Some(url) = &self.metadata {
            ensure!(
                self.sha256.is_none(),
                "metadata provides per-artifact digest"
            );
            Some(Source::Metadata { url: url.clone() })
        } else if let Some(repo) = &self.repo {
            Some(Source::GithubRelease {
                repo: repo.clone(),
                asset_template: self
                    .asset_template
                    .clone()
                    .context("--repo requires --asset-template")?,
                sha256: self.sha256.clone(),
            })
        } else {
            ensure!(
                self.sha256.is_none() && self.asset_template.is_none(),
                "unused source arguments"
            );
            None
        };
        ensure!(
            self.backend == Backend::Bash
                || (!self.allow_script && self.script_arg.is_empty() && self.script_env.is_empty()),
            "script options require bash backend"
        );
        let tool = Tool {
            runtime: self.runtime.clone().map(Into::into).or_else(|| {
                self.runtime_policy.map(|policy| {
                    crate::config::RuntimeSelection::Policy(crate::config::RuntimePolicy {
                        policy,
                        candidates: None,
                    })
                })
            }),
            backend: self.backend,
            version: self.version.clone(),
            package: self
                .package
                .clone()
                .or_else(|| registry.then(|| self.id.clone())),
            source,
            commands,
            allow_builds: vec![],
        };
        tool.validate()?;
        Ok(tool)
    }
    fn configuration(&self, config: &Config) -> Result<Config> {
        crate::config::validate_name(&self.id)?;
        ensure!(
            !config.tools.contains_key(&self.id),
            "tool is already registered; edit tools.yaml explicitly"
        );
        let mut next = config.clone();
        next.tools.insert(self.id.clone(), self.tool()?);
        next.validate()?;
        Ok(next)
    }
    fn pin_digest(
        &self,
        config: &mut Config,
        transport: &dyn crate::network::Transport,
    ) -> Result<()> {
        if self.sha256.is_some() || self.url.is_none() {
            return Ok(());
        }
        let source = config
            .tools
            .get_mut(&self.id)
            .context("missing registration")?
            .source
            .as_mut();
        let (url, sha256, limit, script) = match source {
            Some(Source::Url { url, sha256, .. }) => {
                (url, sha256, crate::artifact::DOWNLOAD_LIMIT, false)
            }
            Some(Source::Script { url, sha256, .. }) => {
                (url, sha256, crate::script::SCRIPT_LIMIT, true)
            }
            _ => bail!("automatic digest requires a URL source"),
        };
        let bytes = transport
            .get(url, limit)
            .context("could not calculate registration SHA-256")?;
        ensure!(
            bytes.len() <= limit,
            "registration download exceeds size limit"
        );
        if script {
            let text = std::str::from_utf8(&bytes).context("installer script is not UTF-8")?;
            ensure!(!text.contains('\0'), "installer script contains NUL");
        }
        *sha256 = crate::artifact::digest(&bytes);
        Ok(())
    }
}
pub fn parse_format(value: &str) -> Result<Format> {
    match value {
        "raw" => Ok(Format::Raw),
        "tar" => Ok(Format::Tar),
        "tar-gz" | "tar.gz" => Ok(Format::TarGz),
        _ => bail!("supported formats: raw, tar, tar-gz"),
    }
}
pub fn run(cli: &Cli) -> Result<Value> {
    let root = match &cli.root {
        Some(path) => path.clone(),
        None => PathBuf::from(std::env::var_os("HOME").context("HOME is missing; use --root")?)
            .join("cli"),
    };
    let layout = Layout::new(root)?;
    if let Command::Setup {
        backend,
        manager,
        runtime,
        bootstrap,
    } = &cli.command
    {
        ensure!(
            backend.is_some() || (manager.is_none() && runtime.is_none() && bootstrap.is_none()),
            "setup program paths and bootstrap require a backend"
        );
        ensure!(
            bootstrap.is_none() || (manager.is_none() && runtime.is_none()),
            "bootstrap cannot be combined with explicit program paths"
        );
        ensure!(
            !matches!(backend, Some(Backend::Binary | Backend::Bash))
                || (manager.is_none() && runtime.is_none() && bootstrap.is_none()),
            "binary and bash setup do not accept language program paths or bootstrap"
        );
    }
    if let Command::Status { verify } = cli.command {
        let mut status =
            crate::dependencies::status(&layout, &crate::dependencies::default_bin()?)?;
        if verify {
            let mut issues = Vec::new();
            let config = if status["initialized"] == true {
                match Config::load(&layout.path("tools.yaml")) {
                    Ok(config) => config,
                    Err(error) => {
                        issues.push(format!("tools.yaml: {error:#}"));
                        Config::default()
                    }
                }
            } else {
                issues.push("not initialized; run clim setup or clim setup binary".to_string());
                Config::default()
            };
            if let Some(error) = status["configuration_error"].as_str() {
                issues.push(format!("environments.yaml: {error}"));
            }
            issues.extend(installation_issues(&layout, &config)?);
            status["healthy"] = issues.is_empty().into();
            status["issues"] = json!(issues);
        }
        return Ok(status);
    }
    if let Command::Install(InstallTargets {
        list: true,
        targets,
    }) = &cli.command
    {
        return crate::listing::installed(&layout, targets.id.as_deref());
    }
    let mutating = !matches!(
        cli.command,
        Command::List { .. } | Command::InspectScript { .. }
    );
    let _lock = if mutating && !cli.dry_run {
        Some(layout.lock()?)
    } else {
        None
    };
    if mutating && !cli.dry_run {
        if matches!(cli.command, Command::Setup { .. }) {
            layout.init()?;
        }
        crate::dependencies::recover_managers(&layout)?;
        crate::lifecycle::recover(&layout)?;
    }
    let mut config =
        if matches!(cli.command, Command::Setup { .. }) && !layout.path("tools.yaml").exists() {
            Config::default()
        } else {
            Config::load(&layout.path("tools.yaml"))
                .context("initialize with clim setup or clim setup binary first")?
        };
    match &cli.command {
        Command::Status { .. } => unreachable!(),
        Command::Register(register) => {
            config = register.configuration(&config)?;
            let transport = crate::network::HttpTransport::for_config(&config)?;
            register.pin_digest(&mut config, &transport)?;
            config.validate()?;
            if !cli.dry_run {
                write_yaml(&layout.path("tools.yaml"), &config)?;
            }
            let tool = &config.tools[&register.id];
            let sha256 = match &tool.source {
                Some(Source::Url { sha256, .. } | Source::Script { sha256, .. }) => Some(sha256),
                _ => None,
            };
            Ok(
                json!({"action":"register", "id":register.id, "dry_run":cli.dry_run,
                "package":tool.package, "commands":tool.commands, "sha256":sha256,
                "warning":if register.url.is_some() && register.sha256.is_none() { Some("Calculated SHA-256 pins downloaded content, not publisher identity. Review Bash installers before --allow-script; private HOME is not a sandbox.") } else { None }}),
            )
        }
        Command::Unregister { id } => {
            crate::config::validate_name(id)?;
            ensure!(
                crate::lifecycle::current(&layout, id)?.is_none(),
                "uninstall before unregistering"
            );
            ensure!(config.tools.remove(id).is_some(), "tool is not registered");
            if !cli.dry_run {
                write_yaml(&layout.path("tools.yaml"), &config)?;
            }
            Ok(json!({"action":"unregister", "id":id, "dry_run":cli.dry_run}))
        }
        Command::List { id: None } => {
            let mut tools = Vec::new();
            for (id, tool) in &config.tools {
                let receipt = crate::lifecycle::current(&layout, id)?;
                tools.push(json!({"id":id,"backend":tool.backend,"requested_version":tool.version,"installed_version":receipt.as_ref().map(|r|&r.installed_version),"status":if receipt.is_some(){"installed"}else{"registered"}}));
            }
            Ok(json!({"tools":tools}))
        }
        Command::List { id: Some(id) } => {
            crate::config::validate_name(id)?;
            let tool = config.tools.get(id).context("tool is not registered")?;
            let mut registration = tool.clone();
            if let Some(
                Source::Url { url, .. } | Source::Metadata { url } | Source::Script { url, .. },
            ) = &mut registration.source
            {
                *url = crate::network::redacted_url(url);
            }
            Ok(
                json!({"id":id, "registration":registration,"installation":crate::lifecycle::current(&layout,id)?}),
            )
        }
        Command::Setup {
            backend,
            manager,
            runtime,
            bootstrap,
        } => {
            if let Some(path) = bootstrap {
                ensure!(
                    manager.is_none() && runtime.is_none(),
                    "bootstrap cannot be combined with explicit program paths"
                );
                let manifest = crate::environment::Bootstrap::load(path)?;
                config.trusted_hosts.extend(manifest.trusted_hosts()?);
                let transport = crate::network::HttpTransport::for_config(&config)?;
                crate::environment::setup_manifest(
                    &layout,
                    backend.context("bootstrap requires a backend")?,
                    path,
                    &transport,
                    cli.dry_run,
                )
            } else if manager.is_some() || matches!(backend, Some(Backend::Binary | Backend::Bash))
            {
                crate::environment::setup(
                    &layout,
                    backend.context("program paths require a backend")?,
                    manager.as_deref(),
                    runtime.as_deref(),
                    cli.dry_run,
                )
            } else {
                let transport = crate::network::HttpTransport::for_config(&config)?;
                if backend.is_none() {
                    return setup_registered(
                        &layout,
                        &config,
                        &crate::dependencies::default_bin()?,
                        &transport,
                        cli.dry_run,
                    );
                }
                crate::dependencies::setup_latest(
                    &layout,
                    *backend,
                    runtime.as_deref(),
                    &crate::dependencies::default_bin()?,
                    &transport,
                    cli.dry_run,
                )
            }
        }
        Command::Install(targets) => batch(cli, &layout, &config, &targets.targets),
        Command::Update(targets) => batch(cli, &layout, &config, targets),
        Command::Uninstall { id } => {
            crate::config::validate_name(id)?;
            ensure!(
                crate::lifecycle::current(&layout, id)?.is_some(),
                "tool is not installed"
            );
            if !cli.dry_run {
                crate::lifecycle::uninstall(&layout, id)?;
            }
            Ok(
                json!({"action":"uninstall","id":id,"dry_run":cli.dry_run,"retained_generations":true}),
            )
        }
        Command::Rollback { id } => {
            crate::config::validate_name(id)?;
            ensure!(
                crate::lifecycle::current(&layout, id)?.is_some(),
                "tool is not installed"
            );
            if cli.dry_run {
                Ok(json!({"action":"rollback","id":id,"status":"planned","dry_run":true}))
            } else {
                Ok(
                    json!({"action":"rollback","installation":crate::lifecycle::rollback(&layout,id)?}),
                )
            }
        }
        Command::InspectScript { url } => {
            crate::config::validate_url(url)?;
            let mut hosts = config.trusted_hosts.clone();
            hosts.push(
                reqwest::Url::parse(url)?
                    .host_str()
                    .context("missing script host")?
                    .into(),
            );
            let transport = crate::network::HttpTransport::new(hosts)?;
            crate::script::inspect(url, &transport)
        }
    }
}
fn setup_registered(
    layout: &Layout,
    config: &Config,
    bin: &std::path::Path,
    transport: &(dyn crate::network::Transport + Sync),
    dry_run: bool,
) -> Result<Value> {
    config.validate()?;
    if !dry_run {
        crate::dependencies::recover_managers(layout)?;
    }
    let mut managers = match crate::dependencies::setup_latest_for_tools(
        layout, bin, transport, dry_run,
    ) {
        Ok(value) => value,
        Err(error) => {
            json!({"action":"setup","success":false,"manager_bin":bin,"dry_run":dry_run,"results":[
                {"backend":"uv","status":"failed","error":format!("{error:#}")},
                {"backend":"pnpm","status":"failed","error":format!("{error:#}")}
            ]})
        }
    };
    if !dry_run {
        crate::dependencies::recover_managers(layout)?;
    }
    let tools = batch_with_transport(
        layout,
        config,
        &Targets {
            id: None,
            all: true,
        },
        transport,
        true,
        dry_run,
        Some(&managers),
    )?;
    managers["success"] = json!(managers["success"] == true && tools["success"] == true);
    managers["tools"] = tools;
    Ok(managers)
}
fn batch(cli: &Cli, layout: &Layout, config: &Config, targets: &Targets) -> Result<Value> {
    let transport = crate::network::HttpTransport::for_config(config)?;
    batch_with_transport(
        layout,
        config,
        targets,
        &transport,
        matches!(cli.command, Command::Update(_)),
        cli.dry_run,
        None,
    )
}
fn batch_with_transport(
    layout: &Layout,
    config: &Config,
    targets: &Targets,
    transport: &(dyn crate::network::Transport + Sync),
    update: bool,
    dry_run: bool,
    setup_managers: Option<&Value>,
) -> Result<Value> {
    ensure!(
        targets.all != targets.id.is_some(),
        "specify a tool ID or --all, but not both"
    );
    let ids = if let Some(id) = &targets.id {
        crate::config::validate_name(id)?;
        vec![id.clone()]
    } else {
        config.tools.keys().cloned().collect()
    };
    if !dry_run {
        crate::lifecycle::recover(layout)?;
    }
    let preparation = BatchPreparation {
        layout,
        config,
        targets,
        transport,
        update,
        dry_run,
        setup_managers,
    };
    let workers = ids.len().min(MAX_TOOL_WORKERS);
    let next = AtomicUsize::new(0);
    let mut results = vec![None; ids.len()];
    let mut success = true;
    std::thread::scope(|scope| -> Result<()> {
        // Bound both worker creation and prepared receipts awaiting publication.
        let (sender, receiver) = mpsc::sync_channel(workers);
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let sender = sender.clone();
                let preparation = &preparation;
                let ids = &ids;
                let next = &next;
                scope.spawn(move || {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(id) = ids.get(index) else { break };
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            preparation.prepare(id)
                        }))
                        .unwrap_or_else(|_| {
                            Err(anyhow::anyhow!("tool preparation worker panicked"))
                        });
                        if sender.send((index, result)).is_err() {
                            break;
                        }
                    }
                })
            })
            .collect();
        drop(sender);
        for (index, prepared) in receiver {
            // Only this coordinator may touch the shared journal, pointers and index.
            let result = prepared.and_then(|prepared| match prepared {
                PreparedTool::Ready(value) => Ok(value),
                PreparedTool::Install(receipt) => {
                    crate::lifecycle::recover(layout)?;
                    crate::lifecycle::assert_config(layout, &receipt.config_digest)?;
                    let value = json!({"id":receipt.id,"status":"installed","version":receipt.installed_version,"generation":receipt.generation,"runtime":receipt.environment.as_ref().map(|e|&e.runtime)});
                    crate::lifecycle::activate(layout, *receipt)?;
                    Ok(value)
                }
            });
            results[index] = Some(match result {
                Ok(value) => value,
                Err(error) => {
                    success = false;
                    json!({"id":ids[index],"status":"failed","error":format!("{error:#}")})
                }
            });
        }
        for handle in handles {
            handle
                .join()
                .map_err(|_| anyhow::anyhow!("batch worker panicked outside tool preparation"))?;
        }
        Ok(())
    })?;
    let results: Vec<_> = results
        .into_iter()
        .map(|value| value.context("batch worker did not return a tool result"))
        .collect::<Result<_>>()?;
    Ok(json!({"success":success,"results":results}))
}

const MAX_TOOL_WORKERS: usize = 10;

enum PreparedTool {
    Ready(Value),
    Install(Box<crate::lifecycle::Receipt>),
}

struct BatchPreparation<'a> {
    layout: &'a Layout,
    config: &'a Config,
    targets: &'a Targets,
    transport: &'a (dyn crate::network::Transport + Sync),
    update: bool,
    dry_run: bool,
    setup_managers: Option<&'a Value>,
}

impl BatchPreparation<'_> {
    fn prepare(&self, id: &str) -> Result<PreparedTool> {
        let Self {
            layout,
            config,
            targets,
            transport,
            update,
            dry_run,
            setup_managers,
        } = *self;
        let tool = config.tools.get(id).context("tool is not registered")?;
        if dry_run {
            ensure!(
                !crate::dependencies::manager_publication_pending(layout)?,
                "pending manager publication; run a real command to recover"
            );
            ensure!(
                !fs_exists(&layout.path("state/transaction.yaml")),
                "pending transaction; run a real command to recover"
            );
        }
        let current = crate::lifecycle::current(layout, id)?;
        if update && !targets.all && current.is_none() {
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"not-installed"}),
            ));
        }
        if update && !targets.all && tool.version != "latest" {
            return Ok(PreparedTool::Ready(json!({"id":id,"status":"pinned"})));
        }
        let plan = if dry_run
            && matches!(tool.backend, Backend::Uv | Backend::Pnpm)
            && setup_managers.is_some()
        {
            let managers = setup_managers.context("missing setup context")?;
            ensure!(
                managers["results"]
                    .as_array()
                    .is_some_and(|results| results.iter().any(|result| {
                        result["backend"] == json!(tool.backend) && result["status"] == "planned"
                    })),
                "required manager was not planned successfully"
            );
            crate::lifecycle::make_setup_preview(layout, config, id, transport)?
        } else {
            crate::lifecycle::make_plan(layout, config, id, transport)?
        };
        if dry_run {
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"planned","installed_version":current.as_ref().map(|r|&r.installed_version),"target_version":plan.resolved.version,"backend":tool.backend,"dry_run":dry_run,"runtime_candidates":plan.runtime_candidates.iter().map(|e|&e.runtime).chain(plan.preview_runtimes.iter()).collect::<Vec<_>>(),"runtime_compatibility":"untested"}),
            ));
        }
        if update
            && current
                .as_ref()
                .map(|r| r.matches_plan(&plan))
                .transpose()?
                .unwrap_or(false)
        {
            let receipt = current.as_ref().context("missing installation")?;
            receipt.verify(layout)?;
            verify_command_links(layout, id, &receipt.exports)?;
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"up-to-date","version":plan.resolved.version,"runtime":receipt.environment.as_ref().map(|e|&e.runtime)}),
            ));
        }
        let receipt = if update {
            crate::lifecycle::prepare_for_update(layout, &plan, transport)?
        } else {
            crate::lifecycle::prepare(layout, &plan, transport)?
        };
        if current
            .as_ref()
            .is_some_and(|old| old.generation == receipt.generation)
        {
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"up-to-date","version":receipt.installed_version,"runtime":receipt.environment.as_ref().map(|e|&e.runtime)}),
            ));
        }
        Ok(PreparedTool::Install(Box::new(receipt)))
    }
}
fn installation_issues(layout: &Layout, config: &Config) -> Result<Vec<String>> {
    let mut issues = Vec::new();
    match crate::dependencies::manager_publication_pending(layout) {
        Ok(true) => issues
            .push("pending manager publication; the next mutation will attempt recovery".into()),
        Err(error) => issues.push(format!("manager publication journal: {error:#}")),
        Ok(false) => (),
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    if !std::env::split_paths(&path).any(|p| p == layout.path("bin")) {
        issues.push("managed bin is not in PATH".to_string());
    }
    if fs_exists(&layout.path("state/transaction.yaml")) {
        issues.push("pending transaction; the next mutation will attempt recovery".into());
    }
    for (id, tool) in &config.tools {
        match crate::lifecycle::current(layout, id) {
            Ok(Some(receipt)) => {
                if let Err(error) = receipt.verify(layout) {
                    issues.push(format!("{id}: {error:#}"));
                }
                if let Err(error) = verify_command_links(layout, id, &receipt.exports) {
                    issues.push(format!("{id}: {error:#}"));
                }
                for name in tool
                    .commands
                    .keys()
                    .filter(|name| !receipt.exports.contains_key(*name))
                {
                    issues.push(format!(
                        "{id}: command {name} is not in the installed receipt"
                    ));
                }
            }
            Ok(None) => (),
            Err(error) => issues.push(format!("{id}: {error:#}")),
        }
    }
    Ok(issues)
}
fn fs_exists(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

#[cfg(test)]
mod batch_tests;

#[cfg(test)]
mod setup_tests {
    use super::*;
    use crate::{artifact, network::Transport, storage::Layout};
    use std::{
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
            let mut gzip =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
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
        let result =
            setup_registered(&layout, &config(false, false), &bin, &transport, true).unwrap();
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
                return Ok(
                    br#"{"version":"1.2.3","dist":{"integrity":"sha512-example"}}"#.to_vec(),
                );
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
            let mut gzip =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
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
}

#[cfg(test)]
mod registration_tests {
    use super::*;

    struct Download(Vec<u8>);
    impl crate::network::Transport for Download {
        fn get(&self, url: &str, _: usize) -> Result<Vec<u8>> {
            ensure!(url == "https://example.org/demo", "unexpected URL");
            Ok(self.0.clone())
        }
    }
    struct Offline;
    impl crate::network::Transport for Offline {
        fn get(&self, _: &str, _: usize) -> Result<Vec<u8>> {
            bail!("offline fixture")
        }
    }
    fn registration(args: &[&str]) -> Box<Register> {
        let cli = Cli::try_parse_from(
            ["clim", "register", "demo"]
                .into_iter()
                .chain(args.iter().copied()),
        )
        .unwrap();
        let Command::Register(register) = cli.command else {
            unreachable!()
        };
        register
    }

    #[test]
    fn url_registration_accepts_omitted_digest_for_binary_and_bash() {
        for (backend, command) in [
            ("binary", "demo=artifact"),
            ("bash", "demo=payload/bin/demo"),
        ] {
            let register = registration(&[
                "--backend",
                backend,
                "--url",
                "https://example.org/demo",
                "--command",
                command,
            ]);
            let mut config = register.configuration(&Config::default()).unwrap();
            register
                .pin_digest(&mut config, &Download(b"hello".to_vec()))
                .unwrap();
            let digest = match config.tools["demo"].source.as_ref().unwrap() {
                Source::Url { sha256, .. } | Source::Script { sha256, .. } => sha256,
                _ => unreachable!(),
            };
            assert_eq!(
                digest,
                "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
            );
            config.validate().unwrap();
            let tmp = tempfile::tempdir().unwrap();
            write_yaml(&tmp.path().join("tools.yaml"), &config).unwrap();
            let saved: Config = crate::storage::read_yaml(&tmp.path().join("tools.yaml")).unwrap();
            assert_eq!(
                serde_json::to_value(saved).unwrap(),
                serde_json::to_value(config).unwrap()
            );
        }
    }
    #[test]
    fn supplied_digest_and_registry_defaults_work_offline() {
        for args in [
            vec![
                "--backend",
                "binary",
                "--url",
                "https://example.org/demo",
                "--command",
                "demo=artifact",
                "--sha256",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            ],
            vec!["--backend", "pnpm"],
            vec!["--backend", "uv"],
        ] {
            let register = registration(&args);
            let mut config = register.configuration(&Config::default()).unwrap();
            register.pin_digest(&mut config, &Offline).unwrap();
            config.validate().unwrap();
        }
    }
    #[test]
    fn invalid_or_conflicting_registrations_are_rejected_before_digest_download() {
        for args in [
            vec![
                "--backend",
                "bash",
                "--url",
                "http://example.org/demo",
                "--command",
                "demo=payload/bin/demo",
            ],
            vec![
                "--backend",
                "binary",
                "--url",
                "https://example.org/demo",
                "--command",
                "demo=../escape",
            ],
            vec![
                "--backend",
                "bash",
                "--url",
                "https://example.org/demo",
                "--command",
                "demo=payload/bin/demo",
                "--script-env",
                "HOME=override",
            ],
            vec!["--backend", "uv", "--url", "https://example.org/demo"],
            vec!["--backend", "binary", "--url", "https://example.org/demo"],
        ] {
            assert!(
                registration(&args)
                    .configuration(&Config::default())
                    .is_err()
            );
        }
        let mut config = Config::default();
        config.tools.insert(
            "other".into(),
            registration(&["--backend", "uv"]).tool().unwrap(),
        );
        let before = serde_json::to_value(&config).unwrap();
        assert!(
            registration(&[
                "--backend",
                "bash",
                "--url",
                "https://example.org/demo",
                "--command",
                "demo=payload/bin/demo"
            ])
            .configuration(&config)
            .is_err()
        );
        assert_eq!(serde_json::to_value(&config).unwrap(), before);
    }
    #[test]
    fn failed_or_invalid_script_downloads_cannot_become_pinned_registrations() {
        let register = registration(&[
            "--backend",
            "bash",
            "--url",
            "https://example.org/demo",
            "--command",
            "demo=payload/bin/demo",
            "--allow-script",
        ]);
        let original = Config::default();
        let mut config = register.configuration(&original).unwrap();
        assert!(register.pin_digest(&mut config, &Offline).is_err());
        for bytes in [
            vec![0xff],
            b"hello\0".to_vec(),
            vec![b'a'; crate::script::SCRIPT_LIMIT + 1],
        ] {
            let mut config = register.configuration(&original).unwrap();
            assert!(register.pin_digest(&mut config, &Download(bytes)).is_err());
        }
        assert!(original.tools.is_empty());
    }
    #[test]
    fn automatically_pinned_scripts_still_require_authorization_and_reject_content_changes() {
        let register = registration(&[
            "--backend",
            "bash",
            "--url",
            "https://example.org/demo",
            "--command",
            "demo=payload/bin/demo",
        ]);
        let mut config = register.configuration(&Config::default()).unwrap();
        register
            .pin_digest(&mut config, &Download(b"hello".to_vec()))
            .unwrap();
        let tool = &config.tools["demo"];
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        write_yaml(&layout.path("tools.yaml"), &config).unwrap();
        let plan = crate::lifecycle::make_plan(&layout, &config, "demo", &Offline).unwrap();
        let error = crate::lifecycle::prepare(&layout, &plan, &Offline).unwrap_err();
        assert!(error.to_string().contains("explicit script authorization"));
        assert!(!layout.path("tools/demo").exists());
        let Some(Source::Script {
            sha256, trusted, ..
        }) = &tool.source
        else {
            unreachable!()
        };
        assert!(!trusted);
        assert!(crate::artifact::verify(b"changed", sha256).is_err());
        assert!(crate::artifact::verify(b"hello", sha256).is_ok());
    }
    #[test]
    fn automatically_pinned_binary_installation_rejects_later_changed_downloads() {
        let register = registration(&[
            "--backend",
            "binary",
            "--url",
            "https://example.org/demo",
            "--command",
            "demo=artifact",
        ]);
        let mut config = register.configuration(&Config::default()).unwrap();
        register
            .pin_digest(&mut config, &Download(b"hello".to_vec()))
            .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let layout = Layout::new(tmp.path().join("cli")).unwrap();
        layout.init().unwrap();
        write_yaml(&layout.path("tools.yaml"), &config).unwrap();
        let plan = crate::lifecycle::make_plan(&layout, &config, "demo", &Offline).unwrap();
        assert!(crate::lifecycle::prepare(&layout, &plan, &Download(b"changed".to_vec())).is_err());
        assert!(
            crate::lifecycle::current(&layout, "demo")
                .unwrap()
                .is_none()
        );
        assert!(!layout.path("bin/demo").exists());
        assert!(!layout.path("installed.yaml").exists());
    }
}
