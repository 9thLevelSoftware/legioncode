//! Durable SQLite repositories for the Four-Layer Harness & Loop Workbench (`BUILD_MIGRATION_HEAD = 115`).
//!
//! Covers workspace autonomy modes & human policy overrides (`workbench_project_modes`),
//! scoped context pack snapshots (`workbench_context_packs`), runtime qualification receipts
//! (`workbench_qualifications`), Codify lesson proposals (`workbench_lessons`), and sealed
//! run/card archive bundles (`workbench_archives`).

pub mod archives;
pub mod lessons;
pub mod modes_and_packs;
pub mod qualifications;

use rusqlite::Connection;
use thiserror::Error;

pub use archives::{get_archive_bundle, insert_archive_bundle, list_archive_bundles};
pub use lessons::{
    ProposeLessonRecordInput, ResolveLessonRecordInput, get_lesson, list_lessons, resolve_lesson,
    upsert_or_create_lesson,
};
pub use modes_and_packs::{
    UpsertContextPackInput, WorkbenchProjectModeState, context_pack_scope_key, get_context_pack,
    get_project_mode_state, set_project_autonomy_mode, set_project_policy_overrides,
    upsert_context_pack,
};
pub use qualifications::{get_qualification, list_qualifications, upsert_qualification};

/// Errors produced by [`workbench_repo`](self) SQLite persistence operations.
#[derive(Debug, Error)]
pub enum WorkbenchRepoError {
    /// Underlying SQLite failure.
    #[error("workbench SQLite error during '{operation}': {source}")]
    Sqlite {
        /// SQLite operation name.
        operation: &'static str,
        /// Underlying `rusqlite::Error`.
        #[source]
        source: rusqlite::Error,
    },
    /// JSON serialization or deserialization failure.
    #[error("workbench JSON error during '{operation}': {source}")]
    Json {
        /// JSON operation name.
        operation: &'static str,
        /// Underlying `serde_json::Error`.
        #[source]
        source: serde_json::Error,
    },
    /// Requested Codify lesson proposal was not found in the target project.
    #[error("workbench lesson '{lesson_id}' was not found in project '{project_id}'")]
    LessonNotFound {
        /// Target project ID.
        project_id: String,
        /// Missing lesson ID.
        lesson_id: String,
    },
    /// Requested archive bundle was not found in the target project.
    #[error("workbench archive '{archive_id}' was not found in project '{project_id}'")]
    ArchiveNotFound {
        /// Target project ID.
        project_id: String,
        /// Missing archive ID.
        archive_id: String,
    },
    /// Caller supplied invalid input.
    #[error("invalid workbench repository input: {0}")]
    InvalidInput(String),
    /// Requested lifecycle transition is invalid.
    #[error("invalid workbench state transition: {0}")]
    InvalidStateTransition(String),
}

pub(crate) struct WriteTx<'a> {
    conn: &'a Connection,
    savepoint: bool,
    committed: bool,
}

impl<'a> WriteTx<'a> {
    pub(crate) fn begin(conn: &'a Connection) -> Result<Self, WorkbenchRepoError> {
        let savepoint = !conn.is_autocommit();
        let sql = if savepoint {
            "SAVEPOINT legion_workbench_repo;"
        } else {
            "BEGIN IMMEDIATE;"
        };
        conn.execute_batch(sql)
            .map_err(|source| WorkbenchRepoError::Sqlite {
                operation: "begin_transaction",
                source,
            })?;
        Ok(Self {
            conn,
            savepoint,
            committed: false,
        })
    }

    pub(crate) fn commit(mut self) -> Result<(), WorkbenchRepoError> {
        let sql = if self.savepoint {
            "RELEASE SAVEPOINT legion_workbench_repo;"
        } else {
            "COMMIT;"
        };
        self.conn
            .execute_batch(sql)
            .map_err(|source| WorkbenchRepoError::Sqlite {
                operation: "commit_transaction",
                source,
            })?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for WriteTx<'_> {
    fn drop(&mut self) {
        if !self.committed {
            let sql = if self.savepoint {
                "ROLLBACK TO SAVEPOINT legion_workbench_repo; RELEASE SAVEPOINT legion_workbench_repo;"
            } else {
                "ROLLBACK;"
            };
            let _ = self.conn.execute_batch(sql);
        }
    }
}

/// Ensures all Migration 115 Workbench tables and indexes exist on `conn`.
pub fn ensure_workbench_schema(conn: &Connection) -> Result<(), WorkbenchRepoError> {
    crate::sqlite::schema_workbench::apply_workbench_schema(conn).map_err(|source| {
        WorkbenchRepoError::Sqlite {
            operation: "apply_workbench_schema",
            source,
        }
    })
}

pub(crate) fn require_non_empty<'a>(
    value: &'a str,
    field: &'static str,
) -> Result<&'a str, WorkbenchRepoError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(WorkbenchRepoError::InvalidInput(format!(
            "{field} cannot be empty"
        )));
    }
    Ok(trimmed)
}
