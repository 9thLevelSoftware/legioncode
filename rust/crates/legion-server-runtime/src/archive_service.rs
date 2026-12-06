#![forbid(unsafe_code)]
//! Phase 5 Structured Artifact Creation & Archival Vault (`workbench.archiveRun` & `workbench.listArchives`):
//! Seals immutable SHA-256 manifest bundles under `.legion/archives/<archive-id>/` and records
//! [`ArchiveBundleRecord`] rows in SQLite `workbench_archives`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::ids::{ProjectId, WorkbenchArchiveId, WorkflowCardId};
use legion_contracts::workbench::{
    ArchiveBundleRecord, WorkbenchArchiveRunInput, WorkbenchGetContextPackInput,
    WorkbenchListArchivesInput, WorkbenchListArchivesResult, WorkbenchRequestError,
    WorkbenchRequestErrorCode,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::{
    ensure_workbench_schema, insert_archive_bundle, list_archive_bundles,
};
use legion_persistence::workflow_board_repo::get_card_execution_detail;
use legion_workflows::sha256_prefixed;
use rusqlite::Connection;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::archive_artifacts::{
    build_normalized_artifacts, pretty_bytes, write_normalized_workflow_dir,
};
use crate::context_pack::{get_or_compute_context_pack, internal_wb, invalid_in, map_wb_repo_err};
use crate::outbox_state::utc_now_iso;
use crate::workflow_board_fs::{
    is_symlink_or_reparse_point, resolve_card_workspace_root, validate_safe_card_id,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SealedArtifactEntry {
    path: String,
    sha256: String,
    bytes: u64,
}

/// Lists sealed [`ArchiveBundleRecord`] rows for `projectId` (`workbench.listArchives`).
pub fn list_archives_service(
    conn: &Connection,
    input: &WorkbenchListArchivesInput,
) -> Result<WorkbenchListArchivesResult, WorkbenchRequestError> {
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let proj = find_project_by_id_or_workspace(conn, input.project_id.as_str())
        .map_err(|e| internal_wb(e.to_string()))?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", input.project_id.as_str()),
            )
        })?;
    let archives = list_archive_bundles(
        conn,
        &proj.id,
        input.card_id.as_ref().map(WorkflowCardId::as_str),
        input.run_id.as_deref(),
    )
    .map_err(map_wb_repo_err)?;
    Ok(WorkbenchListArchivesResult {
        project_id: ProjectId::new(&proj.id).map_err(invalid_in)?,
        archives,
    })
}

/// Normalizes run/card artifacts, seals an immutable SHA-256 manifest bundle under
/// `.legion/archives/<archive-id>/`, and records [`ArchiveBundleRecord`] in SQLite.
pub fn archive_run_service(
    conn: &Connection,
    input: &WorkbenchArchiveRunInput,
    feedback_enabled: bool,
) -> Result<ArchiveBundleRecord, WorkbenchRequestError> {
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let proj = find_project_by_id_or_workspace(conn, input.project_id.as_str())
        .map_err(|e| internal_wb(e.to_string()))?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", input.project_id.as_str()),
            )
        })?;

    let mut ws_root = PathBuf::from(&proj.workspace_root);
    let card_exec = if let Some(ref cid) = input.card_id {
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
        if let Ok(cws) = resolve_card_workspace_root(conn, &exec.planning.card_detail.card) {
            ws_root = cws;
        }
        Some(exec)
    } else {
        None
    };

    let run_json = input.run_id.as_deref().map(|rid| load_run_json(conn, rid));

    let archived_at = utc_now_iso();
    let cp_report = get_or_compute_context_pack(
        conn,
        &WorkbenchGetContextPackInput {
            project_id: ProjectId::new(&proj.id).map_err(invalid_in)?,
            card_id: input.card_id.clone(),
            run_id: input.run_id.clone(),
        },
        feedback_enabled,
    )?;

    let artifacts = build_normalized_artifacts(
        &ws_root,
        card_exec.as_ref(),
        run_json.as_ref(),
        &cp_report,
        &archived_at,
    );
    let scope_id = input
        .card_id
        .as_ref()
        .map(WorkflowCardId::as_str)
        .or(input.run_id.as_deref())
        .unwrap_or("run");
    write_normalized_workflow_dir(&ws_root, scope_id, &artifacts);

    let archive_id = format!("arch-{}", Uuid::new_v4().simple());
    let (bundle_path, manifest_digest, artifact_count) = seal_archive_bundle(
        &ws_root,
        &archive_id,
        &proj.id,
        input.card_id.as_ref().map(WorkflowCardId::as_str),
        input.run_id.as_deref(),
        &archived_at,
        &artifacts,
    )?;

    let record = ArchiveBundleRecord {
        archive_id: WorkbenchArchiveId::new(&archive_id).map_err(invalid_in)?,
        project_id: ProjectId::new(&proj.id).map_err(invalid_in)?,
        card_id: input.card_id.clone(),
        run_id: input.run_id.clone(),
        manifest_digest,
        bundle_path,
        artifact_count,
        archived_at,
    };
    insert_archive_bundle(conn, &record).map_err(map_wb_repo_err)
}

