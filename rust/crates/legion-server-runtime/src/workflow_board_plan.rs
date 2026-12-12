#![forbid(unsafe_code)]
//! M2 Plan authoring (`updatePlan`) and content-bound approval (`approvePlan`) service handlers.

#[path = "workflow_board_plan_document.rs"]
mod document;
pub(crate) use document::{
    build_merged_plan_doc, build_plan_writes, verify_plan_artifacts_on_disk,
};

use crate::protected_inputs::refresh_plan_verification_manifest;
use crate::workflow_board_cli_source_guard::require_plan_ready;
use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use legion_contracts::orchestration::PatchValue;
use legion_contracts::workflow_board::{
    WorkflowBoardApprovePlanInput, WorkflowBoardApprovePlanResult, WorkflowBoardPlanDocument,
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowBoardTaskContract,
    WorkflowBoardUpdatePlanInput, WorkflowBoardUpdatePlanResult, WorkflowCardDetail,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::types_m2::ApprovePlanInput;
use legion_persistence::workflow_board_repo::{
    approve_plan, get_card_planning_detail, preview_plan_approval_card_state,
};
use legion_workflows::sha256_prefixed;
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_fs::{
    ensure_confined_card_dir, enumerate_artifact_keys, resolve_card_workspace_root,
    validate_safe_card_id,
};
use crate::workflow_board_hydration::to_approval_receipt;
use crate::workflow_board_hydration_m2::to_card_detail_from_planning;
use crate::workflow_board_journal::{
    JournaledWriteSpec, execute_journaled_writes, read_confined_digest_if_file,
};
use crate::workflow_board_locks::acquire_card_lock;
use crate::workflow_board_plan_inputs::{cleanup_obsolete_task_files, persist_plan_with_journal};
use crate::workflow_board_recovery::{reconcile_card_external_edits, verify_disk_task_contracts};
use crate::workflow_board_render::{parse_stored_spec_fields, render_card_json};
use crate::workflow_board_render_plan::{
    render_design_markdown, render_plan_markdown, render_task_contract_markdown,
};
use crate::workflow_board_snapshot::clear_deliverable_stale_if_clean_and_reload;
use crate::workflow_board_types::{
    check_revision, db_lock_err, internal, map_repo_err, parse_expected_rev,
};

pub(crate) async fn update_plan_impl(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardUpdatePlanInput,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardUpdatePlanResult, WorkflowBoardRequestError> {
    update_plan_guarded_impl(orchestrator, input, None, notify_project).await
}
pub(crate) async fn update_plan_guarded_impl(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardUpdatePlanInput,
    draft_guard: Option<crate::workflow_board_stage_draft::DraftGuard<'_>>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardUpdatePlanResult, WorkflowBoardRequestError> {
    let card_id = validate_safe_card_id(input.card_id.as_str())?;
    let _card_guard = acquire_card_lock(orchestrator, card_id).await;
    let now_iso = utc_now_iso();
    let expected_rev_i64 = parse_expected_rev(input.expected_revision)?;

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    if let Some(guard) = draft_guard {
        guard.require_stage(
            &conn,
            card_id,
            legion_contracts::workflow_board::WorkflowBoardStageDraftStage::Plan,
        )?;
    }
    let invalidated = reconcile_card_external_edits(&conn, card_id, &now_iso)?;
    let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
    if invalidated {
        notify_project(&planning.card_detail.card.project_id);
    }
    check_revision(
        card_id,
        planning.card_detail.card.revision,
        input.expected_revision,
    )?;

    let ws_root = resolve_card_workspace_root(&conn, &planning.card_detail.card)?;
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    let existing_keys = enumerate_artifact_keys(&ws_root, card_id);
    let existing_detail = to_card_detail_from_planning(&planning, existing_keys)?;
    let source_omits_granularity = existing_detail
        .cli_import
        .as_ref()
        .and_then(|source| source.adoption.as_ref())
        .is_some_and(
            legion_persistence::workflow_board_repo::cli_adoption_plan_mapping::source_omits_granularity,
        );
    let (authored_input, mut merged_doc) = authored_plan_update(&existing_detail, input, &now_iso);
    if source_omits_granularity {
        if input.granularity.is_some() {
            return Err(crate::workflow_board_types::wb_err(
                WorkflowBoardRequestErrorCode::InvalidInput,
                "Task granularity is unset in the adopted source",
            ));
        }
        merged_doc.granularity = None;
    }
    validate_check_task_bindings(&merged_doc)?;
    crate::workflow_board_immutable_route::validate_plan(&merged_doc)?;
    crate::workflow_board_risk_probe::validate(&merged_doc)?;
    crate::workflow_board_retirement::validate(&merged_doc)?;
    if let Some(artifacts) = &merged_doc.preparation_artifacts {
        crate::workflow_board_preparation::validate_artifacts(artifacts)?;
    }
    if let (Some(previous), Some(next)) = (
        existing_detail
            .plan
            .as_ref()
            .and_then(|p| p.preparation_artifacts.as_ref()),
        merged_doc.preparation_artifacts.as_ref(),
    ) {
        crate::workflow_board_preparation::validate_versions(previous, next)?;
    }

    let (plan_json, plan_digest, design_digest, writes) =
        build_plan_writes(card_id, &planning.card_detail.card, &merged_doc, &now_iso)?;

    let updated = persist_plan_with_journal(
        &conn,
        card_id,
        &card_dir,
        &writes,
        expected_rev_i64,
        &authored_input,
        &plan_json,
        &plan_digest,
        &design_digest,
        &now_iso,
        draft_guard,
    )?;
    let updated = clear_deliverable_stale_if_clean_and_reload(&conn, card_id, updated, &now_iso)?;

    cleanup_obsolete_task_files(&conn, &card_dir, &updated);
    refresh_plan_verification_manifest(&ws_root, &card_dir, &updated, &now_iso);
    notify_project(&updated.card_detail.card.project_id);
    let keys = enumerate_artifact_keys(&ws_root, card_id);
    let detail = to_card_detail_from_planning(&updated, keys)?;
    Ok(WorkflowBoardUpdatePlanResult {
        card_id: detail.summary.card_id.clone(),
        revision: detail.summary.revision,
        plan_digest: detail.plan.as_ref().and_then(|p| p.plan_digest.clone()),
        spec_approval: detail.spec_approval.clone(),
        plan_approval: detail.plan_approval.clone(),
        lenses: detail.lenses.clone(),
        alternatives: detail.alternatives.clone(),
        selected_alternative_id: detail.selected_alternative_id.clone(),
        selection_rationale: detail.selection_rationale.clone(),
        strategy: detail.strategy,
        strategy_metadata: detail.strategy_metadata.clone(),
        granularity: detail.granularity,
        tasks: detail.tasks.clone(),
        ac_mappings: detail.ac_mappings.clone(),
        card: detail,
    })
}

fn authored_plan_update<'a>(
    existing: &WorkflowCardDetail,
    input: &'a WorkflowBoardUpdatePlanInput,
    now: &str,
) -> (
    Cow<'a, WorkflowBoardUpdatePlanInput>,
    WorkflowBoardPlanDocument,
) {
    let adopted = existing
        .cli_import
        .as_ref()
        .is_some_and(|source| source.adoption.is_some());
    let mut input = Cow::Borrowed(input);
    if adopted
        && input
            .tasks
            .iter()
            .flatten()
            .any(|task| task.status.is_some())
    {
        for task in input.to_mut().tasks.iter_mut().flatten() {
            task.status = None;
        }
    }
    let mut plan = build_merged_plan_doc(existing.plan.as_ref(), &input, now);
    if adopted {
        // Mapped source contracts contain authored facts. Native task progress is relational.
        for task in &mut plan.tasks {
            task.status = None;
        }
    }
    (input, plan)
}

fn validate_check_task_bindings(
    plan: &WorkflowBoardPlanDocument,
) -> Result<(), WorkflowBoardRequestError> {
    for check in &plan.checks {
        let Some(owner) = check.owner_task_id.as_ref() else {
            continue;
        };
        let exact = plan
            .tasks
            .iter()
            .find(|task| &task.task_id == owner)
            .and_then(|task| task.verification_commands.as_ref())
            .is_some_and(|commands| commands.contains(&check.argv));
        if !exact {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!(
                    "Planned Check `{}` must match a verification command of task `{owner}`",
                    check.id
                ),
            ));
        }
    }
    Ok(())
}

