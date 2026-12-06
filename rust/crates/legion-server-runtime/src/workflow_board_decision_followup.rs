use legion_contracts::workflow_board::{
    WorkflowBoardExploreStepResult, WorkflowBoardRecordDecisionFollowupInput,
    WorkflowBoardRequestError,
};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_persistence::workflow_board_repo::{decision_followup, get_card_planning_detail};

use crate::ProjectWorkflowBoardService;
use crate::outbox_state::utc_now_iso;
use crate::workflow_board_explore_challenge::render_next_card_json_write;
use crate::workflow_board_fs::{
    ensure_confined_card_dir, enumerate_artifact_keys, resolve_card_workspace_root,
    validate_safe_card_id,
};
use crate::workflow_board_hydration_m2::to_card_detail_from_planning;
use crate::workflow_board_journal::execute_journaled_writes;
use crate::workflow_board_locks::acquire_card_lock;
use crate::workflow_board_recovery::reconcile_card_external_edits;
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

impl ProjectWorkflowBoardService {
    pub async fn record_decision_followup(
        &self,
        input: &WorkflowBoardRecordDecisionFollowupInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<WorkflowBoardExploreStepResult, WorkflowBoardRequestError> {
        let orchestrator = self.orchestrator_ref();
        let card_id = validate_safe_card_id(input.card_id.as_str())?;
        let _card_guard = acquire_card_lock(orchestrator, card_id).await;
        let now = utc_now_iso();
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        decision_followup::preflight(&conn, input, actor, &now).map_err(map_repo_err)?;
        let reconciled = reconcile_card_external_edits(&conn, card_id, &now)?;
        let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
        if reconciled {
            self.notify_project_change(&planning.card_detail.card.project_id);
        }
        decision_followup::preflight(&conn, input, actor, &now).map_err(map_repo_err)?;
        let root = resolve_card_workspace_root(&conn, &planning.card_detail.card)?;
        let directory = ensure_confined_card_dir(&root, card_id)?;
        let writes = render_next_card_json_write(&planning, &now, |_| {})?;
        let revision_id = format!("rev-{}", uuid::Uuid::new_v4().simple());
        let updated = execute_journaled_writes(&conn, card_id, &directory, &writes, &now, |tx| {
            decision_followup::record(tx, input, actor, &revision_id, &now)
                .map_err(map_repo_err)?;
            get_card_planning_detail(tx, card_id).map_err(map_repo_err)
        })?;
        self.notify_project_change(&updated.card_detail.card.project_id);
        let detail =
            to_card_detail_from_planning(&updated, enumerate_artifact_keys(&root, card_id))?;
        let exploration = detail
            .exploration
            .clone()
            .ok_or_else(|| internal("Decision exploration projection is unavailable"))?;
        Ok(WorkflowBoardExploreStepResult {
            card_id: detail.summary.card_id.clone(),
            revision: detail.summary.revision,
            round_index: exploration.round_index,
            pending_round_prompt: exploration.pending_round_prompt,
            paused: exploration.paused,
            decisions: exploration.decisions.clone(),
            exploration,
            card: detail,
        })
    }
}
