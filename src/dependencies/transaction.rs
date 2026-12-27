use super::{check_bin, owned_link, publish, recorded};
use crate::{
    environment::{Environments, Identity},
    storage::{
        Layout, YAML_LIMIT, read_yaml, regular_or_absent, reject_symlink_ancestors, write_yaml,
    },
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const JOURNAL: &str = "state/manager-transaction.yaml";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    schema_version: u32,
    kind: String,
    bin: PathBuf,
    previous: Option<Identity>,
    old_target: Option<PathBuf>,
    before: Environments,
    after: Environments,
}

fn same<T: Serialize>(left: &T, right: &T) -> Result<bool> {
    Ok(serde_json::to_value(left)? == serde_json::to_value(right)?)
}

fn selected<'a>(state: &'a Environments, kind: &str) -> Option<&'a Identity> {
    state.managers.get(kind).or_else(|| recorded(state, kind))
}

impl Journal {
    fn validate(&self, layout: &Layout) -> Result<&Identity> {
        ensure!(
            self.schema_version == 1,
            "unsupported manager transaction schema"
        );
        ensure!(
            yaml_serde::to_string(&self.after)?.len() as u64 <= YAML_LIMIT,
            "manager state exceeds YAML size limit"
        );
        ensure!(
            matches!(self.kind.as_str(), "uv" | "pnpm"),
            "invalid manager transaction kind"
        );
        check_bin(&self.bin)?;
        ensure!(
            same(&self.previous.as_ref(), &selected(&self.before, &self.kind))?,
            "manager transaction previous identity mismatch"
        );
        if let Some(target) = &self.old_target {
            ensure!(
                self.previous
                    .as_ref()
                    .is_some_and(|id| id.managed && id.path == *target),
                "manager transaction old link mismatch"
            );
        }
        let manager = self
            .after
            .managers
            .get(&self.kind)
            .context("manager transaction has no new manager")?;
        ensure!(
            manager.kind == self.kind && manager.managed,
            "invalid new manager identity"
        );
        let generations = layout.path(&format!("managers/{}/generations", self.kind));
        let relative = manager
            .path
            .strip_prefix(&generations)
            .context("manager transaction escapes managed generations")?;
        crate::config::validate_relative(relative.to_str().context("invalid manager path")?)?;
        ensure!(
            relative.components().count() >= 3,
            "invalid manager generation path"
        );
        reject_symlink_ancestors(&manager.path, &layout.root)?;
        manager.verify()?;
        crate::backend::executable_within(&manager.path, &generations)?;
        // Only the selected manager, its environment and its runtime selection may change.
        let mut unrelated = self.after.clone();
        unrelated.managers = self.before.managers.clone();
        let runtime = if self.kind == "uv" { "python" } else { "node" };
        match self.before.runtime_paths.get(runtime) {
            Some(path) => {
                unrelated.runtime_paths.insert(runtime.into(), path.clone());
            }
            None => {
                unrelated.runtime_paths.remove(runtime);
            }
        }
        if self.kind == "uv" {
            unrelated.uv = self.before.uv.clone();
        } else {
            unrelated.pnpm = self.before.pnpm.clone();
        }
        let mut other_managers = self.after.managers.clone();
        other_managers.remove(&self.kind);
        let mut previous_managers = self.before.managers.clone();
        previous_managers.remove(&self.kind);
        ensure!(
            same(&unrelated, &self.before)? && same(&other_managers, &previous_managers)?,
            "manager transaction changes unrelated state"
        );
        let environment = if self.kind == "uv" {
            &self.after.uv
        } else {
            &self.after.pnpm
        };
        if let Some(environment) = environment {
            environment.validate_kinds(if self.kind == "uv" {
                crate::config::Backend::Uv
            } else {
                crate::config::Backend::Pnpm
            })?;
            ensure!(
                same(&environment.manager, manager)?,
                "manager transaction environment mismatch"
            );
        }
        Ok(manager)
    }
}

