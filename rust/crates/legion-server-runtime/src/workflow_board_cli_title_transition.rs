use super::{
    ProjectWorkflowBoardService, conflict, require_native_spec, selected_title, source_root,
};
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionBlocker as Blocker, WorkflowBoardCliImportProvenance,
    WorkflowBoardCliSourceInputManifest as Manifest,
    WorkflowBoardCliTitleTransitionAuthority as Authority,
    WorkflowBoardCliTitleTransitionCaptureIdentity as Capture,
    WorkflowBoardCliTitleTransitionObservationBoundary as Boundary,
    WorkflowBoardCliTitleTransitionPreflight as Proof,
    WorkflowBoardCliTitleTransitionPreflightInput as Input,
    WorkflowBoardCliTitleTransitionProofStatus as Status, WorkflowBoardRequestError as Error,
};
use legion_persistence::workflow_board_repo as repo;
use legion_workflows::sha256_prefixed as hash;
use std::collections::BTreeMap;
#[path = "workflow_board_cli_title_transition_bytes.rs"]
mod bytes;
fn blocker(code: &str, message: &str) -> Blocker {
    Blocker {
        field: "sourceManifest".into(),
        code: code.into(),
        message: message.into(),
    }
}
fn identity(manifest: &Manifest) -> Result<Capture, Error> {
    Ok(Capture {
        capture_version: manifest.capture_version,
        source_digest: manifest.source_digest.clone(),
        file_count: manifest.file_count,
        omitted_file_count: manifest.omitted_file_count,
        manifest_digest: hash(
            &serde_json::to_vec(manifest)
                .map_err(|_| internal("Cannot encode source capture identity"))?,
        ),
    })
}
fn compare(original: &Manifest, current: &Manifest, selected: &str) -> Vec<Blocker> {
    let mut blockers = Vec::new();
    if original.capture_version != crate::workflow_board_cli_scan::SOURCE_CAPTURE_VERSION
        || current.capture_version != original.capture_version
    {
        blockers.push(blocker(
            "captureVersionUnsupported",
            "Both exact source captures must use the supported capture version",
        ));
    }
    if original.omitted_file_count != 0
        || current.omitted_file_count != 0
        || original.file_count != original.files.len()
        || current.file_count != current.files.len()
    {
        blockers.push(blocker(
            "captureIncomplete",
            "Every original and current source file binding is required for this proof",
        ));
    }
    let before: BTreeMap<_, _> = original
        .files
        .iter()
        .map(|file| (&file.path, &file.digest))
        .collect();
    let after: BTreeMap<_, _> = current
        .files
        .iter()
        .map(|file| (&file.path, &file.digest))
        .collect();
    if before.len() != original.files.len() || after.len() != current.files.len() {
        blockers.push(blocker(
            "captureAmbiguous",
            "Duplicate source file identities cannot prove a title-only change",
        ));
    }
    if before.keys().ne(after.keys()) {
        blockers.push(blocker(
            "sourceInventoryChanged",
            "Original and current physical source inventories differ",
        ));
    }
    if before
        .iter()
        .any(|(path, digest)| path.as_str() != selected && after.get(path) != Some(digest))
    {
        blockers.push(blocker(
            "otherSourceFilesChanged",
            "Non-selected source file hashes differ; inspect the existing source file comparison",
        ));
    }
    blockers
}
struct Context {
    card: repo::types::CardRow,
    import: repo::CliImportRow,
    receipt: legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationReceipt,
    original: Manifest,
    original_spec: legion_contracts::workflow_board::WorkflowBoardCliSourceInput,
    root: std::path::PathBuf,
}
fn load_context(conn: &rusqlite::Connection, input: &Input) -> Result<Context, Error> {
    let card = repo::get_card_detail(conn, input.card_id.as_str())
        .map_err(map_repo_err)?
        .card;
    if card.project_id != input.project_id.as_str()
        || card.archived_at.is_some()
        || card.status == "completed"
    {
        return Err(conflict(
            "Card does not belong to the active preflight project",
        ));
    }
    let receipt = repo::cli_source_reconciliation::history(conn, input.card_id.as_str())
        .map_err(map_repo_err)?
        .receipts
        .into_iter()
        .find(|receipt| receipt.command_id == input.reconciliation_command_id)
        .ok_or_else(|| conflict("Accepted title reconciliation receipt is unavailable"))?;
    if u64::try_from(card.revision).ok() != Some(receipt.revision)
        || card.spec_digest.as_deref() != Some(receipt.spec_digest.as_str())
        || card.title != receipt.subject.proposed_title
    {
        return Err(conflict(
            "The accepted title receipt is not the exact current native subject",
        ));
    }
    let import = repo::get_cli_import_by_card(conn, input.card_id.as_str())
        .map_err(map_repo_err)?
        .ok_or_else(|| conflict("CLI import missing"))?;
    let provenance: WorkflowBoardCliImportProvenance =
        serde_json::from_str(&import.import_provenance_json)
            .map_err(|_| conflict("Original CLI provenance is unavailable"))?;
    let original = provenance
        .source_input_manifest
        .ok_or_else(|| conflict("Original source capture is unavailable"))?;
    let original_spec = provenance
        .adoption
        .as_ref()
        .and_then(|draft| draft.spec_obligations.as_ref())
        .and_then(|manifest| manifest.selected_spec.as_ref())
        .cloned()
        .ok_or_else(|| conflict("Original selected Spec commitment is unavailable"))?;
    if original_spec.path != receipt.subject.source_spec_path
        || repo::cli_source_reconciliation::original_title(conn, input.card_id.as_str())
            .map_err(map_repo_err)?
            != receipt.subject.original_title
    {
        return Err(conflict(
            "Accepted title does not bind the original selected Spec",
        ));
    }
    let root = source_root(conn, input.project_id.as_str())?;
    let workspace = crate::workflow_board_fs::resolve_card_workspace_root(conn, &card)?;
    if root.canonicalize().ok() != workspace.canonicalize().ok() || root.canonicalize().is_err() {
        return Err(conflict(
            "Title transition preflight requires the original shared checkout",
        ));
    }
    require_native_spec(&root, &card)?;
    Ok(Context {
        card,
        import,
        receipt,
        original,
        original_spec,
        root,
    })
}
impl ProjectWorkflowBoardService {
    pub fn preflight_cli_title_transition(&self, input: &Input) -> Result<Proof, Error> {
        self.preflight_cli_title_transition_claimed(input, None)
    }
    pub(super) fn preflight_cli_title_transition_claimed(
        &self,
        input: &Input,
        claim: Option<&crate::workflow_board_cli_locks::CliSourceClaim>,
    ) -> Result<Proof, Error> {
        if input.reconciliation_command_id.is_empty() || input.reconciliation_command_id.len() > 128
        {
            return Err(conflict("Invalid accepted title command identity"));
        }
        let context = {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            load_context(&conn, input)?
        };
        let (scan, raw) = crate::workflow_board_cli_scan::scan_cli_project_with_capture(
            &context.root,
            Some(&context.import.source_cli_dir),
            Some(&context.import.source_cli_spec_id),
            claim,
            |parts| bytes::observe(parts, &context.receipt, &context.original_spec.digest),
        )?;
        if !scan.active_locks.is_empty() || !scan.stale_locks.is_empty() {
            return Err(conflict("CLI source has active or stale run markers"));
        }
        selected_title(&scan.source_spec, &context.import.source_cli_spec_id)?;
        {
            let conn = self
                .orchestrator_ref()
                .sink()
                .db()
                .lock()
                .map_err(|_| db_lock_err())?;
            let current = load_context(&conn, input)?;
            if current.card != context.card
                || current.import != context.import
                || current.root != context.root
                || current.receipt != context.receipt
            {
                return Err(conflict(
                    "Native title source subject changed during preflight",
                ));
            }
        }
        finish(context, &scan, raw)
    }
}
fn finish(
    context: Context,
    scan: &crate::workflow_board_cli_scan::ScannedCliProject,
    raw: bytes::CapturedProof,
) -> Result<Proof, Error> {
    let Context {
        card,
        import,
        receipt,
        original,
        original_spec,
        ..
    } = context;
    let current = &scan.source_input_manifest;
    let mut blockers = compare(&original, current, &original_spec.path);
    blockers.extend(raw.blockers);
    if original.source_digest != import.source_digest
        || import.source_digest != receipt.subject.imported_source_digest
    {
        blockers.push(blocker(
            "originalCaptureMismatch",
            "The original capture no longer matches the retained accepted source identity",
        ));
    }
    if scan.source_digest != receipt.subject.current_source_digest {
        blockers.push(blocker(
            "acceptedSourceChanged",
            "Current source differs from the exact source accepted for the title field",
        ));
    }
    if !original
        .files
        .iter()
        .any(|file| file.path == original_spec.path && file.digest == original_spec.digest)
    {
        blockers.push(blocker(
            "selectedSpecBindingMissing",
            "Original complete file inventory does not bind the selected Spec",
        ));
    }
    let status = if blockers.is_empty() {
        Status::Proven
    } else {
        Status::Blocked
    };
    let spec_digest = receipt.spec_digest.clone();
    let mut proof = Proof {
        schema_version: 1,
        authority: Authority::None,
        observation_boundary: Boundary::CapturedSourceScan,
        receipt,
        card_revision: u64::try_from(card.revision)
            .map_err(|_| conflict("Invalid card revision"))?,
        spec_digest,
        original_capture: identity(&original)?,
        current_capture: identity(current)?,
        original_spec_digest: original_spec.digest,
        reconstructed_spec_digest: raw.spec_digest,
        reconstructed_source_digest: raw.source_digest,
        captured_part_count: raw.part_count,
        captured_synthetic_part_count: raw.synthetic_count,
        status,
        blockers,
        proof_digest: String::new(),
    };
    proof.proof_digest = hash(
        &serde_json::to_vec(&proof).map_err(|_| internal("Cannot encode title-only byte proof"))?,
    );
    Ok(proof)
}