pub(crate) async fn approve_plan_impl(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardApprovePlanInput,
    approved_by: &str,
    session: Option<&str>,
    component_asset_catalog: Option<&std::path::Path>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardApprovePlanResult, WorkflowBoardRequestError> {
    let card_id = validate_safe_card_id(input.card_id.as_str())?;
    let _card_guard = acquire_card_lock(orchestrator, card_id).await;
    let now_iso = utc_now_iso();
    let expected_rev_i64 = parse_expected_rev(input.expected_revision)?;

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    crate::workflow_board_approvals::require_approval_session(&conn, approved_by, session)?;
    let invalidated = reconcile_card_external_edits(&conn, card_id, &now_iso)?;
    let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
    let current = &planning.card_detail;
    if invalidated {
        notify_project(&current.card.project_id);
    }
    check_revision(card_id, current.card.revision, input.expected_revision)?;
    validate_approve_plan_preconditions(current)?;

    let ws_root = resolve_card_workspace_root(&conn, &current.card)?;
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    verify_plan_artifacts_on_disk(&card_dir, card_id, &planning)?;

    require_plan_ready(&conn, &ws_root, &current.card)?;

    let preview = preview_plan_approval_card_state(&conn, &planning).map_err(map_repo_err)?;
    let fields = parse_stored_spec_fields(&current.card.spec_json);
    let mut next_card = current.card.clone();
    next_card.revision += 1;
    "execute".clone_into(&mut next_card.stage);
    next_card.status = preview.status;
    next_card.blocker_reason = preview.blocker_reason;
    next_card.tasks_digest = Some(preview.tasks_digest);
    next_card.next_action = Some(preview.next_action);
    now_iso.clone_into(&mut next_card.updated_at);
    let card_json = render_card_json(&next_card, &fields)?;
    let writes = vec![JournaledWriteSpec {
        key: "card.json".to_owned(),
        bytes: card_json.as_bytes().to_vec(),
        expected_digest: sha256_prefixed(card_json.as_bytes()),
        revision: Some(next_card.revision),
    }];

    let rev_id = format!("rev-{}", Uuid::new_v4().simple());
    let app_id = format!("apr-{}", Uuid::new_v4().simple());
    let updated = execute_journaled_writes(&conn, card_id, &card_dir, &writes, &now_iso, |tx| {
        crate::workflow_board_approvals::require_approval_session(tx, approved_by, session)?;
        crate::workflow_board_cli_component_assurance::require_current_asset(
            tx,
            component_asset_catalog,
            card_id,
        )?;

        require_plan_ready(tx, &ws_root, &current.card)?;
        approve_plan(
            tx,
            &ApprovePlanInput {
                card_id,
                revision_id: &rev_id,
                approval_id: &app_id,
                expected_revision: expected_rev_i64,
                expected_spec_digest: input.expected_spec_digest.as_deref(),
                expected_plan_digest: input.expected_plan_digest.as_deref(),
                approved_by,
            },
            &now_iso,
        )
        .map_err(map_repo_err)?;
        crate::workflow_board_approvals::record_approval_session(tx, &app_id, session)?;
        get_card_planning_detail(tx, card_id).map_err(map_repo_err)
    })?;
    let updated = clear_deliverable_stale_if_clean_and_reload(&conn, card_id, updated, &now_iso)?;

    let receipt = updated
        .card_detail
        .approvals
        .iter()
        .find(|a| a.id == app_id)
        .map(to_approval_receipt)
        .transpose()?
        .ok_or_else(|| internal("Newly recorded plan approval receipt missing"))?;

    cleanup_obsolete_task_files(&conn, &card_dir, &updated);
    refresh_plan_verification_manifest(&ws_root, &card_dir, &updated, &now_iso);
    notify_project(&updated.card_detail.card.project_id);
    let keys = enumerate_artifact_keys(&ws_root, card_id);
    let detail = to_card_detail_from_planning(&updated, keys)?;
    Ok(WorkflowBoardApprovePlanResult {
        card_id: detail.summary.card_id.clone(),
        revision: detail.summary.revision,
        plan_approval: receipt,
        card: detail,
    })
}

fn validate_approve_plan_preconditions(
    current: &legion_persistence::workflow_board_repo::types::CardDetail,
) -> Result<(), WorkflowBoardRequestError> {
    if matches!(
        current.card.status.as_str(),
        "paused" | "completed" | "shipped"
    ) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            format!(
                "Cannot approve plan while card status is `{}`",
                current.card.status
            ),
        ));
    }
    if !current
        .approvals
        .iter()
        .any(|a| a.gate == "spec" && a.status == "valid")
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::SpecNotApproved,
            "cannot approve plan without a valid spec approval",
        ));
    }
    if current.card.stage != "plan" {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            format!(
                "Cannot approve plan in stage `{}` with status `{}`",
                current.card.stage, current.card.status
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "workflow_board_plan/required_output_tests.rs"]
mod required_output_tests;
