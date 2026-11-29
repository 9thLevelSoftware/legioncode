#![forbid(unsafe_code)]
//! `previewCliImport` and idempotent `applyCliImport` service implementations.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::orchestration::WorkspaceStrategy;
use legion_contracts::workflow_board::{
    WorkflowBoardApplyCliImportInput, WorkflowBoardApplyCliImportResult,
    WorkflowBoardCliImportLockKind, WorkflowBoardCliImportPolicyStatus,
    WorkflowBoardCliImportProvenance, WorkflowBoardCliImportReconciliation,
    WorkflowBoardCliImportTaskPreview, WorkflowBoardCliSourceFileChange,
    WorkflowBoardCliSourceFileComparison, WorkflowBoardCliSourceInputManifest,
    WorkflowBoardPreviewCliImportInput, WorkflowBoardPreviewCliImportResult,
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workflow_board_repo::{
    ApplyCliImportInput, CliImportApprovalSeed, apply_cli_import_tx, find_cli_import_by_spec,
    get_card_detail, get_card_planning_detail, pick_available_card_id,
};
use rusqlite::Connection;
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_cli_adoption::AdoptionAuthority;
use crate::workflow_board_cli_import_seeds::OwnedCliImportSeeds;
use crate::workflow_board_cli_locks::{CliSourceClaim, reject_active_run_markers};
use crate::workflow_board_cli_render::{
    RenderedCliImportArtifacts, blocked_task_id, build_cli_import_artifacts,
    build_cli_import_journal_writes,
};
use crate::workflow_board_cli_restore::has_missing_cli_deliverable;
use crate::workflow_board_cli_scan::{ScannedCliProject, resolve_cli_root, scan_cli_project};
use crate::workflow_board_create::CreateTxGuard;
use crate::workflow_board_fs::{ensure_confined_card_dir, validate_safe_card_id};
use crate::workflow_board_hydration_m3::load_hydrated_card_detail;
use crate::workflow_board_journal::{
    finalize_staged_files, remove_confined_staging_file, stage_and_write_temp_files,
};
use crate::workflow_board_types::{db_lock_err, enum_as_str, internal, map_repo_err};

fn resolve_project_root(
    conn: &Connection,
    project_id: &ProjectId,
) -> Result<(String, PathBuf), WorkflowBoardRequestError> {
    let proj = find_project_by_id_or_workspace(conn, project_id.as_str())
        .map_err(|e| {
            internal(format!(
                "Failed to resolve project `{}`: {e}",
                project_id.as_str()
            ))
        })?
        .ok_or_else(|| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", project_id.as_str()),
            )
        })?;
    Ok((proj.id, PathBuf::from(proj.workspace_root)))
}

fn derive_candidate_card_id(spec_id: &str) -> String {
    let mut slug = String::from("cli-");
    for ch in spec_id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            slug.push(ch);
        } else {
            slug.push('-');
        }
        if slug.len() >= 56 {
            break;
        }
    }
    if slug.len() <= 4 {
        slug.push_str("import");
    }
    slug
}

