#![forbid(unsafe_code)]
//! M2 Plan authoring (`updatePlan`) and content-bound approval (`approvePlan`) service handlers.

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

pub(crate) fn build_merged_plan_doc(
    prior: Option<&WorkflowBoardPlanDocument>,
    input: &WorkflowBoardUpdatePlanInput,
    now_iso: &str,
) -> WorkflowBoardPlanDocument {
    let mut doc = prior.cloned().unwrap_or_else(|| WorkflowBoardPlanDocument {
        required_preventive_controls: None,
        exclusive_resources: None,
        immutable_check_candidates: None,
        preparation_artifacts: None,
        acceptance_method_catalog: None,
        lenses: Vec::new(),
        alternatives: Vec::new(),
        alternatives_revision_count: 0,
        selected_alternative_id: None,
        selection_rationale: None,
        strategy: None,
        strategy_rationale: None,
        strategy_metadata: None,
        granularity: None,
        tasks: Vec::new(),
        checks: Vec::new(),
        ac_mappings: Vec::new(),
        plan_digest: None,
        tasks_digest: None,
        updated_at: now_iso.to_owned(),
    });
    if let Some(ref lenses) = input.lenses {
        doc.lenses.clone_from(lenses);
    }
    if let Some(ref alts) = input.alternatives {
        doc.alternatives.clone_from(alts);
        if let Some(ref sel) = doc.selected_alternative_id
            && !alts.iter().any(|a| a.id.trim() == sel.trim())
        {
            doc.selected_alternative_id = None;
            doc.selection_rationale = None;
        }
    }
    match &input.selected_alternative_id {
        PatchValue::Absent => {}
        PatchValue::Null => {
            doc.selected_alternative_id = None;
            doc.selection_rationale = None;
        }
        PatchValue::Set(id) => doc.selected_alternative_id = Some(id.clone()),
    }
    if let Some(ref rat) = input.selection_rationale {
        doc.selection_rationale = Some(rat.clone());
    }
    if input.revise_alternatives_feedback.is_some() {
        doc.alternatives_revision_count = (doc.alternatives_revision_count + 1).min(1);
    }
    if input.strategy.is_some() {
        doc.strategy = input.strategy;
    }
    if let Some(ref srat) = input.strategy_rationale {
        doc.strategy_rationale = Some(srat.clone());
    }
    if let Some(ref smeta) = input.strategy_metadata {
        doc.strategy_metadata = Some(crate::workflow_board_risk_probe::merge(
            doc.strategy_metadata.as_ref(),
            smeta,
        ));
    }
    if input.granularity.is_some() {
        doc.granularity = input.granularity;
    }
    if let Some(ref tasks) = input.tasks {
        doc.tasks = tasks
            .iter()
            .cloned()
            .map(|mut task| {
                if let Some(prior) = doc.tasks.iter().find(|prior| prior.task_id == task.task_id) {
                    if task.required_outputs.is_none() {
                        task.required_outputs.clone_from(&prior.required_outputs);
                    }
                    if task.testing_intent.is_none() {
                        task.testing_intent.clone_from(&prior.testing_intent);
                    }
                }
                merge_order_evidence(&mut task, &doc.tasks);
                task
            })
            .collect();
    }
    if let Some(ref checks) = input.checks {
        doc.checks.clone_from(checks);
    }
    if let Some(ref mappings) = input.ac_mappings {
        doc.ac_mappings.clone_from(mappings);
    }
    merge_optional_plan_contracts(&mut doc, input);
    now_iso.clone_into(&mut doc.updated_at);
    doc
}

fn merge_optional_plan_contracts(
    doc: &mut WorkflowBoardPlanDocument,
    input: &WorkflowBoardUpdatePlanInput,
) {
    if let Some(controls) = &input.required_preventive_controls {
        doc.required_preventive_controls = Some(controls.clone());
    }
    if let Some(candidates) = &input.immutable_check_candidates {
        doc.immutable_check_candidates = Some(candidates.clone());
    }
    if let Some(catalog) = &input.acceptance_method_catalog {
        doc.acceptance_method_catalog = Some(catalog.clone());
    }
    if let Some(resources) = &input.exclusive_resources {
        doc.exclusive_resources = Some(resources.clone());
    }
    if let Some(artifacts) = &input.preparation_artifacts {
        doc.preparation_artifacts = Some(artifacts.clone());
    }
}

