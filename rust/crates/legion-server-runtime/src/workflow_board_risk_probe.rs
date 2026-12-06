use legion_contracts::workflow_board::{
    WorkflowBoardPlanDocument as Plan, WorkflowBoardPlanningStrategy as Strategy,
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
    WorkflowBoardStrategyMetadata as Metadata,
};
use std::path::Path;

fn blocked(message: impl Into<String>) -> Error {
    Error::new(Code::ContractConflict, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcomes_preserve_omission_and_require_explicit_clear()
    -> Result<(), Box<dyn std::error::Error>> {
        let groups = serde_json::json!([{"id":"O1","statement":"Deliver outcome","criterionIds":["AC1"],"taskIds":["T1"]}]);
        let original: Metadata = serde_json::from_value(serde_json::json!({"outcomes":groups}))?;
        let omitted: Metadata =
            serde_json::from_value(serde_json::json!({"uncertainty":"Updated"}))?;
        assert_eq!(
            serde_json::to_value(merge(Some(&original), &omitted))?["outcomes"],
            groups
        );
        let clear: Metadata = serde_json::from_value(serde_json::json!({"outcomes":null}))?;
        assert!(
            serde_json::to_value(merge(Some(&original), &clear))?
                .get("outcomes")
                .is_none()
        );
        let empty: Metadata = serde_json::from_value(serde_json::json!({"outcomes":[]}))?;
        assert_eq!(
            serde_json::to_value(merge(Some(&original), &empty))?["outcomes"],
            serde_json::json!([])
        );
        Ok(())
    }

    #[test]
    fn probe_exit_requires_explicit_clear_and_preserves_older_metadata_updates()
    -> Result<(), Box<dyn std::error::Error>> {
        let original: Metadata = serde_json::from_value(
            serde_json::json!({"probeExitCriterion":{"checkId":"probe-check","expectedExitCode":0},"uncertainty":"Original question","probeTaskId":"probe","dependentTaskIds":["dependent"]}),
        )?;
        let omitted: Metadata = serde_json::from_value(
            serde_json::json!({"uncertainty":"Updated question","probeTaskId":"probe","dependentTaskIds":["dependent"]}),
        )?;
        let preserved = merge(Some(&original), &omitted);
        assert_eq!(
            preserved.probe_exit_criterion(),
            original.probe_exit_criterion()
        );
        let clear: Metadata = serde_json::from_value(
            serde_json::json!({"probeExitCriterion":null,"uncertainty":"Explicit revised methodology"}),
        )?;
        let cleared = merge(Some(&original), &clear);
        assert!(
            serde_json::to_value(cleared)?
                .get("probeExitCriterion")
                .is_none()
        );
        Ok(())
    }
}

pub(crate) fn merge(previous: Option<&Metadata>, incoming: &Metadata) -> Metadata {
    let mut next = incoming.clone();
    next.probe_exit_criterion = match &incoming.probe_exit_criterion {
        legion_contracts::orchestration::PatchValue::Absent => {
            previous.map_or_default(|metadata| metadata.probe_exit_criterion.clone())
        }
        legion_contracts::orchestration::PatchValue::Null => {
            legion_contracts::orchestration::PatchValue::Absent
        }
        legion_contracts::orchestration::PatchValue::Set(exit) => {
            legion_contracts::orchestration::PatchValue::Set(exit.clone())
        }
    };
    next.outcomes = match &incoming.outcomes {
        legion_contracts::orchestration::PatchValue::Absent => {
            previous.map_or_default(|metadata| metadata.outcomes.clone())
        }
        legion_contracts::orchestration::PatchValue::Null => {
            legion_contracts::orchestration::PatchValue::Absent
        }
        legion_contracts::orchestration::PatchValue::Set(outcomes) => {
            legion_contracts::orchestration::PatchValue::Set(outcomes.clone())
        }
    };
    crate::workflow_board_retirement::merge(previous, &mut next);
    next
}

pub(crate) fn validate(plan: &Plan) -> Result<(), Error> {
    let Some(metadata) = &plan.strategy_metadata else {
        return Ok(());
    };
    let Some(exit) = metadata.probe_exit_criterion() else {
        return Ok(());
    };
    let probe = metadata.probe_task_id.as_deref().unwrap_or("");
    let dependents = metadata.dependent_task_ids.as_deref().unwrap_or_default();
    let check = plan.checks.iter().find(|check| check.id == exit.check_id);
    let probe_task = plan.tasks.iter().find(|task| task.task_id == probe);
    if plan.strategy != Some(Strategy::RiskFirst)
        || exit.expected_exit_code != 0
        || exit.check_id.trim().is_empty()
        || check.is_none()
        || !probe_task.is_some_and(|task| {
            task.verification_commands
                .as_ref()
                .is_some_and(|commands| check.is_some_and(|check| commands.contains(&check.argv)))
        })
        || dependents.is_empty()
        || dependents
            .iter()
            .any(|id| id == probe || !plan.tasks.iter().any(|task| &task.task_id == id))
    {
        return Err(blocked(
            "A risk probe exit requires risk-first strategy, an exact probe and dependent tasks, and a current planned check expecting exit code zero",
        ));
    }
    Ok(())
}

pub(crate) fn require_ready(
    conn: &rusqlite::Connection,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
    task: &str,
    root: &Path,
) -> Result<(), Error> {
    let Some(raw) = card.plan_json.as_deref() else {
        return Ok(());
    };
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|_| blocked("Risk probe Plan cannot be read"))?;
    if value
        .pointer("/strategyMetadata/probeExitCriterion")
        .is_none()
    {
        return Ok(());
    }
    let plan: Plan =
        serde_json::from_value(value).map_err(|_| blocked("Risk probe Plan is malformed"))?;
    validate(&plan)?;
    let metadata = plan
        .strategy_metadata
        .as_ref()
        .ok_or_else(|| blocked("Risk probe metadata missing"))?;
    if !metadata
        .dependent_task_ids
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|id| id == task)
    {
        return Ok(());
    }
    let exit = metadata
        .probe_exit_criterion()
        .ok_or_else(|| blocked("Risk probe exit missing"))?;
    let check = plan
        .checks
        .iter()
        .find(|check| check.id == exit.check_id)
        .ok_or_else(|| blocked("Risk probe exit check missing"))?;
    require_task_check(
        conn,
        card,
        metadata.probe_task_id.as_deref().unwrap_or(""),
        check,
        root,
    )
}