pub(crate) fn preview_cli_import_impl(
    orchestrator: &Orchestrator,
    input: &WorkflowBoardPreviewCliImportInput,
) -> Result<WorkflowBoardPreviewCliImportResult, WorkflowBoardRequestError> {
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let (resolved_project_id, ws_root) = resolve_project_root(&conn, &input.project_id)?;
    drop(conn);

    let scan = scan_cli_project(
        &ws_root,
        input.cli_dir.as_deref(),
        input.spec_id.as_deref(),
        None,
    )?;

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let existing = find_cli_import_by_spec(&conn, &resolved_project_id, &scan.spec_id)
        .map_err(map_repo_err)?;
    let reconciliation =
        import_reconciliation(&conn, existing.as_ref(), &scan.source_input_manifest)?;
    drop(conn);

    let ownership_refusal = reconciliation
        .as_ref()
        .is_some_and(|state| state.native_owned && state.source_changed);
    let preparation_refusal = source_preparation_refusal(&scan);
    let stale_engine_lock = scan
        .stale_locks
        .iter()
        .any(|lock| lock.kind == WorkflowBoardCliImportLockKind::EngineLock);
    let can_apply = scan.active_locks.is_empty()
        && preparation_refusal.is_none()
        && !stale_engine_lock
        && !ownership_refusal;
    let refusal_reason = if can_apply {
        None
    } else if preparation_refusal.is_some() {
        preparation_refusal
    } else if ownership_refusal {
        Some("This card has native edits. Changed CLI source cannot replace its native decisions or contents. Inspect the source differences and continue editing the native card.".to_owned())
    } else if !scan.active_locks.is_empty() {
        let paths: Vec<&str> = scan
            .active_locks
            .iter()
            .map(|l| l.relative_path.as_str())
            .collect();
        Some(format!(
            "Active CLI run lock conflict detected ({}); refusing takeover while CLI run is active",
            paths.join(", ")
        ))
    } else {
        Some("A stale CLI engine lock is present. Let Legion CLI recover the engine lock, then preview the source again.".to_owned())
    };

    let tasks = scan
        .tasks
        .iter()
        .map(|t| WorkflowBoardCliImportTaskPreview {
            id: t.id.clone(),
            task_id: t.id.clone(),
            title: t.title.clone(),
            status: t.status,
            blocker_summary: t.blocker_summary.clone(),
            verification_commands: t.verification_commands.clone(),
            missing_log_notes: t.missing_log_notes.clone(),
        })
        .collect();

    let adoption_compatibility = crate::workflow_board_cli_adoption_compatibility::assess(&scan)?;
    Ok(WorkflowBoardPreviewCliImportResult {
        assistance_history: scan.assistance_history.clone(),
        adoption_compatibility,
        reconciliation,
        project_id: ProjectId::new(&resolved_project_id).map_err(|e| internal(e.to_string()))?,
        source_path: scan.source_cli_dir,
        source_digest: scan.source_digest,
        source_input_manifest: Some(scan.source_input_manifest),
        spec_manifest: scan.spec_manifest,
        spec_id: scan.spec_id,
        title: scan.title,
        stage: scan.stage,
        status: scan.status,
        existing_card_id: existing
            .as_ref()
            .map(|row| WorkflowCardId::new(&row.card_id))
            .transpose()
            .map_err(|e| internal(e.to_string()))?,
        already_imported: existing.is_some(),
        active_locks: scan.active_locks,
        stale_locks: scan.stale_locks,
        can_apply,
        refusal_reason,
        tasks,
        decision_ids: scan.decisions.iter().map(|d| d.id.clone()).collect(),
        assumption_ids: scan.assumption_ids,
        acceptance_criterion_ids: scan.acceptance_criterion_ids,
        historical_receipts: scan.historical_receipts,
        unsupported_policies: scan.unsupported_policies,
        missing_log_notes: scan.missing_log_notes,
        warnings: scan.warnings,
    })
}

fn import_reconciliation(
    conn: &Connection,
    existing: Option<&legion_persistence::workflow_board_repo::CliImportRow>,
    current: &WorkflowBoardCliSourceInputManifest,
) -> Result<Option<WorkflowBoardCliImportReconciliation>, WorkflowBoardRequestError> {
    existing
        .map(|import| {
            let card = get_card_detail(conn, &import.card_id)
                .map_err(map_repo_err)?
                .card;
            Ok(WorkflowBoardCliImportReconciliation {
                card_id: WorkflowCardId::new(&import.card_id)
                    .map_err(|error| internal(error.to_string()))?,
                imported_source_digest: import.source_digest.clone(),
                current_source_digest: current.source_digest.clone(),
                last_imported_revision: u64::try_from(import.last_imported_revision)
                    .map_err(|error| internal(error.to_string()))?,
                card_revision: u64::try_from(card.revision)
                    .map_err(|error| internal(error.to_string()))?,
                native_owned: card.revision > import.last_imported_revision,
                source_changed: import.source_digest != current.source_digest,
                source_file_comparison: imported_source_file_comparison(import, current),
            })
        })
        .transpose()
}

fn imported_source_file_comparison(
    import: &legion_persistence::workflow_board_repo::CliImportRow,
    current: &WorkflowBoardCliSourceInputManifest,
) -> Option<WorkflowBoardCliSourceFileComparison> {
    if import.source_digest == current.source_digest {
        return None;
    }
    let provenance: WorkflowBoardCliImportProvenance =
        serde_json::from_str(&import.import_provenance_json).ok()?;
    let imported = provenance.source_input_manifest?;
    (imported.source_digest == import.source_digest)
        .then(|| compare_source_files(&imported, current))
}

