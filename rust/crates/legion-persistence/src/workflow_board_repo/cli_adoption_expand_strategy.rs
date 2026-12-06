use super::{CardPlanningDetail, Manifest, Plan, Result, blocked, field, row};
use legion_contracts::workflow_board::WorkflowBoardStrategyMetadata;
use serde_json::{Value, json};
use std::collections::BTreeSet;
#[cfg(test)]
#[path = "cli_adoption_expand_strategy_tests.rs"]
mod tests;

pub(super) fn validate(
    planning: Option<&CardPlanningDetail>,
    plan: &Plan,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
    pending: bool,
) -> Result<()> {
    let source = &row(manifest, "strategy")?["value"];
    let proposal = crate::workflow_board_repo::cli_adoption_strategy::map_source_strategy(source)?;
    let mut expected = proposal.strategy_metadata;
    let retiring = expected.retirement_task_ids.as_deref().unwrap_or_default();
    if retiring.iter().collect::<BTreeSet<_>>().len() != retiring.len()
        || retiring
            .iter()
            .any(|id| !plan.tasks.iter().any(|task| &task.task_id == id))
    {
        return Err(blocked(
            "Source retirement identities must name distinct exact current tasks",
        ));
    }
    let actual = plan
        .strategy_metadata
        .as_ref()
        .ok_or_else(|| blocked("Explicit native migration metadata required"))?;
    if pending && planning.is_none() && actual == &expected {
        if plan.strategy != Some(proposal.strategy)
            || plan.strategy_rationale.as_ref() != Some(&proposal.strategy_rationale)
            || plan.granularity != proposal.granularity
        {
            return Err(blocked("Pending migration source fields differ"));
        }
        return coverage(source, manifest, covered);
    }
    validate_augmentation(plan, actual)?;
    expected
        .compatibility_task_ids
        .clone_from(&actual.compatibility_task_ids);
    expected
        .transition_task_ids
        .clone_from(&actual.transition_task_ids);
    expected
        .retirement_prereq
        .clone_from(&actual.retirement_prereq);
    let source_gate = expected
        .retirement_gate()
        .ok_or_else(|| blocked("Exact source prerequisites required"))?;
    let actual_gate = actual
        .retirement_gate()
        .ok_or_else(|| blocked("Explicit retirement gate required"))?;
    if source_gate.prerequisite_inputs != actual_gate.prerequisite_inputs {
        return Err(blocked(
            "Retirement prerequisite paths and digests differ from exact source",
        ));
    }
    expected.retirement_gate = actual.retirement_gate.clone();
    if plan.strategy != Some(proposal.strategy)
        || plan.strategy_rationale.as_ref() != Some(&proposal.strategy_rationale)
        || plan.granularity != proposal.granularity
        || actual != &expected
    {
        return Err(blocked(
            "Native migration differs from exact source and explicit augmentation",
        ));
    }
    if let Some(planning) = planning {
        let design = planning
            .plan_design
            .as_ref()
            .ok_or_else(|| blocked("Native Plan design required"))?;
        if design.strategy != "expand-contract"
            || json!(design.granularity) != json!(plan.granularity)
            || design.strategy_rationale != plan.strategy_rationale
            || serde_json::from_str::<Value>(&design.strategy_metadata_json).ok()
                != Some(json!(actual))
        {
            return Err(blocked("Relational migration differs from authored Plan"));
        }
    }
    coverage(source, manifest, covered)
}

fn coverage(source: &Value, manifest: &Manifest, covered: &mut BTreeSet<String>) -> Result<()> {
    for (key, payload) in [
        ("strategy", field(Some(source))),
        ("strategy/kind", field(source.get("kind"))),
        ("strategy/granularity", field(source.get("granularity"))),
        ("strategy/outcomes", source["outcomes"].clone()),
        ("strategy/migration", source["migration"].clone()),
    ] {
        if row(manifest, key)? != &payload {
            return Err(blocked("Migration source coverage differs"));
        }
        covered.insert(key.into());
    }
    for key in [
        "compatibility",
        "transition",
        "retirementTaskIds",
        "prerequisites",
    ] {
        let name = format!("strategy/migration/{key}");
        if row(manifest, &name)? != &field(source["migration"].get(key)) {
            return Err(blocked("Migration field coverage differs"));
        }
        covered.insert(name);
    }
    for (index, input) in source["migration"]["prerequisites"]
        .as_array()
        .ok_or_else(|| blocked("Prerequisites required"))?
        .iter()
        .enumerate()
    {
        let name = format!("strategy/migration/prerequisites/{index}");
        if row(manifest, &name)? != input {
            return Err(blocked("Prerequisite identity coverage differs"));
        }
        covered.insert(name);
    }
    Ok(())
}

fn validate_augmentation(plan: &Plan, metadata: &WorkflowBoardStrategyMetadata) -> Result<()> {
    let compatibility = metadata
        .compatibility_task_ids
        .as_deref()
        .unwrap_or_default();
    let transition = metadata.transition_task_ids.as_deref().unwrap_or_default();
    let retirement = metadata.retirement_task_ids.as_deref().unwrap_or_default();
    let prerequisite: BTreeSet<_> = compatibility.iter().chain(transition).collect();
    let retiring: BTreeSet<_> = retirement.iter().collect();
    let gate = metadata
        .retirement_gate()
        .ok_or_else(|| blocked("Explicit human-authored retirement gate required"))?;
    if compatibility.is_empty()
        || transition.is_empty()
        || retirement.is_empty()
        || prerequisite.len() != compatibility.len() + transition.len()
        || retiring.len() != retirement.len()
        || !prerequisite.is_disjoint(&retiring)
        || metadata
            .retirement_prereq
            .as_deref()
            .is_none_or(|s| s.trim().is_empty())
        || gate.task_checks.len() != prerequisite.len()
        || gate.task_checks.len() > 100
    {
        return Err(blocked(
            "Migration requires explicit distinct task roles, retirement prerequisite and independent Checks",
        ));
    }
    let mut checks = BTreeSet::new();
    let mut tasks = BTreeSet::new();
    for selected in &gate.task_checks {
        let task = plan
            .tasks
            .iter()
            .find(|t| t.task_id == selected.task_id)
            .ok_or_else(|| blocked("Prerequisite task unavailable"))?;
        let check = plan
            .checks
            .iter()
            .find(|c| c.id == selected.check_id)
            .ok_or_else(|| blocked("Prerequisite Check unavailable"))?;
        if selected.expected_exit_code != 0
            || !prerequisite.contains(&selected.task_id)
            || !checks.insert(&selected.check_id)
            || !tasks.insert(&selected.task_id)
            || check.owner_task_id.as_deref() != Some(selected.task_id.as_str())
            || !task
                .verification_commands
                .as_ref()
                .is_some_and(|commands| commands.contains(&check.argv))
        {
            return Err(blocked(
                "Retirement requires independent exact owned task Checks expecting zero",
            ));
        }
    }
    for id in retiring {
        let task = plan
            .tasks
            .iter()
            .find(|t| &t.task_id == id)
            .ok_or_else(|| blocked("Retirement task unavailable"))?;
        if !prerequisite.iter().all(|required| {
            task.blocked_by
                .as_ref()
                .is_some_and(|deps| deps.contains(required))
        }) {
            return Err(blocked(
                "Retirement task must explicitly depend on every compatibility and transition task",
            ));
        }
    }
    Ok(())
}
