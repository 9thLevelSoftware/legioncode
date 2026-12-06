use crate::{
    ProjectWorkflowBoardService,
    workflow_board_types::{db_lock_err, internal, map_repo_err},
};
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptCliTitleReconciliationInput as Accept,
    WorkflowBoardCliTitleReconciliation as Subject,
    WorkflowBoardCliTitleReconciliationReceipt as Receipt,
    WorkflowBoardPreviewCliTitleReconciliationInput as Preview, WorkflowBoardRequestError as Error,
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
#[path = "workflow_board_cli_reconciliation_commit.rs"]
mod commit;
#[path = "workflow_board_cli_source_revision.rs"]
mod source_revision;
#[path = "workflow_board_cli_title_transition.rs"]
mod transition;
fn conflict(message: &str) -> Error {
    crate::workflow_board_cli_adoption::conflict(message)
}
impl ProjectWorkflowBoardService {
    pub fn cli_title_reconciliation_history(
        &self,
        input: &Preview,
    ) -> Result<legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationHistory, Error>
    {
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
            return Err(conflict(
                "Card does not belong to the reconciliation project",
            ));
        }
        repo::cli_source_reconciliation::history(&conn, input.card_id.as_str())
            .map_err(map_repo_err)
    }

    pub fn preview_cli_title_reconciliation(&self, input: &Preview) -> Result<Subject, Error> {
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        snapshot(&conn, input, None)
    }
    pub async fn accept_cli_title_reconciliation(
        &self,
        input: &Accept,
        actor: DecisionPrincipal<'_>,
    ) -> Result<Receipt, Error> {
        if input.command_id.trim() != input.command_id
            || input.command_id.is_empty()
            || input.command_id.len() > 128
            || input.subject.schema_version != 1
            || repo::cli_source_reconciliation::subject_digest(&input.subject)
                .map_err(map_repo_err)?
                != input.subject.subject_digest
        {
            return Err(conflict("Invalid exact CLI title reconciliation command"));
        }
        let card = crate::workflow_board_fs::validate_safe_card_id(input.subject.card_id.as_str())?;
        let _guard =
            crate::workflow_board_locks::acquire_card_lock(self.orchestrator_ref(), card).await;
        let conn = self
            .orchestrator_ref()
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        let now = crate::outbox_state::utc_now_iso();
        repo::cli_source_reconciliation::require_authority(&conn, actor, &now)
            .map_err(map_repo_err)?;
        let current_card = repo::get_card_detail(&conn, card)
            .map_err(map_repo_err)?
            .card;
        if current_card.project_id != input.subject.project_id.as_str()
            || current_card.archived_at.is_some()
            || current_card.status == "completed"
        {
            return Err(conflict(
                "Card does not belong to the active reconciliation project",
            ));
        }
        let import = repo::get_cli_import_by_card(&conn, card)
            .map_err(map_repo_err)?
            .ok_or_else(|| conflict("CLI import missing"))?;
        let root = source_root(&conn, input.subject.project_id.as_str())?;
        if let Some(receipt) =
            repo::cli_source_reconciliation::replay(&conn, &input.command_id, &input.subject, actor)
                .map_err(map_repo_err)?
        {
            require_native_spec(&root, &current_card)?;
            if scan(&root, &import, None)?.source_digest != input.subject.current_source_digest {
                return Err(conflict("CLI source changed after title reconciliation"));
            }
            return Ok(receipt);
        }
        let (_, directory) =
            crate::workflow_board_cli_scan::resolve_cli_root(&root, Some(&import.source_cli_dir))?;
        let claim = crate::workflow_board_cli_locks::CliSourceClaim::acquire(&directory)?;
        let preview = Preview {
            project_id: input.subject.project_id.clone(),
            card_id: input.subject.card_id.clone(),
        };
        crate::workflow_board_recovery::reconcile_card_external_edits(&conn, card, &now)?;
        if snapshot(&conn, &preview, Some(&claim))? != input.subject {
            return Err(conflict(
                "CLI title reconciliation preview is stale or changed",
            ));
        }
        let receipt = commit::accept(&conn, &root, input, actor, &now, || {
            require_source(&root, &import, &claim, &input.subject)
        })?;
        self.notify_project_change(input.subject.project_id.as_str());
        Ok(receipt)
    }
}
fn source_root(conn: &Connection, project: &str) -> Result<PathBuf, Error> {
    legion_persistence::project_store::find_project_by_id_or_workspace(conn, project)
        .map_err(|error| internal(error.to_string()))?
        .filter(|row| row.id == project && row.is_active())
        .map(|row| PathBuf::from(row.workspace_root))
        .ok_or_else(|| conflict("Reconciliation project is unavailable"))
}
fn scan(
    root: &Path,
    import: &repo::CliImportRow,
    claim: Option<&crate::workflow_board_cli_locks::CliSourceClaim>,
) -> Result<crate::workflow_board_cli_scan::ScannedCliProject, Error> {
    let scan = crate::workflow_board_cli_scan::scan_cli_project(
        root,
        Some(&import.source_cli_dir),
        Some(&import.source_cli_spec_id),
        claim,
    )?;
    if !scan.active_locks.is_empty() || !scan.stale_locks.is_empty() {
        return Err(conflict("CLI source has active or stale run markers"));
    }
    Ok(scan)
}
fn require_source(
    root: &Path,
    import: &repo::CliImportRow,
    claim: &crate::workflow_board_cli_locks::CliSourceClaim,
    subject: &Subject,
) -> Result<(), Error> {
    claim.verify_commit(&import.source_cli_dir)?;
    let current = scan(root, import, Some(claim))?;
    if current.source_digest != subject.current_source_digest
        || current
            .source_spec
            .pointer("/frontmatter/title")
            .and_then(serde_json::Value::as_str)
            != Some(subject.proposed_title.as_str())
    {
        return Err(conflict("CLI source changed during title reconciliation"));
    }
    Ok(())
}
fn snapshot(
    conn: &Connection,
    input: &Preview,
    claim: Option<&crate::workflow_board_cli_locks::CliSourceClaim>,
) -> Result<Subject, Error> {
    let card = repo::get_card_detail(conn, input.card_id.as_str())
        .map_err(map_repo_err)?
        .card;
    if card.project_id != input.project_id.as_str()
        || card.archived_at.is_some()
        || card.status == "completed"
    {
        return Err(conflict(
            "Card does not belong to the active reconciliation project",
        ));
    }
    let import = repo::get_cli_import_by_card(conn, input.card_id.as_str())
        .map_err(map_repo_err)?
        .ok_or_else(|| conflict("CLI import missing"))?;
    let original_title =
        repo::cli_source_reconciliation::original_title(conn, input.card_id.as_str())
            .map_err(map_repo_err)?;
    if card.title != original_title {
        return Err(conflict(
            "Native title was independently edited; source title cannot replace it",
        ));
    }
    let root = source_root(conn, input.project_id.as_str())?;
    let workspace = crate::workflow_board_fs::resolve_card_workspace_root(conn, &card)?;
    if root.canonicalize().ok() != workspace.canonicalize().ok() || root.canonicalize().is_err() {
        return Err(conflict(
            "Title reconciliation currently requires the original shared checkout",
        ));
    }
    require_native_spec(&root, &card)?;
    let current = scan(&root, &import, claim)?;
    let title = selected_title(&current.source_spec, &import.source_cli_spec_id)?;
    if title == original_title || current.source_digest == import.source_digest {
        return Err(conflict("No changed source title to reconcile"));
    }
    let path = current
        .source_spec
        .get("path")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| conflict("Selected source Spec path missing"))?;
    let file = current
        .source_input_manifest
        .files
        .iter()
        .find(|file| file.path == path)
        .ok_or_else(|| conflict("Selected source Spec bytes missing"))?;
    let mut subject = Subject {
        schema_version: 1,
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        expected_revision: u64::try_from(card.revision)
            .map_err(|_| conflict("Invalid card revision"))?,
        expected_spec_digest: card
            .spec_digest
            .ok_or_else(|| conflict("Native Spec digest missing"))?,
        imported_source_digest: import.source_digest,
        current_source_digest: current.source_digest,
        source_spec_id: import.source_cli_spec_id,
        source_spec_path: file.path.clone(),
        source_spec_digest: file.digest.clone(),
        original_title,
        current_native_title: card.title,
        proposed_title: title.into(),
        subject_digest: String::new(),
    };
    subject.subject_digest =
        repo::cli_source_reconciliation::subject_digest(&subject).map_err(map_repo_err)?;
    Ok(subject)
}