fn compare_source_files(
    imported: &WorkflowBoardCliSourceInputManifest,
    current: &WorkflowBoardCliSourceInputManifest,
) -> WorkflowBoardCliSourceFileComparison {
    const MAX_CHANGES: usize = 128;
    let imported_complete =
        imported.omitted_file_count == 0 && imported.file_count == imported.files.len();
    let current_complete =
        current.omitted_file_count == 0 && current.file_count == current.files.len();
    let mut by_path = BTreeMap::new();
    for file in &imported.files {
        by_path.entry(file.path.as_str()).or_insert((None, None)).0 = Some(file.digest.as_str());
    }
    for file in &current.files {
        by_path.entry(file.path.as_str()).or_insert((None, None)).1 = Some(file.digest.as_str());
    }
    let mut changes = Vec::new();
    let mut omitted_change_count = 0;
    for (path, (before, after)) in by_path {
        if before == after
            || (before.is_none() && !imported_complete)
            || (after.is_none() && !current_complete)
        {
            continue;
        }
        if changes.len() == MAX_CHANGES {
            omitted_change_count += 1;
            continue;
        }
        changes.push(WorkflowBoardCliSourceFileChange {
            path: path.to_owned(),
            imported_digest: before.map(str::to_owned),
            current_digest: after.map(str::to_owned),
        });
    }
    WorkflowBoardCliSourceFileComparison {
        complete: imported_complete && current_complete && omitted_change_count == 0,
        omitted_change_count,
        changes,
    }
}

fn unmapped_preparation_reason(scan: &ScannedCliProject) -> Option<String> {
    let entry = scan
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == scan.spec_id)?;
    let path = entry.preparation_path.as_deref()?;
    let version = entry.preparation_policy_version.map_or_else(
        || "missing or invalid policy version".to_owned(),
        |version| format!("policy version {version}"),
    );
    let integrity = entry
        .preparation_review_error
        .as_ref()
        .map_or_else(String::new, |diagnostic| {
            format!("; preparation integrity: {diagnostic}")
        });
    Some(format!(
        "CLI preparation for `{}` at `{path}` has {version} and no native semantic mapping; import is blocked{integrity}",
        scan.spec_id
    ))
}

fn validate_import_source(
    scan: &ScannedCliProject,
    expected_digest: Option<&str>,
    adopting: bool,
) -> Result<(), WorkflowBoardRequestError> {
    reject_active_run_markers(&scan.active_locks)?;
    if let Some(reason) = scan
        .tasks
        .iter()
        .find_map(|task| task.contract_refusal.as_ref())
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            reason.clone(),
        ));
    }
    let preparation_refusal = unmapped_preparation_reason(scan);
    if (scan.spec_manifest.len() > 1 || preparation_refusal.is_some()) && expected_digest.is_none()
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            "expectedSourceDigest is required for multi-spec sources or sources with a preparation record; preview the source again",
        ));
    }
    if expected_digest.is_some_and(|expected| expected != scan.source_digest) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            "CLI source changed since preview; preview it again before importing",
        ));
    }
    if let Some(reason) = scan.task_scope_refusals.first() {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            reason.clone(),
        ));
    }
    if !adopting && let Some(reason) = preparation_refusal {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            reason,
        ));
    }
    Ok(())
}

