use legion_contracts::workflow_board::{
    WorkflowBoardPreparationArtifact as Artifact, WorkflowBoardPreparationGate as Gate,
    WorkflowBoardPreparationObligations as Model, WorkflowBoardRequestError as Error,
    WorkflowBoardRequestErrorCode as Code,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
#[path = "workflow_board_preparation_evaluate.rs"]
mod evaluate;
#[path = "workflow_board_preparation_knowledge.rs"]
pub(crate) mod knowledge;
pub(crate) use evaluate::evaluate;
pub(crate) fn require_materialized_launch(
    orchestrator: &legion_orchestrator::Orchestrator,
    request: &crate::thread_launcher_types::LaunchThreadRequest,
    root: &str,
    project: &str,
) -> Result<(), crate::thread_launcher_workspace::ThreadLaunchError> {
    use crate::thread_launcher_workspace::ThreadLaunchError;
    let Some(origin) = request
        .workflow_run
        .as_ref()
        .filter(|origin| origin.workflow == legion_workflows::WORKFLOW_BOARD_EXECUTE_NAME)
    else {
        return Ok(());
    };
    let conn =
        orchestrator.sink().db().lock().map_err(|_| {
            ThreadLaunchError::Persistence("Preparation database lock failed".into())
        })?;
    let key = request.stable_launch_key.as_deref().ok_or_else(|| {
        ThreadLaunchError::ReuseConflict(
            "Board Execute launch is missing its stable identity".into(),
        )
    })?;
    let (card_id, revision, task): (String, i64, String) = conn.query_row(
        "SELECT card_id,card_revision,task_id FROM workflow_board_stage_runs WHERE stable_launch_key=?1 AND stage='execute' AND status IN ('pending','launching') AND (workflow_run_id IS NULL OR workflow_run_id=?2) AND EXISTS (SELECT 1 FROM workflow_runs WHERE run_id=?2 AND workflow='workflowBoard.execute' AND idempotency_key=?1 AND ended_at IS NULL)",
        rusqlite::params![key,origin.run_id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
    ).map_err(|_| ThreadLaunchError::ReuseConflict("Board Execute preparation launch identity is unavailable".into()))?;
    let detail = legion_persistence::workflow_board_repo::get_card_detail(&conn, &card_id)
        .map_err(|error| ThreadLaunchError::Persistence(error.to_string()))?;
    let approval = legion_persistence::workflow_board_repo::effective_execute_plan_approval(
        false,
        &detail.approvals,
    );
    let governed = serde_json::from_str::<serde_json::Value>(&detail.card.spec_json)
        .is_ok_and(|spec| spec.get("preparationObligations").is_some());
    if detail.card.project_id != project
        || (governed && approval.is_none())
        || approval.is_some_and(|approval| approval.revision > revision)
    {
        return Err(ThreadLaunchError::ReuseConflict(
            "Board Execute preparation authority changed before dispatch".into(),
        ));
    }
    crate::workflow_board_risk_probe::require_ready(&conn, &detail.card, &task, Path::new(root))
        .and_then(|()| {
            crate::workflow_board_retirement::require_ready(
                &conn,
                &detail.card,
                &task,
                Path::new(root),
            )
        })
        .and_then(|()| require_plan_ready(&conn, Path::new(root), &detail.card))
        .map_err(|error| ThreadLaunchError::ReuseConflict(error.message))
}
pub(crate) fn editable_spec(
    spec_json: &str,
) -> Result<crate::workflow_board_render::StoredSpecFields, Error> {
    let Ok(raw) = serde_json::from_str::<serde_json::Value>(spec_json) else {
        return Ok(crate::workflow_board_render::parse_stored_spec_fields(
            spec_json,
        ));
    };
    if raw.get("preparationObligations").is_some()
        && serde_json::from_str::<crate::workflow_board_render::StoredSpecFields>(spec_json)
            .is_err()
    {
        return Err(invalid(
            "Persisted preparation obligations cannot be decoded. Reconcile this specification with a compatible host before editing it.",
        ));
    }
    Ok(crate::workflow_board_render::parse_stored_spec_fields(
        spec_json,
    ))
}
pub(crate) fn apply_spec(
    fields: &mut crate::workflow_board_render::StoredSpecFields,
    model: Option<&Model>,
) -> Result<bool, Error> {
    let Some(model) = model else { return Ok(false) };
    validate_model(model)?;
    if let Some(previous) = &fields.preparation_obligations {
        validate_versions(&previous.spec_artifacts, &model.spec_artifacts)?;
    }
    fields.preparation_obligations = Some(model.clone());
    Ok(true)
}
pub(crate) fn require_spec_ready(
    conn: &rusqlite::Connection,
    root: &Path,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
) -> Result<(), Error> {
    let effective = crate::workflow_board_cli_preparation_decisions::effective_spec(conn, card)?;
    let bound = adopted_spec_documents(conn, card)?;
    require_ready(root, &effective, None, Gate::Spec, &bound)
}
pub(crate) fn require_plan_ready(
    conn: &rusqlite::Connection,
    root: &Path,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
) -> Result<(), Error> {
    let effective = crate::workflow_board_cli_preparation_decisions::effective_spec(conn, card)?;
    let bound = adopted_spec_documents(conn, card)?;
    require_ready(
        root,
        &effective,
        card.plan_json.as_deref(),
        Gate::Plan,
        &bound,
    )
}
/// An adopted CLI source binds its SPEC.md bytes through the import source digest, so the
/// reference CLI's SPEC.md applicability evidence stays bound after adoption.
fn adopted_spec_documents(
    conn: &rusqlite::Connection,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
) -> Result<BTreeSet<String>, Error> {
    let import =
        legion_persistence::workflow_board_repo::get_cli_import_by_card(conn, &card.card_id)
            .map_err(|_| invalid("CLI import provenance cannot be read"))?;
    Ok(import.map_or_else(BTreeSet::new, |import| {
        cli_spec_documents(&import.source_cli_spec_id)
    }))
}
/// Reference CLI applicability evidence may cite the approval-bound SPEC.md of its own Spec.
pub(crate) fn cli_spec_documents(spec_id: &str) -> BTreeSet<String> {
    BTreeSet::from([
        "spec.md".to_owned(),
        format!(".legion-cli/specs/{spec_id}/spec.md").to_ascii_lowercase(),
    ])
}

pub(crate) fn require_execute_ready(
    conn: &rusqlite::Connection,
    stage: legion_contracts::workflow_board::WorkflowBoardStageRunStage,
    current_root: &Path,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
    config: &crate::workflow_board_stage_prep::ResolvedLaunchConfig,
) -> Result<(), Error> {
    use legion_contracts::orchestration::WorkspaceStrategy;
    if stage != legion_contracts::workflow_board::WorkflowBoardStageRunStage::Execute {
        return Ok(());
    }
    let root = match &config.workspace_strategy {
        WorkspaceStrategy::Root { .. } => Path::new(&config.project.workspace_root),
        WorkspaceStrategy::ExistingWorktree { worktree_path, .. } => Path::new(worktree_path),
        WorkspaceStrategy::Worktree { .. } => current_root,
    };
    require_plan_ready(conn, root, card)
}

pub(crate) fn invalid(message: impl Into<String>) -> Error {
    Error::new(Code::InvalidInput, message)
}
pub(crate) fn validate_model(model: &Model) -> Result<(), Error> {
    if model.stage_decisions.len() > 16
        || model.knowledge_sources.len() > 128
        || model.unresolved_decision_ids.len() > 128
        || serde_json::to_vec(model).map_or(true, |v| v.len() > 256 * 1024)
    {
        return Err(invalid("Native preparation exceeds bounded model size"));
    }
    if model.stage_decisions.iter().any(|d| {
        d.rationale.len() > 8192
            || d.evidence_refs.len() > 128
            || d.evidence_refs.iter().any(|v| v.len() > 4096)
    }) || model
        .unresolved_decision_ids
        .iter()
        .any(|id| id.trim().is_empty() || id.len() > 256)
    {
        return Err(invalid(
            "Native preparation text or reference budget exceeded",
        ));
    }
    if model.knowledge_sources.iter().any(|source| {
        !safe(&source.path)
            || !legion_contracts::workflow_board::is_valid_preparation_knowledge_path(&source.path)
            || !digest(&source.digest)
    }) {
        return Err(invalid(
            "Knowledge sources require exact safe paths and SHA256 digests",
        ));
    }
    validate_artifacts(&model.spec_artifacts)
}
pub(crate) fn validate_artifacts(artifacts: &[Artifact]) -> Result<(), Error> {
    if artifacts.len() > 64 || serde_json::to_vec(artifacts).map_or(true, |v| v.len() > 256 * 1024)
    {
        return Err(invalid(
            "Native preparation exceeds 64 artifacts or 256 KiB",
        ));
    }
    for a in artifacts {
        if a.id.trim().is_empty()
            || a.id.len() > 256
            || a.version == 0
            || !safe(&a.path)
            || !digest(&a.digest)
            || a.inputs.len() > 128
            || a.fields.len() > 32
            || a.fields
                .iter()
                .any(|(k, v)| k.len() > 256 || v.len() > 8192)
            || a.inputs.iter().any(|i| {
                !safe(&i.path)
                    || !digest(&i.digest)
                    || i.producer.as_ref().is_some_and(|p| {
                        p.artifact_id.trim().is_empty()
                            || p.artifact_id.len() > 256
                            || p.version == 0
                    })
            })
        {
            return Err(invalid(format!(
                "Invalid bounded preparation artifact {}",
                a.id
            )));
        }
    }
    Ok(())
}
fn safe(path: &str) -> bool {
    crate::workflow_board_cli_preparation::safe_path(path)
}
pub(crate) fn validate_versions(previous: &[Artifact], next: &[Artifact]) -> Result<(), Error> {
    for artifact in next {
        if previous.iter().any(|old| {
            old.id == artifact.id
                && (artifact.version < old.version
                    || (artifact.version == old.version && artifact != old))
        }) {
            return Err(invalid(format!(
                "Preparation artifact {} must use a new version for changed content or bindings",
                artifact.id
            )));
        }
    }
    Ok(())
}
fn digest(hash: &str) -> bool {
    hash.strip_prefix("sha256:").is_some_and(|v| {
        v.len() == 64
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

pub(crate) fn require_ready(
    root: &Path,
    spec_json: &str,
    plan_json: Option<&str>,
    gate: Gate,
    approval_bound: &BTreeSet<String>,
) -> Result<(), Error> {
    let spec: serde_json::Value = serde_json::from_str(spec_json)
        .map_err(|_| invalid("Native preparation specification cannot be read"))?;
    let plan: serde_json::Value = plan_json
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| invalid("Native preparation Plan cannot be read"))?
        .unwrap_or_default();
    let Some(raw) = spec.get("preparationObligations") else {
        if plan.get("preparationArtifacts").is_some() {
            return Err(invalid(
                "Plan preparation requires explicit governing Spec preparation obligations",
            ));
        }
        return Ok(());
    };
    let model: Model = serde_json::from_value(raw.clone()).map_err(|_| {
        invalid("Native preparation obligations are malformed; no legacy fallback is allowed")
    })?;
    validate_model(&model)?;
    let downstream: Vec<Artifact> = plan
        .get("preparationArtifacts")
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
        .map_err(|_| invalid("Native Plan preparation artifacts are malformed"))?
        .unwrap_or_default();
    validate_artifacts(&downstream)?;
    let artifacts: Vec<_> = model
        .spec_artifacts
        .iter()
        .chain(downstream.iter().filter(|_| gate == Gate::Plan))
        .collect();
    let paths: BTreeSet<_> = artifacts
        .iter()
        .flat_map(|a| std::iter::once(&a.path).chain(a.inputs.iter().map(|i| &i.path)))
        .chain(model.knowledge_sources.iter().map(|source| &source.path))
        .collect();
    if paths.len() > 128 {
        return Err(invalid(
            "Native preparation exceeds 128 distinct source paths",
        ));
    }
    let mut observations = BTreeMap::new();
    let mut captured_parts = vec![];
    let mut remaining = 8 * 1024 * 1024;
    for path in paths {
        let captured = crate::workflow_board_cli_preparation::read_observed(
            root,
            path,
            &mut remaining,
            &mut captured_parts,
        )
        .map(|digest| format!("sha256:{digest}"));
        observations.insert(path.clone(), captured.ok());
    }
    observations.extend(knowledge::observations(&captured_parts));
    let criteria: Vec<String> = spec
        .get("acceptanceCriteria")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            v.get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    let readiness = evaluate(
        &model,
        &downstream,
        gate,
        &criteria,
        &observations,
        approval_bound,
    );
    if readiness.ready {
        return Ok(());
    }
    let detail = readiness
        .diagnostics
        .iter()
        .take(8)
        .map(|d| {
            format!(
                "{:?} [{}] {}{}",
                d.stage,
                d.code,
                d.message,
                d.path
                    .as_ref()
                    .map_or_else(String::new, |p| format!(" ({p})"))
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    Err(Error::new(
        Code::ContractConflict,
        format!("Native preparation readiness blocked: {detail}"),
    ))
}