fn merge_order_evidence(
    task: &mut WorkflowBoardTaskContract,
    prior_tasks: &[WorkflowBoardTaskContract],
) {
    let Some(intent) = &mut task.testing_intent else {
        return;
    };
    if intent.order_evidence.is_absent()
        && let Some(previous) = prior_tasks
            .iter()
            .find(|prior| prior.task_id == task.task_id)
            .and_then(|prior| prior.testing_intent.as_ref())
    {
        intent.order_evidence.clone_from(&previous.order_evidence);
    }
    if matches!(intent.order_evidence, PatchValue::Null) {
        intent.order_evidence = PatchValue::Absent;
    }
}

pub(crate) fn build_plan_writes(
    card_id: &str,
    current_card: &legion_persistence::workflow_board_repo::types::CardRow,
    merged_doc: &WorkflowBoardPlanDocument,
    now_iso: &str,
) -> Result<(String, String, String, Vec<JournaledWriteSpec>), WorkflowBoardRequestError> {
    if let Some(controls) = &merged_doc.required_preventive_controls {
        legion_contracts::workflow_board::validate_required_preventive_controls(
            controls,
            Some(&merged_doc.checks),
        )
        .map_err(crate::workflow_board_preparation::invalid)?;
    }
    if let Some(resources) = &merged_doc.exclusive_resources {
        legion_contracts::workflow_board::validate_workflow_board_resources(
            resources,
            Some(&merged_doc.tasks),
        )
        .map_err(crate::workflow_board_preparation::invalid)?;
    }
    for task in &merged_doc.tasks {
        crate::workflow_board_required_outputs::validate_task_outputs(task)?;
    }
    let design_md = render_design_markdown(card_id, &current_card.title, merged_doc);
    let design_digest = sha256_prefixed(design_md.as_bytes());
    let plan_md = render_plan_markdown(card_id, &current_card.title, merged_doc);
    let plan_digest = sha256_prefixed(plan_md.as_bytes());
    let mut final_doc = merged_doc.clone();
    final_doc.plan_digest = Some(plan_digest.clone());
    let plan_json = serde_json::to_string(&final_doc).map_err(|e| internal(e.to_string()))?;

    let mut next_card = current_card.clone();
    next_card.revision += 1;
    if matches!(next_card.stage.as_str(), "execute" | "ship") {
        "plan".clone_into(&mut next_card.stage);
        next_card.next_action = Some("revise_plan".to_owned());
    }
    next_card.design_digest = Some(design_digest.clone());
    next_card.plan_digest = Some(plan_digest.clone());
    next_card.plan_json = Some(plan_json.clone());
    now_iso.clone_into(&mut next_card.updated_at);
    let fields = parse_stored_spec_fields(&next_card.spec_json);
    let card_json = render_card_json(&next_card, &fields)?;

    let mut writes = vec![
        JournaledWriteSpec {
            key: "design.md".to_owned(),
            bytes: design_md.into_bytes(),
            expected_digest: design_digest.clone(),
            revision: Some(next_card.revision),
        },
        JournaledWriteSpec {
            key: "plan.md".to_owned(),
            bytes: plan_md.into_bytes(),
            expected_digest: plan_digest.clone(),
            revision: Some(next_card.revision),
        },
        JournaledWriteSpec {
            key: "card.json".to_owned(),
            bytes: card_json.as_bytes().to_vec(),
            expected_digest: sha256_prefixed(card_json.as_bytes()),
            revision: Some(next_card.revision),
        },
    ];
    for task in &merged_doc.tasks {
        let task_md = render_task_contract_markdown(card_id, task);
        let task_digest = sha256_prefixed(task_md.as_bytes());
        writes.push(JournaledWriteSpec {
            key: format!("tasks/{}.md", task.task_id),
            bytes: task_md.into_bytes(),
            expected_digest: task_digest,
            revision: Some(next_card.revision),
        });
    }
    Ok((plan_json, plan_digest, design_digest, writes))
}

