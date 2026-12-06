//! Native receipt bindings for the runner's bounded mutable source inventory.

use rusqlite::{Connection, params};
use uuid::Uuid;

use super::cards::load_card_row;
use super::execution_checks::record_check_receipt;
use super::execution_queries::get_card_execution_detail;
use super::invalidation::{
    RevisionWrite, insert_revision_ledger_with_actor, stale_approvals_for_gates,
};
use super::review_source_captures::reconcile_review_source_captures;
use super::types_m3::{CardExecutionDetail, RecordCheckReceiptInput};
use super::{WorkflowBoardRepoError, WriteTx, require_non_empty};

pub struct TaskCheckCapture {
    pub check_id: String,
    pub source_digest: Option<String>,
    pub runner_digest: Option<String>,
}

/// Finds approved planned checks matching task argv and their eligible runner capture, if any.
pub fn current_task_check_sources(
    conn: &Connection,
    card_id: &str,
    argv_json: &str,
    snapshot: &str,
) -> Result<Vec<TaskCheckCapture>, WorkflowBoardRepoError> {
    let mut query = conn
        .prepare_cached(
            "SELECT planned.check_id, captured.source_digest, captured.runner_digest
         FROM workflow_board_planned_checks planned
         JOIN workflow_board_cards card ON card.card_id = planned.card_id
         LEFT JOIN workflow_board_check_receipts receipt ON receipt.id = planned.last_receipt_id
             AND receipt.card_id = planned.card_id AND receipt.check_id = planned.check_id
             AND planned.status = 'passed' AND receipt.status = 'passed' AND receipt.exit_code = 0
             AND planned.product_snapshot_digest = ?3 AND receipt.snapshot_digest = ?3
             AND receipt.argv_json = planned.argv_json AND receipt.spec_digest = card.spec_digest
             AND receipt.plan_digest = card.plan_digest AND receipt.invalidated_at IS NULL
         LEFT JOIN workflow_board_check_source_captures captured ON captured.receipt_id = receipt.id
             AND captured.capture_version = 1
         WHERE planned.card_id = ?1 AND planned.argv_json = ?2
         ORDER BY planned.check_id",
        )
        .map_err(sql_error("prepare_task_check_sources"))?;
    query
        .query_map(params![card_id, argv_json, snapshot], |row| {
            Ok(TaskCheckCapture {
                check_id: row.get(0)?,
                source_digest: row.get(1)?,
                runner_digest: row.get(2)?,
            })
        })
        .map_err(sql_error("query_task_check_sources"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error("collect_task_check_sources"))
}

pub struct CheckRunnerCapture {
    pub check_id: String,
    pub argv_json: String,
    pub runner_digest: String,
}

pub fn current_check_runner_captures(
    conn: &Connection,
    card_id: &str,
) -> Result<Vec<CheckRunnerCapture>, WorkflowBoardRepoError> {
    let mut query = conn.prepare_cached(
        "SELECT p.check_id, r.argv_json, c.runner_digest
         FROM workflow_board_planned_checks p
         JOIN workflow_board_check_receipts r ON r.id=p.last_receipt_id AND r.card_id=p.card_id AND r.check_id=p.check_id
         JOIN workflow_board_check_source_captures c ON c.receipt_id=r.id
         WHERE p.card_id=?1 AND p.status IN ('passed','failed') AND r.status IN ('passed','failed')
           AND c.runner_digest IS NOT NULL",
    ).map_err(sql_error("prepare_check_runner_captures"))?;
    query
        .query_map([card_id], |row| {
            Ok(CheckRunnerCapture {
                check_id: row.get(0)?,
                argv_json: row.get(1)?,
                runner_digest: row.get(2)?,
            })
        })
        .map_err(sql_error("query_check_runner_captures"))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(sql_error("collect_check_runner_captures"))
}

pub fn stale_check_runner_captures(
    conn: &Connection,
    card_id: &str,
    check_ids: &[String],
    now: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    if check_ids.is_empty() {
        return Ok(false);
    }
    let tx = WriteTx::begin(conn)?;
    let reason = "check_runner_identity_changed";
    for check in check_ids {
        for sql in [
            "UPDATE workflow_board_planned_checks SET status='stale', stale_reason=?3, updated_at=?4
             WHERE card_id=?1 AND check_id=?2 AND status IN ('passed','failed')",
            "UPDATE workflow_board_check_receipts SET status='stale', stale_reason=?3, updated_at=?4, invalidated_at=?4
             WHERE card_id=?1 AND check_id=?2 AND status IN ('passed','failed')",
            "UPDATE workflow_board_ac_evidence SET status='stale', stale_reason=?3, updated_at=?4
             WHERE card_id=?1 AND status IN ('pass','fail','not_applicable') AND method='automated'
               AND EXISTS(SELECT 1 FROM json_each(check_ids_json) WHERE value=?2)",
        ] {
            conn.execute(sql, params![card_id, check, reason, now])
                .map_err(sql_error("stale_check_runner_capture"))?;
        }
    }
    stale_approvals_for_gates(conn, card_id, &["delivery"], reason, now)?;
    record_evidence_stale(
        conn,
        card_id,
        "Executable-bound check evidence requires revalidation",
        now,
    )?;
    tx.commit()?;
    Ok(true)
}

pub fn has_current_source_captures(
    conn: &Connection,
    card_id: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    conn.query_row(
        "SELECT EXISTS (
            SELECT 1 FROM workflow_board_check_source_captures c
            JOIN workflow_board_check_receipts r ON r.id = c.receipt_id
            JOIN workflow_board_planned_checks p ON p.last_receipt_id = r.id
              AND p.card_id = r.card_id AND p.check_id = r.check_id
            WHERE r.card_id = ?1 AND r.status IN ('passed', 'failed')
              AND p.status IN ('passed', 'failed')
        )",
        [card_id],
        |row| row.get(0),
    )
    .map_err(sql_error("has_current_source_captures"))
}

