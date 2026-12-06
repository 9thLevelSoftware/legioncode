use super::{CardPlanningDetail, Manifest, Plan, Result, blocked, field, row};
use serde_json::{Value, json};

pub(super) fn validate(
    planning: Option<&CardPlanningDetail>,
    plan: &Plan,
    manifest: &Manifest,
    covered: &mut std::collections::BTreeSet<String>,
) -> Result<()> {
    let source = &row(manifest, "strategy")?["value"];
    let proposal = crate::workflow_board_repo::cli_adoption_strategy::map_source_strategy(source)?;
    let mut expected = proposal.strategy_metadata;
    let actual = plan
        .strategy_metadata
        .as_ref()
        .ok_or_else(|| blocked("Native risk metadata is required"))?;
    match (
        expected.probe_exit_criterion(),
        actual.probe_exit_criterion(),
    ) {
        (Some(source_exit), Some(exit)) if source_exit == exit => {}
        (None, Some(exit)) => {
            expected.probe_exit_criterion =
                legion_contracts::orchestration::PatchValue::Set(exit.clone());
        }
        (None, None) if planning.is_none() => {}
        _ => {
            return Err(blocked(
                "An explicit exact native probe exit is required; none is inferred",
            ));
        }
    }
    if plan.strategy != Some(proposal.strategy)
        || plan.strategy_rationale.as_ref() != Some(&proposal.strategy_rationale)
        || plan.granularity != proposal.granularity
        || actual != &expected
    {
        return Err(blocked("Native risk strategy differs from exact source"));
    }
    if actual.probe_exit_criterion().is_some() {
        validate_probe(plan, actual)?;
    }
    validate_outcomes(plan, manifest, actual)?;
    let metadata = serde_json::to_value(&expected)
        .map_err(|_| blocked("Native risk metadata cannot encode"))?;
    if let Some(planning) = planning {
        let design = planning
            .plan_design
            .as_ref()
            .ok_or_else(|| blocked("Native Plan design missing"))?;
        if design.strategy != "risk-first"
            || json!(design.granularity) != json!(plan.granularity)
            || design.strategy_rationale != plan.strategy_rationale
            || serde_json::from_str::<Value>(&design.strategy_metadata_json).ok() != Some(metadata)
        {
            return Err(blocked(
                "Relational risk strategy differs from authored Plan",
            ));
        }
    }
    for (key, payload) in [
        ("strategy", field(Some(source))),
        ("strategy/kind", field(source.get("kind"))),
        ("strategy/granularity", field(source.get("granularity"))),
        ("strategy/outcomes", source["outcomes"].clone()),
        ("strategy/risk", source["risk"].clone()),
    ] {
        if row(manifest, key)? != &payload {
            return Err(blocked("Risk strategy coverage differs"));
        }
        covered.insert(key.into());
    }
    for key in [
        "uncertainty",
        "probeTaskId",
        "dependentTaskIds",
        "probeExitCriterion",
    ] {
        let name = format!("strategy/risk/{key}");
        if row(manifest, &name)? != &field(source["risk"].get(key)) {
            return Err(blocked("Risk field coverage differs"));
        }
        covered.insert(name);
    }
    Ok(())
}

fn validate_outcomes(
    plan: &Plan,
    manifest: &Manifest,
    metadata: &legion_contracts::workflow_board::WorkflowBoardStrategyMetadata,
) -> Result<()> {
    let criteria: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.key.starts_with("acceptanceMappings/"))
        .filter_map(|row| row.payload.as_ref()?.get("criterionId")?.as_str())
        .collect();
    legion_contracts::workflow_board::validate_plan_outcome_coverage(
        metadata
            .outcomes()
            .ok_or_else(|| blocked("Exact risk outcome groups are required"))?,
        &criteria,
        &plan
            .tasks
            .iter()
            .map(|task| task.task_id.as_str())
            .collect::<Vec<_>>(),
    )
    .map_err(|message| blocked(&message))
}

fn validate_probe(
    plan: &Plan,
    metadata: &legion_contracts::workflow_board::WorkflowBoardStrategyMetadata,
) -> Result<()> {
    let probe = metadata.probe_task_id.as_deref().unwrap_or("");
    let exit = metadata
        .probe_exit_criterion()
        .ok_or_else(|| blocked("Probe exit required"))?;
    let check = plan
        .checks
        .iter()
        .find(|c| c.id == exit.check_id)
        .ok_or_else(|| blocked("Probe Check unavailable"))?;
    let task = plan
        .tasks
        .iter()
        .find(|t| t.task_id == probe)
        .ok_or_else(|| blocked("Probe task unavailable"))?;
    if exit.expected_exit_code != 0
        || check.owner_task_id.as_deref() != Some(probe)
        || !task
            .verification_commands
            .as_ref()
            .is_some_and(|commands| commands.contains(&check.argv))
    {
        return Err(blocked(
            "Probe exit must bind its exact qualified task Check expecting zero",
        ));
    }
    for dependent in metadata.dependent_task_ids.as_deref().unwrap_or_default() {
        let mut pending = vec![dependent.as_str()];
        let mut seen = std::collections::BTreeSet::new();
        let mut found = false;
        while let Some(id) = pending.pop() {
            if !seen.insert(id) {
                continue;
            }
            let task = plan
                .tasks
                .iter()
                .find(|t| t.task_id == id)
                .ok_or_else(|| blocked("Risk dependent unavailable"))?;
            for dependency in task.blocked_by.as_deref().unwrap_or_default() {
                if dependency == probe {
                    found = true;
                }
                pending.push(dependency);
            }
        }
        if dependent == probe || !found {
            return Err(blocked("Risk dependent must follow the exact probe"));
        }
    }
    Ok(())
}