pub(crate) fn apply_cli_import_impl(
    orchestrator: &Orchestrator,
    input: &WorkflowBoardApplyCliImportInput,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardApplyCliImportResult, WorkflowBoardRequestError> {
    apply_cli_import_with_authority(orchestrator, input, None, notify_project)
}

pub(crate) fn adopt_cli_draft_impl(
    orchestrator: &Orchestrator,
    input: &legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput,
    actor: &str,
    session: &str,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardApplyCliImportResult, WorkflowBoardRequestError> {
    if input.source.expected_source_digest.is_none() {
        return Err(crate::workflow_board_cli_adoption::conflict(
            "Draft adoption requires the exact preview source digest",
        ));
    }
    apply_cli_import_with_authority(
        orchestrator,
        &input.source,
        Some(&AdoptionAuthority {
            actor,
            session,
            proposal: &input.preparation_proposal,
            expected_compatibility_digest: None,
        }),
        notify_project,
    )
}

pub(crate) fn adopt_assessed_cli_draft_impl(
    orchestrator: &Orchestrator,
    input: &legion_contracts::workflow_board::WorkflowBoardAdoptAssessedCliDraftInput,
    actor: &str,
    session: &str,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardApplyCliImportResult, WorkflowBoardRequestError> {
    if input.expected_compatibility_digest.len() != 71
        || !input
            .expected_compatibility_digest
            .strip_prefix("sha256:")
            .is_some_and(|h| {
                h.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
    {
        return Err(crate::workflow_board_cli_adoption::conflict(
            "Exact compatibility digest is required",
        ));
    }
    if input.draft.source.expected_source_digest.is_none() {
        return Err(crate::workflow_board_cli_adoption::conflict(
            "Assessed draft adoption requires the exact preview source digest",
        ));
    }
    apply_cli_import_with_authority(
        orchestrator,
        &input.draft.source,
        Some(&AdoptionAuthority {
            actor,
            session,
            proposal: &input.draft.preparation_proposal,
            expected_compatibility_digest: Some(&input.expected_compatibility_digest),
        }),
        notify_project,
    )
}

fn apply_cli_import_with_authority(
    orchestrator: &Orchestrator,
    input: &WorkflowBoardApplyCliImportInput,
    authority: Option<&AdoptionAuthority<'_>>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardApplyCliImportResult, WorkflowBoardRequestError> {
    let now_iso = utc_now_iso();
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    if let Some(authority) = authority {
        authority.require(&conn)?;
    }
    let (resolved_project_id, ws_root) = resolve_project_root(&conn, &input.project_id)?;
    drop(conn);

    let (cli_rel, cli_root) = resolve_cli_root(&ws_root, input.cli_dir.as_deref())?;
    let claim = CliSourceClaim::acquire(&cli_root)?;
    let mut scan = scan_cli_project(
        &ws_root,
        Some(&cli_rel),
        input.spec_id.as_deref(),
        Some(&claim),
    )?;
    validate_import_source(
        &scan,
        input.expected_source_digest.as_deref(),
        authority.is_some(),
    )?;
    if let Some(authority) = authority {
        authority.prepare(&mut scan, &now_iso)?;
    }

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let tx = CreateTxGuard::begin(&conn)?;
    let existing = find_cli_import_by_spec(&conn, &resolved_project_id, &scan.spec_id)
        .map_err(map_repo_err)?;
    if authority.is_some() {
        AdoptionAuthority::validate_existing(existing.as_ref(), &scan)?;
    }
    let authoritative_card_id = if let Some(ref row) = existing {
        validate_safe_card_id(&row.card_id)?.to_owned()
    } else {
        let base_candidate = derive_candidate_card_id(&scan.spec_id);
        let safe_base = validate_safe_card_id(&base_candidate)?;
        let resolved = pick_available_card_id(&conn, safe_base).map_err(map_repo_err)?;
        validate_safe_card_id(&resolved)?.to_owned()
    };

    let rendered = render_import(&authoritative_card_id, &scan, input, &now_iso)?;

    let (outcome, staged) = commit_cli_import_and_files(
        &conn,
        &ws_root,
        tx,
        &resolved_project_id,
        &authoritative_card_id,
        input,
        &scan,
        &claim,
        &rendered,
        &now_iso,
        authority,
    )?;
    drop(claim);
    if !staged.is_empty() {
        finalize_staged_files(&conn, &staged, &now_iso)?;
    }

    let card = load_hydrated_card_detail(&conn, &ws_root, &outcome.card_id)?;
    drop(conn);

    if outcome.created || !outcome.reused {
        notify_project(&resolved_project_id);
    }

    let revision = u64::try_from(outcome.revision.max(1)).unwrap_or(1);
    let (source_spec_id, historical_receipts, unsupported_policies, missing_log_notes) =
        match card.cli_import.as_ref() {
            Some(prov) => (
                prov.source_spec_id.clone(),
                prov.historical_receipts.clone(),
                prov.unsupported_policies.clone(),
                prov.missing_log_notes.clone(),
            ),
            None => (
                scan.spec_id,
                rendered.provenance.historical_receipts,
                rendered.provenance.unsupported_policies,
                rendered.provenance.missing_log_notes,
            ),
        };
    Ok(WorkflowBoardApplyCliImportResult {
        card_id: card.summary.card_id.clone(),
        project_id: card.summary.project_id.clone(),
        revision,
        created: outcome.created,
        source_spec_id,
        tasks: card.tasks.clone(),
        historical_receipts,
        unsupported_policies,
        missing_log_notes,
        card,
    })
}

fn render_import(
    card: &str,
    scan: &ScannedCliProject,
    input: &WorkflowBoardApplyCliImportInput,
    now: &str,
) -> Result<RenderedCliImportArtifacts, WorkflowBoardRequestError> {
    let ack_all = input.acknowledge_unsupported_policies == Some(true);
    let ack_keys = if input.acknowledge_unsupported_policies == Some(false) {
        None
    } else {
        input.acknowledged_policies.as_deref()
    };
    build_cli_import_artifacts(card, scan, ack_all, ack_keys, &[], now)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Coordinates transactional SQLite CLI import upsert and write-journaled deliverable staging"
)]
fn commit_cli_import_and_files(
    conn: &Connection,
    ws_root: &std::path::Path,
    tx: CreateTxGuard<'_>,
    project_id: &str,
    authoritative_card_id: &str,
    input: &WorkflowBoardApplyCliImportInput,
    scan: &ScannedCliProject,
    claim: &CliSourceClaim,
    rendered: &RenderedCliImportArtifacts,
    now_iso: &str,
    authority: Option<&AdoptionAuthority<'_>>,
) -> Result<
    (
        legion_persistence::workflow_board_repo::ApplyCliImportOutcome,
        Vec<crate::workflow_board_journal::StagedEntry>,
    ),
    WorkflowBoardRequestError,
> {
    let ws_strategy = input
        .workspace_strategy
        .clone()
        .unwrap_or(WorkspaceStrategy::Root { branch: None });
    let ws_json = serde_json::to_string(&ws_strategy).map_err(|e| internal(e.to_string()))?;
    let model_json = input
        .model_selection
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| internal(e.to_string()))?;
    let rt_str = input.runtime_mode.and_then(|r| enum_as_str(&r));
    let im_str = input.interaction_mode.and_then(|m| enum_as_str(&m));
    let stage_str = enum_as_str(&scan.stage).unwrap_or_else(|| "execute".to_owned());
    let status_str = enum_as_str(&scan.status).unwrap_or_else(|| "blocked".to_owned());
    let current_task_id =
        blocked_task_id(scan).or_else(|| scan.tasks.first().map(|t| t.id.clone()));
    let blocker_reason = scan
        .execution_state
        .blocker
        .clone()
        .or_else(|| scan.tasks.iter().find_map(|t| t.blocker_summary.clone()));
    let acked_at = blocking_policies_acked_at(rendered, now_iso);
    let owned = OwnedCliImportSeeds::build(scan, rendered);
    let decisions = owned.decision_seeds();
    let tasks = owned.task_seeds(&rendered.tasks_digest);
    let planned_checks = owned.planned_check_seeds();
    let check_receipts = owned.check_receipt_seeds();
    let ac_evidence = owned.ac_evidence_seeds();
    let historical_approvals = historical_approval_seeds(scan);
    let rev_id = format!("rev-cli-{}", Uuid::new_v4().simple());
    let next_action = derive_cli_next_action(rendered, current_task_id.as_deref());

    let outcome = apply_cli_import_tx(
        conn,
        &ApplyCliImportInput {
            candidate_card_id: authoritative_card_id,
            revision_id: &rev_id,
            project_id,
            source_cli_spec_id: &scan.spec_id,
            source_cli_dir: &scan.source_cli_dir,
            source_digest: &scan.source_digest,
            title: &scan.title,
            stage: &stage_str,
            status: &status_str,
            brief: &scan.brief,
            workspace_strategy_json: &ws_json,
            worktree_path: None,
            branch: None,
            model_selection_json: model_json.as_deref(),
            runtime_mode: rt_str.as_deref(),
            interaction_mode: im_str.as_deref(),
            spec_digest: &rendered.spec_digest,
            design_digest: Some(&rendered.design_digest),
            plan_digest: Some(&rendered.plan_digest),
            tasks_digest: Some(&rendered.tasks_digest),
            current_task_id: current_task_id.as_deref(),
            blocker_reason: blocker_reason.as_deref(),
            next_action: Some(next_action),
            spec_json: &rendered.spec_json,
            plan_json: Some(&rendered.plan_json),
            unsupported_policies_json: &rendered.unsupported_policies_json,
            acknowledged_policies_json: &rendered.acknowledged_policies_json,
            policies_acknowledged_at: acked_at,
            assurance_policy_json: scan.assurance_policy_json.as_deref(),
            import_provenance_json: &rendered.provenance_json,
            decisions: &decisions,
            tasks: &tasks,
            planned_checks: &planned_checks,
            check_receipts: &check_receipts,
            ac_evidence: &ac_evidence,
            historical_approvals: &historical_approvals,
            historical_review_summary: scan.plan_review_markdown.as_deref(),
            historical_review_at: None,
        },
        now_iso,
    )
    .map_err(map_repo_err)?;
    if outcome.card_id != authoritative_card_id {
        return Err(internal(format!(
            "CLI import allocated unexpected card_id `{}` (expected `{authoritative_card_id}`)",
            outcome.card_id
        )));
    }

    let staged = stage_cli_deliverables_and_commit(
        conn,
        ws_root,
        tx,
        &outcome,
        &scan.title,
        rendered,
        now_iso,
        || {
            verify_claimed_capture(ws_root, scan, claim)?;
            if let Some(authority) = authority {
                authority.require(conn)?;
            }
            Ok(())
        },
    )?;

    Ok((outcome, staged))
}

fn verify_claimed_capture(
    root: &Path,
    scan: &ScannedCliProject,
    claim: &CliSourceClaim,
) -> Result<(), WorkflowBoardRequestError> {
    let current = scan_cli_project(
        root,
        Some(&scan.source_cli_dir),
        Some(&scan.spec_id),
        Some(claim),
    )
    .map_err(|error| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            format!(
                "CLI source could not be revalidated before takeover: {}",
                error.message
            ),
        )
    })?;
    reject_active_run_markers(&current.active_locks)?;
    if current.source_digest != scan.source_digest {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ContractConflict,
            "CLI source changed before takeover. Preview the source again before importing.",
        ));
    }
    claim.verify_commit(&scan.source_cli_dir)
}

