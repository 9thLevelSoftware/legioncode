use super::WorkflowBoardRepoError;
use rusqlite::{Connection, OptionalExtension as _, params};

fn sql(source: rusqlite::Error) -> WorkflowBoardRepoError {
    WorkflowBoardRepoError::Sqlite {
        operation: "task_testing_order",
        source,
    }
}

pub fn record_start(
    conn: &Connection,
    stage: &str,
    card: &str,
    task: &str,
    capture: &str,
) -> Result<(), WorkflowBoardRepoError> {
    conn.execute("INSERT OR IGNORE INTO workflow_board_testing_order_starts(stage_run_id,card_id,task_id,capture_json) VALUES(?1,?2,?3,?4)", params![stage,card,task,capture]).map_err(sql)?;
    Ok(())
}

pub fn load_start(
    conn: &Connection,
    stage: &str,
    card: &str,
    task: &str,
) -> Result<Option<String>, WorkflowBoardRepoError> {
    conn.query_row("SELECT capture_json FROM workflow_board_testing_order_starts WHERE stage_run_id=?1 AND card_id=?2 AND task_id=?3",params![stage,card,task],|row|row.get(0)).optional().map_err(sql)
}

pub fn record_phase(
    conn: &Connection,
    receipt: &str,
    stage: &str,
    phase: &str,
    capture: &str,
) -> Result<(), WorkflowBoardRepoError> {
    conn.execute("INSERT INTO workflow_board_testing_order_checks(receipt_id,stage_run_id,phase,capture_json) VALUES(?1,?2,?3,?4)", params![receipt,stage,phase,capture]).map_err(sql)?;
    Ok(())
}

pub fn phase_captures(
    conn: &Connection,
    stage: &str,
    phase: &str,
) -> Result<Vec<String>, WorkflowBoardRepoError> {
    let mut statement = conn.prepare("SELECT c.capture_json FROM workflow_board_testing_order_checks c JOIN workflow_board_check_receipts r ON r.id=c.receipt_id JOIN workflow_board_check_source_captures s ON s.receipt_id=r.id AND s.capture_version=1 WHERE c.stage_run_id=?1 AND c.phase=?2 ORDER BY r.card_revision DESC,r.id DESC LIMIT 129").map_err(sql)?;
    statement
        .query_map(params![stage, phase], |row| row.get(0))
        .map_err(sql)?
        .collect::<Result<_, _>>()
        .map_err(sql)
}

pub fn current_receipt_matches(
    conn: &Connection,
    receipt: &str,
    source: &str,
    runner: &str,
) -> Result<bool, WorkflowBoardRepoError> {
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_check_receipts r JOIN workflow_board_cards card ON card.card_id=r.card_id JOIN workflow_board_planned_checks p ON p.card_id=r.card_id AND p.check_id=r.check_id AND p.last_receipt_id=r.id JOIN workflow_board_check_source_captures c ON c.receipt_id=r.id AND c.capture_version=1 WHERE r.id=?1 AND r.status='passed' AND p.status='passed' AND r.exit_code=0 AND r.argv_json=p.argv_json AND r.plan_digest=card.plan_digest AND r.spec_digest=card.spec_digest AND r.snapshot_digest=card.product_snapshot_digest AND p.product_snapshot_digest=card.product_snapshot_digest AND c.source_digest=?2 AND c.runner_digest=?3)",params![receipt,source,runner],|row|row.get(0)).map_err(sql)
}
