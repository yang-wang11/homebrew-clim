use crate::{
    artifact,
    config::{Source, Tool},
    network::Transport,
    plan::Resolved,
    storage::Layout,
};
use anyhow::{Context, Result, bail, ensure};
use std::{collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};

pub const SCRIPT_LIMIT: usize = 2 * 1024 * 1024;
pub fn inspect(url: &str, transport: &dyn Transport) -> Result<serde_json::Value> {
    crate::config::validate_url(url)?;
    let bytes = transport.get(url, SCRIPT_LIMIT)?;
    ensure!(
        bytes.len() <= SCRIPT_LIMIT,
        "installer script exceeds size limit"
    );
    let script = std::str::from_utf8(&bytes).context("installer script is not UTF-8")?;
    ensure!(!script.contains('\0'), "installer script contains NUL");
    Ok(
        serde_json::json!({"url":crate::network::redacted_url(url),"sha256":artifact::digest(&bytes),"script":script,"warning":"Review the script and its child downloads before authorizing it. A downloaded hash does not establish publisher identity. Private HOME is not a sandbox."}),
    )
}
fn expand(value: &str, generation: &Path, data: &Path) -> String {
    value
        .replace("{generation}", &generation.to_string_lossy())
        .replace("{prefix}", &generation.join("payload").to_string_lossy())
        .replace("{home}", &generation.join("home").to_string_lossy())
        .replace("{data}", &data.to_string_lossy())
}
fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// An explicitly trusted script has the user's privileges. Private HOME is hygiene, not a sandbox.
pub fn install(
    layout: &Layout,
    id: &str,
    tool: &Tool,
    resolved: &Resolved,
    generation: &Path,
    transport: &dyn Transport,
) -> Result<()> {
    tool.validate()?;
    crate::config::validate_name(id)?;
    let Some(Source::Script {
        trusted: true,
        args,
        env,
        ..
    }) = &tool.source
    else {
        bail!("explicit script authorization is required")
    };
    let bytes = transport.get(
        resolved.url.as_deref().context("missing script URL")?,
        SCRIPT_LIMIT,
    )?;
    ensure!(
        bytes.len() <= SCRIPT_LIMIT,
        "installer script exceeds size limit"
    );
    artifact::verify(
        &bytes,
        resolved
            .sha256
            .as_deref()
            .context("missing script digest")?,
    )?;
    let text = std::str::from_utf8(&bytes).context("installer script is not UTF-8")?;
    ensure!(!text.contains('\0'), "installer script contains NUL");
    let file = generation.join("installer.sh");
    crate::storage::atomic_write(&file, &bytes)?;
    let data = layout.path(&format!("data/{id}"));
    layout.directory(&data)?;
    let mut environment = BTreeMap::new();
    for (key, name) in [
        ("HOME", "home"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_CACHE_HOME", "cache"),
    ] {
        let directory = generation.join(name);
        layout.directory(&directory)?;
        environment.insert(key.to_owned(), directory.to_string_lossy().into_owned());
    }
    layout.directory(&generation.join("payload"))?;
    environment.insert(
        "PATH".into(),
        format!(
            "{}:/usr/bin:/bin:/usr/sbin:/sbin",
            generation.join("home/.local/bin").display()
        ),
    );
    environment.insert("SHELL".into(), "/bin/bash".into());
    environment.insert("CI".into(), "true".into());
    environment.insert(
        "CLIM_INSTALL_PREFIX".into(),
        generation.join("payload").to_string_lossy().into_owned(),
    );
    environment.insert("CLIM_DATA_DIR".into(), data.to_string_lossy().into_owned());
    for (key, value) in env {
        environment.insert(key.clone(), expand(value, generation, &data));
    }
    let mut arguments = vec![
        "--noprofile".into(),
        "--norc".into(),
        "--".into(),
        file.to_string_lossy().into_owned(),
    ];
    arguments.extend(args.iter().map(|value| expand(value, generation, &data)));
    crate::process::execute(
        Path::new("/bin/bash"),
        &arguments,
        generation,
        &environment,
        Duration::from_secs(900),
    )?;
    environment.remove("CI");
    for (name, target) in &tool.commands {
        let target = generation.join(target);
        crate::backend::executable_within(&target, generation)?;
        let mut wrapper = String::from("#!/bin/sh\n");
        for (key, value) in &environment {
            wrapper.push_str(&format!("export {key}={}\n", quote(value)));
        }
        wrapper.push_str(&format!(
            "exec {} \"$@\"\n",
            quote(&target.to_string_lossy())
        ));
        let export = generation.join("exports").join(name);
        crate::storage::atomic_write(&export, wrapper.as_bytes())?;
        fs::set_permissions(export, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}
