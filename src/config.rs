use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Binary,
    Uv,
    Pnpm,
    Bash,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    Raw,
    Tar,
    TarGz,
    Zip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Source {
    Url {
        url: String,
        sha256: String,
        format: Format,
    },
    Metadata {
        url: String,
    },
    GithubRelease {
        repo: String,
        asset_template: String,
        #[serde(default)]
        sha256: Option<String>,
    },
    Script {
        url: String,
        sha256: String,
        #[serde(default)]
        trusted: bool,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildPermission {
    pub package: String,
    #[serde(deserialize_with = "deserialize_version")]
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub backend: Backend,
    #[serde(default = "latest", deserialize_with = "deserialize_version")]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<RuntimeSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    pub commands: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allow_builds: Vec<BuildPermission>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RuntimeSelection {
    Fixed(std::path::PathBuf),
    Policy(RuntimePolicy),
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeStrategy {
    LatestCompatible,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimePolicy {
    pub policy: RuntimeStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<std::path::PathBuf>>,
}
impl From<std::path::PathBuf> for RuntimeSelection {
    fn from(path: std::path::PathBuf) -> Self {
        Self::Fixed(path)
    }
}
impl RuntimeSelection {
    pub fn fixed(&self) -> Option<&Path> {
        match self {
            Self::Fixed(path) => Some(path),
            Self::Policy(_) => None,
        }
    }
    pub fn policy(&self) -> Option<&RuntimePolicy> {
        match self {
            Self::Policy(policy) => Some(policy),
            Self::Fixed(_) => None,
        }
    }
    fn validate(&self) -> Result<()> {
        let paths: Vec<&Path> = match self {
            Self::Fixed(path) => vec![path],
            Self::Policy(policy) => {
                if let Some(paths) = &policy.candidates {
                    ensure!(
                        !paths.is_empty() && paths.len() <= 32,
                        "runtime candidates must contain 1..32 paths"
                    );
                    paths.iter().map(std::path::PathBuf::as_path).collect()
                } else {
                    vec![]
                }
            }
        };
        for runtime in paths {
            ensure!(
                runtime.is_absolute()
                    && !runtime
                        .components()
                        .any(|part| matches!(part, Component::ParentDir)),
                "runtime must be an absolute path without .."
            );
            ensure!(
                runtime
                    .to_str()
                    .is_some_and(|path| !path.chars().any(char::is_control)),
                "runtime path must be UTF-8 without control characters"
            );
        }
        Ok(())
    }
}
fn latest() -> String {
    "latest".into()
}
pub fn deserialize_version<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<String, D::Error> {
    let value = yaml_serde::Value::deserialize(deserializer)?;
    value.as_str().map(String::from).ok_or_else(|| {
        serde::de::Error::custom("version must be a YAML string; quote numeric-looking versions")
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trusted_hosts: Vec<String>,
    pub tools: BTreeMap<String, Tool>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 1,
            trusted_hosts: vec![],
            tools: BTreeMap::new(),
        }
    }
}
impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let config: Self = crate::storage::read_yaml(path)?;
        config.validate()?;
        Ok(config)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema_version == 1, "unsupported schema_version");
        for host in &self.trusted_hosts {
            ensure!(
                !host.is_empty()
                    && host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)),
                "invalid trusted host"
            );
        }
        let mut commands = BTreeSet::new();
        for (id, tool) in &self.tools {
            validate_name(id)?;
            tool.validate()?;
            for name in tool.commands.keys() {
                ensure!(
                    commands.insert(name),
                    "command {name} is exported by multiple tools"
                );
            }
        }
        Ok(())
    }
}
impl Tool {
    pub fn validate(&self) -> Result<()> {
        validate_version(&self.version)?;
        if let Some(runtime) = &self.runtime {
            ensure!(
                matches!(self.backend, Backend::Uv | Backend::Pnpm),
                "runtime override requires uv or pnpm"
            );
            runtime.validate()?;
        }
        ensure!(!self.commands.is_empty(), "declare at least one command");
        for (name, target) in &self.commands {
            validate_name(name)?;
            ensure!(name != "clim", "clim is a reserved command");
            match self.backend {
                Backend::Binary | Backend::Bash => validate_relative(target)?,
                _ => validate_name(target)?,
            }
        }
        match self.backend {
            Backend::Binary => {
                ensure!(
                    self.package.is_none(),
                    "binary backend does not accept package"
                );
                self.source
                    .as_ref()
                    .context("binary backend requires source")?
                    .validate()?;
                ensure!(
                    !matches!(self.source, Some(Source::Script { .. })),
                    "script sources require bash backend"
                );
            }
            Backend::Uv | Backend::Pnpm => {
                ensure!(
                    self.source.is_none(),
                    "package backend does not accept source"
                );
                validate_package(
                    self.package.as_deref().context("package is required")?,
                    self.backend,
                )?;
            }
            Backend::Bash => {
                ensure!(
                    self.package.is_none(),
                    "bash backend does not accept package"
                );
                let source = self
                    .source
                    .as_ref()
                    .context("bash backend requires script source")?;
                source.validate()?;
                ensure!(
                    matches!(source, Source::Script { .. }),
                    "bash backend requires script source"
                );
                ensure!(
                    self.version == "latest",
                    "bash tracks the script digest, not an application version; pin application releases in script args"
                );
            }
        }
        ensure!(
            self.backend == Backend::Pnpm || self.allow_builds.is_empty(),
            "build permissions require pnpm"
        );
        for permission in &self.allow_builds {
            validate_package(&permission.package, Backend::Pnpm)?;
            validate_version(&permission.version)?;
            ensure!(
                permission.version != "latest",
                "build permission must pin an exact version"
            );
        }
        Ok(())
    }
}
impl Source {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Url { url, sha256, .. } => {
                validate_url(url)?;
                validate_digest(sha256)?;
            }
            Self::Metadata { url } => validate_url(url)?,
            Self::Script {
                url,
                sha256,
                args,
                env,
                ..
            } => {
                validate_url(url)?;
                validate_digest(sha256)?;
                ensure!(
                    args.len() <= 64 && env.len() <= 64,
                    "too many script arguments or environment entries"
                );
                for value in args {
                    validate_script_template(value)?;
                }
                for (key, value) in env {
                    ensure!(
                        !key.is_empty()
                            && key.len() <= 128
                            && key.as_bytes()[0].is_ascii_uppercase()
                            && key
                                .bytes()
                                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'),
                        "invalid script environment name"
                    );
                    ensure!(
                        !matches!(
                            key.as_str(),
                            "HOME"
                                | "PATH"
                                | "ENV"
                                | "SHELLOPTS"
                                | "BASHOPTS"
                                | "LD_PRELOAD"
                                | "LD_LIBRARY_PATH"
                        ) && !key.starts_with("BASH_")
                            && !key.starts_with("DYLD_")
                            && !key.starts_with("XDG_")
                            && !key.starts_with("CLIM_"),
                        "reserved script environment name"
                    );
                    validate_script_template(value)?;
                }
            }
            Self::GithubRelease {
                repo,
                asset_template,
                sha256,
            } => {
                let parts: Vec<_> = repo.split('/').collect();
                ensure!(parts.len() == 2, "repo must be owner/name");
                for part in parts {
                    validate_name(part)?;
                }
                ensure!(
                    !asset_template.is_empty() && asset_template.len() <= 256,
                    "invalid asset template"
                );
                let mut template = asset_template.clone();
                for variable in ["{tag}", "{version}", "{os}", "{arch}"] {
                    template = template.replace(variable, "value");
                }
                ensure!(
                    !template.contains(['{', '}', '/', '\\'])
                        && !template.chars().any(char::is_control),
                    "invalid asset template"
                );
                if let Some(digest) = sha256 {
                    validate_digest(digest)?;
                }
            }
        }
        Ok(())
    }
}
pub fn validate_script_template(value: &str) -> Result<()> {
    ensure!(
        value.len() <= 4096 && !value.chars().any(char::is_control),
        "invalid script argument or environment value"
    );
    let mut remaining = value.to_owned();
    for name in ["{generation}", "{prefix}", "{home}", "{data}"] {
        remaining = remaining.replace(name, "");
    }
    ensure!(
        !remaining.contains(['{', '}']),
        "unknown script template variable"
    );
    Ok(())
}
pub fn validate_name(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 128
            && value.as_bytes()[0].is_ascii_alphanumeric()
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
        "invalid tool or command name"
    );
    Ok(())
}
pub fn validate_relative(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty() && !value.contains('\\') && !value.chars().any(char::is_control),
        "invalid relative path"
    );
    ensure!(
        Path::new(value)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "path must stay within payload"
    );
    ensure!(
        Path::new(value)
            .components()
            .any(|c| matches!(c, Component::Normal(_))),
        "empty payload path"
    );
    Ok(())
}
pub fn validate_version(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b)),
        "version must be latest or an exact version"
    );
    Ok(())
}
pub fn validate_package(value: &str, backend: Backend) -> Result<()> {
    let valid = |s: &str| {
        !s.is_empty()
            && s.as_bytes()[0].is_ascii_alphanumeric()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    let ok = if backend == Backend::Pnpm && value.starts_with('@') {
        let p: Vec<_> = value[1..].split('/').collect();
        p.len() == 2 && p.iter().all(|s| valid(s))
    } else {
        valid(value)
    };
    ensure!(
        ok && value.len() <= 214,
        "package must be a registry package name, not a URL or source path"
    );
    Ok(())
}
pub fn validate_digest(value: &str) -> Result<()> {
    ensure!(
        value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "expected SHA-256 hex digest"
    );
    Ok(())
}
pub fn validate_url(value: &str) -> Result<()> {
    let url = reqwest::Url::parse(value).context("invalid source URL")?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "source must be HTTPS without credentials or fragment"
    );
    Ok(())
}
