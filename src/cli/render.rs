use super::{Command, InstallTargets};
use serde_json::Value;
use std::fmt::Write;

pub fn format(command: &Command, value: &Value) -> Option<String> {
    match command {
        Command::Install(InstallTargets { list: true, .. }) => Some(crate::listing::table(value)),
        Command::List { id: None } => Some(list_overview(value)),
        Command::List { id: Some(_) } => Some(list_detail(value)),
        Command::Status { .. } => Some(status_report(value)),
        Command::Install(InstallTargets { list: false, .. }) | Command::Update(_) => {
            Some(batch_summary(value))
        }
        _ => None,
    }
}

fn align_table(cells: &[Vec<String>]) -> String {
    let columns = cells.first().map_or(0, Vec::len);
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            cells
                .iter()
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let mut output = String::new();
    for row in cells {
        for (index, value) in row.iter().enumerate() {
            if index > 0 {
                output.push_str("  ");
            }
            if index + 1 == widths.len() {
                output.push_str(value);
            } else {
                let _ = write!(output, "{value:<width$}", width = widths[index]);
            }
        }
        output.push('\n');
    }
    output
}

fn runtime_label(value: &Value) -> String {
    if value.is_object() {
        format!(
            "{} {}",
            value["kind"].as_str().unwrap_or("-"),
            value["version"].as_str().unwrap_or("-")
        )
    } else {
        "-".into()
    }
}

