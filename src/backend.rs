use crate::{config::Tool, environment::Identity, plan::Resolved};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    time::{Duration, Instant},
};
pub fn install(
    tool: &Tool,
    resolved: &Resolved,
    manager: &Identity,
    runtime: &Identity,
    generation: &Path,
) -> Result<()> {
    install_until(
        tool,
        resolved,
        manager,
        runtime,
        generation,
        Instant::now() + Duration::from_secs(300),
    )
}
#[derive(Debug)]
pub struct RuntimeIncompatibility;
impl std::fmt::Display for RuntimeIncompatibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("initial package installation is incompatible with the selected runtime")
    }
}
impl std::error::Error for RuntimeIncompatibility {}
fn installer_result(result: Result<String>, backend: crate::config::Backend) -> Result<String> {
    result.map_err(|error| {
        let incompatible = error
            .downcast_ref::<crate::process::ProgramFailure>()
            .is_some_and(|failure| {
                matches!(
                    (backend, failure.category),
                    (
                        crate::config::Backend::Uv,
                        crate::process::FailureCategory::WheelsUnavailable
                            | crate::process::FailureCategory::PythonRequirement
                    ) | (
                        crate::config::Backend::Pnpm,
                        crate::process::FailureCategory::NodeRequirement
                    )
                )
            });
        if incompatible {
            error.context(RuntimeIncompatibility)
        } else {
            error
        }
    })
}
fn remaining(deadline: Instant) -> Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .context("runtime candidate installation budget exhausted")
}
pub(crate) fn install_until(
    tool: &Tool,
    resolved: &Resolved,
    manager: &Identity,
    runtime: &Identity,
    generation: &Path,
    deadline: Instant,
) -> Result<()> {
    tool.validate()?;
    manager.verify()?;
    runtime.verify()?;
    let mut env = BTreeMap::new();
    for (key, directory) in [
        ("HOME", "home"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_CACHE_HOME", "cache"),
    ] {
        let path = generation.join(directory);
        fs::create_dir_all(&path)?;
        env.insert(key.into(), path.to_string_lossy().into_owned());
    }
    env.insert(
        "PATH".into(),
        format!(
            "{}:/usr/bin:/bin",
            runtime
                .path
                .parent()
                .context("missing runtime parent")?
                .display()
        ),
    );
    let runtime_bin = generation.join("runtime-bin");
    fs::create_dir(&runtime_bin)?;
    symlink(
        &runtime.path,
        runtime_bin.join(if runtime.kind == "node" {
            "node"
        } else {
            "python3"
        }),
    )?;
    env.insert(
        "PATH".into(),
        format!("{}:/usr/bin:/bin", runtime_bin.display()),
    );
    fs::create_dir_all(generation.join("exports"))?;
    let package = tool
        .package
        .as_deref()
        .context("missing registry package")?;
    match tool.backend {
        crate::config::Backend::Uv => {
            ensure!(
                manager.kind == "uv" && runtime.kind == "python",
                "wrong Python environment"
            );
            for (key, directory) in [
                ("UV_TOOL_DIR", "uv-tools"),
                ("UV_TOOL_BIN_DIR", "uv-bin"),
                ("UV_CACHE_DIR", "cache"),
            ] {
                env.insert(
                    key.into(),
                    generation.join(directory).to_string_lossy().into_owned(),
                );
            }
            env.insert("UV_NO_BUILD".into(), "true".into());
            env.insert("UV_PYTHON_DOWNLOADS".into(), "never".into());
            let args = vec![
                "tool".into(),
                "install".into(),
                format!("{package}=={}", resolved.version),
                "--no-config".into(),
                "--no-build".into(),
                "--no-python-downloads".into(),
                "--python".into(),
                runtime.path.to_string_lossy().into_owned(),
                "--default-index".into(),
                "https://pypi.org/simple".into(),
                "--keyring-provider".into(),
                "disabled".into(),
            ];
            installer_result(
                crate::process::execute(
                    &manager.path,
                    &args,
                    generation,
                    &env,
                    remaining(deadline)?,
                ),
                tool.backend,
            )
            .with_context(|| {
                format!("uv install failed with selected Python {}", runtime.version)
            })?;
            verify_python_version(generation, package, &resolved.version)?;
            for (name, original) in &tool.commands {
                let command = generation.join("uv-bin").join(original);
                executable_within(&command, generation)?;
                symlink(command, generation.join("exports").join(name))?;
            }
        }
        crate::config::Backend::Pnpm => {
            ensure!(
                manager.kind == "pnpm" && runtime.kind == "node",
                "wrong Node environment"
            );
            let project = generation.join("node");
            fs::create_dir_all(&project)?;
            let package_json = serde_json::json!({"name":"clim-private-tool","private":true,"version":"0.0.0","dependencies":{package:&resolved.version}});
            crate::storage::atomic_write(
                &project.join("package.json"),
                serde_json::to_string_pretty(&package_json)?.as_bytes(),
            )?;
            let pnpm12 = semver::Version::parse(&manager.version)?.major == 12;
            let settings = if pnpm12 {
                // pnpm 12 reads only registry/auth settings from .npmrc.
                "registry=https://registry.npmjs.org/\n".to_owned()
            } else {
                format!(
                    "registry=https://registry.npmjs.org/\nengine-strict=true\nnode-version={}\nignore-scripts=true\nside-effects-cache=false\nmanage-package-manager-versions=false\n",
                    runtime.version
                )
            };
            crate::storage::atomic_write(&project.join(".npmrc"), settings.as_bytes())?;
            let permissions: Vec<_> = tool
                .allow_builds
                .iter()
                .map(|p| format!("{}@{}", p.package, p.version))
                .collect();
            let mut workspace = serde_json::json!({"packages":[],"engineStrict":true,"nodeVersion":runtime.version});
            if pnpm12 {
                let permissions: BTreeMap<_, _> =
                    permissions.into_iter().map(|name| (name, true)).collect();
                workspace["allowBuilds"] = serde_json::to_value(permissions)?;
                workspace["ignoreScripts"] = true.into();
                workspace["sideEffectsCache"] = false.into();
                workspace["pmOnFail"] = "error".into();
                let config = generation.join("config/pnpm");
                fs::create_dir(&config)?;
                crate::storage::write_yaml(&config.join("config.yaml"), &serde_json::json!({}))?;
                crate::storage::atomic_write(&config.join("auth.ini"), b"")?;
                env.insert(
                    "PNPM_CONFIG_HOME".into(),
                    config.to_string_lossy().into_owned(),
                );
            } else {
                workspace["onlyBuiltDependencies"] = serde_json::to_value(permissions)?;
            }
            crate::storage::write_yaml(&project.join("pnpm-workspace.yaml"), &workspace)?;
            for (key, file) in [
                ("NPM_CONFIG_USERCONFIG", "user.npmrc"),
                ("NPM_CONFIG_GLOBALCONFIG", "global.npmrc"),
            ] {
                let path = generation.join("config").join(file);
                crate::storage::atomic_write(&path, b"")?;
                env.insert(key.into(), path.to_string_lossy().into_owned());
            }
            env.insert("CI".into(), "true".into());
            env.insert(
                "PNPM_HOME".into(),
                generation.join("pnpm-home").to_string_lossy().into_owned(),
            );
            let args = vec![
                "--dir".into(),
                project.to_string_lossy().into_owned(),
                "install".into(),
                "--store-dir".into(),
                generation.join("store").to_string_lossy().into_owned(),
                "--engine-strict".into(),
                "--ignore-scripts".into(),
            ];
            installer_result(
                crate::process::execute(&manager.path, &args, &project, &env, remaining(deadline)?),
                tool.backend,
            )
            .with_context(|| {
                format!("installation with selected Node {} failed", runtime.version)
            })?;
            verify_node_package(&project, package, resolved)?;
            if !tool.allow_builds.is_empty() {
                // Rebuild only the already installed, verified dependency graph; do not resolve again.
                let lock_digest = crate::artifact::file_digest(&project.join("pnpm-lock.yaml"))?;
                manager.verify()?;
                runtime.verify()?;
                if pnpm12 {
                    workspace["ignoreScripts"] = false.into();
                    crate::storage::write_yaml(&project.join("pnpm-workspace.yaml"), &workspace)?;
                } else {
                    crate::storage::atomic_write(
                        &project.join(".npmrc"),
                        settings
                            .replace("ignore-scripts=true", "ignore-scripts=false")
                            .as_bytes(),
                    )?;
                }
                let rebuild = vec![
                    "--dir".into(),
                    project.to_string_lossy().into_owned(),
                    "--store-dir".into(),
                    generation.join("store").to_string_lossy().into_owned(),
                    "rebuild".into(),
                    "--pending".into(),
                ];
                crate::process::execute(
                    &manager.path,
                    &rebuild,
                    &project,
                    &env,
                    remaining(deadline)?,
                )?;
                ensure!(
                    crate::artifact::file_digest(&project.join("pnpm-lock.yaml"))? == lock_digest,
                    "authorized build changed frozen dependency resolution"
                );
                verify_node_package(&project, package, resolved)?;
            }
            for (name, original) in &tool.commands {
                let shim = project.join("node_modules/.bin").join(original);
                executable_within(&shim, generation)?;
                let wrapper = format!(
                    "#!/bin/sh\nexport PATH={}:\"$PATH\"\nexec {} \"$@\"\n",
                    quote(runtime_bin.to_string_lossy().as_ref()),
                    quote(shim.to_string_lossy().as_ref())
                );
                let export = generation.join("exports").join(name);
                crate::storage::atomic_write(&export, wrapper.as_bytes())?;
                fs::set_permissions(export, fs::Permissions::from_mode(0o755))?;
            }
        }
        crate::config::Backend::Binary | crate::config::Backend::Bash => {
            anyhow::bail!("this backend does not use a language environment")
        }
    }
    manager.verify()?;
    runtime.verify()?;
    Ok(())
}
fn verify_node_package(project: &Path, package: &str, resolved: &Resolved) -> Result<()> {
    let root: serde_json::Value = serde_json::from_slice(&fs::read(
        project
            .join("node_modules")
            .join(package)
            .join("package.json"),
    )?)?;
    ensure!(
        root["version"] == resolved.version,
        "installed Node package differs from plan"
    );
    let expected = resolved
        .integrity
        .as_deref()
        .context("Node install plan has no integrity")?;
    let lock: serde_json::Value = crate::storage::read_yaml(&project.join("pnpm-lock.yaml"))?;
    let key = format!("{package}@{}", resolved.version);
    ensure!(
        lock["packages"][&key]["resolution"]["integrity"].as_str() == Some(expected),
        "installed Node package integrity differs from plan"
    );
    Ok(())
}
pub fn executable_within(path: &Path, root: &Path) -> Result<()> {
    let target = path.canonicalize().context("declared command is missing")?;
    let root = root.canonicalize()?;
    ensure!(
        target.starts_with(root) && target.is_file(),
        "declared command escapes generation"
    );
    ensure!(
        std::process::Command::new("/bin/test")
            .arg("-x")
            .arg(&target)
            .env_clear()
            .stdin(std::process::Stdio::null())
            .status()
            .context("could not check command executability")?
            .success(),
        "declared command is not executable"
    );
    Ok(())
}
fn normalized(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    for character in name.chars() {
        if matches!(character, '-' | '_' | '.') {
            if !normalized.ends_with('-') {
                normalized.push('-');
            }
        } else {
            normalized.push(character.to_ascii_lowercase());
        }
    }
    normalized
}
fn verify_python_version(generation: &Path, package: &str, expected: &str) -> Result<()> {
    let lib = generation
        .join("uv-tools")
        .join(normalized(package))
        .join("lib");
    let mut found = Vec::new();
    for directory in fs::read_dir(lib)? {
        let site = directory?.path().join("site-packages");
        if !site.is_dir() {
            continue;
        }
        for entry in fs::read_dir(site)? {
            let path = entry?.path();
            if !path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().ends_with(".dist-info"))
            {
                continue;
            }
            let metadata = fs::read_to_string(path.join("METADATA"))?;
            let name = metadata.lines().find_map(|l| l.strip_prefix("Name: "));
            if name.is_some_and(|n| normalized(n) == normalized(package)) {
                found.push(
                    metadata
                        .lines()
                        .find_map(|l| l.strip_prefix("Version: "))
                        .unwrap_or_default()
                        .to_owned(),
                );
            }
        }
    }
    ensure!(
        found == [expected],
        "installed Python root version differs from plan"
    );
    Ok(())
}
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