/// Stales source-bound evidence and advances the card revision so old acceptance inputs cannot replay.
pub fn reconcile_workflow_source_captures(
    conn: &Connection,
    card_id: &str,
    current_digest: Option<&str>,
    now: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    let (check_reason, review_reason) = if current_digest.is_some() {
        (
            "check_source_inputs_changed",
            "Review source changed or launch capture missing; rerun Review on current source",
        )
    } else {
        (
            "check_source_capture_unavailable",
            "Review source capture unavailable; rerun Review on current source",
        )
    };
    let tx = WriteTx::begin(conn)?;
    let checks_changed =
        reconcile_source_captures(conn, card_id, current_digest, check_reason, now)?;
    let review_changed =
        reconcile_review_source_captures(conn, card_id, current_digest, review_reason, now)?;
    let changed = checks_changed || review_changed;
    if changed {
        record_evidence_stale(
            conn,
            card_id,
            "Source-bound evidence requires revalidation",
            now,
        )?;
    }
    tx.commit()?;
    Ok(changed)
}

fn record_evidence_stale(
    conn: &Connection,
    card_id: &str,
    summary: &str,
    now: &str,
) -> Result<(), WorkflowBoardRepoError> {
    let card = load_card_row(conn, card_id)?;
    let revision = card.revision + 1;
    conn.execute(
        "UPDATE workflow_board_cards SET revision = ?2, updated_at = ?3 WHERE card_id = ?1",
        params![card_id, revision, now],
    )
    .map_err(sql_error("update_source_evidence_revision"))?;
    insert_revision_ledger_with_actor(
        conn,
        &RevisionWrite {
            revision_id: &format!("rev-{}", Uuid::new_v4().simple()),
            card_id,
            revision,
            stage: &card.stage,
            kind: "source_evidence_stale",
            summary,
            spec_digest: card.spec_digest.as_deref(),
            plan_digest: card.plan_digest.as_deref(),
            payload_json: "{}",
            now,
        },
        "system",
    )?;
    Ok(())
}