fn list_overview(value: &Value) -> String {
    let mut cells = vec![
        vec!["ID", "BACKEND", "REQUESTED", "INSTALLED", "STATUS"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    ];
    if let Some(rows) = value["tools"].as_array() {
        for row in rows {
            let cell = |key: &str| row[key].as_str().unwrap_or("-");
            cells.push(vec![
                cell("id").into(),
                cell("backend").into(),
                cell("requested_version").into(),
                cell("installed_version").into(),
                cell("status").into(),
            ]);
        }
    }
    align_table(&cells)
}

fn list_detail(value: &Value) -> String {
    let reg = &value["registration"];
    let mut out = String::new();
    let _ = writeln!(out, "ID: {}", value["id"].as_str().unwrap_or("-"));
    let _ = writeln!(out, "Backend: {}", reg["backend"].as_str().unwrap_or("-"));
    let _ = writeln!(out, "Version: {}", reg["version"].as_str().unwrap_or("-"));
    if let Some(package) = reg["package"].as_str() {
        let _ = writeln!(out, "Package: {package}");
    }
    if !reg["runtime"].is_null() {
        if let Some(path) = reg["runtime"].as_str() {
            let _ = writeln!(out, "Runtime: {path}");
        } else if let Some(policy) = reg["runtime"]["policy"].as_str() {
            let _ = writeln!(out, "Runtime: policy={policy}");
            if let Some(candidates) = reg["runtime"]["candidates"].as_array()
                && !candidates.is_empty()
            {
                let list: Vec<&str> = candidates.iter().filter_map(Value::as_str).collect();
                let _ = writeln!(out, "Runtime candidates: {}", list.join(", "));
            }
        }
    }
    if let Some(source) = reg["source"].as_object() {
        let kind = source
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("source");
        if let Some(url) = source.get("url").and_then(Value::as_str) {
            let _ = writeln!(out, "Source: {kind} {url}");
        } else if let Some(repo) = source.get("repo").and_then(Value::as_str) {
            let template = source
                .get("asset_template")
                .and_then(Value::as_str)
                .unwrap_or("-");
            let _ = writeln!(out, "Source: {kind} {repo} ({template})");
        } else {
            let _ = writeln!(out, "Source: {kind}");
        }
    }
    if let Some(commands) = reg["commands"].as_object() {
        out.push_str("Commands:\n");
        for (name, target) in commands {
            let _ = writeln!(out, "  {name} -> {}", target.as_str().unwrap_or("-"));
        }
    }
    let inst = &value["installation"];
    if inst.is_object() {
        let _ = writeln!(
            out,
            "Installation: {} (generation {})",
            inst["installed_version"].as_str().unwrap_or("-"),
            inst["generation"].as_str().unwrap_or("-")
        );
        if inst["environment"]["runtime"].is_object() {
            let _ = writeln!(
                out,
                "Runtime used: {}",
                runtime_label(&inst["environment"]["runtime"])
            );
        }
    } else {
        out.push_str("Installation: not installed\n");
    }
    out
}

fn status_report(value: &Value) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Root: {}", value["root"].as_str().unwrap_or("-"));
    let _ = writeln!(
        out,
        "Config: {}",
        value["config_file"].as_str().unwrap_or("-")
    );
    let _ = writeln!(
        out,
        "Manager bin: {}",
        value["manager_bin"].as_str().unwrap_or("-")
    );
    let _ = writeln!(
        out,
        "Initialized: {}",
        if value["initialized"] == true {
            "yes"
        } else {
            "no"
        }
    );
    if let Some(error) = value["configuration_error"].as_str() {
        let _ = writeln!(out, "Config error: {error}");
    }
    if let Some(backends) = value["backends"].as_object() {
        out.push_str("Backends:\n");
        let mut cells = vec![
            vec!["  BACKEND", "READY", "CONFIGURED"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        ];
        for name in ["binary", "bash", "uv", "pnpm"] {
            if let Some(entry) = backends.get(name) {
                let ready = if entry["ready"] == true { "yes" } else { "no" };
                let configured = match entry["configured"].as_bool() {
                    Some(true) => "yes",
                    Some(false) => "no",
                    None => "-",
                };
                cells.push(vec![format!("  {name}"), ready.into(), configured.into()]);
            }
        }
        out.push_str(&align_table(&cells));
    }
    if let Some(deps) = value["dependencies"].as_object() {
        out.push_str("Dependencies:\n");
        let show_errors = deps.values().any(|entry| entry["error"].as_str().is_some());
        let mut header = vec!["  TOOL", "STATUS", "VERSION", "PATH"];
        if show_errors {
            header.push("ERROR");
        }
        let mut cells = vec![header.into_iter().map(str::to_owned).collect::<Vec<_>>()];
        for (name, entry) in deps {
            let mut row = vec![
                format!("  {name}"),
                entry["status"].as_str().unwrap_or("-").into(),
                entry["version"].as_str().unwrap_or("-").into(),
                entry["path"].as_str().unwrap_or("-").into(),
            ];
            if show_errors {
                row.push(entry["error"].as_str().unwrap_or("-").into());
            }
            cells.push(row);
        }
        out.push_str(&align_table(&cells));
    }
    if let Some(healthy) = value["healthy"].as_bool() {
        let _ = writeln!(out, "Healthy: {}", if healthy { "yes" } else { "no" });
    }
    if let Some(issues) = value["issues"].as_array()
        && !issues.is_empty()
    {
        out.push_str("Issues:\n");
        for issue in issues {
            if let Some(text) = issue.as_str() {
                let _ = writeln!(out, "  - {text}");
            }
        }
    }
    out
}

fn batch_summary(value: &Value) -> String {
    let mut cells = vec![
        vec!["ID", "STATUS", "VERSION", "RUNTIME", "DETAIL"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>(),
    ];
    if let Some(rows) = value["results"].as_array() {
        for row in rows {
            let id = row["id"].as_str().unwrap_or("-");
            let status = row["status"].as_str().unwrap_or("-");
            let version = row["version"]
                .as_str()
                .or_else(|| row["target_version"].as_str())
                .unwrap_or("-");
            let runtime = if row["runtime"].is_object() {
                runtime_label(&row["runtime"])
            } else if let Some(candidates) = row["runtime_candidates"].as_array()
                && !candidates.is_empty()
            {
                candidates
                    .iter()
                    .map(runtime_label)
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                "-".into()
            };
            let detail = if let Some(error) = row["error"].as_str() {
                error.to_owned()
            } else if status == "planned" {
                let current = row["installed_version"].as_str().unwrap_or("none");
                if row["runtime_candidates"]
                    .as_array()
                    .is_some_and(|c| !c.is_empty())
                {
                    format!("installed={current}, compatibility=untested")
                } else {
                    format!("installed={current}")
                }
            } else {
                "-".into()
            };
            cells.push(vec![
                id.into(),
                status.into(),
                version.into(),
                runtime,
                detail,
            ]);
        }
    }
    align_table(&cells)
}
