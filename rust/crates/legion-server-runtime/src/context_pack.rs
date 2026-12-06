#![forbid(unsafe_code)]
//! Layer 2 Context Engineering: Repo-map budget analyzer (`AGENTS.md` / `CLAUDE.md`),
//! progressive-disclosure link validator, skill discovery, scoped MCP tool budget calculator,
//! `BaselineManifest` digest builder, and SQLite `workbench_context_packs` persistence.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::workbench::{
    AutonomyMode, ContextPackReport, WorkbenchGetContextPackInput,
    WorkbenchRefreshContextPackInput, WorkbenchRequestError, WorkbenchRequestErrorCode,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::{
    UpsertContextPackInput, ensure_workbench_schema, get_context_pack, get_project_mode_state,
    upsert_context_pack,
};
use legion_persistence::workflow_board_repo::get_card_execution_detail;
use legion_workflows::sha256_prefixed;
use rusqlite::Connection;
use serde_json::json;
use uuid::Uuid;

pub use crate::context_pack_scan::{discover_workspace_skills, find_broken_markdown_links};
use crate::context_pack_scan::{inspect_card_staleness_and_poisoning, inspect_repo_map};
use crate::outbox_state::utc_now_iso;
use crate::protected_inputs::{
    collect_protected_verification_inputs, compute_verification_inputs_digest,
};
use crate::workflow_board_fs::{
    ensure_confined_card_dir, resolve_card_workspace_root, validate_safe_card_id,
};
use crate::workflow_board_journal::ensure_confined_deliverable_target;
use crate::workflow_board_snapshot::{compute_product_snapshot_digest, resolve_head_commit_sha};

/// Default progressive-disclosure line budget for root `AGENTS.md` / `CLAUDE.md`.
pub const DEFAULT_REPO_MAP_BUDGET_LINES: u64 = 150;

/// Computes the exact number of MCP tools exposed to an agent thread under `mode` and `stage`.
#[must_use]
pub fn compute_scoped_mcp_tool_count(
    mode: AutonomyMode,
    stage: Option<&str>,
    feedback_enabled: bool,
) -> u64 {
    let fb = u64::from(feedback_enabled);
    match mode {
        AutonomyMode::Manual => 0,
        AutonomyMode::Assist => {
            if stage.is_some() {
                5
            } else {
                4
            }
        }
        AutonomyMode::Delegate | AutonomyMode::Automate => match stage {
            Some("spec" | "plan" | "execute" | "review" | "ship") => 9 + fb,
            _ => 10 + fb,
        },
    }
}

/// Reads the persisted [`ContextPackReport`] for `(projectId, cardId, runId)`, or computes and
/// persists an initial snapshot when none has been captured yet.
pub fn get_or_compute_context_pack(
    conn: &Connection,
    input: &WorkbenchGetContextPackInput,
    feedback_enabled: bool,
) -> Result<ContextPackReport, WorkbenchRequestError> {
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let scope = resolve_pack_scope(
        conn,
        &input.project_id,
        input.card_id.as_ref(),
        input.run_id.as_deref(),
    )?;
    if let Some(existing) = get_context_pack(
        conn,
        &scope.project_id,
        scope.card_id.as_deref(),
        scope.run_id.as_deref(),
    )
    .map_err(map_wb_repo_err)?
    {
        return Ok(existing);
    }
    let refresh_in = WorkbenchRefreshContextPackInput {
        project_id: ProjectId::new(&scope.project_id).map_err(invalid_in)?,
        card_id: input.card_id.clone(),
        run_id: input.run_id.clone(),
        repo_map_budget_lines: None,
    };
    refresh_context_pack(conn, &refresh_in, feedback_enabled)
}

