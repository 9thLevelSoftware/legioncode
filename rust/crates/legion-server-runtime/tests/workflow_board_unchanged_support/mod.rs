//! Confirms as a signed-in person that a task which edited no file needs no change.

use legion_contracts::workflow_board::{WorkflowBoardTaskStatus, WorkflowCardDetail};
use legion_orchestrator::Orchestrator;
use legion_persistence::auth_mutations::{IssueSessionInput, issue_scoped_session};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::json;

pub async fn confirm_unchanged_task(
    orch: &Orchestrator,
    board: &ProjectWorkflowBoardService,
    card_id: &str,
    task_id: &str,
) -> Result<WorkflowCardDetail, Box<dyn std::error::Error>> {
    let card = board.get_card_detail(&serde_json::from_value(json!({"cardId": card_id}))?)?;
    let task = card
        .task_executions
        .iter()
        .find(|task| task.task_id == task_id)
        .ok_or("task")?;
    assert_eq!(task.status, WorkflowBoardTaskStatus::Blocked);
    assert_eq!(task.no_changes, Some(true));
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        issue_scoped_session(
            &conn,
            IssueSessionInput::default()
                .with_subject("unchanged-reviewer")
                .with_scopes(["orchestration:operate"]),
        )?
    };
    let confirmed = board
        .retry_step_authenticated(
            &serde_json::from_value(json!({
                "cardId": card_id, "expectedRevision": card.summary.revision,
                "stepKind": "task", "targetId": task_id, "completeWithoutChanges": true,
            }))?,
            &human.subject,
            &human.session_id,
        )
        .await?;
    Ok(confirmed.card)
}
