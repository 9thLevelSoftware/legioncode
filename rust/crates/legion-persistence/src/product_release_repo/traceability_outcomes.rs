use std::collections::BTreeSet;

use legion_contracts::workflow_board::{
    WorkflowBoardPlanDocument, WorkflowBoardPlanningStrategy,
    release::{
        ProductRequirementPlanOutcomeRef, ProductRequirementPlanTraceGap,
        ProductRequirementWorkTrace,
    },
    validate_plan_outcome_coverage,
};
use rusqlite::{Connection, params};

use super::{Result, WorkflowBoardRepoError};
pub(super) use legion_contracts::workflow_board::release::ProductRequirementPlanTraceGapKind as Gap;
const GROUP_LIMIT: usize = 8;
const GAP_LIMIT: usize = 16;
const BYTE_LIMIT: usize = 16 * 1024;

pub(super) fn gap(work: &mut ProductRequirementWorkTrace, kind: Gap, target: Option<&str>) {
    let value = ProductRequirementPlanTraceGap {
        kind,
        target_id: target.map(str::to_owned),
    };
    if !work.plan_trace_gaps.contains(&value) {
        if work.plan_trace_gaps.len() < GAP_LIMIT {
            work.plan_trace_gaps.push(value);
        } else {
            work.truncated = true;
        }
    }
}

pub(super) fn append(conn: &Connection, work: &mut ProductRequirementWorkTrace) -> Result<()> {
    match crate::workflow_board_repo::product_governance::validate_current_plan_product_governance(
        conn,
        &work.card_id,
    ) {
        Ok(()) => {}
        Err(WorkflowBoardRepoError::PreconditionFailed(_)) => {
            gap(work, Gap::StaleProductGovernance, None);
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    }
    let raw:Option<String>=conn.query_row("SELECT CASE WHEN length(CAST(plan_json AS BLOB))<=1048576 THEN plan_json END FROM workflow_board_cards WHERE card_id=?1",[&work.card_id],|r|r.get(0))?;
    let Some(plan) =
        raw.and_then(|raw| serde_json::from_str::<WorkflowBoardPlanDocument>(&raw).ok())
    else {
        gap(work, Gap::UnavailableAuthoredPlan, None);
        return Ok(());
    };
    let current:bool=conn.query_row("SELECT COALESCE(plan_digest IS NOT NULL AND plan_digest=?2 AND tasks_digest IS NOT NULL AND tasks_digest=?3,0) FROM workflow_board_cards WHERE card_id=?1",params![work.card_id,plan.plan_digest,plan.tasks_digest],|r|r.get(0))?;
    if !current {
        gap(work, Gap::AuthoredPlanIdentityMismatch, None);
        return Ok(());
    }
    let Some(outcomes) = plan
        .strategy_metadata
        .as_ref()
        .and_then(|metadata| metadata.outcomes())
    else {
        if plan.strategy == Some(WorkflowBoardPlanningStrategy::Outcomes) {
            gap(work, Gap::InvalidOutcomeCoverage, None);
        }
        return Ok(());
    };
    let criteria: BTreeSet<_> = plan
        .ac_mappings
        .iter()
        .map(|mapping| mapping.criterion_id.as_str())
        .chain(
            plan.acceptance_method_catalog
                .iter()
                .flatten()
                .map(|entry| entry.criterion_id.as_str()),
        )
        .collect();
    let tasks: Vec<_> = plan
        .tasks
        .iter()
        .map(|task| task.task_id.as_str())
        .collect();
    if validate_plan_outcome_coverage(outcomes, &criteria.into_iter().collect::<Vec<_>>(), &tasks)
        .is_err()
    {
        gap(work, Gap::InvalidOutcomeCoverage, None);
        return Ok(());
    }
    append_groups(conn, work, outcomes)
}

fn append_groups(
    conn: &Connection,
    work: &mut ProductRequirementWorkTrace,
    outcomes: &[legion_contracts::workflow_board::WorkflowBoardPlanOutcome],
) -> Result<()> {
    let known_tasks = identities(
        conn,
        &work.card_id,
        "SELECT task_id FROM workflow_board_tasks WHERE card_id=?1 ORDER BY task_id LIMIT 257",
    )?;
    let known_criteria = identities(
        conn,
        &work.card_id,
        "SELECT criterion_id FROM workflow_board_ac_evidence WHERE card_id=?1 ORDER BY criterion_id LIMIT 257",
    )?;
    if known_tasks.len() > 256 || known_criteria.len() > 256 {
        work.truncated = true;
        return Ok(());
    }
    let mut bytes = 0;
    for outcome in outcomes {
        let mut current = true;
        for task in &outcome.task_ids {
            if !known_tasks.contains(task) {
                gap(work, Gap::MissingOperativeTask, Some(task));
                current = false;
            }
        }
        for criterion in &outcome.criterion_ids {
            if !known_criteria.contains(criterion) {
                gap(work, Gap::MissingOperativeCriterion, Some(criterion));
                current = false;
            }
        }
        if current {
            if work.plan_outcome_refs.len() >= GROUP_LIMIT {
                work.truncated = true;
                continue;
            }
            let reference = ProductRequirementPlanOutcomeRef {
                outcome_id: outcome.id.clone(),
                criterion_ids: outcome.criterion_ids.clone(),
                task_ids: outcome.task_ids.clone(),
            };
            let size = serde_json::to_vec(&reference)?.len();
            if bytes + size > BYTE_LIMIT {
                work.truncated = true;
                continue;
            }
            bytes += size;
            work.plan_outcome_refs.push(reference);
        }
    }
    Ok(())
}

fn identities(conn: &Connection, card: &str, query: &str) -> Result<BTreeSet<String>> {
    let mut statement = conn.prepare_cached(query)?;
    Ok(statement
        .query_map([card], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}
