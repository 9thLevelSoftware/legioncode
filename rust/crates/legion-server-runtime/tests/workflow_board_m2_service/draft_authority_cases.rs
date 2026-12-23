use super::*;
use legion_contracts::workflow_board::{
    WorkflowBoardStageDraftAuthorizationInput, WorkflowBoardStageDraftAuthorizationStatus as Status,
};
use legion_persistence::auth_mutations::{IssueSessionInput, issue_scoped_session};
use legion_persistence::paths::ServerDerivedPaths;
use legion_server_runtime::ManagedSpecMcp;

#[tokio::test]
async fn a_persons_codex_spec_start_authorizes_its_first_turn_only() -> TestResult {
    let (tmp, orch, board, _root) = setup_m2_board()?;
    fs::write(
        ServerDerivedPaths::derive(tmp.path(), false, true).settings_path,
        serde_json::to_vec(&serde_json::json!({"providerInstances":{
            "mock-codex":{"driver":"codex","config":{"binaryPath":"git"}}}}))?,
    )?;
    let broker = ManagedSpecMcp::for_listener("127.0.0.1:34567".parse()?).ok_or("broker")?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        issue_scoped_session(
            &conn,
            IssueSessionInput::default()
                .with_subject("owner")
                .with_scopes(["orchestration:operate"]),
        )?
    };
    let runs = || -> Result<i64, Box<dyn std::error::Error>> {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        Ok(conn.query_row(
            "SELECT count(*) FROM orchestration_v2_projection_runs",
            [],
            |row| row.get(0),
        )?)
    };
    for (actor, expected) in [
        ("thread:agent", Status::Unavailable),
        ("owner", Status::Authorized),
    ] {
        let card = board.create_card(&serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1", "title": actor, "wireframesEnabled": false,
            "modelSelection": {"instanceId": "mock-codex", "model": "model"},
        }))?)?;
        let started = board
            .start_stage_authenticated(
                &serde_json::from_value(serde_json::json!({
                    "cardId": card.summary.card_id, "stage": "spec", "runtimeMode": "approval-required",
                    "expectedRevision": card.summary.revision,
                }))?,
                actor,
                &human.session_id,
                &broker,
            )
            .await?;
        let scope: WorkflowBoardStageDraftAuthorizationInput =
            serde_json::from_value(serde_json::json!({
                "projectId": "proj-board-1", "cardId": started.card_id,
                "stageRunId": started.stage_run_id, "threadId": started.thread_id,
                "expectedRevision": started.revision,
            }))?;
        let shown = board
            .get_stage_draft_authorization(&scope, "owner", &human.session_id, &broker)
            .await?;
        assert_eq!(shown.status, expected, "{actor}");

        let before = runs()?;
        {
            let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
            conn.execute(
                "UPDATE orchestration_v2_projection_runs SET status='completed' WHERE thread_id=?1",
                [started.thread_id.as_str()],
            )?;
        }
        let granted = board
            .authorize_stage_draft(&scope, "owner", &human.session_id, &broker)
            .await?;
        assert_eq!(granted.status, Status::Authorized);
        assert_eq!(
            runs()?,
            before + 1,
            "authorizing an idle thread starts its turn"
        );
    }
    Ok(())
}
