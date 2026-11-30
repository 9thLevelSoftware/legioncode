//! Attempt-local Execute context preserved alongside its stage run.

use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowCardDetail,
};
use legion_persistence::product_target_repo::get_accepted_product_baseline;
use legion_persistence::workflow_board_repo::effective_execute_plan_approval;
use legion_persistence::workflow_board_repo::method_catalog;
use legion_persistence::workflow_board_repo::product_governance::{
    ProductGovernanceBinding, current_product_governance_binding,
};
use legion_persistence::workflow_board_repo::types::StageRunRow;
use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use legion_workflows::sha256_prefixed;
use rusqlite::OptionalExtension as _;
use serde_json::json;

use crate::workflow_board_briefs::PreparedBriefFiles;
use crate::workflow_board_hydration_m3::to_card_detail_from_execution;
use crate::workflow_board_journal::{JournaledWriteSpec, execute_journaled_writes};
use crate::workflow_board_stage_prep::{ResolvedLaunchConfig, StageLaunchEnv};
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

#[path = "workflow_board_dispatch_dependencies.rs"]
mod dependencies;
#[path = "workflow_board_dispatch_design.rs"]
mod design_context;
#[path = "workflow_board_dispatch_context.rs"]
mod task_context;
pub(crate) use task_context::append_stop_recovery;

pub(crate) fn verify_execute_packet(
    env: &StageLaunchEnv<'_>,
    stage_run: &StageRunRow,
    workspace: &std::path::Path,
) -> Result<(), WorkflowBoardRequestError> {
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    let card_dir =
        crate::workflow_board_fs::ensure_confined_card_dir(workspace, &stage_run.card_id)?;
    verify_packet_files(&conn, &card_dir, stage_run)?;
    Ok(())
}

fn task_acceptance_choices(
    conn: &rusqlite::Connection,
    card: &WorkflowCardDetail,
    plan_approval_id: &str,
    task_id: &str,
) -> Result<Option<serde_json::Value>, WorkflowBoardRequestError> {
    const MAX_CRITERIA: usize = 32;
    const MAX_CRITERIA_BYTES: usize = 64 * 1024;
    let Some((catalog, identity)) = card
        .plan
        .as_ref()
        .and_then(|plan| plan.acceptance_method_catalog.as_ref())
        .zip(card.acceptance_method_catalog_identity.as_ref())
    else {
        return Ok(None);
    };
    let selections =
        method_catalog::selections(conn, card.summary.card_id.as_str()).map_err(map_repo_err)?;
    let mut criteria = Vec::new();
    let mut bytes = 0;
    let mut omitted = 0;
    for entry in catalog {
        let relevant = entry.methods.iter().filter(|method| {
            method
                .task_ids
                .iter()
                .any(|responsible| responsible == task_id)
        });
        let options = relevant
            .map(|method| {
                Ok(json!({
                    "methodId": method.id,
                    "methodKind": method.kind,
                    "methodDigest": method_catalog::digest(method).map_err(map_repo_err)?,
                    "responsibleTaskIds": method.task_ids,
                    "checkIds": method.mapping.as_ref().and_then(|mapping|mapping.check_ids.as_ref()),
                    "procedure": method.mapping.as_ref().and_then(|mapping|mapping.acceptance_procedure.as_ref()),"assurance":method.assurance,
                }))
            })
            .collect::<Result<Vec<_>, WorkflowBoardRequestError>>()?;
        if options.is_empty() {
            continue;
        }
        let selected = selections
            .iter()
            .find(|selection| {
                selection.criterion_id == entry.criterion_id
                    && selection.plan_approval_id == plan_approval_id
                    && selection.catalog_digest == identity.catalog_digest
            })
            .map(|selection| {
                json!({
                    "methodId": selection.method_id,
                    "methodDigest": selection.method_digest,
                    "selectionId": selection.selection_id,
                })
            });
        let item =
            json!({"criterionId":entry.criterion_id, "selectedMethod":selected, "options":options});
        let item_bytes = serde_json::to_vec(&item)
            .map_err(|error| internal(error.to_string()))?
            .len();
        if criteria.len() == MAX_CRITERIA || bytes + item_bytes > MAX_CRITERIA_BYTES {
            omitted += 1;
        } else {
            bytes += item_bytes;
            criteria.push(item);
        }
    }
    Ok((!criteria.is_empty() || omitted != 0).then(|| {
        json!({
            "planApprovalId":plan_approval_id,
            "catalogDigest":identity.catalog_digest,
            "criteria":criteria,
            "omittedCriterionCount":omitted,
        })
    }))
}

fn packet_digest(
    conn: &rusqlite::Connection,
    stage_run: &StageRunRow,
    key: &str,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    conn.query_row(
        "SELECT expected_digest FROM workflow_board_write_journal
         WHERE card_id = ?1 AND replace(target_path, char(92), '/') LIKE '%' || ?2
           AND operation = 'write' AND status = 'committed'
         ORDER BY created_at DESC, id DESC LIMIT 1",
        rusqlite::params![stage_run.card_id, format!("/{key}")],
        |row| row.get(0),
    )
    .optional()
    .map_err(|error| internal(error.to_string()))
}

