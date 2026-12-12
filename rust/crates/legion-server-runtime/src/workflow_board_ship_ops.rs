#![forbid(unsafe_code)]
//! Human-only Ship & Review handlers (`resolveFinding`, `recordManualAcceptance`, `approveDelivery`).

use std::sync::Arc;

use legion_contracts::workflow_board::{
    WorkflowBoardApproveDeliveryInput, WorkflowBoardApproveDeliveryResult, WorkflowBoardCardStatus,
    WorkflowBoardDeliveryStatus, WorkflowBoardRecordManualAcceptanceInput,
    WorkflowBoardRecordManualAcceptanceResult, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, WorkflowBoardResolveFindingInput,
    WorkflowBoardResolveFindingResult,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::types_m3::{
    ApproveDeliveryInput, CardExecutionDetail, RecordManualAcceptanceInput, ResolveFindingInput,
};
use legion_persistence::workflow_board_repo::{
    get_card_detail, get_card_execution_detail, record_manual_acceptance, resolve_finding,
};
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
#[path = "workflow_board_ship_journal.rs"]
mod journal;
use crate::workflow_board_diff::get_card_diff_impl;
use crate::workflow_board_fs::{
    ensure_confined_card_dir, resolve_card_workspace_root, validate_safe_card_id,
};
use crate::workflow_board_hydration::to_approval_receipt;
use crate::workflow_board_hydration_m3::load_hydrated_card_detail;
use crate::workflow_board_locks::acquire_card_lock;
use crate::workflow_board_recovery::reconcile_card_external_edits;
use crate::workflow_board_snapshot::{
    reconcile_card_and_snapshot, reconcile_evidence_source_captures, resolve_head_commit_sha,
};
use crate::workflow_board_types::{
    check_revision, db_lock_err, enum_as_str, internal, map_repo_err, parse_expected_rev,
};

fn ensure_human_client_caller(caller_kind: &str) -> Result<(), WorkflowBoardRequestError> {
    let trimmed = caller_kind.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("thread:")
        || trimmed.starts_with("mcp")
        || trimmed.starts_with("peer-link:")
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            format!("Human client caller required; `{trimmed}` is not permitted"),
        ));
    }
    Ok(())
}

pub(crate) async fn resolve_finding_impl(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardResolveFindingInput,
    resolved_by: &str,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardResolveFindingResult, WorkflowBoardRequestError> {
    ensure_human_client_caller(resolved_by)?;
    let card_id = validate_safe_card_id(input.card_id.as_str())?;
    let _guard = acquire_card_lock(orchestrator, card_id).await;
    let now_iso = utc_now_iso();
    let expected_rev_i64 = parse_expected_rev(input.expected_revision)?;
    let disp_str = enum_as_str(&input.disposition).ok_or_else(|| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            "Invalid finding disposition",
        )
    })?;

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let invalidated = reconcile_card_external_edits(&conn, card_id, &now_iso)?;
    let current = get_card_execution_detail(&conn, card_id).map_err(map_repo_err)?;
    if invalidated {
        notify_project(&current.planning.card_detail.card.project_id);
    }
    check_revision(
        card_id,
        current.planning.card_detail.card.revision,
        input.expected_revision,
    )?;

    let ws_root = resolve_card_workspace_root(&conn, &current.planning.card_detail.card)?;
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    let rev_id = format!("rev-{}", Uuid::new_v4().simple());
    let updated = journal::commit(&conn, &card_dir, &now_iso, &notify_project, |tx| {
        resolve_finding(
            tx,
            &ResolveFindingInput {
                card_id,
                revision_id: &rev_id,
                expected_revision: expected_rev_i64,
                review_id: input.review_id.as_deref(),
                finding_id: input.finding_id.trim(),
                disposition: &disp_str,
                reason: input.reason.as_deref(),
                resolved_by,
            },
            &now_iso,
        )
        .map_err(map_repo_err)
    })?;

    notify_project(&updated.planning.card_detail.card.project_id);
    let detail = load_hydrated_card_detail(&conn, &ws_root, card_id)?;
    let review_report = detail
        .review_report
        .clone()
        .ok_or_else(|| internal("Review report missing after resolveFinding"))?;
    let finding = review_report
        .findings
        .iter()
        .find(|f| f.id == input.finding_id.trim())
        .cloned()
        .ok_or_else(|| internal("Resolved finding missing from review report"))?;

    Ok(WorkflowBoardResolveFindingResult {
        card_id: detail.summary.card_id.clone(),
        revision: detail.summary.revision,
        finding,
        review_report,
        card: detail,
    })
}

