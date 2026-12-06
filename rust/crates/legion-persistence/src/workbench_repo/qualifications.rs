//! CRUD helpers for `workbench_qualifications` (`ouroboros` runtime qualification receipts).

use legion_contracts::ids::{ProviderDriverKind, ProviderInstanceId};
use legion_contracts::workbench::{
    QualificationStatus, RuntimeQualificationRecord, SandboxBackend,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{WorkbenchRepoError, WriteTx, require_non_empty};

fn parse_sandbox_backend(raw: &str) -> Result<SandboxBackend, WorkbenchRepoError> {
    match raw {
        "bwrap" => Ok(SandboxBackend::Bwrap),
        "seatbelt" => Ok(SandboxBackend::Seatbelt),
        "docker" => Ok(SandboxBackend::Docker),
        "copy" => Ok(SandboxBackend::Copy),
        other => Err(WorkbenchRepoError::InvalidInput(format!(
            "unrecognized sandbox_backend '{other}'"
        ))),
    }
}

fn parse_qualification_status(raw: &str) -> Result<QualificationStatus, WorkbenchRepoError> {
    match raw {
        "qualified" => Ok(QualificationStatus::Qualified),
        "degraded" => Ok(QualificationStatus::Degraded),
        "failed" => Ok(QualificationStatus::Failed),
        "unverified" => Ok(QualificationStatus::Unverified),
        other => Err(WorkbenchRepoError::InvalidInput(format!(
            "unrecognized qualification status '{other}'"
        ))),
    }
}

type QualificationRowTuple = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
    String,
);

fn decode_qualification_row(row: &Row<'_>) -> rusqlite::Result<QualificationRowTuple> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ))
}

fn build_qualification_record(
    tuple: QualificationRowTuple,
) -> Result<RuntimeQualificationRecord, WorkbenchRepoError> {
    let (
        instance_str,
        driver_str,
        executable_path,
        runtime_version,
        binary_sha256,
        backend_str,
        status_str,
        detail,
        verified_at,
    ) = tuple;
    let provider_instance_id = ProviderInstanceId::new(&instance_str)
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;
    let driver = driver_str
        .map(ProviderDriverKind::new)
        .transpose()
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;
    let sandbox_backend = parse_sandbox_backend(&backend_str)?;
    let status = parse_qualification_status(&status_str)?;
    Ok(RuntimeQualificationRecord {
        provider_instance_id,
        driver,
        executable_path,
        runtime_version,
        binary_sha256,
        sandbox_backend,
        status,
        detail,
        verified_at,
    })
}

/// Inserts or updates a [`RuntimeQualificationRecord`] for `(project_id, provider_instance_id)`.
pub fn upsert_qualification(
    conn: &Connection,
    project_id: &str,
    record: &RuntimeQualificationRecord,
) -> Result<RuntimeQualificationRecord, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let verified_at = require_non_empty(&record.verified_at, "verified_at")?;
    let instance_id = record.provider_instance_id.as_str();
    let driver = record.driver.as_ref().map(ProviderDriverKind::as_str);

    let tx = WriteTx::begin(conn)?;
    conn.execute(
        "INSERT INTO workbench_qualifications (
           project_id, provider_instance_id, driver, executable_path, runtime_version,
           binary_sha256, sandbox_backend, status, detail, verified_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(project_id, provider_instance_id) DO UPDATE SET
           driver = excluded.driver,
           executable_path = excluded.executable_path,
           runtime_version = excluded.runtime_version,
           binary_sha256 = excluded.binary_sha256,
           sandbox_backend = excluded.sandbox_backend,
           status = excluded.status,
           detail = excluded.detail,
           verified_at = excluded.verified_at",
        params![
            project_id,
            instance_id,
            driver,
            record.executable_path,
            record.runtime_version,
            record.binary_sha256,
            record.sandbox_backend.as_str(),
            record.status.as_str(),
            record.detail,
            verified_at,
        ],
    )
    .map_err(|source| WorkbenchRepoError::Sqlite {
        operation: "upsert_qualification",
        source,
    })?;
    tx.commit()?;

    get_qualification(conn, project_id, instance_id)?.ok_or_else(|| {
        WorkbenchRepoError::InvalidInput("missing workbench_qualifications row after upsert".into())
    })
}

/// Reads the persisted [`RuntimeQualificationRecord`] for `(project_id, provider_instance_id)`.
pub fn get_qualification(
    conn: &Connection,
    project_id: &str,
    provider_instance_id: &str,
) -> Result<Option<RuntimeQualificationRecord>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let provider_instance_id = require_non_empty(provider_instance_id, "provider_instance_id")?;
    let tuple = conn
        .query_row(
            "SELECT provider_instance_id, driver, executable_path, runtime_version,
                    binary_sha256, sandbox_backend, status, detail, verified_at
             FROM workbench_qualifications
             WHERE project_id = ?1 AND provider_instance_id = ?2",
            params![project_id, provider_instance_id],
            decode_qualification_row,
        )
        .optional()
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "get_qualification",
            source,
        })?;
    tuple.map(build_qualification_record).transpose()
}

/// Lists all [`RuntimeQualificationRecord`] rows for `project_id`, newest first.
pub fn list_qualifications(
    conn: &Connection,
    project_id: &str,
) -> Result<Vec<RuntimeQualificationRecord>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let mut stmt = conn
        .prepare(
            "SELECT provider_instance_id, driver, executable_path, runtime_version,
                    binary_sha256, sandbox_backend, status, detail, verified_at
             FROM workbench_qualifications
             WHERE project_id = ?1
             ORDER BY verified_at DESC, provider_instance_id ASC",
        )
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "prepare_list_qualifications",
            source,
        })?;
    let rows = stmt
        .query_map(params![project_id], decode_qualification_row)
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "query_list_qualifications",
            source,
        })?;

    let mut out = Vec::new();
    for row in rows {
        let tuple = row.map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "read_qualification_row",
            source,
        })?;
        out.push(build_qualification_record(tuple)?);
    }
    Ok(out)
}