fn selected_title<'a>(source: &'a serde_json::Value, spec: &str) -> Result<&'a str, Error> {
    if source
        .pointer("/frontmatter/schemaVersion")
        .and_then(serde_json::Value::as_str)
        != Some("legion-cli-spec/v1")
        || source
            .pointer("/frontmatter/workflowPolicyVersion")
            .and_then(serde_json::Value::as_u64)
            != Some(2)
        || source
            .pointer("/frontmatter/id")
            .and_then(serde_json::Value::as_str)
            != Some(spec)
    {
        return Err(conflict(
            "Title reconciliation requires the exact selected policy-2 v1 Spec schema and identity",
        ));
    }
    source
        .pointer("/frontmatter/title")
        .and_then(serde_json::Value::as_str)
        .filter(|title| !title.is_empty() && title.trim() == *title && title.len() <= 512)
        .ok_or_else(|| conflict("Source title is missing or not exactly representable"))
}

fn require_native_spec(root: &Path, card: &repo::types::CardRow) -> Result<(), Error> {
    let directory =
        crate::workflow_board_fs::resolve_confined_card_dir_if_exists(root, &card.card_id)?
            .ok_or_else(|| conflict("Native Spec directory is missing"))?;
    let actual = crate::workflow_board_journal::read_confined_digest_if_file(
        &directory,
        &directory.join("spec.md"),
    )?;
    if actual != card.spec_digest {
        return Err(conflict(
            "Native Spec file changed; save or reconcile the native edit first",
        ));
    }
    Ok(())
}

#[path = "workflow_board_cli_source_return.rs"]
mod source_return;

#[path = "workflow_board_cli_original_source_restoration.rs"]
mod original_source_restoration;