fn load_run_json(conn: &Connection, rid: &str) -> Value {
    let trimmed = rid.trim();
    let row: Option<(String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT workflow_name, status, input_json, output_json FROM workflow_runs WHERE id = ?1",
            [trimmed],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();
    row.map_or_else(
        || json!({ "runId": trimmed, "status": "settled" }),
        |(wf_name, st, inp, outp)| {
            json!({
                "runId": trimmed,
                "workflowName": wf_name,
                "status": st,
                "input": serde_json::from_str::<Value>(&inp).unwrap_or(Value::Null),
                "output": outp.and_then(|o| serde_json::from_str::<Value>(&o).ok()),
            })
        },
    )
}

fn seal_archive_bundle(
    ws_root: &Path,
    archive_id: &str,
    project_id: &str,
    card_id: Option<&str>,
    run_id: Option<&str>,
    archived_at: &str,
    artifacts: &BTreeMap<String, Vec<u8>>,
) -> Result<(String, String, u64), WorkbenchRequestError> {
    let root_meta = fs::symlink_metadata(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    if is_symlink_or_reparse_point(&root_meta) || !root_meta.is_dir() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "Workspace root is missing or is a symlink/reparse point",
        ));
    }
    let canonical_root = fs::canonicalize(ws_root).map_err(|e| internal_wb(e.to_string()))?;
    let archives_root = canonical_root.join(".legion").join("archives");
    for check_dir in [canonical_root.join(".legion"), archives_root.clone()] {
        if let Ok(meta) = fs::symlink_metadata(&check_dir)
            && is_symlink_or_reparse_point(&meta)
        {
            return Err(WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::PolicyDenied,
                "Refusing symlinked `.legion/archives` directory",
            ));
        }
    }
    let bundle_dir = archives_root.join(archive_id);
    fs::create_dir_all(&bundle_dir).map_err(|e| internal_wb(e.to_string()))?;
    let canonical_bundle = fs::canonicalize(&bundle_dir).map_err(|e| internal_wb(e.to_string()))?;
    if canonical_bundle.strip_prefix(&canonical_root).is_err() {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::PolicyDenied,
            "Archive bundle escaped workspace root",
        ));
    }

    let mut entries = Vec::with_capacity(artifacts.len());
    for (rel, bytes) in artifacts {
        let dest = rel
            .split('/')
            .fold(canonical_bundle.clone(), |acc, s| acc.join(s));
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| internal_wb(e.to_string()))?;
        }
        fs::write(&dest, bytes).map_err(|e| internal_wb(e.to_string()))?;
        entries.push(SealedArtifactEntry {
            path: rel.clone(),
            sha256: sha256_prefixed(bytes),
            bytes: bytes.len() as u64,
        });
    }

    let count = entries.len() as u64;
    let manifest_val = json!({
        "version": 1,
        "archiveId": archive_id,
        "projectId": project_id,
        "cardId": card_id,
        "runId": run_id,
        "archivedAt": archived_at,
        "artifactCount": count,
        "artifacts": entries,
    });
    let manifest_bytes = pretty_bytes(&manifest_val);
    let manifest_digest = sha256_prefixed(&manifest_bytes);
    fs::write(canonical_bundle.join("manifest.json"), &manifest_bytes)
        .map_err(|e| internal_wb(e.to_string()))?;

    Ok((
        format!(".legion/archives/{archive_id}"),
        manifest_digest,
        count,
    ))
}
