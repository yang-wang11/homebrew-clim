use crate::{config::Config, storage::Layout};
use anyhow::{Context, Result};
use serde_json::{Value, json};

pub fn installed(layout: &Layout, filter: Option<&str>) -> Result<Value> {
    if let Some(id) = filter {
        crate::config::validate_name(id)?;
    }
    let config = if layout.path("tools.yaml").exists() {
        Config::load(&layout.path("tools.yaml"))?
    } else {
        Config::default()
    };
    if let Some(id) = filter {
        config.tools.get(id).context("tool is not registered")?;
    }
    let mut rows = Vec::new();
    for (id, tool) in &config.tools {
        if filter.is_some_and(|filter| filter != id) {
            continue;
        }
        let receipt = crate::lifecycle::current(layout, id)?;
        rows.push(json!({"id":id,"backend":tool.backend,"requested_version":tool.version,"installed":receipt.is_some(),"installed_version":receipt.as_ref().map(|r|&r.installed_version),"status":if receipt.is_some(){"installed"}else{"registered"},"runtime":receipt.as_ref().and_then(|r|r.environment.as_ref()).map(|e|&e.runtime)}));
    }
    Ok(json!({"tools":rows}))
}

pub fn table(value: &Value) -> String {
    let mut cells = vec![
        vec![
            "ID",
            "BACKEND",
            "REQUESTED",
            "INSTALLED",
            "VERSION",
            "STATUS",
            "RUNTIME",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>(),
    ];
    if let Some(rows) = value["tools"].as_array() {
        for row in rows {
            let cell = |key: &str| row[key].as_str().unwrap_or("-");
            let runtime = if row["runtime"].is_object() {
                format!(
                    "{} {}",
                    row["runtime"]["kind"].as_str().unwrap_or("-"),
                    row["runtime"]["version"].as_str().unwrap_or("-")
                )
            } else {
                "-".into()
            };
            cells.push(vec![
                cell("id").into(),
                cell("backend").into(),
                cell("requested_version").into(),
                if row["installed"] == true {
                    "yes".into()
                } else {
                    "no".into()
                },
                cell("installed_version").into(),
                cell("status").into(),
                runtime,
            ]);
        }
    }
    let widths: Vec<_> = (0..cells[0].len())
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
        let line: Vec<_> = row
            .iter()
            .enumerate()
            .map(|(column, cell)| {
                if column + 1 == row.len() {
                    cell.clone()
                } else {
                    format!("{cell:<width$}", width = widths[column])
                }
            })
            .collect();
        output.push_str(&line.join("  "));
        output.push('\n');
    }
    output
}