fn blocking_policies_acked_at<'a>(
    rendered: &RenderedCliImportArtifacts,
    now_iso: &'a str,
) -> Option<&'a str> {
    let has_blocking = rendered
        .provenance
        .unsupported_policies
        .iter()
        .any(|p| p.blocks_execution);
    let all_blocking_acked = rendered
        .provenance
        .unsupported_policies
        .iter()
        .filter(|p| p.blocks_execution)
        .all(|p| p.status == WorkflowBoardCliImportPolicyStatus::Acknowledged);
    (has_blocking && all_blocking_acked).then_some(now_iso)
}

fn historical_approval_seeds(scan: &ScannedCliProject) -> Vec<CliImportApprovalSeed<'_>> {
    scan.approvals
        .iter()
        .map(|a| CliImportApprovalSeed {
            id: &a.id,
            gate: &a.gate,
            artifact_digest: &a.artifact_digest,
            spec_digest: a.spec_digest.as_deref(),
            plan_digest: a.plan_digest.as_deref(),
            tasks_digest: a.tasks_digest.as_deref(),
            approved_by: &a.approved_by,
            approved_at: &a.approved_at,
            metadata_json: &a.metadata_json,
        })
        .collect()
}

fn derive_cli_next_action(
    rendered: &RenderedCliImportArtifacts,
    current_task_id: Option<&str>,
) -> &'static str {
    if rendered.provenance.adoption.is_some() {
        return "resolve_adoption_mappings";
    }
    if rendered.provenance.unsupported_policies.iter().any(|p| {
        p.blocks_execution
            && p.status
                == legion_contracts::workflow_board::WorkflowBoardCliImportPolicyStatus::Unsupported
    }) {
        "acknowledge_policies"
    } else if current_task_id.is_some() {
        "resolve_blocked_task"
    } else {
        "start_execute"
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Binds the source claim to the journal and SQL commit"
)]
fn stage_cli_deliverables_and_commit(
    conn: &Connection,
    ws_root: &std::path::Path,
    tx: CreateTxGuard<'_>,
    outcome: &legion_persistence::workflow_board_repo::ApplyCliImportOutcome,
    fallback_title: &str,
    rendered: &RenderedCliImportArtifacts,
    now_iso: &str,
    verify_source_claim: impl FnOnce() -> Result<(), WorkflowBoardRequestError>,
) -> Result<Vec<crate::workflow_board_journal::StagedEntry>, WorkflowBoardRequestError> {
    let card_dir = ensure_confined_card_dir(ws_root, &outcome.card_id)?;
    let preserve_existing_deliverables =
        outcome.policy_ack_only || outcome.reused || outcome.ownership_preserved;
    let planning = if preserve_existing_deliverables {
        get_card_planning_detail(conn, &outcome.card_id).ok()
    } else {
        None
    };
    let missing_deliverable = outcome.card_detail.card.external_edit_state.as_deref()
        != Some("deliverable_stale")
        && has_missing_cli_deliverable(
            &card_dir,
            &outcome.card_detail.card,
            planning.as_ref(),
            &rendered.plan_doc.tasks,
        );
    let needs_disk_write = (!outcome.reused && !outcome.ownership_preserved)
        || !card_dir.join("card.json").is_file()
        || !card_dir.join("import-provenance.json").is_file()
        || missing_deliverable;

    let staged = if needs_disk_write {
        let authoritative_prov: Option<WorkflowBoardCliImportProvenance> =
            serde_json::from_str(&outcome.cli_import.import_provenance_json).ok();
        let writes = build_cli_import_journal_writes(
            outcome,
            planning.as_ref(),
            fallback_title,
            rendered,
            authoritative_prov.as_ref(),
            &card_dir,
            preserve_existing_deliverables,
        )?;
        stage_and_write_temp_files(conn, &outcome.card_id, &card_dir, &writes, now_iso)?
    } else {
        Vec::new()
    };

    if let Err(err) = verify_source_claim().and_then(|()| tx.commit()) {
        for entry in &staged {
            remove_confined_staging_file(&entry.card_dir, &entry.journal_id, &entry.staging_path);
        }
        return Err(err);
    }
    Ok(staged)
}