pub(super) fn pending(layout: &Layout) -> Result<bool> {
    let path = layout.path(JOURNAL);
    regular_or_absent(&path)?;
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn state(layout: &Layout) -> Result<Environments> {
    let path = layout.path("environments.yaml");
    regular_or_absent(&path)?;
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Environments::default()),
        Err(error) => Err(error.into()),
        Ok(_) => read_yaml(&path),
    }
}

fn sync_directory_ancestors(path: &Path) -> Result<()> {
    for directory in path.ancestors() {
        fs::File::open(directory)?.sync_all()?;
    }
    Ok(())
}

fn sync_generation(layout: &Layout, kind: &str, manager: &Identity) -> Result<()> {
    let generations = layout.path(&format!("managers/{kind}/generations"));
    let relative = manager.path.strip_prefix(&generations)?;
    let generation = generations.join(relative.components().next().context("missing generation")?);
    let mut directories = vec![generation];
    let mut index = 0;
    while index < directories.len() {
        for entry in fs::read_dir(&directories[index])? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                directories.push(entry.path());
            } else {
                ensure!(kind.is_file(), "unexpected link in manager generation");
                fs::File::open(entry.path())?.sync_all()?;
            }
        }
        index += 1;
    }
    for directory in directories.iter().rev() {
        fs::File::open(directory)?.sync_all()?;
    }
    // Persist both extracted entries and any newly created management-root ancestors.
    sync_directory_ancestors(&generations)
}

fn finish(layout: &Layout) -> Result<()> {
    fs::remove_file(layout.path(JOURNAL))?;
    fs::File::open(layout.path("state"))?.sync_all()?;
    Ok(())
}

pub(super) fn recover(layout: &Layout) -> Result<()> {
    if !pending(layout)? {
        return Ok(());
    }
    let journal: Journal = read_yaml(&layout.path(JOURNAL))?;
    let manager = journal.validate(layout)?;
    let current = state(layout)?;
    let before = same(&current, &journal.before)?;
    ensure!(
        before || same(&current, &journal.after)?,
        "manager state changed during pending publication"
    );
    let link = journal.bin.join(&journal.kind);
    let actual = match fs::symlink_metadata(&link) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
        Ok(metadata) => {
            ensure!(
                metadata.file_type().is_symlink(),
                "manager link was replaced; pending publication preserved"
            );
            Some(fs::read_link(&link)?)
        }
    };
    if actual.as_ref() == Some(&manager.path) {
        sync_directory_ancestors(&journal.bin)?;
        if before {
            write_yaml(&layout.path("environments.yaml"), &journal.after)?;
        }
    } else {
        ensure!(
            before && actual == journal.old_target,
            "manager link changed; pending publication preserved"
        );
        owned_link(
            layout,
            &journal.bin,
            &journal.kind,
            journal.previous.as_ref(),
        )?;
    }
    finish(layout)
}

pub(super) fn commit(
    layout: &Layout,
    bin: &Path,
    kind: &str,
    before: &Environments,
    after: &Environments,
) -> Result<()> {
    ensure!(
        !pending(layout)?,
        "pending manager publication requires recovery"
    );
    ensure!(
        same(&state(layout)?, before)?,
        "manager state changed before publication"
    );
    let previous = selected(before, kind).cloned();
    let old_target = owned_link(layout, bin, kind, previous.as_ref())?;
    let journal = Journal {
        schema_version: 1,
        kind: kind.into(),
        bin: bin.into(),
        previous,
        old_target,
        before: before.clone(),
        after: after.clone(),
    };
    let manager = journal.validate(layout)?;
    ensure!(
        yaml_serde::to_string(&journal)?.len() as u64 <= YAML_LIMIT,
        "manager transaction exceeds YAML size limit"
    );
    sync_generation(layout, kind, manager)?;
    sync_directory_ancestors(&layout.path("state"))?;
    write_yaml(&layout.path(JOURNAL), &journal)?;
    if let Err(error) = publish(layout, bin, kind, &manager.path, journal.previous.as_ref()) {
        recover(layout).context("manager publication failed and recovery could not finish")?;
        return Err(error);
    }
    recover(layout).context("manager publication is pending; retry a real command to recover")
}
