use super::{ProjectWorkflowBoardService, conflict, require_native_spec, source_root};
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptCliOriginalSourceRestorationInput as Input,
    WorkflowBoardCliOriginalSourceRestorationHistory as History,
    WorkflowBoardCliOriginalSourceRestorationReceipt as Receipt,
    WorkflowBoardCliOriginalSourceRestorationSubject as Subject,
    WorkflowBoardPreviewCliTitleReconciliationInput as Query, WorkflowBoardRequestError as Error,
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
#[path = "workflow_board_cli_original_source_restoration_commit.rs"]
mod commit;
#[path = "workflow_board_cli_original_source_root.rs"]
mod reviewed_root;
fn checkout(root: &Path) -> Result<String, Error> {
    crate::workflow_board_execute_admission::checkout_identity(
        root.to_str()
            .ok_or_else(|| conflict("Checkout encoding unsupported"))?,
    )
    .ok_or_else(|| conflict("Checkout identity unavailable"))
}
fn require_root(conn: &Connection, subject: &Subject, root: &Path) -> Result<(), Error> {
    reviewed_root::require_reviewed_root(conn, subject, root)?;
    let card = repo::get_card_detail(conn, subject.card_id.as_str())
        .map_err(map_repo_err)?
        .card;
    let project = source_root(conn, subject.project_id.as_str())?;
    let workspace = crate::workflow_board_fs::resolve_card_workspace_root(conn, &card)?;
    let bound = root
        .canonicalize()
        .map_err(|_| conflict("Original workspace unavailable"))?;
    if project.canonicalize().ok().as_ref() != Some(&bound)
        || workspace.canonicalize().ok().as_ref() != Some(&bound)
    {
        return Err(conflict(
            "Original restoration requires unchanged original shared checkout",
        ));
    }
    Ok(())
}
fn verify_source(
    conn: &Connection,
    root: &Path,
    subject: &Subject,
    claim: Option<&crate::workflow_board_cli_locks::CliSourceClaim>,
) -> Result<(), Error> {
    require_root(conn, subject, root)?;
    let import = repo::get_cli_import_by_card(conn, subject.card_id.as_str())
        .map_err(map_repo_err)?
        .ok_or_else(|| conflict("CLI origin missing"))?;
    if let Some(claim) = claim {
        claim.verify_commit(&import.source_cli_dir)?;
    }
    let scan = super::scan(root, &import, claim)?;
    let capture = &scan.source_input_manifest;
    if scan.source_digest != subject.original_capture.source_digest
        || import.source_digest != scan.source_digest
        || capture.capture_version != subject.original_capture.capture_version
        || capture.file_count != subject.original_capture.file_count
        || capture.omitted_file_count != 0
        || legion_workflows::sha256_prefixed(
            &serde_json::to_vec(capture).map_err(|_| internal("Cannot encode original capture"))?,
        ) != subject.original_capture.manifest_digest
        || !capture
            .files
            .iter()
            .any(|file| file == &subject.original_source_spec)
        || super::selected_title(&scan.source_spec, &import.source_cli_spec_id)?
            != subject.original_title
    {
        return Err(conflict(
            "CLI source is not the exact complete immutable original capture",
        ));
    }
    super::source_return::require_idle(conn, subject.project_id.as_str(), &checkout(root)?)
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
        || !matches!(card.stage.as_str(), "spec" | "plan" | "execute" | "ship")
    {
        return Err(conflict(
            "Original restoration requires an active reviewed card",
        ));
    }
    let root = source_root(conn, input.project_id.as_str())?;
    require_native_spec(&root, &card)?;
    let review =
        repo::cli_source_revision::genesis_review(conn, &card.card_id).map_err(map_repo_err)?;
    let proof = &review.input.proposal.proof;
    let import = repo::get_cli_import_by_card(conn, &card.card_id)
        .map_err(map_repo_err)?
        .ok_or_else(|| conflict("CLI origin missing"))?;
    let provenance: legion_contracts::workflow_board::WorkflowBoardCliImportProvenance =
        serde_json::from_str(&import.import_provenance_json)
            .map_err(|_| conflict("CLI origin is malformed"))?;
    let original = provenance
        .adoption
        .as_ref()
        .and_then(|draft| draft.spec_obligations.as_ref())
        .and_then(|manifest| manifest.selected_spec.clone())
        .ok_or_else(|| conflict("Original selected Spec missing"))?;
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
            .ok_or_else(|| conflict("Reviewed source epoch missing"))?,
        genesis_review_command_id: review.input.command_id.clone(),
        original_native_spec_digest: proof.receipt.subject.expected_spec_digest.clone(),
        original_capture: proof.original_capture.clone(),
        original_source_spec: original,
        original_title: proof.receipt.subject.original_title.clone(),
        current_native_title: card.title,
        subject_digest: String::new(),
    };
    subject.subject_digest =
        repo::cli_original_source_restoration::subject_digest(&subject).map_err(map_repo_err)?;
    repo::cli_original_source_restoration::require_subject(conn, &subject).map_err(map_repo_err)?;
    verify_source(conn, &root, &subject, claim)?;
    Ok(subject)
}
impl ProjectWorkflowBoardService {
    pub fn cli_original_source_restoration_history(&self, input: &Query) -> Result<History, Error> {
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
            return Err(conflict("Original restoration history project mismatch"));
        }
        repo::cli_original_source_restoration::history(&conn, input.card_id.as_str())
            .map_err(map_repo_err)
    }
    pub fn preview_cli_original_source_restoration(&self, input: &Query) -> Result<Subject, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        snapshot(&conn, input, None)
    }
    pub async fn accept_cli_original_source_restoration(
        &self,
        input: &Input,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        let id = crate::workflow_board_fs::validate_safe_card_id(input.subject.card_id.as_str())?;
        let _card =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), id).await;
        let root = {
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
            let root = source_root(&conn, input.subject.project_id.as_str())?;
            require_root(&conn, &input.subject, &root)?;
            if let Some(receipt) =
                repo::cli_original_source_restoration::replay(&conn, input, actor)
                    .map_err(map_repo_err)?
            {
                let card = repo::get_card_detail(&conn, id).map_err(map_repo_err)?.card;
                require_native_spec(&root, &card)?;
                verify_source(&conn, &root, &input.subject, None)?;
                return Ok(receipt);
            }
            if snapshot(
                &conn,
                &Query {
                    project_id: input.subject.project_id.clone(),
                    card_id: input.subject.card_id.clone(),
                },
                None,
            )? != input.subject
            {
                return Err(conflict("Original restoration preview changed"));
            }
            root
        };
        self.commit_original_restoration(input, actor, root).await
    }
    async fn commit_original_restoration(
        &self,
        input: &Input,
        actor: DecisionPrincipal<'_>,
        root: PathBuf,
    ) -> Result<Receipt, Error> {
        let identity = checkout(&root)?;
        let _checkout = crate::workflow_board_locks::acquire_checkout_dispatch(
            self.orchestrator_ref(),
            &identity,
        )
        .await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        require_root(&conn, &input.subject, &root)?;
        let import = repo::get_cli_import_by_card(&conn, input.subject.card_id.as_str())
            .map_err(map_repo_err)?
            .ok_or_else(|| conflict("CLI origin missing"))?;
        super::source_return::require_idle(&conn, input.subject.project_id.as_str(), &identity)?;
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
            return Err(conflict(
                "Original restoration changed while acquiring ownership",
            ));
        }
        let result = commit::apply(
            &conn,
            &root,
            input,
            actor,
            &crate::outbox_state::utc_now_iso(),
            || {
                repo::cli_source_reconciliation::require_authority(
                    &conn,
                    actor,
                    &crate::outbox_state::utc_now_iso(),
                )
                .map_err(map_repo_err)?;
                verify_source(&conn, &root, &input.subject, Some(&claim))
            },
        )?;
        self.notify_project_change(input.subject.project_id.as_str());
        Ok(result)
    }
}