fn verify_packet_files(
    conn: &rusqlite::Connection,
    card_dir: &std::path::Path,
    stage_run: &StageRunRow,
) -> Result<bool, WorkflowBoardRequestError> {
    let base = format!("packets/{}", stage_run.id);
    // Attempts created before packet capture retain the existing resume route.
    if packet_digest(conn, stage_run, &format!("{base}/packet.json"))?.is_none() {
        return Ok(false);
    }
    for name in ["packet.json", "execute-brief.md"] {
        let key = format!("{base}/{name}");
        let expected = packet_digest(conn, stage_run, &key)?;
        let observed = crate::workflow_board_journal::read_confined_digest_if_file(
            card_dir,
            &card_dir.join(&key),
        )?;
        if expected.is_none() || observed != expected {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ExternalEditDetected,
                format!(
                    "Frozen Execute context `{key}` is missing or changed; reconcile before resuming"
                ),
            ));
        }
    }
    Ok(true)
}

pub(crate) fn persist_execute_packet(
    env: &StageLaunchEnv<'_>,
    exec: &CardExecutionDetail,
    cfg: &ResolvedLaunchConfig,
    stage_run: &StageRunRow,
    prep: &mut PreparedBriefFiles,
    now_iso: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    let detail = &exec.planning.card_detail;
    let approval = effective_execute_plan_approval(exec.cli_import.is_some(), &detail.approvals)
        .ok_or_else(|| internal("Execute packet requires its approved plan"))?;
    legion_persistence::workflow_board_repo::product_governance::validate_approval_product_governance(
        &conn, &detail.card.card_id, &approval.metadata_json,
    ).map_err(map_repo_err)?;
    if reuse_packet(&conn, stage_run, prep)? {
        return Ok(());
    }
    let hydrated = to_card_detail_from_execution(exec, &[], Vec::new())?;
    let task = hydrated
        .tasks
        .iter()
        .find(|task| Some(&task.task_id) == stage_run.task_id.as_ref())
        .ok_or_else(|| internal("Execute packet task is missing"))?;
    let governance =
        current_product_governance_binding(&conn, &detail.card.card_id).map_err(map_repo_err)?;
    let accepted_design =
        design_context::current_identity(&conn, &detail.card.project_id, governance.is_some())?;
    let intent = accepted_intent_context(&conn, &detail.card, governance.as_ref())?;
    let design_context = design_context::build(
        &conn,
        &detail.card,
        accepted_design.as_ref(),
        intent.as_ref(),
    )?;
    let fields = crate::workflow_board_render::parse_stored_spec_fields(&detail.card.spec_json);
    let task_acceptance = task_acceptance_choices(&conn, &hydrated, &approval.id, &task.task_id)?;
    let resource_reservations =
        crate::workflow_board_stage_resources::packet_context(&conn, stage_run)?;
    let task_context = task_context::build(
        &hydrated,
        &task.task_id,
        intent.as_ref(),
        &json!({"capturedAt":now_iso,"stageRunId":stage_run.id,"taskId":task.task_id,"cardRevision":detail.card.revision,"planApprovalId":approval.id,"approvedSpecDigest":approval.spec_digest,"approvedPlanDigest":approval.plan_digest,"productBaselineId":intent.as_ref().and_then(|value|value["baselineId"].as_str()),"productBaselineDigest":intent.as_ref().and_then(|value|value["baselineDigest"].as_str()),"workspaceSnapshotDigest":detail.card.product_snapshot_digest,"sourceBoundary":"dispatch preparation; mutable workspace snapshot, not a claim that later execution inputs are unchanged"}),
    )?;
    let packet = json!({
        "schemaVersion": 1,
        "stageRunId": stage_run.id,
        "attempt": stage_run.attempt,
        "stableLaunchKey": stage_run.stable_launch_key,
        "cardId": detail.card.card_id,
        "cardRevision": detail.card.revision,
        "projectId": detail.card.project_id,
        "environmentId": env.environment_id,
        "purpose": detail.card.brief,
        "taskContext":task_context,
        "dependencyHandoffs":dependencies::build(&conn, exec, &hydrated, stage_run, approval)?,
        "stopRecovery":task_context::stop_recovery(),
        "resourceReservations":resource_reservations,
        "planApproval": { "id": approval.id, "revision": approval.revision,
            "specDigest": approval.spec_digest, "planDigest": approval.plan_digest,
            "tasksDigest": approval.tasks_digest, "approvedBy": approval.approved_by,
            "approvedAt": approval.approved_at, "status": approval.status },
        "productGovernance": governance,
        "acceptedIntent": intent,
        "acceptedDesign": accepted_design,
        "acceptedDesignContext": design_context,
        "source": { "digest": detail.card.product_snapshot_digest,
            "workspaceRoot": prep.ws_root, "worktreePath": detail.card.worktree_path,
            "scope": "dispatch-preparation-workspace",
            "assurance": "mutable-workspace-snapshot" },
        "task": task,
        "taskContractDigest": exec.planning.tasks.iter().find(|row| row.task_id == task.task_id).and_then(|row| row.contract_digest.as_deref()),
        "acceptanceCriteria": fields.acceptance_criteria,
        "constraints": fields.constraints,
        "sourceRefs": fields.source_refs,
        "checks": hydrated.checks,
        "acceptanceMethods": hydrated.ac_mappings,
        "taskAcceptanceChoices": task_acceptance,
        "effectiveAssurance": crate::workflow_board_assurance::from_config(cfg,"execute"),
        "modelSelection": cfg.model_selection,
        "runtimeMode": cfg.runtime_mode,
        "interactionMode": cfg.interaction_mode,
        "workspaceStrategy": cfg.workspace_strategy,
        "briefDigest": prep.brief_digest,
    });
    write_packet(
        &conn,
        stage_run,
        prep,
        &packet,
        detail.card.revision,
        now_iso,
    )
}