fn require_acceptance_session(
    conn: &rusqlite::Connection,
    card: &str,
    criterion: &str,
    actor: &str,
    session: Option<&str>,
) -> Result<(), WorkflowBoardRequestError> {
    if session.is_none()
        && legion_persistence::workflow_board_repo::check_observation::requires_authenticated_claim(
            conn, card, criterion,
        )
        .map_err(map_repo_err)?
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            "Check observation requires a current authenticated human session",
        ));
    }
    crate::workflow_board_approvals::require_approval_session(conn, actor, session)
}

pub(crate) async fn record_manual_acceptance_impl(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardRecordManualAcceptanceInput,
    observed_by: &str,
    session: Option<&str>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardRecordManualAcceptanceResult, WorkflowBoardRequestError> {
    ensure_human_client_caller(observed_by)?;
    let card_id = validate_safe_card_id(input.card_id.as_str())?;
    let _guard = acquire_card_lock(orchestrator, card_id).await;
    let now_iso = utc_now_iso();
    let expected_rev_i64 = parse_expected_rev(input.expected_revision)?;
    let verdict_str = enum_as_str(&input.verdict).ok_or_else(|| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            "Invalid manual acceptance verdict",
        )
    })?;

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    require_acceptance_session(
        &conn,
        card_id,
        input.criterion_id.trim(),
        observed_by,
        session,
    )?;

    let current = get_card_execution_detail(&conn, card_id).map_err(map_repo_err)?;
    check_revision(
        card_id,
        current.planning.card_detail.card.revision,
        input.expected_revision,
    )?;
    let ws_root = resolve_card_workspace_root(&conn, &current.planning.card_detail.card)?;
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    let (snapshot_invalidated, _) =
        reconcile_card_and_snapshot(&conn, card_id, &ws_root, &now_iso)?;
    let capture_invalidated =
        reconcile_evidence_source_captures(&conn, card_id, &ws_root, &now_iso, &notify_project)?;
    if snapshot_invalidated {
        notify_project(&current.planning.card_detail.card.project_id);
    }
    if snapshot_invalidated || capture_invalidated {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ExternalEditDetected,
            "Source or supporting evidence changed. Refresh and verify the current source before recording acceptance.",
        ));
    }

    let rev_id = format!("rev-{}", Uuid::new_v4().simple());
    let updated = journal::commit(&conn, &card_dir, &now_iso, &notify_project, |tx| {
        persist_manual_observation(
            tx,
            &RecordManualAcceptanceInput {
                expected_procedure_digest: input.expected_procedure_digest.as_deref(),
                boundary: input.boundary.as_ref().and_then(enum_as_str).as_deref(),
                applicability_observation: input.applicability_observation.as_deref(),
                card_id,
                revision_id: &rev_id,
                expected_revision: expected_rev_i64,
                criterion_id: input.criterion_id.trim(),
                verdict: &verdict_str,
                note: input.note.as_deref(),
                evidence_ref: input.evidence_ref.as_deref(),
                evidence_digest: input.evidence_digest.as_deref(),
                expected_product_snapshot_digest: input.expected_product_snapshot_digest.as_deref(),
                observed_by,
            },
            &ws_root,
            session,
            &now_iso,
        )
    })?;
    notify_project(&updated.planning.card_detail.card.project_id);
    let detail = load_hydrated_card_detail(&conn, &ws_root, card_id)?;
    let observation = detail
        .ac_observations
        .iter()
        .find(|o| o.criterion_id == input.criterion_id.trim())
        .cloned()
        .ok_or_else(|| internal("Recorded AC observation missing"))?;
    let ship_readiness = detail
        .ship_readiness
        .clone()
        .ok_or_else(|| internal("Ship readiness missing"))?;

    Ok(WorkflowBoardRecordManualAcceptanceResult {
        card_id: detail.summary.card_id.clone(),
        revision: detail.summary.revision,
        observation,
        ship_readiness,
        card: detail,
    })
}

