use std::collections::BTreeSet;

use legion_contracts::workflow_board::{WorkflowBoardRequestError as Error, WorkflowCardDetail};
use legion_persistence::workflow_board_repo::types::{ApprovalRow, CardRow, StageRunRow};
use legion_persistence::workflow_board_repo::types_m2::TaskContractRow;
use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde_json::{Value, json};

use crate::workflow_board_types::internal;

const MAX_ROWS: usize = 32;
const MAX_ROW_BYTES: usize = 16 * 1024;
const MAX_BYTES: usize = 64 * 1024;

pub(super) fn build(
    conn: &Connection,
    exec: &CardExecutionDetail,
    card: &WorkflowCardDetail,
    stage: &StageRunRow,
    approval: &ApprovalRow,
) -> Result<Value, Error> {
    let task = card.plan.as_ref().and_then(|plan| {
        plan.tasks
            .iter()
            .find(|task| Some(&task.task_id) == stage.task_id.as_ref())
    });
    let Some(task) = task else {
        return Ok(
            json!({"schemaVersion":1,"scope":"directApprovedTaskDependencies","stageRunId":stage.id,"planApprovalId":approval.id,"status":"contextGapRequiresRetrieval","unavailableReason":"approvedDispatchTaskUnavailable","items":[],"omittedCount":0,"omittedItemsDigest":null,"evidenceBoundary":"No approved dependency contract or successful completion evidence is inferred from legacy task labels."}),
        );
    };
    let links: BTreeSet<_> = task
        .depends_on
        .as_deref()
        .unwrap_or_default()
        .iter()
        .chain(task.blocked_by.as_deref().unwrap_or_default())
        .map(String::as_str)
        .collect();
    let current_basis = links.is_empty() || approved_basis_current(exec, approval);
    let mut budget = HandoffBudget::default();
    for id in links {
        let authored = card
            .plan
            .as_ref()
            .and_then(|plan| plan.tasks.iter().find(|task| task.task_id == id));
        let persisted = exec.planning.tasks.iter().find(|task| task.task_id == id);
        let completion = if current_basis {
            match (persisted, authored) {
                (Some(task), Some(_)) => {
                    completion(conn, &exec.planning.card_detail.card, task, approval)?
                }
                (None, _) => unavailable("dependencyTaskUnavailable"),
                (_, None) => unavailable("approvedDependencyContractUnavailable"),
            }
        } else {
            unavailable("approvedTaskDigestMismatch")
        };
        let item = json!({"taskId":id,"approvedContract":authored,"contractDigest":if current_basis { persisted.and_then(|task|task.contract_digest.as_deref()) } else { None },"taskStatus":persisted.map(|task|task.status.as_str()),"completion":completion});
        budget.push(item)?;
    }
    let HandoffBudget { items, omitted, .. } = budget;
    Ok(
        json!({"schemaVersion":1,"scope":"directApprovedTaskDependencies","stageRunId":stage.id,"planApprovalId":approval.id,"planApprovalRevision":approval.revision,"approvedPlanDigest":approval.plan_digest,"approvedTasksDigest":approval.tasks_digest,"items":items,"omittedCount":omitted.len(),"omittedItemsDigest":if omitted.is_empty(){None}else{Some(legion_workflows::sha256_prefixed(&serde_json::to_vec(&omitted).map_err(|error|internal(error.to_string()))?))},"status":if omitted.is_empty(){"complete"}else{"contextGapRequiresRetrieval"},"limits":{"maxRows":MAX_ROWS,"maxRowBytes":MAX_ROW_BYTES,"maxRetainedBytes":MAX_BYTES},"evidenceBoundary":"Native task settlement of the identified approved contract. To verify current outputs or accept a requirement, collect separate evidence."}),
    )
}

fn approved_basis_current(exec: &CardExecutionDetail, approval: &ApprovalRow) -> bool {
    approval.status == "valid" && exec.planning.card_detail.card.tasks_digest == approval.tasks_digest && approval.tasks_digest.as_deref().is_some_and(|expected|legion_persistence::workflow_board_repo::card_runtime_sync::task_contract_state_matches_digest(&exec.planning.tasks,expected))
}

#[derive(Default)]
struct HandoffBudget {
    items: Vec<Value>,
    omitted: Vec<String>,
    bytes: usize,
}
impl HandoffBudget {
    fn push(&mut self, item: Value) -> Result<(), Error> {
        let encoded = serde_json::to_vec(&item).map_err(|error| internal(error.to_string()))?;
        if self.items.len() >= MAX_ROWS
            || encoded.len() > MAX_ROW_BYTES
            || self.bytes + encoded.len() > MAX_BYTES
        {
            self.omitted
                .push(legion_workflows::sha256_prefixed(&encoded));
        } else {
            self.bytes += encoded.len();
            self.items.push(item);
        }
        Ok(())
    }
}

fn unavailable(reason: &str) -> Value {
    json!({"status":"unavailable","reason":reason,"witness":null})
}

struct CompletedStage {
    ended_at: Option<String>,
    attempt: i64,
    card_revision: i64,
}

