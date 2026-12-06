use legion_contracts::orchestration::PatchValue;
use legion_contracts::workflow_board::{
    WorkflowBoardPlanDocument as Plan, WorkflowBoardPlanningStrategy as Strategy,
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
    WorkflowBoardStrategyMetadata as Metadata,
};
use std::{collections::BTreeSet, path::Path};

fn blocked(message: impl Into<String>) -> Error {
    Error::new(Code::ContractConflict, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retirement_gate_preserves_omission_and_clears_only_explicitly()
    -> Result<(), Box<dyn std::error::Error>> {
        let original: Metadata = serde_json::from_value(
            serde_json::json!({"compatibilityTaskIds":["compatibility"],"transitionTaskIds":["transition"],"retirementTaskIds":["retirement"],"prerequisiteEvidencePaths":["contract.md"],"retirementGate":{"taskChecks":[],"prerequisiteInputs":[]}}),
        )?;
        let mut omitted: Metadata =
            serde_json::from_value(serde_json::json!({"compatibilityWindow":"One release"}))?;
        merge(Some(&original), &mut omitted);
        assert_eq!(omitted.retirement_gate(), original.retirement_gate());
        assert_eq!(
            omitted.compatibility_task_ids,
            original.compatibility_task_ids
        );
        assert_eq!(omitted.transition_task_ids, original.transition_task_ids);
        assert_eq!(omitted.retirement_task_ids, original.retirement_task_ids);
        assert_eq!(
            omitted.prerequisite_evidence_paths,
            original.prerequisite_evidence_paths
        );
        let mut clear: Metadata =
            serde_json::from_value(serde_json::json!({"retirementGate":null}))?;
        merge(Some(&original), &mut clear);
        assert!(serde_json::to_value(clear)?.get("retirementGate").is_none());
        Ok(())
    }
}

pub(crate) fn merge(previous: Option<&Metadata>, next: &mut Metadata) {
    next.retirement_gate = match &next.retirement_gate {
        PatchValue::Absent => previous.map_or_default(|previous| previous.retirement_gate.clone()),
        PatchValue::Null => PatchValue::Absent,
        PatchValue::Set(gate) => PatchValue::Set(gate.clone()),
    };
    if let Some(previous) = previous.filter(|previous| previous.retirement_gate().is_some()) {
        next.compatibility_task_ids = next
            .compatibility_task_ids
            .take()
            .or_else(|| previous.compatibility_task_ids.clone());
        next.transition_task_ids = next
            .transition_task_ids
            .take()
            .or_else(|| previous.transition_task_ids.clone());
        next.retirement_task_ids = next
            .retirement_task_ids
            .take()
            .or_else(|| previous.retirement_task_ids.clone());
        next.prerequisite_evidence_paths = next
            .prerequisite_evidence_paths
            .take()
            .or_else(|| previous.prerequisite_evidence_paths.clone());
        next.compatibility_window = next
            .compatibility_window
            .take()
            .or_else(|| previous.compatibility_window.clone());
        next.transition_step = next
            .transition_step
            .take()
            .or_else(|| previous.transition_step.clone());
        next.retirement_prereq = next
            .retirement_prereq
            .take()
            .or_else(|| previous.retirement_prereq.clone());
    }
}

pub(crate) fn validate(plan: &Plan) -> Result<(), Error> {
    let Some(metadata) = &plan.strategy_metadata else {
        return Ok(());
    };
    let Some(gate) = metadata.retirement_gate() else {
        return Ok(());
    };
    let compatibility = metadata
        .compatibility_task_ids
        .as_deref()
        .unwrap_or_default();
    let transition = metadata.transition_task_ids.as_deref().unwrap_or_default();
    let retirement = metadata.retirement_task_ids.as_deref().unwrap_or_default();
    let covered: BTreeSet<_> = compatibility.iter().chain(transition).collect();
    let retiring: BTreeSet<_> = retirement.iter().collect();
    if plan.strategy != Some(Strategy::ExpandContract)
        || compatibility.is_empty()
        || transition.is_empty()
        || retiring.is_empty()
        || covered.len() != compatibility.len() + transition.len()
        || retiring.len() != retirement.len()
        || !covered.is_disjoint(&retiring)
        || covered
            .iter()
            .chain(&retiring)
            .any(|id| !plan.tasks.iter().any(|task| &task.task_id == *id))
        || gate.task_checks.len() != covered.len()
        || gate.task_checks.len() > 100
        || gate.prerequisite_inputs.len() > 20
    {
        return Err(blocked(
            "Expand-contract retirement requires distinct current compatibility, transition and retirement tasks with exact bounded evidence coverage",
        ));
    }
    let mut checks = BTreeSet::new();
    let mut tasks = BTreeSet::new();
    for selected in &gate.task_checks {
        let check = plan
            .checks
            .iter()
            .find(|check| check.id == selected.check_id);
        let task = plan
            .tasks
            .iter()
            .find(|task| task.task_id == selected.task_id);
        if selected.expected_exit_code != 0
            || !covered.contains(&selected.task_id)
            || !checks.insert(&selected.check_id)
            || !tasks.insert(&selected.task_id)
            || !task.is_some_and(|task| {
                task.verification_commands.as_ref().is_some_and(|commands| {
                    check.is_some_and(|check| commands.contains(&check.argv))
                })
            })
        {
            return Err(blocked(
                "Each retirement prerequisite task requires its own approved planned check with matching verification arguments and expected exit code zero",
            ));
        }
    }
    let mut paths = BTreeSet::new();
    for source in &gate.prerequisite_inputs {
        if !paths.insert(&source.path)
            || !crate::workflow_board_cli_preparation::safe_path(&source.path)
            || !source.digest.strip_prefix("sha256:").is_some_and(|hash| {
                hash.len() == 64
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
        {
            return Err(blocked(
                "Retirement prerequisites require unique safe paths and exact SHA-256 digests",
            ));
        }
    }
    if let Some(declared) = &metadata.prerequisite_evidence_paths {
        let declared: BTreeSet<_> = declared.iter().collect();
        if declared != paths {
            return Err(blocked(
                "Retirement evidence paths must match the approved prerequisite inputs",
            ));
        }
    }
    Ok(())
}

pub(crate) fn require_ready(
    conn: &rusqlite::Connection,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
    task: &str,
    root: &Path,
) -> Result<(), Error> {
    let Some(raw) = &card.plan_json else {
        return Ok(());
    };
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|_| blocked("Retirement Plan cannot be read"))?;
    if value.pointer("/strategyMetadata/retirementGate").is_none() {
        return Ok(());
    }
    let plan: Plan =
        serde_json::from_value(value).map_err(|_| blocked("Retirement Plan is malformed"))?;
    validate(&plan)?;
    let metadata = plan
        .strategy_metadata
        .as_ref()
        .ok_or_else(|| blocked("Retirement metadata missing"))?;
    if !metadata
        .retirement_task_ids
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|id| id == task)
    {
        return Ok(());
    }
    let gate = metadata
        .retirement_gate()
        .ok_or_else(|| blocked("Retirement gate missing"))?;
    for selected in &gate.task_checks {
        let check = plan
            .checks
            .iter()
            .find(|check| check.id == selected.check_id)
            .ok_or_else(|| blocked("Retirement check missing"))?;
        crate::workflow_board_risk_probe::require_task_check(
            conn,
            card,
            &selected.task_id,
            check,
            root,
        )
        .map_err(|error| {
            blocked(format!(
                "Expand-contract retirement blocked: {}",
                error.message
            ))
        })?;
    }
    let mut remaining = 8 * 1024 * 1024;
    for source in &gate.prerequisite_inputs {
        let observed = crate::workflow_board_cli_preparation::read_observed(
            root,
            &source.path,
            &mut remaining,
            &mut vec![],
        )
        .map_err(|error| {
            blocked(format!(
                "Retirement prerequisite {} is unavailable: {error}",
                source.path
            ))
        })?;
        if source.digest != format!("sha256:{observed}") {
            return Err(blocked(format!(
                "Retirement prerequisite {} changed",
                source.path
            )));
        }
    }
    Ok(())
}