/// Invalidates evaluated evidence when a current runner capture has changed or is unavailable.
pub fn reconcile_source_captures(
    conn: &Connection,
    card_id: &str,
    current_digest: Option<&str>,
    reason: &str,
    now: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    let tx = WriteTx::begin(conn)?;
    let mismatched = conn
        .query_row(
            "SELECT EXISTS (
            SELECT 1 FROM workflow_board_check_source_captures c
            JOIN workflow_board_check_receipts r ON r.id = c.receipt_id
            JOIN workflow_board_planned_checks p ON p.last_receipt_id = r.id
              AND p.card_id = r.card_id AND p.check_id = r.check_id
            WHERE r.card_id = ?1 AND r.status IN ('passed', 'failed')
              AND p.status IN ('passed', 'failed')
              AND (?2 IS NULL OR c.capture_version != 1 OR c.source_digest != ?2)
        )",
            params![card_id, current_digest],
            |row| row.get::<_, bool>(0),
        )
        .map_err(sql_error("find_changed_source_captures"))?;
    if mismatched {
        stale_source_evidence(conn, card_id, reason, now)?;
    }
    tx.commit()?;
    Ok(mismatched)
}

/// Records runner result and source binding atomically, preserving the older receipt API.
pub fn record_source_bound_check_receipt(
    conn: &Connection,
    input: &RecordCheckReceiptInput<'_>,
    source_digest: &str,
    runner_digest: Option<&str>,
    stdout_digest: Option<&str>,
    now: &str,
) -> Result<CardExecutionDetail, WorkflowBoardRepoError> {
    let source_digest = require_non_empty(source_digest, "source_digest")?;
    let tx = WriteTx::begin(conn)?;
    reconcile_source_captures(
        conn,
        input.card_id,
        Some(source_digest),
        "check_source_inputs_changed",
        now,
    )?;
    record_check_receipt(conn, input, now)?;
    conn.execute(
        "INSERT INTO workflow_board_check_source_captures
            (receipt_id, capture_version, source_digest, boundary, captured_at, runner_digest, stdout_digest)
         VALUES (?1, 1, ?2, 'tracked-nonignored-or-bounded-source', ?3, ?4, ?5)",
        params![input.receipt_id, source_digest, now, runner_digest, stdout_digest],
    )
    .map_err(sql_error("record_check_source_capture"))?;
    super::execution_check_sync::sync_automated_ac_evidence(
        conn,
        input.card_id,
        input.snapshot_digest,
        now,
    )?;
    let detail = get_card_execution_detail(conn, input.card_id)?;
    tx.commit()?;
    Ok(detail)
}

fn stale_source_evidence(
    conn: &Connection,
    card_id: &str,
    reason: &str,
    now: &str,
) -> Result<(), WorkflowBoardRepoError> {
    for sql in [
        "UPDATE workflow_board_planned_checks SET status = 'stale', stale_reason = ?2, updated_at = ?3
         WHERE card_id = ?1 AND status IN ('passed', 'failed')",
        "UPDATE workflow_board_check_receipts SET status = 'stale', stale_reason = ?2, updated_at = ?3, invalidated_at = ?3
         WHERE card_id = ?1 AND status IN ('passed', 'failed')",
        "UPDATE workflow_board_ac_evidence SET status = 'stale', stale_reason = ?2, updated_at = ?3
         WHERE card_id = ?1 AND status IN ('pass', 'fail', 'not_applicable')",
        "UPDATE workflow_board_review_runs SET status = 'stale', verdict = 'stale', stale_reason = ?2, updated_at = ?3
         WHERE card_id = ?1 AND status IN ('pending', 'running', 'completed', 'failed')",
    ] {
        conn.execute(sql, params![card_id, reason, now]).map_err(sql_error("stale_source_evidence"))?;
    }
    stale_approvals_for_gates(conn, card_id, &["delivery"], reason, now)?;
    Ok(())
}

fn sql_error(operation: &'static str) -> impl FnOnce(rusqlite::Error) -> WorkflowBoardRepoError {
    move |source| WorkflowBoardRepoError::Sqlite { operation, source }
}
