use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardPlanOutcome {
    pub id: String,
    pub statement: String,
    pub criterion_ids: Vec<String>,
    pub task_ids: Vec<String>,
}

pub fn validate_plan_outcome_coverage(
    outcomes: &[WorkflowBoardPlanOutcome],
    criteria: &[&str],
    tasks: &[&str],
) -> Result<(), String> {
    if outcomes.is_empty()
        || outcomes.len() > 128
        || !serde_json::to_vec(outcomes).is_ok_and(|bytes| bytes.len() <= 128 * 1024)
    {
        return Err("outcomes require 1–128 bounded groups within 128 KiB".into());
    }
    let known_criteria: BTreeSet<_> = criteria.iter().copied().collect();
    let known_tasks: BTreeSet<_> = tasks.iter().copied().collect();
    if known_criteria.is_empty()
        || known_tasks.is_empty()
        || known_criteria.len() != criteria.len()
        || known_tasks.len() != tasks.len()
    {
        return Err("outcome context requires unique current criteria and tasks".into());
    }
    let mut ids = BTreeSet::new();
    let mut covered_criteria = BTreeSet::new();
    let mut covered_tasks = BTreeSet::new();
    for outcome in outcomes {
        if outcome.id.trim() != outcome.id
            || outcome.id.is_empty()
            || outcome.id.len() > 256
            || !ids.insert(outcome.id.as_str())
            || outcome.statement.trim().is_empty()
            || outcome.statement.len() > 8192
        {
            return Err(
                "outcome groups require unique exact IDs and nonempty bounded statements".into(),
            );
        }
        validate_references(&outcome.criterion_ids, &known_criteria, "criterion")?;
        validate_references(&outcome.task_ids, &known_tasks, "task")?;
        covered_criteria.extend(outcome.criterion_ids.iter().map(String::as_str));
        covered_tasks.extend(outcome.task_ids.iter().map(String::as_str));
    }
    if let Some(id) = known_criteria.difference(&covered_criteria).next() {
        return Err(format!("outcomes do not cover current criterion {id}"));
    }
    if let Some(id) = known_tasks.difference(&covered_tasks).next() {
        return Err(format!("outcomes do not cover current task {id}"));
    }
    Ok(())
}

fn validate_references(
    values: &[String],
    known: &BTreeSet<&str>,
    kind: &str,
) -> Result<(), String> {
    let unique: BTreeSet<_> = values.iter().map(String::as_str).collect();
    if values.is_empty()
        || values.len() > 128
        || unique.len() != values.len()
        || values
            .iter()
            .any(|id| id.is_empty() || id.len() > 256 || id.trim() != id)
    {
        return Err(format!(
            "outcome {kind} references require 1–128 unique exact identities"
        ));
    }
    if let Some(id) = unique.difference(known).next() {
        return Err(format!("outcome references unknown current {kind} {id}"));
    }
    Ok(())
}
