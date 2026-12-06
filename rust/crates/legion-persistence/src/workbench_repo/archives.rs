//! CRUD helpers for `workbench_archives` (sealed run & card evidence bundles).

use legion_contracts::ids::{ProjectId, WorkbenchArchiveId, WorkflowCardId};
use legion_contracts::workbench::{ArchiveBundleRecord, is_valid_workbench_relative_path};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{WorkbenchRepoError, WriteTx, require_non_empty};

type ArchiveRowTuple = (
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    i64,
    String,
);

fn decode_archive_row(row: &Row<'_>) -> rusqlite::Result<ArchiveRowTuple> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}

fn build_archive_record(tuple: ArchiveRowTuple) -> Result<ArchiveBundleRecord, WorkbenchRepoError> {
    let (
        archive_id_str,
        project_id_str,
        card_id_str,
        run_id,
        manifest_digest,
        bundle_path,
        artifact_count,
        archived_at,
    ) = tuple;

    let archive_id = WorkbenchArchiveId::new(&archive_id_str)
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;
    let project_id = ProjectId::new(&project_id_str)
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;
    let card_id = card_id_str
        .map(WorkflowCardId::new)
        .transpose()
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;

    Ok(ArchiveBundleRecord {
        archive_id,
        project_id,
        card_id,
        run_id,
        manifest_digest,
        bundle_path,
        artifact_count: u64::try_from(artifact_count.max(0)).unwrap_or(0),
        archived_at,
    })
}

/// Inserts an immutable [`ArchiveBundleRecord`] into `workbench_archives` (idempotent on `archive_id`).
pub fn insert_archive_bundle(
    conn: &Connection,
    record: &ArchiveBundleRecord,
) -> Result<ArchiveBundleRecord, WorkbenchRepoError> {
    let manifest_digest = require_non_empty(&record.manifest_digest, "manifest_digest")?;
    let bundle_path = require_non_empty(&record.bundle_path, "bundle_path")?;
    let archived_at = require_non_empty(&record.archived_at, "archived_at")?;
    if !is_valid_workbench_relative_path(bundle_path) {
        return Err(WorkbenchRepoError::InvalidInput(format!(
            "bundle_path '{bundle_path}' must be a safe relative path"
        )));
    }
    let card_id = record.card_id.as_ref().map(WorkflowCardId::as_str);
    let run_id = record
        .run_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if card_id.is_none() && run_id.is_none() {
        return Err(WorkbenchRepoError::InvalidInput(
            "archive bundle requires at least one of card_id or run_id".into(),
        ));
    }
    let artifact_count = i64::try_from(record.artifact_count)
        .map_err(|_| WorkbenchRepoError::InvalidInput("artifact_count exceeds i64::MAX".into()))?;

    let tx = WriteTx::begin(conn)?;
    conn.execute(
        "INSERT OR IGNORE INTO workbench_archives (
           archive_id, project_id, card_id, run_id, manifest_digest,
           bundle_path, artifact_count, archived_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            record.archive_id.as_str(),
            record.project_id.as_str(),
            card_id,
            run_id,
            manifest_digest,
            bundle_path,
            artifact_count,
            archived_at,
        ],
    )
    .map_err(|source| WorkbenchRepoError::Sqlite {
        operation: "insert_archive_bundle",
        source,
    })?;
    tx.commit()?;

    get_archive_bundle(conn, record.project_id.as_str(), record.archive_id.as_str())?.ok_or_else(
        || WorkbenchRepoError::ArchiveNotFound {
            project_id: record.project_id.as_str().to_owned(),
            archive_id: record.archive_id.as_str().to_owned(),
        },
    )
}

/// Reads a single [`ArchiveBundleRecord`] by `(project_id, archive_id)`.
pub fn get_archive_bundle(
    conn: &Connection,
    project_id: &str,
    archive_id: &str,
) -> Result<Option<ArchiveBundleRecord>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let archive_id = require_non_empty(archive_id, "archive_id")?;
    let tuple = conn
        .query_row(
            "SELECT archive_id, project_id, card_id, run_id, manifest_digest,
                    bundle_path, artifact_count, archived_at
             FROM workbench_archives
             WHERE project_id = ?1 AND archive_id = ?2",
            params![project_id, archive_id],
            decode_archive_row,
        )
        .optional()
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "get_archive_bundle",
            source,
        })?;
    tuple.map(build_archive_record).transpose()
}

/// Lists [`ArchiveBundleRecord`] rows for `project_id`, optionally filtered by `card_id` or `run_id`, newest first.
pub fn list_archive_bundles(
    conn: &Connection,
    project_id: &str,
    card_id: Option<&str>,
    run_id: Option<&str>,
) -> Result<Vec<ArchiveBundleRecord>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let card_filter = card_id.map(str::trim).filter(|s| !s.is_empty());
    let run_filter = run_id.map(str::trim).filter(|s| !s.is_empty());

    let mut stmt = conn
        .prepare(
            "SELECT archive_id, project_id, card_id, run_id, manifest_digest,
                    bundle_path, artifact_count, archived_at
             FROM workbench_archives
             WHERE project_id = ?1
               AND (?2 IS NULL OR card_id = ?2)
               AND (?3 IS NULL OR run_id = ?3)
             ORDER BY archived_at DESC, archive_id ASC",
        )
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "prepare_list_archive_bundles",
            source,
        })?;
    let rows = stmt
        .query_map(
            params![project_id, card_filter, run_filter],
            decode_archive_row,
        )
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "query_list_archive_bundles",
            source,
        })?;
    let mut out = Vec::new();
    for row in rows {
        let tuple = row.map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "read_archive_row",
            source,
        })?;
        out.push(build_archive_record(tuple)?);
    }
    Ok(out)
}
