use super::{Cli, Command, Targets, status::fs_exists};
use crate::{
    config::{Backend, Config},
    lifecycle::verify_command_links,
    storage::Layout,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    mpsc,
};

pub(super) const MAX_TOOL_WORKERS: usize = 10;

pub(super) fn setup_registered(
    layout: &Layout,
    config: &Config,
    bin: &std::path::Path,
    transport: &(dyn crate::network::Transport + Sync),
    dry_run: bool,
) -> Result<Value> {
    config.validate()?;
    if !dry_run {
        crate::dependencies::recover_managers(layout)?;
    }
    let mut managers = match crate::dependencies::setup_latest_for_tools(
        layout, bin, transport, dry_run,
    ) {
        Ok(value) => value,
        Err(error) => {
            json!({"action":"setup","success":false,"manager_bin":bin,"dry_run":dry_run,"results":[
                {"backend":"uv","status":"failed","error":format!("{error:#}")},
                {"backend":"pnpm","status":"failed","error":format!("{error:#}")}
            ]})
        }
    };
    if !dry_run {
        crate::dependencies::recover_managers(layout)?;
    }
    let tools = batch_with_transport_options(
        layout,
        config,
        &Targets {
            id: None,
            all: true,
        },
        transport,
        true,
        dry_run,
        Some(&managers),
        false,
    )?;
    managers["success"] = json!(managers["success"] == true && tools["success"] == true);
    managers["tools"] = tools;
    Ok(managers)
}

pub(super) fn batch(
    cli: &Cli,
    layout: &Layout,
    config: &Config,
    targets: &Targets,
) -> Result<Value> {
    let transport = crate::network::HttpTransport::for_config(config)?;
    batch_with_transport_options(
        layout,
        config,
        targets,
        &transport,
        matches!(cli.command, Command::Update(_)),
        cli.dry_run,
        None,
        !cli.json,
    )
}

#[cfg(test)]
pub(super) fn batch_with_transport(
    layout: &Layout,
    config: &Config,
    targets: &Targets,
    transport: &(dyn crate::network::Transport + Sync),
    update: bool,
    dry_run: bool,
    setup_managers: Option<&Value>,
) -> Result<Value> {
    batch_with_transport_options(
        layout,
        config,
        targets,
        transport,
        update,
        dry_run,
        setup_managers,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn batch_with_transport_options(
    layout: &Layout,
    config: &Config,
    targets: &Targets,
    transport: &(dyn crate::network::Transport + Sync),
    update: bool,
    dry_run: bool,
    setup_managers: Option<&Value>,
    progress: bool,
) -> Result<Value> {
    ensure!(
        targets.all != targets.id.is_some(),
        "specify a tool ID or --all, but not both"
    );
    let ids = if let Some(id) = &targets.id {
        crate::config::validate_name(id)?;
        vec![id.clone()]
    } else {
        config.tools.keys().cloned().collect()
    };
    if !dry_run {
        crate::lifecycle::recover(layout)?;
    }
    let preparation = BatchPreparation {
        layout,
        config,
        targets,
        transport,
        update,
        dry_run,
        setup_managers,
    };
    let workers = ids.len().min(MAX_TOOL_WORKERS);
    let next = AtomicUsize::new(0);
    let mut results = vec![None; ids.len()];
    let mut success = true;
    let total = ids.len();
    let mut completed = 0usize;
    std::thread::scope(|scope| -> Result<()> {
        // Bound both worker creation and prepared receipts awaiting publication.
        let (sender, receiver) = mpsc::sync_channel(workers);
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let sender = sender.clone();
                let preparation = &preparation;
                let ids = &ids;
                let next = &next;
                scope.spawn(move || {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(id) = ids.get(index) else { break };
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            preparation.prepare(id)
                        }))
                        .unwrap_or_else(|_| {
                            Err(anyhow::anyhow!("tool preparation worker panicked"))
                        });
                        if sender.send((index, result)).is_err() {
                            break;
                        }
                    }
                })
            })
            .collect();
        drop(sender);
        for (index, prepared) in receiver {
            // Only this coordinator may touch the shared journal, pointers and index.
            let result = prepared.and_then(|prepared| match prepared {
                PreparedTool::Ready(value) => Ok(value),
                PreparedTool::Install(receipt) => {
                    crate::lifecycle::recover(layout)?;
                    crate::lifecycle::assert_config(layout, &receipt.config_digest)?;
                    let value = json!({"id":receipt.id,"status":"installed","version":receipt.installed_version,"generation":receipt.generation,"runtime":receipt.environment.as_ref().map(|e|&e.runtime)});
                    crate::lifecycle::activate(layout, *receipt)?;
                    Ok(value)
                }
            });
            let value = match result {
                Ok(value) => value,
                Err(error) => {
                    success = false;
                    json!({"id":ids[index],"status":"failed","error":format!("{error:#}")})
                }
            };
            completed += 1;
            if progress {
                emit_progress(completed, total, &value);
            }
            results[index] = Some(value);
        }
        for handle in handles {
            handle
                .join()
                .map_err(|_| anyhow::anyhow!("batch worker panicked outside tool preparation"))?;
        }
        Ok(())
    })?;
    let results: Vec<_> = results
        .into_iter()
        .map(|value| value.context("batch worker did not return a tool result"))
        .collect::<Result<_>>()?;
    Ok(json!({"success":success,"results":results}))
}

