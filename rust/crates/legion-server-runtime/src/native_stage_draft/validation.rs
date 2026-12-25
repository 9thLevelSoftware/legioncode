use legion_contracts::{
    permissions::EnvironmentScope,
    workflow_board::{
        WorkflowBoardStageDraftAuthorizationInput, WorkflowBoardStageDraftStage as Stage,
    },
};
use rusqlite::{Connection, params};
pub(super) fn denied() -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(
        "Native stage draft authorization is unavailable or no longer current".into(),
    )
}
pub(super) fn require_human(
    conn: &Connection,
    actor: &str,
    session: &str,
    now: i64,
) -> rusqlite::Result<()> {
    if !legion_persistence::auth_records::active_human_session_grants(
        conn,
        actor,
        session,
        EnvironmentScope::OrchestrationOperate,
        now,
    )
    .map_err(|_| denied())?
    {
        return Err(denied());
    }
    Ok(())
}
pub(super) fn require_scope(
    conn: &Connection,
    input: &WorkflowBoardStageDraftAuthorizationInput,
    revision: Option<u64>,
) -> rusqlite::Result<()> {
    let stage = match input.stage {
        Stage::Spec => "spec",
        Stage::Plan => "plan",
    };
    let exact:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_stage_runs run JOIN workflow_board_cards card ON card.card_id=run.card_id JOIN projection_projects project ON project.project_id=card.project_id JOIN orchestration_v2_projection_threads thread ON thread.thread_id=run.thread_id WHERE run.id=?1 AND run.thread_id=?2 AND card.card_id=?3 AND card.project_id=?4 AND thread.project_id=card.project_id AND thread.deleted_at IS NULL AND run.stage=?6 AND run.status='running' AND card.stage=?6 AND card.status='active' AND card.archived_at IS NULL AND project.deleted_at IS NULL AND (?5 IS NULL OR card.revision=?5) AND NOT EXISTS(SELECT 1 FROM workflow_board_stage_runs newer WHERE newer.card_id=card.card_id AND newer.stage=?6 AND newer.attempt>run.attempt))",params![input.stage_run_id,input.thread_id.as_str(),input.card_id.as_str(),input.project_id.as_str(),revision,stage],|r|r.get(0))?;
    if !exact || input.stage_run_id.trim().is_empty() || input.expected_revision == 0 {
        return Err(denied());
    }
    if input.stage == Stage::Plan {
        require_native_plan(conn, input)?;
    }
    Ok(())
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct SpecSubject {
    pub approval_id: String,
    pub digest: String,
    governance_digest: String,
}
pub(super) fn spec_subject(
    conn: &Connection,
    input: &WorkflowBoardStageDraftAuthorizationInput,
) -> rusqlite::Result<Option<SpecSubject>> {
    if input.stage == Stage::Spec {
        return if input.expected_spec_digest.is_none() {
            Ok(None)
        } else {
            Err(denied())
        };
    }
    let expected = input
        .expected_spec_digest
        .as_deref()
        .filter(|s| {
            s.starts_with("sha256:")
                && s.len() == 71
                && s[7..]
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
        .ok_or_else(denied)?;
    legion_persistence::workflow_board_repo::decision_graph::require_approved(
        conn,
        input.card_id.as_str(),
    )
    .map_err(|_| denied())?;
    legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::require_approved(
        conn,
        input.card_id.as_str(),
    )
    .map_err(|_| denied())?;
    let (approval_id,digest):(String,String)=conn.query_row("SELECT approval.id,card.spec_digest FROM workflow_board_cards card JOIN workflow_board_approvals approval ON approval.card_id=card.card_id AND approval.gate='spec' AND approval.status='valid' AND approval.artifact_digest=card.spec_digest WHERE card.card_id=?1 AND card.spec_digest=?2 ORDER BY approval.revision DESC,approval.id DESC LIMIT 1",params![input.card_id.as_str(),expected],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let governance=legion_persistence::workflow_board_repo::product_governance::current_product_governance_binding(conn,input.card_id.as_str()).map_err(|_|denied())?;
    let governance_digest =
        legion_workflows::sha256_prefixed(&serde_json::to_vec(&governance).map_err(|_| denied())?);
    Ok(Some(SpecSubject {
        approval_id,
        digest,
        governance_digest,
    }))
}
fn require_native_plan(
    conn: &Connection,
    input: &WorkflowBoardStageDraftAuthorizationInput,
) -> rusqlite::Result<()> {
    let exact:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_stage_runs stage JOIN orchestration_v2_projection_threads thread ON thread.thread_id=stage.thread_id JOIN workflow_runs workflow ON workflow.run_id=stage.workflow_run_id WHERE stage.id=?1 AND stage.thread_id=?2 AND workflow.workflow='workflowBoard.plan' AND workflow.idempotency_key=stage.stable_launch_key AND json_valid(thread.payload_json) AND json_extract(thread.payload_json,'$.createdBy')='system' AND json_extract(thread.payload_json,'$.creationSource')='server' AND json_extract(thread.payload_json,'$.workflowRun.runId')=workflow.run_id AND json_extract(thread.payload_json,'$.workflowRun.workflow')=workflow.workflow AND json_extract(thread.payload_json,'$.workflowRun.step')='plan' AND json_valid(workflow.input_json) AND json_extract(workflow.input_json,'$.cardId')=?3 AND json_extract(workflow.input_json,'$.projectId')=?4 AND json_extract(workflow.input_json,'$.stableLaunchKey')=stage.stable_launch_key)",params![input.stage_run_id,input.thread_id.as_str(),input.card_id.as_str(),input.project_id.as_str()],|r|r.get(0))?;
    if exact || drafted_in_chat(conn, input)? {
        Ok(())
    } else {
        Err(denied())
    }
}
/// A card created from a chat drafts its Plan in that chat, without a workflow run.
fn drafted_in_chat(
    conn: &Connection,
    input: &WorkflowBoardStageDraftAuthorizationInput,
) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM workflow_board_stage_runs stage
           JOIN workflow_board_chat_links link
             ON link.card_id = stage.card_id AND link.thread_id = stage.thread_id
           WHERE stage.id = ?1 AND stage.thread_id = ?2 AND stage.card_id = ?3
             AND stage.workflow_run_id IS NULL AND link.unlinked_at IS NULL)",
        params![
            input.stage_run_id,
            input.thread_id.as_str(),
            input.card_id.as_str()
        ],
        |row| row.get(0),
    )
}