pub(crate) async fn approve_delivery_impl(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardApproveDeliveryInput,
    approved_by: &str,
    session: Option<&str>,
    component_asset_catalog: Option<&std::path::Path>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardApproveDeliveryResult, WorkflowBoardRequestError> {
    ensure_human_client_caller(approved_by)?;
    let card_id = validate_safe_card_id(input.card_id.as_str())?;
    let _guard = acquire_card_lock(orchestrator, card_id).await;
    let now_iso = utc_now_iso();
    let expected_rev_i64 = parse_expected_rev(input.expected_revision)?;
    let checkout =
        crate::workflow_board_delivery_commit::lock_checkout(orchestrator, card_id).await?;
    let workspace = checkout.root();

    {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        crate::workflow_board_approvals::require_approval_session(&conn, approved_by, session)?;
        let current = get_card_detail(&conn, card_id).map_err(map_repo_err)?;
        check_revision(card_id, current.card.revision, input.expected_revision)?;
    }
    let diff = get_card_diff_impl(
        orchestrator,
        &legion_contracts::workflow_board::WorkflowBoardGetCardDiffInput {
            card_id: input.card_id.clone(),
            task_id: None,
            include_patches: Some(false),
        },
    )
    .ok();

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    crate::workflow_board_approvals::require_approval_session(&conn, approved_by, session)?;
    let current = get_card_detail(&conn, card_id).map_err(map_repo_err)?;
    let card = &current.card;
    check_revision(card_id, card.revision, input.expected_revision)?;
    let ws_root = resolve_card_workspace_root(&conn, card)?;
    if ws_root.canonicalize().ok().as_deref() != Some(workspace) {
        return Err(internal(
            "Acceptance checkout changed; refresh before accepting",
        ));
    }
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    let (snapshot_invalidated, snapshot) =
        reconcile_card_and_snapshot(&conn, card_id, &ws_root, &now_iso)?;
    reconcile_evidence_source_captures(&conn, card_id, &ws_root, &now_iso, &notify_project)?;
    if snapshot_invalidated {
        notify_project(&card.project_id);
    }
    let commit_sha = resolve_head_commit_sha(&ws_root);
    let commit_proof = checkout.capture(&conn, commit_sha.as_deref(), &snapshot);
    if let Some(diff) = &diff {
        validate_delivery_diff_endpoint(
            diff.product_snapshot_digest.as_deref(),
            diff.base_ref.as_deref(),
            &snapshot,
            commit_sha.as_deref(),
        )?;
    }
    let diff_digest = diff.and_then(|diff| diff.diff_digest);

    let rev_id = format!("rev-{}", Uuid::new_v4().simple());
    let app_id = format!("apr-{}", Uuid::new_v4().simple());
    let del_id = format!("del-{}", Uuid::new_v4().simple());
    let updated = journal::commit(&conn, &card_dir, &now_iso, &notify_project, |tx| {
        persist_delivery_approval(
            tx,
            &ApproveDeliveryInput {
                card_id,
                revision_id: &rev_id,
                approval_id: &app_id,
                delivery_receipt_id: &del_id,
                expected_revision: expected_rev_i64,
                expected_product_snapshot_digest: input.expected_product_snapshot_digest.as_deref(),
                commit_sha: commit_sha.as_deref(),
                diff_digest: diff_digest.as_deref(),
                note: input.note.as_deref(),
                approved_by,
            },
            session,
            &now_iso,
            &ws_root,
            commit_proof.as_ref(),
            component_asset_catalog,
        )
    })?;

    let delivery_approval = recorded_delivery_approval(&updated, &app_id)?;

    notify_project(&updated.planning.card_detail.card.project_id);
    let detail = load_hydrated_card_detail(&conn, &ws_root, card_id)?;
    let delivery_receipt = detail
        .delivery_receipt
        .clone()
        .ok_or_else(|| internal("Newly recorded delivery receipt missing"))?;

    Ok(WorkflowBoardApproveDeliveryResult {
        card_id: detail.summary.card_id.clone(),
        revision: detail.summary.revision,
        status: WorkflowBoardCardStatus::Completed,
        delivery_status: WorkflowBoardDeliveryStatus::Shipped,
        delivery_receipt,
        delivery_approval,
        card: detail,
    })
}

fn recorded_delivery_approval(
    detail: &CardExecutionDetail,
    id: &str,
) -> Result<legion_contracts::workflow_board::WorkflowBoardApprovalReceipt, WorkflowBoardRequestError>
{
    detail
        .planning
        .card_detail
        .approvals
        .iter()
        .find(|approval| approval.id == id)
        .map(to_approval_receipt)
        .transpose()?
        .ok_or_else(|| internal("Newly recorded delivery approval missing"))
}

fn persist_manual_observation(
    conn: &rusqlite::Connection,
    input: &RecordManualAcceptanceInput<'_>,
    root: &std::path::Path,
    session: Option<&str>,
    now: &str,
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    crate::workflow_board_cli_source_guard::require_current(conn, input.card_id, root)?;
    require_acceptance_session(
        conn,
        input.card_id,
        input.criterion_id,
        input.observed_by,
        session,
    )?;
    let result = record_manual_acceptance(conn, input, now).map_err(map_repo_err)?;
    crate::workflow_board_cli_source_guard::require_current(conn, input.card_id, root)?;
    Ok(result)
}

fn persist_delivery_approval(
    conn: &rusqlite::Connection,
    input: &ApproveDeliveryInput<'_>,
    session: Option<&str>,
    now_iso: &str,
    root: &std::path::Path,
    proof: Option<&crate::workflow_board_delivery_commit::CapturedCommit>,
    component_asset_catalog: Option<&std::path::Path>,
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    let tx = conn;
    crate::workflow_board_approvals::require_approval_session(tx, input.approved_by, session)?;
    crate::workflow_board_cli_source_guard::require_current(tx, input.card_id, root)?;
    let card = get_card_detail(tx, input.card_id)
        .map_err(map_repo_err)?
        .card;
    crate::workflow_board_cli_component_assurance::require_delivery_current(
        tx,
        component_asset_catalog,
        &card,
    )?;
    crate::workflow_board_delivery_commit::ensure_current(root, proof)?;
    let bound = proof.map(|proof| {
        legion_persistence::workflow_board_repo::delivery_commit_proofs::ExactDeliveryCommitProof {
            commit_sha: &proof.commit_sha,
            snapshot_digest: &proof.snapshot_digest,
            source_digest: &proof.source_digest,
        }
    });
    legion_persistence::workflow_board_repo::delivery_commit_proofs::approve_delivery_with_commit_proof(tx,input,bound.as_ref(),now_iso).map_err(map_repo_err)?;
    crate::workflow_board_approvals::record_approval_session(tx, input.approval_id, session)?;
    let detail = get_card_execution_detail(tx, input.card_id).map_err(map_repo_err)?;
    crate::workflow_board_delivery_commit::ensure_current(root, proof)?;
    crate::workflow_board_cli_source_guard::require_current(tx, input.card_id, root)?;
    crate::workflow_board_cli_component_assurance::require_delivery_current(
        tx,
        component_asset_catalog,
        &card,
    )?;
    Ok(detail)
}

fn validate_delivery_diff_endpoint(
    diff_snapshot: Option<&str>,
    diff_head: Option<&str>,
    current_snapshot: &str,
    current_head: Option<&str>,
) -> Result<(), WorkflowBoardRequestError> {
    if diff_snapshot.is_some_and(|snapshot| snapshot != current_snapshot)
        || diff_head != current_head
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ExternalEditDetected,
            "Source changed while preparing acceptance. Refresh and verify the current source before accepting.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_diff_must_match_final_reconciled_source_endpoint() {
        assert!(
            validate_delivery_diff_endpoint(Some("new"), Some("head"), "new", Some("head")).is_ok()
        );
        assert!(validate_delivery_diff_endpoint(Some("new"), None, "new", None).is_ok());
        for (snapshot, head) in [(Some("old"), Some("head")), (Some("new"), Some("old-head"))] {
            let error = validate_delivery_diff_endpoint(snapshot, head, "new", Some("head"))
                .expect_err("metadata from a different source endpoint must block acceptance");
            assert_eq!(
                error.code,
                WorkflowBoardRequestErrorCode::ExternalEditDetected
            );
        }
    }
}
