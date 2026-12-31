use crate::{config::Config, lifecycle::verify_command_links, storage::Layout};
use anyhow::Result;
use serde_json::{Value, json};

pub(super) fn run_status(layout: &Layout, verify: bool) -> Result<Value> {
    let mut status = crate::dependencies::status(layout, &crate::dependencies::default_bin()?)?;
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
        issues.extend(installation_issues(layout, &config)?);
        status["healthy"] = issues.is_empty().into();
        status["issues"] = json!(issues);
    }
    Ok(status)
}

pub(super) fn installation_issues(layout: &Layout, config: &Config) -> Result<Vec<String>> {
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

pub(super) fn fs_exists(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}
