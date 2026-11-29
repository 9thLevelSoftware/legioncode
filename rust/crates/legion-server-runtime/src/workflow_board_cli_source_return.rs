use super::{ProjectWorkflowBoardService, conflict, require_native_spec, source_root};
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};
use legion_contracts::workflow_board::{
    WorkflowBoardCliSourceReturnReceipt as Receipt, WorkflowBoardCliSourceReturnSubject as Subject,
    WorkflowBoardPreviewCliTitleReconciliationInput as Query, WorkflowBoardRequestError as Error,
    WorkflowBoardReturnCliSourceForRevisionInput as Input,
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
use rusqlite::Connection;
use std::path::Path;
#[path = "workflow_board_cli_source_return_commit.rs"]
mod commit;
pub(super) fn require_idle(conn: &Connection, project: &str, checkout: &str) -> Result<(), Error> {
    if crate::workflow_board_execute_admission::checkout_has_active_writer(conn, checkout)? {
        return Err(conflict(
            "Source return is blocked by active or unresolved checkout work",
        ));
    }
    let busy:bool=conn.query_row("SELECT EXISTS(
    SELECT 1 FROM workflow_board_stage_runs s JOIN workflow_board_cards c ON c.card_id=s.card_id WHERE c.project_id=?1 AND s.status IN ('pending','launching','running','paused')
    UNION ALL SELECT 1 FROM orchestration_v2_projection_runs r JOIN orchestration_v2_projection_threads t ON t.thread_id=r.thread_id WHERE t.project_id=?1 AND r.status IN ('queued','preparing','starting','running','waiting','interrupted')
    UNION ALL SELECT 1 FROM orchestration_v2_effect_outbox e JOIN orchestration_v2_projection_threads t ON t.thread_id=e.thread_id WHERE t.project_id=?1 AND e.effect_type IN ('provider-turn.start','provider-turn.restart') AND e.status IN ('pending','running')
    UNION ALL SELECT 1 FROM workflow_board_external_actions a JOIN workflow_board_cards c ON c.card_id=a.card_id WHERE c.project_id=?1 AND a.status IN ('in_progress','interrupted'))",[project],|r|r.get(0)).map_err(|error|internal(error.to_string()))?;
    if busy {
        return Err(conflict(
            "Source return requires ended workers and reconciled external actions",
        ));
    }
    Ok(())
}
fn verify_capture(
    conn: &Connection,
    root: &Path,
    subject: &Subject,
    claim: Option<&crate::workflow_board_cli_locks::CliSourceClaim>,
) -> Result<(), Error> {
    let card = repo::get_card_detail(conn, subject.card_id.as_str())
        .map_err(map_repo_err)?
        .card;
    require_native_spec(root, &card)?;
    let import = repo::get_cli_import_by_card(conn, subject.card_id.as_str())
        .map_err(map_repo_err)?
        .ok_or_else(|| conflict("CLI origin missing"))?;
    if let Some(claim) = claim {
        claim.verify_commit(&import.source_cli_dir)?;
    }
    let current = super::scan(root, &import, claim)?;
    let capture = &subject.source_capture;
    if current.source_digest != capture.source_digest
        || current.source_input_manifest.capture_version != capture.capture_version
        || current.source_input_manifest.file_count != capture.file_count
        || current.source_input_manifest.omitted_file_count != 0
        || legion_workflows::sha256_prefixed(
            &serde_json::to_vec(&current.source_input_manifest)
                .map_err(|_| internal("Cannot encode source capture"))?,
        ) != capture.manifest_digest
    {
        return Err(conflict("Reviewed CLI source changed before return"));
    }
    let checkout = crate::workflow_board_execute_admission::checkout_identity(
        root.to_str()
            .ok_or_else(|| conflict("Checkout encoding unsupported"))?,
    )
    .ok_or_else(|| conflict("Checkout identity unavailable"))?;
    require_idle(conn, subject.project_id.as_str(), &checkout)
}
fn snapshot(
    conn: &Connection,
    input: &Query,
    claim: Option<&crate::workflow_board_cli_locks::CliSourceClaim>,
) -> Result<Subject, Error> {
    let card = repo::get_card_detail(conn, input.card_id.as_str())
        .map_err(map_repo_err)?
        .card;
    if card.project_id != input.project_id.as_str()
        || card.archived_at.is_some()
        || card.status != "active"
        || !matches!(card.stage.as_str(), "plan" | "execute" | "ship")
    {
        return Err(conflict(
            "Source return requires the active reviewed card in a later stage",
        ));
    }
    let root = source_root(conn, input.project_id.as_str())?;
    if crate::workflow_board_fs::resolve_card_workspace_root(conn, &card)?
        .canonicalize()
        .ok()
        != root.canonicalize().ok()
        || root.canonicalize().is_err()
    {
        return Err(conflict("Source return requires original shared checkout"));
    }
    let genesis = repo::cli_source_revision::genesis_review(conn, card.card_id.as_str())
        .map_err(map_repo_err)?;
    let basis = repo::cli_source_revision::current_basis(conn, &card.card_id)
        .map_err(map_repo_err)?
        .ok_or_else(|| conflict("Reviewed source basis missing"))?;
    let mut subject = Subject {
        schema_version: 1,
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        expected_revision: u64::try_from(card.revision)
            .map_err(|_| conflict("Invalid revision"))?,
        expected_spec_digest: card
            .spec_digest
            .ok_or_else(|| conflict("Spec digest missing"))?,
        expected_source_epoch: repo::cli_source_revision::current_ref(conn, &card.card_id)
            .map_err(map_repo_err)?
            .ok_or_else(|| conflict("Reviewed epoch missing"))?,
        genesis_review_command_id: genesis.input.command_id,
        source_capture: basis.source_capture,
        native_title: card.title,
        subject_digest: String::new(),
    };
    subject.subject_digest =
        repo::cli_source_return::subject_digest(&subject).map_err(map_repo_err)?;
    repo::cli_source_return::require_subject(conn, &subject).map_err(map_repo_err)?;
    verify_capture(conn, &root, &subject, claim)?;
    Ok(subject)
}
impl ProjectWorkflowBoardService {
    pub fn cli_source_return_history(
        &self,
        input: &Query,
    ) -> Result<legion_contracts::workflow_board::WorkflowBoardCliSourceReturnHistory, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let card = repo::get_card_detail(&conn, input.card_id.as_str())
            .map_err(map_repo_err)?
            .card;
        if card.project_id != input.project_id.as_str() {
            return Err(conflict("Source return history project mismatch"));
        }
        repo::cli_source_return::history(&conn, input.card_id.as_str()).map_err(map_repo_err)
    }

    pub fn preview_cli_source_return(&self, input: &Query) -> Result<Subject, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        snapshot(&conn, input, None)
    }
    pub async fn return_cli_source_for_revision(
        &self,
        input: &Input,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        let card = crate::workflow_board_fs::validate_safe_card_id(input.subject.card_id.as_str())?;
        let _card =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card).await;
        let (root, checkout) = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            repo::cli_source_reconciliation::require_authority(
                &conn,
                actor,
                &crate::outbox_state::utc_now_iso(),
            )
            .map_err(map_repo_err)?;
            let current = repo::get_card_detail(&conn, card)
                .map_err(map_repo_err)?
                .card;
            if current.project_id != input.subject.project_id.as_str()
                || current.archived_at.is_some()
                || current.status != "active"
            {
                return Err(conflict("Source return project/card is inactive"));
            }
            let root = source_root(&conn, input.subject.project_id.as_str())?;
            if let Some(receipt) =
                repo::cli_source_return::replay(&conn, input, actor).map_err(map_repo_err)?
            {
                verify_capture(&conn, &root, &input.subject, None)?;
                return Ok(receipt);
            }
            repo::cli_source_return::require_new_epoch_identity(&conn, &input.command_id)
                .map_err(map_repo_err)?;
            if snapshot(
                &conn,
                &Query {
                    project_id: input.subject.project_id.clone(),
                    card_id: input.subject.card_id.clone(),
                },
                None,
            )? != input.subject
            {
                return Err(conflict("Source return preview changed"));
            }
            let checkout = crate::workflow_board_execute_admission::checkout_identity(
                root.to_str()
                    .ok_or_else(|| conflict("Checkout encoding unsupported"))?,
            )
            .ok_or_else(|| conflict("Checkout identity unavailable"))?;
            (root, checkout)
        };
        let _checkout = crate::workflow_board_locks::acquire_checkout_dispatch(
            self.orchestrator_ref(),
            &checkout,
        )
        .await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let import = repo::get_cli_import_by_card(&conn, card)
            .map_err(map_repo_err)?
            .ok_or_else(|| conflict("CLI origin missing"))?;
        require_idle(&conn, input.subject.project_id.as_str(), &checkout)?;
        let (_, directory) =
            crate::workflow_board_cli_scan::resolve_cli_root(&root, Some(&import.source_cli_dir))?;
        let claim = crate::workflow_board_cli_locks::CliSourceClaim::acquire(&directory)?;
        if snapshot(
            &conn,
            &Query {
                project_id: input.subject.project_id.clone(),
                card_id: input.subject.card_id.clone(),
            },
            Some(&claim),
        )? != input.subject
        {
            return Err(conflict("Source return changed while acquiring ownership"));
        }
        let result = commit::apply(
            &conn,
            &root,
            input,
            actor,
            &crate::outbox_state::utc_now_iso(),
            || verify_capture(&conn, &root, &input.subject, Some(&claim)),
        )?;
        self.notify_project_change(input.subject.project_id.as_str());
        Ok(result)
    }
}
