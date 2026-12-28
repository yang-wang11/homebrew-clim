//! Bounded discovery of existing runtimes. Configuration is intent, not selection state.
use crate::{
    config::{Backend, RuntimePolicy},
    environment::{Environment, Environments, Identity},
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeSet, fs, path::PathBuf};

pub const MAX_CANDIDATES: usize = 8;
const MAX_PROBES: usize = 32;
const MAX_PATH_DIRECTORIES: usize = 32;
const MAX_DIRECTORY_ENTRIES: usize = 512;

pub fn discover(
    backend: Backend,
    policy: &RuntimePolicy,
    environments: &Environments,
    current: Option<&Identity>,
) -> Result<Vec<Identity>> {
    let (kind, selected) = match backend {
        Backend::Uv => ("python", &environments.uv),
        Backend::Pnpm => ("node", &environments.pnpm),
        _ => anyhow::bail!("runtime policy requires uv or pnpm"),
    };
    let mut paths = Vec::new();
    if let Some(candidates) = &policy.candidates {
        paths.extend(candidates.iter().cloned());
    } else {
        if let Some(current) = current {
            paths.push(source_path(current));
        }
        if let Some(selected) = selected {
            selected.validate_kinds(backend)?;
            paths.push(source_path(&selected.runtime));
        }
        if let Some(path) = environments.runtime_paths.get(kind) {
            paths.push(path.clone());
        }
        for directory in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|path| path.is_absolute())
            .take(MAX_PATH_DIRECTORIES)
        {
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            let mut found: Vec<_> = entries
                .take(MAX_DIRECTORY_ENTRIES)
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name();
                    let name = name.to_str()?;
                    is_runtime_name(kind, name).then(|| entry.path())
                })
                .collect();
            found.sort();
            paths.extend(found);
            if paths.len() >= MAX_PROBES {
                break;
            }
        }
    }
    let mut seen_paths = BTreeSet::new();
    let mut seen_identities = BTreeSet::new();
    let mut identities = Vec::new();
    for path in paths
        .into_iter()
        .filter(|path| seen_paths.insert(path.clone()))
        .take(MAX_PROBES)
    {
        let Ok(identity) = Identity::capture(kind, &path, None, false) else {
            continue;
        };
        if seen_identities.insert(identity.path.clone()) {
            identities.push(identity);
        }
    }
    identities.sort_by(|a, b| {
        version_key(&b.version)
            .cmp(&version_key(&a.version))
            .then_with(|| a.path.cmp(&b.path))
    });
    identities.truncate(MAX_CANDIDATES);
    ensure!(
        !identities.is_empty(),
        "no usable existing runtime candidates; configure absolute candidates in tools.yaml or add runtimes to PATH; no runtime was downloaded"
    );
    Ok(identities)
}
fn source_path(identity: &Identity) -> PathBuf {
    identity
        .requested_path
        .clone()
        .unwrap_or_else(|| identity.path.clone())
}
fn is_runtime_name(kind: &str, name: &str) -> bool {
    let prefix = if kind == "python" { "python3" } else { "node" };
    if name == prefix {
        return true;
    }
    name.strip_prefix(prefix).is_some_and(|suffix| {
        let suffix = suffix.trim_start_matches(['.', '-', 'v']);
        !suffix.is_empty() && suffix.bytes().all(|c| c.is_ascii_digit() || c == b'.')
    })
}
fn version_key(version: &str) -> (u64, u64, u64, bool) {
    let mut parts = version.splitn(3, '.');
    let major = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let rest = parts.next().unwrap_or("0");
    let end = rest.bytes().take_while(u8::is_ascii_digit).count();
    (
        major,
        minor,
        rest[..end].parse().unwrap_or(0),
        end == rest.len() || rest[end..].starts_with('+'),
    )
}
pub fn environments(
    backend: Backend,
    runtimes: Vec<Identity>,
    configured: &Environments,
) -> Result<Vec<Environment>> {
    let first = runtimes.first().context("no runtime candidates")?;
    // Freeze one manager identity under the preferred runtime. Probing that
    // manager under unselected lower runtimes can fail before a viable install.
    // A manager failure under an attempted candidate remains fatal, not retryable.
    let manager = configured
        .get_with_runtime(
            backend,
            Some(first.requested_path.as_ref().unwrap_or(&first.path)),
        )?
        .manager;
    runtimes
        .into_iter()
        .map(|runtime| {
            let captured = Identity::capture(
                &runtime.kind,
                runtime.requested_path.as_ref().unwrap_or(&runtime.path),
                None,
                false,
            )?;
            ensure!(
                captured.path == runtime.path
                    && captured.sha256 == runtime.sha256
                    && captured.version == runtime.version,
                "runtime changed during discovery; retry the command"
            );
            let environment = Environment {
                manager: manager.clone(),
                runtime,
            };
            environment.verify(backend)?;
            Ok(environment)
        })
        .collect::<Result<Vec<_>>>()
        .context("cannot capture candidate environments")
}