/// Recomputes a fresh [`ContextPackReport`] from disk + SQLite, persists it in
/// `workbench_context_packs`, and writes `context-pack.json` + `baseline.json` when scoped to a card/run.
pub fn refresh_context_pack(
    conn: &Connection,
    input: &WorkbenchRefreshContextPackInput,
    feedback_enabled: bool,
) -> Result<ContextPackReport, WorkbenchRequestError> {
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let scope = resolve_pack_scope(
        conn,
        &input.project_id,
        input.card_id.as_ref(),
        input.run_id.as_deref(),
    )?;
    let budget = input
        .repo_map_budget_lines
        .unwrap_or(DEFAULT_REPO_MAP_BUDGET_LINES);
    let now_iso = utc_now_iso();

    let mode = get_project_mode_state(conn, &scope.project_id)
        .map_err(map_wb_repo_err)?
        .map_or(AutonomyMode::Delegate, |s| s.autonomy_mode);

    let (repo_map_path, repo_map_lines, broken_links, mut poisoning_warnings) =
        inspect_repo_map(&scope.ws_root, budget);
    let skills_loaded = discover_workspace_skills(&scope.ws_root);
    let exposed_mcp_tools_count =
        compute_scoped_mcp_tool_count(mode, scope.card_stage.as_deref(), feedback_enabled);

    let mut stale_set: BTreeSet<String> = broken_links.into_iter().collect();
    let mut planning_opt = None;
    if let Some(ref cid) = scope.card_id
        && let Ok(exec) = get_card_execution_detail(conn, cid)
    {
        inspect_card_staleness_and_poisoning(
            &scope.ws_root,
            &exec,
            &mut stale_set,
            &mut poisoning_warnings,
        );
        planning_opt = Some(exec.planning);
    }

    let (declared_verif, verif_digests) =
        collect_protected_verification_inputs(&scope.ws_root, planning_opt.as_ref(), &[]);
    let product_snap = compute_product_snapshot_digest(&scope.ws_root);
    let verif_dg = compute_verification_inputs_digest(&verif_digests);
    let baseline_digest = sha256_prefixed(format!("{product_snap}\n{verif_dg}").as_bytes());

    let report = ContextPackReport {
        repo_map_path,
        repo_map_lines,
        repo_map_within_budget: repo_map_lines <= budget,
        skills_loaded,
        exposed_mcp_tools_count,
        baseline_digest: Some(baseline_digest),
        stale_sources: stale_set.into_iter().collect(),
        poisoning_warnings,
        project_id: Some(ProjectId::new(&scope.project_id).map_err(invalid_in)?),
        card_id: scope
            .card_id
            .as_deref()
            .map(WorkflowCardId::new)
            .transpose()
            .map_err(invalid_in)?,
        run_id: scope.run_id.clone(),
        generated_at: Some(now_iso.clone()),
    };

    let row_id = format!("cp-{}", Uuid::new_v4().simple());
    let persisted = upsert_context_pack(
        conn,
        &UpsertContextPackInput {
            id: &row_id,
            project_id: &scope.project_id,
            card_id: scope.card_id.as_deref(),
            run_id: scope.run_id.as_deref(),
            report: &report,
            now: &now_iso,
        },
    )
    .map_err(map_wb_repo_err)?;

    if let Some(scope_dir_id) = scope.card_id.as_deref().or(scope.run_id.as_deref()) {
        write_scoped_pack_artifacts(
            &scope.ws_root,
            scope_dir_id,
            &persisted,
            &product_snap,
            &declared_verif,
            &verif_digests,
            &now_iso,
        );
    }

    Ok(persisted)
}

struct ResolvedPackScope {
    project_id: String,
    ws_root: PathBuf,
    card_id: Option<String>,
    card_stage: Option<String>,
    run_id: Option<String>,
}