#[cfg(test)]
mod capture_commit_tests {
    use super::*;
    use std::fs;

    #[test]
    fn claimed_cli_capture_rechecks_source_bytes_before_commit()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = tempfile::tempdir()?;
        let cli = root.path().join(".legion-cli");
        let spec = cli.join("specs/request/SPEC.md");
        fs::create_dir_all(spec.parent().ok_or("spec parent")?)?;
        fs::write(
            &spec,
            "---\nid: request\ntitle: Initial request\n---\nInitial intent.\n",
        )?;
        let claim = CliSourceClaim::acquire(&cli)?;
        let capture = scan_cli_project(root.path(), None, Some("request"), Some(&claim))?;
        verify_claimed_capture(root.path(), &capture, &claim)?;

        fs::write(
            &spec,
            "---\nid: request\ntitle: Revised request\n---\nChanged intent.\n",
        )?;
        let refusal = verify_claimed_capture(root.path(), &capture, &claim).expect_err(
            "holding the claim does not establish that the captured files stayed unchanged",
        );
        assert_eq!(
            refusal.code,
            WorkflowBoardRequestErrorCode::ContractConflict
        );
        assert!(
            refusal.message.contains("changed before takeover"),
            "{refusal}"
        );
        claim.verify()?;
        Ok(())
    }
}

fn source_preparation_refusal(
    scan: &crate::workflow_board_cli_scan::ScannedCliProject,
) -> Option<String> {
    scan.task_scope_refusals
        .first()
        .cloned()
        .or_else(|| {
            scan.tasks
                .iter()
                .find_map(|task| task.contract_refusal.clone())
        })
        .or_else(|| unmapped_preparation_reason(scan))
}
