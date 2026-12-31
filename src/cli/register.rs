use crate::config::{Backend, Config, Format, Source, Tool};
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Debug, Args)]
pub struct Register {
    pub id: String,
    /// Update an existing registration in place without uninstalling it.
    #[arg(long)]
    pub update: bool,
    #[arg(long, value_enum, required_unless_present = "update")]
    pub backend: Option<Backend>,
    /// Registry package; defaults to ID for uv/pnpm. Override for aliases or scoped names.
    #[arg(long)]
    pub package: Option<String>,
    /// Existing Python/Node path for this uv/pnpm tool only; no runtime download or fallback.
    #[arg(long)]
    pub runtime: Option<PathBuf>,
    /// Select the newest compatible existing runtime; opt-in only, no downloads.
    #[arg(long, value_enum, conflicts_with = "runtime")]
    pub runtime_policy: Option<crate::config::RuntimeStrategy>,
    /// Remove a tool-specific runtime path or policy when updating an existing registration.
    #[arg(
        long,
        requires = "update",
        conflicts_with_all = ["runtime", "runtime_policy"]
    )]
    pub clear_runtime: bool,
    /// Target version; defaults to "latest" on new registrations and is preserved on --update.
    #[arg(long)]
    pub version: Option<String>,
    /// Export NAME or NAME=PAYLOAD_PATH/ORIGINAL_COMMAND. Repeat for multiple commands.
    /// Defaults to ID for uv/pnpm; official Herdr script has a managed-path preset.
    #[arg(long)]
    pub command: Vec<String>,
    #[arg(long)]
    pub url: Option<String>,
    /// Optional publisher SHA-256; URL registrations calculate and pin it when omitted.
    #[arg(long)]
    pub sha256: Option<String>,
    /// Binary URL archive format (raw, tar, tar-gz, zip); defaults to "raw" for new URL sources.
    #[arg(long)]
    pub format: Option<String>,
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
    fn parse_commands(&self) -> Result<BTreeMap<String, String>> {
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
        Ok(commands)
    }

    fn parse_script_env(&self) -> Result<BTreeMap<String, String>> {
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
        Ok(env)
    }

    fn build_source(&self, backend: Backend, existing: Option<&Source>) -> Result<Option<Source>> {
        let herdr =
            backend == Backend::Bash && self.url.as_deref() == Some("https://herdr.dev/install.sh");
        let sources = usize::from(self.url.is_some())
            + usize::from(self.metadata.is_some())
            + usize::from(self.repo.is_some());
        ensure!(sources <= 1, "choose exactly one source");
        if let Some(url) = &self.url {
            ensure!(self.asset_template.is_none(), "unused source arguments");
            // Validate the complete registration before fetching its automatic digest.
            let sha256 = self.sha256.clone().unwrap_or_else(|| "0".repeat(64));
            if backend == Backend::Bash {
                ensure!(
                    self.format.as_deref().unwrap_or("raw") == "raw",
                    "bash requires a raw script URL"
                );
                let (prev_args, prev_env) = match existing {
                    Some(Source::Script { args, env, .. }) => (Some(args), Some(env)),
                    _ => (None, None),
                };
                let mut env = if !self.script_env.is_empty() {
                    self.parse_script_env()?
                } else {
                    prev_env.cloned().unwrap_or_default()
                };
                if herdr {
                    env.entry("HERDR_INSTALL_DIR".into())
                        .or_insert_with(|| "{prefix}/bin".into());
                }
                let args = if !self.script_arg.is_empty() {
                    self.script_arg.clone()
                } else {
                    prev_args.cloned().unwrap_or_default()
                };
                Ok(Some(Source::Script {
                    url: url.clone(),
                    sha256,
                    trusted: self.allow_script,
                    args,
                    env,
                }))
            } else {
                let format = if let Some(value) = &self.format {
                    parse_format(value)?
                } else if let Some(Source::Url { format, .. }) = existing {
                    *format
                } else {
                    Format::Raw
                };
                Ok(Some(Source::Url {
                    url: url.clone(),
                    sha256,
                    format,
                }))
            }
        } else if let Some(url) = &self.metadata {
            ensure!(
                self.sha256.is_none(),
                "metadata provides per-artifact digest"
            );
            ensure!(
                self.format.is_none() && self.asset_template.is_none(),
                "unused source arguments"
            );
            Ok(Some(Source::Metadata { url: url.clone() }))
        } else if let Some(repo) = &self.repo {
            ensure!(self.format.is_none(), "unused source arguments");
            let prev_template = match existing {
                Some(Source::GithubRelease { asset_template, .. }) => Some(asset_template.clone()),
                _ => None,
            };
            Ok(Some(Source::GithubRelease {
                repo: repo.clone(),
                asset_template: self
                    .asset_template
                    .clone()
                    .or(prev_template)
                    .context("--repo requires --asset-template")?,
                sha256: self.sha256.clone(),
            }))
        } else {
            ensure!(
                self.sha256.is_none() && self.asset_template.is_none() && self.format.is_none(),
                "unused source arguments"
            );
            Ok(None)
        }
    }

    fn tool(&self) -> Result<Tool> {
        let backend = self
            .backend
            .context("--backend is required when registering a new tool")?;
        ensure!(!self.clear_runtime, "--clear-runtime requires --update");
        let mut commands = self.parse_commands()?;
        let registry = matches!(backend, Backend::Uv | Backend::Pnpm);
        if commands.is_empty() && registry {
            commands.insert(self.id.clone(), self.id.clone());
        }
        let herdr =
            backend == Backend::Bash && self.url.as_deref() == Some("https://herdr.dev/install.sh");
        if herdr && commands.is_empty() {
            commands.insert(self.id.clone(), "payload/bin/herdr".into());
        }
        let source = self.build_source(backend, None)?;
        ensure!(
            backend == Backend::Bash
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
            backend,
            version: self.version.clone().unwrap_or_else(|| "latest".into()),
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

    fn updated_tool(&self, existing: &Tool) -> Result<Tool> {
        if let Some(backend) = self.backend {
            ensure!(
                backend == existing.backend,
                "cannot change backend with --update; uninstall, unregister, and re-register"
            );
        }
        let backend = existing.backend;
        let has_update = self.package.is_some()
            || self.runtime.is_some()
            || self.runtime_policy.is_some()
            || self.clear_runtime
            || self.version.is_some()
            || !self.command.is_empty()
            || self.url.is_some()
            || self.sha256.is_some()
            || self.format.is_some()
            || self.metadata.is_some()
            || self.repo.is_some()
            || self.asset_template.is_some()
            || self.allow_script
            || !self.script_arg.is_empty()
            || !self.script_env.is_empty();
        ensure!(
            has_update,
            "register --update requires at least one field to change"
        );
        ensure!(
            backend == Backend::Bash
                || (!self.allow_script && self.script_arg.is_empty() && self.script_env.is_empty()),
            "script options require bash backend"
        );
        ensure!(
            !self.clear_runtime || matches!(backend, Backend::Uv | Backend::Pnpm),
            "runtime selection is only supported for uv and pnpm tools"
        );
        let mut tool = existing.clone();
        if let Some(version) = &self.version {
            tool.version = version.clone();
        }
        if let Some(package) = &self.package {
            tool.package = Some(package.clone());
        }
        if self.clear_runtime {
            tool.runtime = None;
        } else if let Some(path) = &self.runtime {
            tool.runtime = Some(path.clone().into());
        } else if let Some(policy) = self.runtime_policy {
            tool.runtime = Some(crate::config::RuntimeSelection::Policy(
                crate::config::RuntimePolicy {
                    policy,
                    candidates: None,
                },
            ));
        }
        if !self.command.is_empty() {
            tool.commands = self.parse_commands()?;
        }
        let explicit_sources = usize::from(self.url.is_some())
            + usize::from(self.metadata.is_some())
            + usize::from(self.repo.is_some());
        if explicit_sources > 0 {
            tool.source = self.build_source(backend, existing.source.as_ref())?;
        } else if self.sha256.is_some()
            || self.format.is_some()
            || self.asset_template.is_some()
            || self.allow_script
            || !self.script_arg.is_empty()
            || !self.script_env.is_empty()
        {
            match &mut tool.source {
                Some(Source::Url { sha256, format, .. }) => {
                    ensure!(self.asset_template.is_none(), "unused source arguments");
                    if let Some(digest) = &self.sha256 {
                        *sha256 = digest.clone();
                    }
                    if let Some(value) = &self.format {
                        *format = parse_format(value)?;
                    }
                }
                Some(Source::GithubRelease {
                    asset_template,
                    sha256,
                    ..
                }) => {
                    ensure!(self.format.is_none(), "unused source arguments");
                    if let Some(template) = &self.asset_template {
                        *asset_template = template.clone();
                    }
                    if let Some(digest) = &self.sha256 {
                        *sha256 = Some(digest.clone());
                    }
                }
                Some(Source::Script {
                    sha256,
                    trusted,
                    args,
                    env,
                    ..
                }) => {
                    ensure!(self.asset_template.is_none(), "unused source arguments");
                    if let Some(value) = &self.format {
                        ensure!(value == "raw", "bash requires a raw script URL");
                    }
                    if let Some(digest) = &self.sha256 {
                        *sha256 = digest.clone();
                        // Updating a script digest changes the code to execute; require fresh trust.
                        *trusted = self.allow_script;
                    } else if self.allow_script {
                        *trusted = true;
                    }
                    if !self.script_arg.is_empty() {
                        *args = self.script_arg.clone();
                    }
                    if !self.script_env.is_empty() {
                        *env = self.parse_script_env()?;
                    }
                }
                Some(Source::Metadata { .. }) | None => bail!("unused source arguments"),
            }
        }
        tool.validate()?;
        Ok(tool)
    }

    pub(super) fn configuration(&self, config: &Config) -> Result<Config> {
        crate::config::validate_name(&self.id)?;
        let mut next = config.clone();
        if self.update {
            let existing = config
                .tools
                .get(&self.id)
                .context("tool is not registered; omit --update to register it")?;
            next.tools
                .insert(self.id.clone(), self.updated_tool(existing)?);
        } else {
            ensure!(
                !config.tools.contains_key(&self.id),
                "tool is already registered; use --update or edit tools.yaml explicitly"
            );
            next.tools.insert(self.id.clone(), self.tool()?);
        }
        next.validate()?;
        Ok(next)
    }

    pub(super) fn pin_digest(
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
        "zip" => Ok(Format::Zip),
        _ => bail!("supported formats: raw, tar, tar-gz, zip"),
    }
}

#[cfg(test)]
mod registration_tests {
    use super::super::{Cli, Command};
    use super::*;
    use crate::storage::{Layout, write_yaml};
    use clap::Parser;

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
