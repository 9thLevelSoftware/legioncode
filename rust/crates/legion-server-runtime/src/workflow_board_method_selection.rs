use legion_contracts::workflow_board::{
    SelectAcceptanceMethodInput, SelectAcceptanceMethodResult, WorkflowBoardRequestError,
};
use legion_persistence::workflow_board_repo::{get_card_planning_detail, method_catalog};
use legion_workflows::sha256_prefixed;

use crate::ProjectWorkflowBoardService;
use crate::workflow_board_fs::{ensure_confined_card_dir, resolve_card_workspace_root};
use crate::workflow_board_hydration_m3::load_hydrated_card_detail;
use crate::workflow_board_journal::{JournaledWriteSpec, execute_journaled_writes};
use crate::workflow_board_render::{parse_stored_spec_fields, render_card_json};
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

impl ProjectWorkflowBoardService {
    pub async fn select_acceptance_method_authenticated(
        &self,
        input: &SelectAcceptanceMethodInput,
        actor: &str,
        session: &str,
    ) -> Result<SelectAcceptanceMethodResult, WorkflowBoardRequestError> {
        let card_id = input.card_id.as_str();
        let _card =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card_id).await;
        let now = crate::outbox_state::utc_now_iso();
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        crate::workflow_board_approvals::require_approval_session(&conn, actor, Some(session))?;
        if let Some(selection) =
            method_catalog::replay(&conn, input, actor, session).map_err(map_repo_err)?
        {
            let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
            let root = resolve_card_workspace_root(&conn, &planning.card_detail.card)?;
            return Ok(SelectAcceptanceMethodResult {
                selection,
                card: load_hydrated_card_detail(&conn, &root, card_id)?,
            });
        }
        crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card_id, &now)?;
        let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
        crate::workflow_board_types::check_revision(
            card_id,
            planning.card_detail.card.revision,
            input.expected_revision,
        )?;
        let root = resolve_card_workspace_root(&conn, &planning.card_detail.card)?;
        if crate::workflow_board_immutable_route::reconcile(&conn, card_id, &root, &now)? {
            let current = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
            crate::workflow_board_types::check_revision(
                card_id,
                current.card_detail.card.revision,
                input.expected_revision,
            )?;
        }
        let card_dir = ensure_confined_card_dir(&root, card_id)?;
        let mut next = planning.card_detail.card.clone();
        next.revision += 1;
        next.updated_at.clone_from(&now);
        let bytes =
            render_card_json(&next, &parse_stored_spec_fields(&next.spec_json))?.into_bytes();
        let write = JournaledWriteSpec {
            key: "card.json".into(),
            expected_digest: sha256_prefixed(&bytes),
            bytes,
            revision: Some(next.revision),
        };
        let selection =
            execute_journaled_writes(&conn, card_id, &card_dir, &[write], &now, |tx| {
                crate::workflow_board_approvals::require_approval_session(
                    tx,
                    actor,
                    Some(session),
                )?;
                method_catalog::select(tx, input, actor, session, &now).map_err(map_repo_err)
            })?;
        let card = load_hydrated_card_detail(&conn, &root, card_id)?;
        if card.summary.revision != selection.card_revision {
            return Err(internal("Method selection revision did not persist"));
        }
        self.notify_project_change(&planning.card_detail.card.project_id);
        Ok(SelectAcceptanceMethodResult { selection, card })
    }
}
