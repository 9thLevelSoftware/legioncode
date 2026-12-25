use crate::workflow_board_checks::sync_card_json_file;
use crate::{
    ProjectWorkflowBoardService,
    workflow_board_execute_admission::{
        checkout_has_active_writer_excluding_key, checkout_identity,
    },
    workflow_board_fs::{
        ensure_confined_card_dir, resolve_card_workspace_root, validate_safe_card_id,
    },
    workflow_board_locks::{acquire_card_lock, try_acquire_checkout_dispatch},
    workflow_board_snapshot::{
        capture_check_source_inputs, card_product_snapshot_digest, compute_product_snapshot_digest,
        reconcile_card_and_snapshot, reconcile_evidence_source_captures,
    },
    workflow_board_types::{db_lock_err, map_repo_err},
};
use legion_contracts::workflow_board::{
    WorkflowBoardGetReviewRemediationInput as GetInput,
    WorkflowBoardQualifyReviewFindingInput as QualifyInput,
    WorkflowBoardQualifyReviewFindingResult as Output, WorkflowBoardRequestError as Error,
    WorkflowBoardRequestErrorCode as Code, WorkflowBoardReviewRemediationSnapshot as Snapshot,
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal, review_remediation as remediation,
};
type Result<T> = std::result::Result<T, Error>;
fn conflict(message: &str) -> Error {
    Error::new(Code::ContractConflict, message)
}

impl ProjectWorkflowBoardService {
    pub async fn get_review_remediation(&self, input: &GetInput) -> Result<Snapshot> {
        let id = validate_safe_card_id(input.card_id.as_str())?;
        let _card = acquire_card_lock(self.orchestrator_ref(), id).await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        crate::workflow_board_cli_spec_mapping::require_mapping_project(
            &conn,
            id,
            Some(&input.project_id),
        )?;
        let card = repo::get_card_detail(&conn, id).map_err(map_repo_err)?.card;
        let root = resolve_card_workspace_root(&conn, &card)?;
        let now = crate::outbox_state::utc_now_iso();
        reconcile_card_and_snapshot(&conn, id, &root, &now)?;
        reconcile_evidence_source_captures(&conn, id, &root, &now, &|project| {
            self.notify_project(project);
        })?;
        if crate::workflow_board_cli_source_guard::require_current(&conn, id, &root).is_err() {
            remediation::invalidate_source(&conn, id, None).map_err(map_repo_err)?;
        }
        let source = if let Ok(source) = capture_check_source_inputs(&root) {
            source
        } else {
            remediation::invalidate_source(&conn, id, None).map_err(map_repo_err)?;
            String::new()
        };
        let card = repo::get_card_detail(&conn, id).map_err(map_repo_err)?.card;
        remediation::snapshot(
            &conn,
            &card,
            &source,
            &card_product_snapshot_digest(&conn, id, &root)?,
        )
        .map_err(map_repo_err)
    }
    pub async fn qualify_review_finding(
        &self,
        input: &QualifyInput,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Output> {
        let id = validate_safe_card_id(input.card_id.as_str())?;
        let _card = acquire_card_lock(self.orchestrator_ref(), id).await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        crate::workflow_board_cli_spec_mapping::require_mapping_project(
            &conn,
            id,
            Some(&input.project_id),
        )?;
        let card = repo::get_card_detail(&conn, id).map_err(map_repo_err)?.card;
        let root = resolve_card_workspace_root(&conn, &card)?;
        let checkout = root
            .to_str()
            .and_then(checkout_identity)
            .ok_or_else(|| conflict("Physical remediation checkout is unavailable"))?;
        let _checkout = try_acquire_checkout_dispatch(self.orchestrator_ref(), &checkout)
            .map_err(|()| conflict("Remediation checkout admission is busy"))?;
        if checkout_has_active_writer_excluding_key(&conn, &checkout, None)
            .map_err(|e| conflict(&e.message))?
        {
            return Err(conflict(
                "A native writer still owns the remediation checkout; settle it before qualifying evidence",
            ));
        }
        let now = crate::outbox_state::utc_now_iso();
        reconcile_card_and_snapshot(&conn, id, &root, &now)?;
        reconcile_evidence_source_captures(&conn, id, &root, &now, &|project| {
            self.notify_project(project);
        })?;
        let source = capture_check_source_inputs(&root)?;
        let snapshot = compute_product_snapshot_digest(&root);
        let result = crate::workflow_board_cli_source_guard::with_current(
            &conn,
            id,
            &root,
            |tx| {
                let result = remediation::qualify(
                    tx,
                    input,
                    actor,
                    &source,
                    &snapshot,
                    crate::http_auth::now_unix_ms(),
                    &now,
                )
                .map_err(map_repo_err)?;
                if capture_check_source_inputs(&root)? != source
                    || compute_product_snapshot_digest(&root) != snapshot
                {
                    return Err(conflict(
                        "Remediation source changed during qualification; no confirmation was committed",
                    ));
                }
                Ok(result)
            },
        )?;
        let card = repo::get_card_detail(&conn, id).map_err(map_repo_err)?.card;
        sync_card_json_file(&ensure_confined_card_dir(&root, id)?, &card)?;
        self.notify_project(&card.project_id);
        Ok(result)
    }
}