fn completion(
    conn: &Connection,
    card: &CardRow,
    task: &TaskContractRow,
    approval: &ApprovalRow,
) -> Result<Value, Error> {
    if task.status != "completed" {
        return Ok(json!({"status":"notCompleted","taskStatus":task.status,"witness":null}));
    }
    let Some(id) = task.active_stage_run_id.as_deref() else {
        return Ok(unavailable("nativeAttemptNotRecorded"));
    };
    if task.contract_digest.is_none()
        || card.plan_digest != approval.plan_digest
        || card.spec_digest != approval.spec_digest
    {
        return Ok(unavailable("approvedContractIdentityUnavailable"));
    }
    let stage = conn.query_row("SELECT ended_at,attempt,card_revision FROM workflow_board_stage_runs WHERE id=?1 AND card_id=?2 AND task_id=?3 AND stage='execute' AND status='completed'",params![id,card.card_id,task.task_id],|row|Ok(CompletedStage{ended_at:row.get(0)?,attempt:row.get(1)?,card_revision:row.get(2)?})).optional().map_err(|error|internal(error.to_string()))?;
    let Some(stage) = stage else {
        return Ok(unavailable("exactCompletedNativeAttemptUnavailable"));
    };
    if stage.card_revision < approval.revision {
        return Ok(unavailable("differentApprovedPlan"));
    }
    let Some(ended) = stage
        .ended_at
        .as_deref()
        .filter(|ended| !ended.is_empty() && task.completed_at.as_deref() == Some(*ended))
    else {
        return Ok(unavailable("completionTimestampMismatch"));
    };
    let newer: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_stage_runs WHERE card_id=?1 AND task_id=?2 AND stage='execute' AND id<>?3 AND attempt>=?4)",params![card.card_id,task.task_id,id,stage.attempt],|row|row.get(0)).map_err(|error|internal(error.to_string()))?;
    if newer {
        return Ok(unavailable("newerOrAmbiguousNativeAttempt"));
    }
    let rows = revisions(conn, card, task, ended, stage.card_revision)?;
    let [row] = rows.as_slice() else {
        return Ok(unavailable("uniqueCompletionRevisionUnavailable"));
    };
    Ok(
        json!({"status":"nativeCompleted","witness":{"stageRunId":id,"attempt":stage.attempt,"completedAt":ended,"completionRevisionId":row.0,"completionRevision":row.1,"completionPayloadDigest":legion_workflows::sha256_prefixed(row.2.as_bytes()),"planApprovalId":approval.id,"contractDigest":task.contract_digest}}),
    )
}

fn revisions(
    conn: &Connection,
    card: &CardRow,
    task: &TaskContractRow,
    ended: &str,
    after: i64,
) -> Result<Vec<(String, i64, String)>, Error> {
    let mut statement=conn.prepare("SELECT id,revision,payload_json FROM workflow_board_revisions WHERE card_id=?1 AND stage='execute' AND kind='task_completed' AND created_at=?2 AND spec_digest IS ?3 AND plan_digest IS ?4 AND revision>?5 AND revision<=?6 AND length(CAST(payload_json AS BLOB))<=4096 AND CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.taskId') END=?7 AND CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.outcome') END='completed' AND CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.hasViolation') END=0 ORDER BY revision DESC LIMIT 2").map_err(|error|internal(error.to_string()))?;
    statement
        .query_map(
            params![
                card.card_id,
                ended,
                card.spec_digest,
                card.plan_digest,
                after,
                card.revision,
                task.task_id
            ],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|error| internal(error.to_string()))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| internal(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{Error, HandoffBudget, MAX_BYTES, MAX_ROW_BYTES, MAX_ROWS};
    use serde_json::json;
    #[test]
    fn dependency_context_retains_whole_rows_and_commits_bounded_omissions() -> Result<(), Error> {
        let mut budget = HandoffBudget::default();
        let large = json!({"approvedContract":{"behavior":"x".repeat(MAX_ROW_BYTES)}});
        let exact =
            json!({"taskId":"kept","approvedContract":{"expectedArtifacts":["exact-output"]}});
        budget.push(large.clone())?;
        budget.push(exact.clone())?;
        assert_eq!(budget.items, vec![exact]);
        assert_eq!(
            budget.omitted,
            vec![legion_workflows::sha256_prefixed(
                &serde_json::to_vec(&large)
                    .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?
            )]
        );
        let mut budget = HandoffBudget::default();
        for _ in 0..5 {
            budget.push(json!({"approvedContract":"x".repeat(MAX_ROW_BYTES-100)}))?;
        }
        assert_eq!(budget.items.len(), 4);
        assert_eq!(budget.omitted.len(), 1);
        assert!(budget.bytes <= MAX_BYTES);
        let mut budget = HandoffBudget::default();
        for id in 0..=MAX_ROWS {
            budget.push(json!({"taskId":id}))?;
        }
        assert_eq!(budget.items.len(), MAX_ROWS);
        assert_eq!(budget.omitted.len(), 1);
        Ok(())
    }
}
