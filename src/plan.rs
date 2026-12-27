use crate::{
    config::{Backend, Format, Source, Tool, validate_digest, validate_url, validate_version},
    network::Transport,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resolved {
    pub version: String,
    pub url: Option<String>,
    pub sha256: Option<String>,
    pub format: Option<Format>,
    pub integrity: Option<String>,
}
pub const METADATA_LIMIT: usize = 2 * 1024 * 1024;
// PyPI's project endpoint includes every historical release, unlike its version endpoint.
const PYPI_PROJECT_METADATA_LIMIT: usize = 16 * 1024 * 1024;
pub fn platform() -> Result<String> {
    ensure!(cfg!(target_os = "macos"), "V1 supports macOS only");
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        _ => bail!("unsupported CPU architecture"),
    };
    Ok(format!("darwin-{arch}"))
}
fn metadata(transport: &dyn Transport, url: &str) -> Result<Value> {
    metadata_with_limit(transport, url, METADATA_LIMIT)
}
fn metadata_with_limit(transport: &dyn Transport, url: &str, limit: usize) -> Result<Value> {
    let bytes = transport
        .get(url, limit)
        .with_context(|| format!("metadata download failed (limit {limit} bytes)"))?;
    ensure!(
        bytes.len() <= limit,
        "metadata exceeds size limit ({limit} bytes)"
    );
    serde_json::from_slice(&bytes).context("invalid metadata JSON")
}
fn string<'a>(value: &'a Value, name: &str) -> Result<&'a str> {
    value[name]
        .as_str()
        .with_context(|| format!("metadata is missing {name}"))
}
fn fixed(tool: &Tool, version: &str) -> Result<()> {
    validate_version(version)?;
    ensure!(
        tool.version == "latest" || tool.version == version,
        "metadata does not match the requested fixed version"
    );
    Ok(())
}
pub fn resolve(tool: &Tool, transport: &dyn Transport) -> Result<Resolved> {
    tool.validate()?;
    let mut resolved = Resolved {
        version: tool.version.clone(),
        url: None,
        sha256: None,
        format: None,
        integrity: None,
    };
    match tool.backend {
        Backend::Binary => match tool.source.as_ref().context("missing binary source")? {
            Source::Url {
                url,
                sha256,
                format,
            } => {
                resolved.url = Some(url.clone());
                resolved.sha256 = Some(sha256.to_ascii_lowercase());
                resolved.format = Some(*format);
                if tool.version == "latest" {
                    resolved.version = format!("content-{}", &sha256[..12]);
                }
            }
            Source::Metadata { url } => {
                let json = metadata(transport, url)?;
                let version = string(&json, "version")?;
                fixed(tool, version)?;
                let artifact = &json["artifacts"][platform()?];
                let url = string(artifact, "url")?;
                let hash = string(artifact, "sha256")?;
                validate_url(url)?;
                validate_digest(hash)?;
                resolved.version = version.into();
                resolved.url = Some(url.into());
                resolved.sha256 = Some(hash.to_ascii_lowercase());
                resolved.format = Some(crate::cli::parse_format(string(artifact, "format")?)?);
            }
            Source::GithubRelease {
                repo,
                asset_template,
                sha256,
            } => {
                let url = if tool.version == "latest" {
                    format!("https://api.github.com/repos/{repo}/releases/latest")
                } else {
                    format!(
                        "https://api.github.com/repos/{repo}/releases/tags/{}",
                        tool.version
                    )
                };
                let json = metadata(transport, &url)?;
                ensure!(
                    json["draft"] == false && json["prerelease"] == false,
                    "expected a published stable release"
                );
                let tag = string(&json, "tag_name")?;
                fixed(tool, tag)?;
                let platform = platform()?;
                let (os, arch) = platform.split_once('-').context("invalid platform")?;
                let name = asset_template
                    .replace("{tag}", tag)
                    .replace("{version}", tag.trim_start_matches('v'))
                    .replace("{os}", os)
                    .replace("{arch}", arch);
                let assets = json["assets"]
                    .as_array()
                    .context("missing release assets")?;
                let matches: Vec<_> = assets
                    .iter()
                    .filter(|a| a["name"].as_str() == Some(&name))
                    .collect();
                ensure!(
                    matches.len() == 1,
                    "expected exactly one matching platform asset, found {}",
                    matches.len()
                );
                let asset = matches[0];
                let url = string(asset, "browser_download_url")?;
                validate_url(url)?;
                let upstream = asset["digest"]
                    .as_str()
                    .and_then(|s| s.strip_prefix("sha256:"));
                let hash = sha256
                    .as_deref()
                    .or(upstream)
                    .context("release asset has no SHA-256; supply an explicit digest")?;
                validate_digest(hash)?;
                if let (Some(provided), Some(upstream)) = (sha256, upstream) {
                    ensure!(
                        provided.eq_ignore_ascii_case(upstream),
                        "configured and upstream digests disagree"
                    );
                }
                resolved.version = tag.into();
                resolved.url = Some(url.into());
                resolved.sha256 = Some(hash.to_ascii_lowercase());
                resolved.format = Some(if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
                    Format::TarGz
                } else if name.ends_with(".tar") {
                    Format::Tar
                } else if name.ends_with(".zip") {
                    bail!("zip assets are not supported in V1")
                } else {
                    Format::Raw
                });
            }
            Source::Script { .. } => bail!("script source requires bash backend"),
        },
        Backend::Bash => {
            let Source::Script { url, sha256, .. } =
                tool.source.as_ref().context("missing script source")?
            else {
                bail!("expected script source")
            };
            resolved.version = format!("script-{}", &sha256.to_ascii_lowercase()[..12]);
            resolved.url = Some(url.clone());
            resolved.sha256 = Some(sha256.to_ascii_lowercase());
            resolved.format = Some(Format::Raw);
        }
        Backend::Uv => {
            let package = tool.package.as_ref().context("missing Python package")?;
            let suffix = if tool.version == "latest" {
                String::new()
            } else {
                format!("/{}", tool.version)
            };
            let limit = if tool.version == "latest" {
                PYPI_PROJECT_METADATA_LIMIT
            } else {
                METADATA_LIMIT
            };
            let json = metadata_with_limit(
                transport,
                &format!("https://pypi.org/pypi/{package}{suffix}/json"),
                limit,
            )
            .with_context(|| format!("could not resolve PyPI package {package}"))?;
            let version = string(&json["info"], "version")?;
            fixed(tool, version)?;
            resolved.version = version.into();
        }
        Backend::Pnpm => {
            let package = tool
                .package
                .as_ref()
                .context("missing Node package")?
                .replace('/', "%2f");
            let json = metadata(
                transport,
                &format!("https://registry.npmjs.org/{package}/{}", tool.version),
            )?;
            let version = string(&json, "version")?;
            fixed(tool, version)?;
            resolved.version = version.into();
            resolved.integrity = Some(string(&json["dist"], "integrity")?.to_string());
        }
    }
    Ok(resolved)
}
