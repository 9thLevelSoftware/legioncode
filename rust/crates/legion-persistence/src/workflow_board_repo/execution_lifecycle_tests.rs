use super::*;
use crate::sqlite::SqliteStore;
use crate::workflow_board_repo::{CreateCardInput, create_card};
const NOW: &str = "2026-11-29T00:00:00Z";
type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;
fn seed(conn: &Connection, id: &str, criteria: bool) -> Result<(), WorkflowBoardRepoError> {
    create_card(
        conn,
        &CreateCardInput {
            card_id: id,
            revision_id: &format!("{id}-create"),
            project_id: "lifecycle-project",
            title: "Paused native stage",
            brief: "Keep stage-specific next action",
            intake_goal: Some("change"),
            brief_path: None,
            brief_digest: None,
            input_paths_json: None,
            source_type: "idea",
            assistance_mode: "direct",
            workspace_strategy_json: "{\"type\":\"root\"}",
            worktree_path: None,
            branch: None,
            model_selection_json: None,
            runtime_mode: None,
            interaction_mode: None,
            spec_json: if criteria {
                "{\"acceptanceCriteria\":[{\"id\":\"AC1\",\"text\":\"Native result\"}]}"
            } else {
                "{\"acceptanceCriteria\":[]}"
            },
            spec_digest: Some("sha256:spec"),
            wireframes_digest: None,
        },
        NOW,
    )?;
    Ok(())
}
fn cycle(
    conn: &Connection,
    id: &str,
    revision: i64,
) -> Result<CardExecutionDetail, WorkflowBoardRepoError> {
    let paused = pause_card(
        conn,
        &PauseCardInput {
            card_id: id,
            revision_id: &format!("{id}-pause-{revision}"),
            expected_revision: revision,
            reason: Some("Operator pause"),
        },
        NOW,
    )?;
    assert_eq!(
        paused.planning.card_detail.card.next_action.as_deref(),
        Some("resume_card")
    );
    resume_card(
        conn,
        &ResumeCardInput {
            card_id: id,
            revision_id: &format!("{id}-resume-{revision}"),
            expected_revision: revision + 1,
            note: None,
        },
        NOW,
    )
}
#[test]
fn empty_spec_resume_restores_authoring_instead_of_execution() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn, "empty-spec", false)?;
    let resumed = cycle(conn, "empty-spec", 1)?;
    let card = &resumed.planning.card_detail.card;
    assert_eq!(card.revision, 3);
    assert_eq!(card.stage, "spec");
    assert_eq!(card.status, "active");
    assert_eq!(card.next_action.as_deref(), Some("draft_spec"));
    assert_eq!(
        resumed.planning.card_detail.approvals,
        [] as [crate::workflow_board_repo::types::ApprovalRow; 0]
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&card.spec_json)?["acceptanceCriteria"],
        json!([])
    );
    Ok(())
}

fn approve_spec_for_plan(conn: &Connection, id: &str) -> Result<(), WorkflowBoardRepoError> {
    crate::workflow_board_repo::approve_spec(
        conn,
        &crate::workflow_board_repo::ApproveSpecInput {
            card_id: id,
            revision_id: &format!("{id}-approve-spec"),
            approval_id: &format!("{id}-spec-approval"),
            expected_revision: 1,
            expected_spec_digest: None,
            wireframes_digest: None,
            approved_by: "client",
        },
        NOW,
    )?;
    Ok(())
}
#[test]
fn resume_preserves_current_stage_authoring_and_unknown_blocked_status() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn, "plan", true)?;
    approve_spec_for_plan(conn, "plan")?;
    let plan = cycle(conn, "plan", 2)?;
    assert_eq!(plan.planning.card_detail.card.stage, "plan");
    assert_eq!(
        plan.planning.card_detail.card.next_action.as_deref(),
        Some("start_plan")
    );
    seed(conn, "authoring", false)?;
    conn.execute("UPDATE workflow_board_cards SET next_action='author_spec',status='blocked',blocker_reason='Current native decision still needs an answer' WHERE card_id='authoring'",[])?;
    let resumed = cycle(conn, "authoring", 1)?;
    let card = &resumed.planning.card_detail.card;
    assert_eq!(card.status, "blocked");
    assert_eq!(
        card.blocker_reason.as_deref(),
        Some("Current native decision still needs an answer")
    );
    assert_eq!(card.next_action.as_deref(), Some("author_spec"));
    assert_eq!(card.paused_from_status, None);
    seed(conn, "execute-recovery", true)?;
    conn.execute("UPDATE workflow_board_cards SET stage='execute',status='blocked',next_action='retry_stage',blocker_reason='Native stage needs an explicit retry' WHERE card_id='execute-recovery'",[])?;
    let resumed = cycle(conn, "execute-recovery", 1)?;
    assert_eq!(resumed.planning.card_detail.card.status, "blocked");
    assert_eq!(
        resumed.planning.card_detail.card.next_action.as_deref(),
        Some("retry_stage")
    );
    Ok(())
}
#[test]
fn legacy_out_of_stage_continue_hint_is_read_normalized_without_history_write() -> TestResult {
    use crate::workflow_board_repo::{get_card_detail, list_project_cards};
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn, "legacy-spec", false)?;
    seed(conn, "legacy-plan", true)?;
    approve_spec_for_plan(conn, "legacy-plan")?;
    conn.execute(
        "UPDATE workflow_board_cards SET next_action='continue_stage'",
        [],
    )?;
    let revisions_before: i64 =
        conn.query_row("SELECT COUNT(*) FROM workflow_board_revisions", [], |r| {
            r.get(0)
        })?;
    for (id, expected, revision) in [
        ("legacy-spec", "draft_spec", 1),
        ("legacy-plan", "start_plan", 2),
    ] {
        let detail = get_card_detail(conn, id)?;
        assert_eq!(detail.card.next_action.as_deref(), Some(expected));
        assert_eq!(detail.card.revision, revision);
        let summaries = list_project_cards(conn, "lifecycle-project")?;
        assert_eq!(
            summaries
                .iter()
                .find(|row| row.card_id == id)
                .and_then(|row| row.next_action.as_deref()),
            Some(expected)
        );
        let raw: String = conn.query_row(
            "SELECT next_action FROM workflow_board_cards WHERE card_id=?1",
            [id],
            |r| r.get(0),
        )?;
        assert_eq!(raw, "continue_stage");
    }
    let revisions_after: i64 =
        conn.query_row("SELECT COUNT(*) FROM workflow_board_revisions", [], |r| {
            r.get(0)
        })?;
    assert_eq!(revisions_after, revisions_before);
    Ok(())
}
