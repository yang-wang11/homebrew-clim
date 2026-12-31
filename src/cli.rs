mod batch;
mod register;
pub mod render;
mod status;

pub use register::{Register, parse_format};

#[cfg(test)]
use crate::lifecycle::verify_command_links;
#[cfg(test)]
use batch::batch_with_transport;
use batch::{batch, setup_registered};
use status::run_status;
#[cfg(test)]
use std::collections::BTreeMap;

use crate::{
    config::{Backend, Config, Source},
    storage::{Layout, write_yaml},
};
use anyhow::{Context, Result, ensure};
use clap::{Args, Parser, Subcommand};
use serde_json::{Value, json};
use std::path::PathBuf;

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
    /// Register a tool without installing it, or update an existing registration with --update.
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
        return run_status(&layout, verify);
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
                json!({"action":"register", "id":register.id, "updated":register.update, "dry_run":cli.dry_run,
                "version":tool.version, "package":tool.package, "runtime":tool.runtime, "commands":tool.commands, "sha256":sha256,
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

#[cfg(test)]
mod batch_tests;
#[cfg(test)]
mod setup_tests;
