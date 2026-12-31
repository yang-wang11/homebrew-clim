//! Bounded discovery of existing runtimes. Configuration is intent, not selection state.
use crate::{
    config::{Backend, RuntimePolicy},
    environment::{Environment, Environments, Identity},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
};

pub const MAX_CANDIDATES: usize = 8;
const MAX_PROBES: usize = 32;
const MAX_PATH_DIRECTORIES: usize = 32;
const MAX_DIRECTORY_ENTRIES: usize = 16_384;

pub fn discover(
    backend: Backend,
    policy: &RuntimePolicy,
    environments: &Environments,
    current: Option<&Identity>,
) -> Result<Vec<Identity>> {
    let path_env = std::env::var_os("PATH");
    discover_with_path(backend, policy, environments, current, path_env.as_deref())
}

pub(crate) fn discover_with_path(
    backend: Backend,
    policy: &RuntimePolicy,
    environments: &Environments,
    current: Option<&Identity>,
    path_env: Option<&OsStr>,
) -> Result<Vec<Identity>> {
    let (kind, selected) = match backend {
        Backend::Uv => ("python", &environments.uv),
        Backend::Pnpm => ("node", &environments.pnpm),
        _ => anyhow::bail!("runtime policy requires uv or pnpm"),
    };
    let mut paths = Vec::new();
    let mut seen_paths = BTreeSet::new();
    if let Some(candidates) = &policy.candidates {
        for path in candidates {
            push_unique(&mut paths, &mut seen_paths, path.clone());
        }
    } else {
        if let Some(current) = current {
            push_unique(&mut paths, &mut seen_paths, source_path(current));
        }
        if let Some(selected) = selected {
            selected.validate_kinds(backend)?;
            push_unique(&mut paths, &mut seen_paths, source_path(&selected.runtime));
        }
        if let Some(path) = environments.runtime_paths.get(kind) {
            push_unique(&mut paths, &mut seen_paths, path.clone());
        }
        let mut seen_dirs = BTreeSet::new();
        let path_dirs: Vec<PathBuf> = std::env::split_paths(path_env.unwrap_or_default())
            .filter(|path| path.is_absolute() && seen_dirs.insert(path.clone()))
            .take(MAX_PATH_DIRECTORIES)
            .collect();
        for directory in &path_dirs {
            scan_bin_dir(kind, directory, &mut paths, &mut seen_paths);
            if paths.len() >= MAX_PROBES {
                break;
            }
        }
        if paths.len() < MAX_PROBES {
            let mut seen_opt = BTreeSet::new();
            for directory in &path_dirs {
                scan_keg_only_opt(kind, directory, &mut seen_opt, &mut paths, &mut seen_paths);
                if paths.len() >= MAX_PROBES {
                    break;
                }
            }
        }
    }
    let mut seen_identities = BTreeSet::new();
    let mut identities = Vec::new();
    for path in paths.into_iter().take(MAX_PROBES) {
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
fn push_unique(paths: &mut Vec<PathBuf>, seen: &mut BTreeSet<PathBuf>, path: PathBuf) {
    if paths.len() < MAX_PROBES && seen.insert(path.clone()) {
        paths.push(path);
    }
}
fn scan_bin_dir(
    kind: &str,
    directory: &Path,
    paths: &mut Vec<PathBuf>,
    seen: &mut BTreeSet<PathBuf>,
) {
    let primary = directory.join(if kind == "python" { "python3" } else { "node" });
    if primary.is_file() {
        push_unique(paths, seen, primary);
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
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
    for path in found {
        push_unique(paths, seen, path);
    }
}
fn scan_keg_only_opt(
    kind: &str,
    bin_dir: &Path,
    seen_opt: &mut BTreeSet<PathBuf>,
    paths: &mut Vec<PathBuf>,
    seen: &mut BTreeSet<PathBuf>,
) {
    if bin_dir.file_name() != Some(OsStr::new("bin")) {
        return;
    }
    let Some(opt_dir) = bin_dir.parent().map(|parent| parent.join("opt")) else {
        return;
    };
    if !seen_opt.insert(opt_dir.clone()) {
        return;
    }
    let Ok(entries) = fs::read_dir(&opt_dir) else {
        return;
    };
    let mut formulas: Vec<(String, PathBuf)> = entries
        .take(MAX_DIRECTORY_ENTRIES)
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let version = opt_formula_version(kind, name)?;
            Some((version.to_string(), entry.path().join("bin")))
        })
        .collect();
    formulas.sort_by(|a, b| {
        version_key(&b.0)
            .cmp(&version_key(&a.0))
            .then_with(|| a.1.cmp(&b.1))
    });
    for (_, formula_bin) in formulas {
        scan_bin_dir(kind, &formula_bin, paths, seen);
        if paths.len() >= MAX_PROBES {
            break;
        }
    }
}
fn opt_formula_version<'a>(kind: &str, name: &'a str) -> Option<&'a str> {
    let version = if kind == "python" {
        let version = name.strip_prefix("python@")?;
        if !(version == "3" || version.starts_with("3.")) {
            return None;
        }
        version
    } else {
        name.strip_prefix("node@")?
    };
    version
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
        .then_some(version)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RuntimeStrategy;
    use std::{ffi::OsStr, os::unix::fs::PermissionsExt, path::Path};

    fn script(path: &Path, version: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("#!/bin/sh\nprintf '%s\\n' '{version}'\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn policy() -> RuntimePolicy {
        RuntimePolicy {
            policy: RuntimeStrategy::LatestCompatible,
            candidates: None,
        }
    }

    #[test]
    fn large_path_directory_discovers_runtimes_past_512_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        fs::create_dir(&bin).unwrap();
        for index in 0..700 {
            fs::write(bin.join(format!("tool-{index:04}")), b"").unwrap();
        }
        script(&bin.join("python3.13"), "Python 3.13.1");
        script(&bin.join("python3.15"), "Python 3.15.2");
        let found = discover_with_path(
            Backend::Uv,
            &policy(),
            &Environments::default(),
            None,
            Some(bin.as_os_str()),
        )
        .unwrap();
        let versions: Vec<&str> = found.iter().map(|id| id.version.as_str()).collect();
        assert_eq!(versions, ["3.15.2", "3.13.1"]);
    }

    #[test]
    fn homebrew_keg_only_opt_runtimes_are_discovered_for_node_and_python() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("homebrew");
        let bin = prefix.join("bin");
        fs::create_dir_all(&bin).unwrap();
        script(&bin.join("node"), "v26.1.0");
        script(&prefix.join("opt/node@22/bin/node"), "v22.14.0");
        script(&prefix.join("opt/node@20/bin/node"), "v20.18.0");
        script(
            &prefix.join("opt/python@3.13/bin/python3.13"),
            "Python 3.13.5",
        );
        let nodes = discover_with_path(
            Backend::Pnpm,
            &policy(),
            &Environments::default(),
            None,
            Some(bin.as_os_str()),
        )
        .unwrap();
        let node_versions: Vec<&str> = nodes.iter().map(|id| id.version.as_str()).collect();
        assert_eq!(node_versions, ["26.1.0", "22.14.0", "20.18.0"]);

        let pythons = discover_with_path(
            Backend::Uv,
            &policy(),
            &Environments::default(),
            None,
            Some(bin.as_os_str()),
        )
        .unwrap();
        let py_versions: Vec<&str> = pythons.iter().map(|id| id.version.as_str()).collect();
        assert_eq!(py_versions, ["3.13.5"]);
    }

    #[test]
    fn explicit_candidates_do_not_scan_path_or_opt() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("homebrew");
        let bin = prefix.join("bin");
        let explicit = tmp.path().join("explicit-node");
        script(&bin.join("node"), "v26.1.0");
        script(&prefix.join("opt/node@22/bin/node"), "v22.14.0");
        script(&explicit, "v20.11.0");
        let policy = RuntimePolicy {
            policy: RuntimeStrategy::LatestCompatible,
            candidates: Some(vec![explicit]),
        };
        let found = discover_with_path(
            Backend::Pnpm,
            &policy,
            &Environments::default(),
            None,
            Some(OsStr::new(bin.as_os_str())),
        )
        .unwrap();
        let versions: Vec<&str> = found.iter().map(|id| id.version.as_str()).collect();
        assert_eq!(versions, ["20.11.0"]);
    }

    #[test]
    fn duplicate_path_entries_and_invalid_opt_names_do_not_hide_later_runtimes() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("homebrew");
        let first = prefix.join("bin");
        let second = tmp.path().join("second");
        script(&first.join("node"), "v26.1.0");
        script(&prefix.join("opt/node@current/bin/node"), "v99.0.0");
        script(&prefix.join("opt/python@2/bin/python3"), "Python 3.99.0");
        script(&second.join("node"), "v22.12.0");
        let mut dirs = vec![first; 40];
        dirs.push(second);
        let joined = std::env::join_paths(dirs).unwrap();
        let found = discover_with_path(
            Backend::Pnpm,
            &policy(),
            &Environments::default(),
            None,
            Some(joined.as_os_str()),
        )
        .unwrap();
        let versions: Vec<&str> = found.iter().map(|id| id.version.as_str()).collect();
        assert_eq!(versions, ["26.1.0", "22.12.0"]);
    }

    #[test]
    fn symlinked_homebrew_opt_formulas_deduplicate_and_ignore_directory_named_node() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("homebrew");
        let bin = prefix.join("bin");
        let decoy = tmp.path().join("decoy");
        fs::create_dir_all(decoy.join("node")).unwrap();

        let cellar26 = prefix.join("Cellar/node/26.2.0");
        let cellar22 = prefix.join("Cellar/node@22/22.14.0");
        script(&cellar26.join("bin/node"), "v26.2.0");
        script(&cellar22.join("bin/node"), "v22.14.0");

        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(prefix.join("opt")).unwrap();
        std::os::unix::fs::symlink(cellar26.join("bin/node"), bin.join("node")).unwrap();
        std::os::unix::fs::symlink(&cellar26, prefix.join("opt/node@26")).unwrap();
        std::os::unix::fs::symlink(&cellar22, prefix.join("opt/node@22")).unwrap();

        let joined = std::env::join_paths([decoy, bin]).unwrap();
        let found = discover_with_path(
            Backend::Pnpm,
            &policy(),
            &Environments::default(),
            None,
            Some(joined.as_os_str()),
        )
        .unwrap();
        let versions: Vec<&str> = found.iter().map(|id| id.version.as_str()).collect();
        assert_eq!(versions, ["26.2.0", "22.14.0"]);
    }
}