fn write_packet(
    conn: &rusqlite::Connection,
    stage_run: &StageRunRow,
    prep: &mut PreparedBriefFiles,
    packet: &serde_json::Value,
    revision: i64,
    now_iso: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let base = format!("packets/{}", stage_run.id);
    let brief_key = format!("{base}/execute-brief.md");
    let packet_bytes =
        serde_json::to_vec_pretty(packet).map_err(|error| internal(error.to_string()))?;
    let writes = [
        JournaledWriteSpec {
            key: format!("{base}/packet.json"),
            expected_digest: sha256_prefixed(&packet_bytes),
            bytes: packet_bytes,
            revision: Some(revision),
        },
        JournaledWriteSpec {
            key: brief_key.clone(),
            bytes: prep.markdown.as_bytes().to_vec(),
            expected_digest: prep.brief_digest.clone(),
            revision: Some(revision),
        },
    ];
    execute_journaled_writes(
        conn,
        &stage_run.card_id,
        &prep.card_dir,
        &writes,
        now_iso,
        |_| Ok(()),
    )?;
    prep.brief_path = prep.card_dir.join(brief_key).to_string_lossy().into_owned();
    Ok(())
}

fn accepted_intent_context(
    conn: &rusqlite::Connection,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
    binding: Option<&ProductGovernanceBinding>,
) -> Result<Option<serde_json::Value>, WorkflowBoardRequestError> {
    let Some(binding) = binding else {
        return Ok(None);
    };
    let baseline = get_accepted_product_baseline(conn, &card.project_id, &binding.baseline_id)
        .map_err(|error| internal(error.to_string()))?
        .ok_or_else(|| internal("Approved product baseline is unavailable"))?;
    let ids = conn.prepare_cached(
        "SELECT capability_id FROM product_card_capabilities WHERE project_id = ?1 AND card_id = ?2 ORDER BY capability_id",
    ).map_err(|error| internal(error.to_string()))?
        .query_map(rusqlite::params![card.project_id, card.card_id], |row| row.get::<_, String>(0))
        .map_err(|error| internal(error.to_string()))?
        .collect::<rusqlite::Result<Vec<_>>>().map_err(|error| internal(error.to_string()))?;
    let target = baseline.target;
    Ok(Some(json!({
        "baselineId": baseline.baseline_id,
        "baselineDigest": baseline.digest,
        "purpose": target.purpose,
        "constraints": target.constraints,
        "exclusions": target.exclusions,
        "capabilities": target.capabilities.iter().filter(|item| ids.contains(&item.id)).collect::<Vec<_>>(),
        "requirements": target.requirements.iter().filter(|item| ids.contains(&item.capability_id)).collect::<Vec<_>>(),
        "journeyReferences": target.journeys.iter().filter(|item| item.capability_ids.iter().any(|id| ids.contains(id))).map(|item| json!({"id": item.id, "title": item.title})).collect::<Vec<_>>(),
    })))
}

fn reuse_packet(
    conn: &rusqlite::Connection,
    stage_run: &StageRunRow,
    prep: &mut PreparedBriefFiles,
) -> Result<bool, WorkflowBoardRequestError> {
    if !verify_packet_files(conn, &prep.card_dir, stage_run)? {
        return Ok(false);
    }
    let brief = prep
        .card_dir
        .join(format!("packets/{}/execute-brief.md", stage_run.id));
    prep.markdown =
        crate::workflow_board_journal::read_confined_utf8_if_file(&prep.card_dir, &brief)?
            .ok_or_else(|| internal("Frozen Execute brief is unavailable"))?;
    prep.brief_digest = sha256_prefixed(prep.markdown.as_bytes());
    prep.brief_path = brief.to_string_lossy().into_owned();
    Ok(true)
}
