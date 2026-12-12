use super::{
    AdoptionAuthority, ApplyCliImportInput, CliImportApprovalSeed, CliSourceClaim, Connection,
    CreateTxGuard, OwnedCliImportSeeds, Path, RenderedCliImportArtifacts, ScannedCliProject, Uuid,
    WorkflowBoardApplyCliImportInput, WorkflowBoardCliImportPolicyStatus,
    WorkflowBoardCliImportProvenance, WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
    WorkspaceStrategy, apply_cli_import_tx, blocked_task_id, build_cli_import_artifacts,
    build_cli_import_journal_writes, ensure_confined_card_dir, enum_as_str,
    get_card_planning_detail, has_missing_cli_deliverable, internal, map_repo_err,
    reject_active_run_markers, remove_confined_staging_file, scan_cli_project,
    stage_and_write_temp_files, unmapped_preparation_reason,
};

#[expect(
    clippy::too_many_arguments,
    reason = "Coordinates transactional SQLite CLI import upsert and write-journaled deliverable staging"
)]
pub(super) fn commit_cli_import_and_files(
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

pub(super) fn verify_claimed_capture(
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

pub(super) fn blocking_policies_acked_at<'a>(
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

pub(super) fn historical_approval_seeds(
    scan: &ScannedCliProject,
) -> Vec<CliImportApprovalSeed<'_>> {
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

pub(super) fn derive_cli_next_action(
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
pub(super) fn stage_cli_deliverables_and_commit(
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

pub(super) fn render_import(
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

pub(super) fn source_preparation_refusal(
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
