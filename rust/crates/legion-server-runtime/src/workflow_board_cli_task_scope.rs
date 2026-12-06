#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use legion_contracts::workflow_board::WorkflowBoardCliImportSpecManifestEntry;
use serde_json::Value;

use crate::workflow_board_cli_scan::ScannedTask;

pub(crate) fn contract_warnings(tasks: &[ScannedTask]) -> impl Iterator<Item = String> + '_ {
    tasks
        .iter()
        .filter_map(|task| task.contract_refusal.clone())
        .take(32)
}

pub(crate) fn attribute_legacy(
    tasks: &mut [ScannedTask],
    manifest: &[WorkflowBoardCliImportSpecManifestEntry],
) {
    if let [entry] = manifest {
        for task in tasks {
            task.source_spec_id
                .get_or_insert_with(|| entry.spec_id.clone());
        }
    }
}

pub(crate) fn select(
    tasks: Vec<ScannedTask>,
    spec_id: &str,
    manifest: &[WorkflowBoardCliImportSpecManifestEntry],
) -> (Vec<ScannedTask>, Vec<String>) {
    let mut refusals = Vec::new();
    let selected: Vec<_> = tasks
        .into_iter()
        .filter_map(|mut task| match task.source_spec_id.as_deref() {
            Some(owner) if owner == spec_id => Some(task),
            None if manifest.len() == 1 => {
                task.source_spec_id = Some(spec_id.to_owned());
                Some(task)
            }
            None => {
                refusals.push(format!(
                    "{}: specId: task `{}` has ambiguous ownership in a multi-spec source",
                    task.source_path, task.id
                ));
                None
            }
            _ => None,
        })
        .collect();
    let mut counts = BTreeMap::new();
    for task in &selected {
        *counts.entry(task.id.as_str()).or_insert(0_usize) += 1;
    }
    for task in &selected {
        if counts.get(task.id.as_str()) != Some(&1) {
            refusals.push(format!(
                "{}: id: duplicate selected task `{}`",
                task.source_path, task.id
            ));
        }
        for (field, ids) in [
            ("parentId", task.parent_id.iter().collect::<Vec<_>>()),
            ("blockedBy", task.blocked_by.iter().collect()),
            ("blocks", task.blocks.iter().collect()),
        ] {
            for id in ids {
                require_task(
                    id,
                    &format!("{}: {field}", task.source_path),
                    &counts,
                    &mut refusals,
                );
            }
        }
    }
    if let Err(error) = legion_contracts::workflow_board::validate_task_parent_relations(
        selected
            .iter()
            .map(|task| (task.id.as_str(), task.parent_id.as_deref())),
    ) {
        let path = selected
            .iter()
            .find(|task| task.parent_id.is_some())
            .map_or("tasks", |task| task.source_path.as_str());
        refusals.push(format!("{path}: parentId: {error}"));
    }
    if let Some(entry) = manifest.iter().find(|entry| entry.spec_id == spec_id)
        && let Some(review) = &entry.preparation_review
    {
        let source = entry.preparation_path.as_deref().unwrap_or("preparation");
        for field in ["testingMethods", "acceptanceMappings", "strategy"] {
            if let Some(value) = review.source_document.get(field) {
                inspect_references(value, &format!("{source}: {field}"), &counts, &mut refusals);
            }
        }
    }
    (selected, refusals)
}

fn require_task(
    id: &str,
    source: &str,
    counts: &BTreeMap<&str, usize>,
    refusals: &mut Vec<String>,
) {
    if counts.get(id.trim()) != Some(&1) {
        refusals.push(format!(
            "{source}: task `{id}` does not resolve uniquely within the selected spec"
        ));
    }
}

fn inspect_references(
    value: &Value,
    source: &str,
    counts: &BTreeMap<&str, usize>,
    refusals: &mut Vec<String>,
) {
    match value {
        Value::Object(fields) => {
            for (field, child) in fields {
                let path = format!("{source}.{field}");
                match field.as_str() {
                    "taskId" | "probeTaskId" => {
                        if let Some(id) = child.as_str() {
                            require_task(id, &path, counts, refusals);
                        }
                    }
                    "taskIds" | "taskRefs" | "dependentTaskIds" | "retirementTaskIds" => {
                        if let Some(ids) = child.as_array() {
                            for (index, id) in ids.iter().enumerate() {
                                if let Some(id) = id.as_str() {
                                    require_task(id, &format!("{path}[{index}]"), counts, refusals);
                                }
                            }
                        }
                    }
                    _ => inspect_references(child, &path, counts, refusals),
                }
            }
        }
        Value::Array(values) => {
            for (index, child) in values.iter().enumerate() {
                inspect_references(child, &format!("{source}[{index}]"), counts, refusals);
            }
        }
        _ => {}
    }
}