pub(crate) fn verify_plan_artifacts_on_disk(
    card_dir: &Path,
    card_id: &str,
    planning: &legion_persistence::workflow_board_repo::types_m2::CardPlanningDetail,
) -> Result<(), WorkflowBoardRequestError> {
    let card = &planning.card_detail.card;
    for (file, expected) in [
        ("plan.md", card.plan_digest.as_deref()),
        ("design.md", card.design_digest.as_deref()),
    ] {
        if let Some(dg) = expected
            && read_confined_digest_if_file(card_dir, &card_dir.join(file))?.as_deref() != Some(dg)
        {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::DigestMismatch,
                format!("{file} on disk does not match persisted digest"),
            ));
        }
    }
    if !verify_disk_task_contracts(card_dir, card_id, planning) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::DigestMismatch,
            "Task contract markdown under tasks/*.md on disk does not match persisted plan",
        ));
    }
    Ok(())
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
mod required_output_tests {
    use super::*;

    #[test]
    fn task_updates_preserve_omitted_contract_fields_and_allow_explicit_clear()
    -> Result<(), serde_json::Error> {
        let testing_intent = serde_json::json!({
            "behavior":"Preserve the last saved view after restart.",
            "testInterface":"Open the saved-session fixture through the app.",
            "orderEvidence":{"checkId":"CHK-order","testPaths":["src/test.ts"],"implementationPaths":["src/result.txt"]}
        });
        let task = serde_json::json!({"taskId":"TSK-1","title":"Produce output","filesAllowed":["src/result.txt","src/test.ts"],"testingMethod":"test-first",
            "testingIntent":testing_intent,
            "requiredOutputs":[{"path":"src/result.txt","change":"newOrChanged","content":"nonempty"}]});
        let input: WorkflowBoardUpdatePlanInput = serde_json::from_value(
            serde_json::json!({"cardId":"card-output","expectedRevision":1,"tasks":[task]}),
        )?;
        let prior = build_merged_plan_doc(None, &input, "2026-01-01T00:00:00Z");
        assert_eq!(
            serde_json::to_value(&prior.tasks[0])?["testingIntent"],
            testing_intent
        );
        let mut updated = serde_json::to_value(&input)?;
        let fields = updated["tasks"][0].as_object_mut().expect("task object");
        fields.remove("requiredOutputs");
        fields.remove("testingIntent");
        let omitted = serde_json::from_value(updated.clone())?;
        let preserved = build_merged_plan_doc(Some(&prior), &omitted, "2026-01-02T00:00:00Z");
        assert_eq!(
            preserved.tasks[0].required_outputs,
            prior.tasks[0].required_outputs
        );
        assert_eq!(
            serde_json::to_value(&preserved.tasks[0])?["testingIntent"],
            testing_intent
        );
        updated["tasks"][0]["requiredOutputs"] = serde_json::json!([]);
        updated["tasks"][0]["testingIntent"] = serde_json::json!({});
        let clear = serde_json::from_value(updated.clone())?;
        let cleared = build_merged_plan_doc(Some(&prior), &clear, "2026-01-03T00:00:00Z");
        assert_eq!(
            cleared.tasks[0].required_outputs.as_deref(),
            Some([].as_slice())
        );
        assert_eq!(
            serde_json::to_value(&cleared.tasks[0])?["testingIntent"],
            serde_json::json!({"orderEvidence":testing_intent["orderEvidence"]})
        );
        assert!(
            crate::workflow_board_render_plan::render_plan_markdown(
                "card-output",
                "Output",
                &cleared
            )
            .contains("CHK-order")
        );
        assert!(
            crate::workflow_board_render_plan::render_task_contract_markdown(
                "card-output",
                &cleared.tasks[0]
            )
            .contains("CHK-order")
        );
        updated["tasks"][0]["testingIntent"] = serde_json::json!({"behavior":"Updated behavior"});
        let narrative = serde_json::from_value(updated.clone())?;
        let narrative = build_merged_plan_doc(Some(&prior), &narrative, "2026-01-04T00:00:00Z");
        assert_eq!(
            serde_json::to_value(&narrative.tasks[0])?["testingIntent"]["orderEvidence"],
            testing_intent["orderEvidence"]
        );
        updated["tasks"][0]["testingIntent"] = serde_json::json!({"orderEvidence":null});
        let clear_order = serde_json::from_value(updated)?;
        let clear_order = build_merged_plan_doc(Some(&prior), &clear_order, "2026-01-05T00:00:00Z");
        assert_eq!(
            serde_json::to_value(&clear_order.tasks[0])?["testingIntent"],
            serde_json::json!({})
        );
        Ok(())
    }
}