fn emit_progress(completed: usize, total: usize, value: &Value) {
    let id = value["id"].as_str().unwrap_or("-");
    let status = value["status"].as_str().unwrap_or("-");
    let version = value["version"]
        .as_str()
        .or_else(|| value["target_version"].as_str());
    match (status, version, value["error"].as_str()) {
        ("failed", _, Some(error)) => eprintln!("[{completed}/{total}] {id}: failed ({error})"),
        (_, Some(version), _) => eprintln!("[{completed}/{total}] {id}: {status} ({version})"),
        _ => eprintln!("[{completed}/{total}] {id}: {status}"),
    }
}

enum PreparedTool {
    Ready(Value),
    Install(Box<crate::lifecycle::Receipt>),
}

struct BatchPreparation<'a> {
    layout: &'a Layout,
    config: &'a Config,
    targets: &'a Targets,
    transport: &'a (dyn crate::network::Transport + Sync),
    update: bool,
    dry_run: bool,
    setup_managers: Option<&'a Value>,
}

impl BatchPreparation<'_> {
    fn prepare(&self, id: &str) -> Result<PreparedTool> {
        let Self {
            layout,
            config,
            targets,
            transport,
            update,
            dry_run,
            setup_managers,
        } = *self;
        let tool = config.tools.get(id).context("tool is not registered")?;
        if dry_run {
            ensure!(
                !crate::dependencies::manager_publication_pending(layout)?,
                "pending manager publication; run a real command to recover"
            );
            ensure!(
                !fs_exists(&layout.path("state/transaction.yaml")),
                "pending transaction; run a real command to recover"
            );
        }
        let current = crate::lifecycle::current(layout, id)?;
        if update && !targets.all && current.is_none() {
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"not-installed"}),
            ));
        }
        if update && !targets.all && tool.version != "latest" {
            return Ok(PreparedTool::Ready(json!({"id":id,"status":"pinned"})));
        }
        let plan = if dry_run
            && matches!(tool.backend, Backend::Uv | Backend::Pnpm)
            && setup_managers.is_some()
        {
            let managers = setup_managers.context("missing setup context")?;
            ensure!(
                managers["results"]
                    .as_array()
                    .is_some_and(|results| results.iter().any(|result| {
                        result["backend"] == json!(tool.backend) && result["status"] == "planned"
                    })),
                "required manager was not planned successfully"
            );
            crate::lifecycle::make_setup_preview(layout, config, id, transport)?
        } else {
            crate::lifecycle::make_plan(layout, config, id, transport)?
        };
        if dry_run {
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"planned","installed_version":current.as_ref().map(|r|&r.installed_version),"target_version":plan.resolved.version,"backend":tool.backend,"dry_run":dry_run,"runtime_candidates":plan.runtime_candidates.iter().map(|e|&e.runtime).chain(plan.preview_runtimes.iter()).collect::<Vec<_>>(),"runtime_compatibility":"untested"}),
            ));
        }
        if update
            && current
                .as_ref()
                .map(|r| r.matches_plan(&plan))
                .transpose()?
                .unwrap_or(false)
        {
            let receipt = current.as_ref().context("missing installation")?;
            receipt.verify(layout)?;
            verify_command_links(layout, id, &receipt.exports)?;
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"up-to-date","version":plan.resolved.version,"runtime":receipt.environment.as_ref().map(|e|&e.runtime)}),
            ));
        }
        let receipt = if update {
            crate::lifecycle::prepare_for_update(layout, &plan, transport)?
        } else {
            crate::lifecycle::prepare(layout, &plan, transport)?
        };
        if current
            .as_ref()
            .is_some_and(|old| old.generation == receipt.generation)
        {
            return Ok(PreparedTool::Ready(
                json!({"id":id,"status":"up-to-date","version":receipt.installed_version,"runtime":receipt.environment.as_ref().map(|e|&e.runtime)}),
            ));
        }
        Ok(PreparedTool::Install(Box::new(receipt)))
    }
}