fn resolve_pack_scope(
    conn: &Connection,
    project_id: &ProjectId,
    card_id: Option<&WorkflowCardId>,
    run_id: Option<&str>,
) -> Result<ResolvedPackScope, WorkbenchRequestError> {
    let proj = find_project_by_id_or_workspace(conn, project_id.as_str())
        .map_err(|e| internal_wb(e.to_string()))?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", project_id.as_str()),
            )
        })?;
    let mut ws_root = PathBuf::from(&proj.workspace_root);
    let mut resolved_card = None;
    let mut card_stage = None;

    if let Some(cid) = card_id {
        let safe_cid = validate_safe_card_id(cid.as_str()).map_err(|e| {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::InvalidInput, e.message)
        })?;
        let exec = get_card_execution_detail(conn, safe_cid).map_err(|_| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::CardNotFound,
                format!("Workflow card `{safe_cid}` was not found"),
            )
        })?;
        if exec.planning.card_detail.card.project_id != proj.id {
            return Err(WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::CardNotFound,
                format!(
                    "Workflow card `{safe_cid}` does not belong to project `{}`",
                    proj.id
                ),
            ));
        }
        if let Ok(card_ws) = resolve_card_workspace_root(conn, &exec.planning.card_detail.card) {
            ws_root = card_ws;
        }
        card_stage = Some(exec.planning.card_detail.card.stage);
        resolved_card = Some(safe_cid.to_owned());
    }

    let resolved_run = run_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    Ok(ResolvedPackScope {
        project_id: proj.id,
        ws_root,
        card_id: resolved_card,
        card_stage,
        run_id: resolved_run,
    })
}

fn write_scoped_pack_artifacts(
    ws_root: &Path,
    scope_dir_id: &str,
    report: &ContextPackReport,
    product_snapshot_digest: &str,
    declared_inputs: &[String],
    verif_digests: &BTreeMap<String, Option<String>>,
    now_iso: &str,
) {
    let Ok(dir) = ensure_confined_card_dir(ws_root, scope_dir_id) else {
        return;
    };
    if let Ok(cp_target) =
        ensure_confined_deliverable_target(&dir, &dir.join("context-pack.json"), true)
        && let Ok(bytes) = serde_json::to_vec_pretty(report)
    {
        let _ = fs::write(cp_target, bytes);
    }
    let baseline_val = json!({
        "headCommit": resolve_head_commit_sha(ws_root),
        "productSnapshotDigest": product_snapshot_digest,
        "baselineDigest": report.baseline_digest,
        "verification": {
            "inputs": declared_inputs,
            "digests": verif_digests,
        },
        "capturedAt": now_iso,
    });
    if let Ok(base_target) =
        ensure_confined_deliverable_target(&dir, &dir.join("baseline.json"), true)
        && let Ok(bytes) = serde_json::to_vec_pretty(&baseline_val)
    {
        let _ = fs::write(base_target, bytes);
    }
}

pub(crate) fn map_wb_repo_err(
    err: legion_persistence::workbench_repo::WorkbenchRepoError,
) -> WorkbenchRequestError {
    use legion_persistence::workbench_repo::WorkbenchRepoError as E;
    match err {
        E::LessonNotFound { .. } => {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::LessonNotFound, err.to_string())
        }
        E::ArchiveNotFound { .. } => {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::ArchiveNotFound, err.to_string())
        }
        E::InvalidInput(msg) => {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::InvalidInput, msg)
        }
        E::InvalidStateTransition(msg) => {
            WorkbenchRequestError::new(WorkbenchRequestErrorCode::InvalidStateTransition, msg)
        }
        E::Sqlite { .. } | E::Json { .. } => internal_wb(err.to_string()),
    }
}

pub(crate) fn invalid_in(err: impl std::fmt::Display) -> WorkbenchRequestError {
    WorkbenchRequestError::new(WorkbenchRequestErrorCode::InvalidInput, err.to_string())
}

pub(crate) fn internal_wb(msg: impl Into<String>) -> WorkbenchRequestError {
    WorkbenchRequestError::new(WorkbenchRequestErrorCode::InternalError, msg)
}