pub(crate) fn require_task_check(
    conn: &rusqlite::Connection,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
    task_id: &str,
    check: &legion_contracts::workflow_board::WorkflowBoardPlannedCheck,
    root: &Path,
) -> Result<(), Error> {
    let fail = || {
        blocked(format!(
            "Task `{task_id}` requires completed native work and a passing `{}` receipt for the current source, Plan and runner",
            check.id
        ))
    };
    let probe_done: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_tasks WHERE card_id=?1 AND task_id=?2 AND status='completed')",rusqlite::params![card.card_id,task_id],|row|row.get(0)).map_err(|_| fail())?;
    if !probe_done {
        return Err(fail());
    }
    let bound_attempt: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM workflow_board_stage_runs stage JOIN workflow_board_planned_checks planned ON planned.card_id=stage.card_id JOIN workflow_board_check_receipts receipt ON receipt.id=planned.last_receipt_id WHERE stage.card_id=?1 AND stage.task_id=?2 AND stage.stage='execute' AND stage.status='completed' AND planned.check_id=?3 AND receipt.card_revision>stage.card_revision AND stage.attempt=(SELECT MAX(attempt) FROM workflow_board_stage_runs WHERE card_id=stage.card_id AND task_id=stage.task_id AND stage='execute') AND stage.card_revision>=(SELECT MAX(revision) FROM workflow_board_approvals WHERE card_id=stage.card_id AND gate='plan' AND status='valid'))",
        rusqlite::params![card.card_id,task_id,check.id], |row|row.get(0),
    ).map_err(|_|fail())?;
    if !bound_attempt {
        return Err(fail());
    }
    let snapshot = crate::workflow_board_snapshot::compute_product_snapshot_digest(root);
    let argv = serde_json::to_string(&check.argv).map_err(|_| fail())?;
    let captures =
        legion_persistence::workflow_board_repo::check_source_captures::current_task_check_sources(
            conn,
            &card.card_id,
            &argv,
            &snapshot,
        )
        .map_err(|_| fail())?;
    let source =
        crate::workflow_board_snapshot::capture_check_source_inputs(root).map_err(|_| fail())?;
    let runner =
        crate::workflow_board_check_identity::CheckLaunchIdentity::capture(root, &check.argv[0])
            .map_err(|_| fail())?;
    if !captures.iter().any(|capture| {
        capture.check_id == check.id
            && crate::workflow_board_immutable_route::is_current(
                conn,
                &card.card_id,
                &capture.check_id,
                root,
            )
            .unwrap_or(false)
            && capture.source_digest.as_deref() == Some(source.as_str())
            && capture.runner_digest.as_deref() == Some(runner.digest.as_str())
    }) {
        return Err(fail());
    }
    Ok(())
}
