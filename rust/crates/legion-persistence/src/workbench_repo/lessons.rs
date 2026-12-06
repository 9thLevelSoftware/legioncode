//! CRUD and human-resolution helpers for `workbench_lessons` (Codify triage queue).

use legion_contracts::ids::{ProjectId, WorkbenchLessonId};
use legion_contracts::workbench::{
    LessonProposal, LessonProposalStatus, LessonResolutionAction, LessonTargetKind,
    is_valid_workbench_relative_path,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{WorkbenchRepoError, WriteTx, require_non_empty};

/// Input for [`upsert_or_create_lesson`].
#[derive(Debug, Clone)]
pub struct ProposeLessonRecordInput<'a> {
    /// Lesson proposal identifier.
    pub lesson_id: &'a str,
    /// Target project identifier.
    pub project_id: &'a str,
    /// Concise proposal title.
    pub title: &'a str,
    /// Evidence summary.
    pub summary: &'a str,
    /// Destination artifact category.
    pub target_kind: LessonTargetKind,
    /// Safe relative target path.
    pub target_path: &'a str,
    /// Reviewable unified diff or patch text.
    pub proposed_diff: &'a str,
    /// Supporting source references.
    pub source_refs: &'a [String],
    /// Linked `BUG-*` or `metrics.jsonl` incident IDs.
    pub incident_ids: &'a [String],
    /// Recurrence count (`>= 1`).
    pub recurrence_count: u64,
    /// ISO-8601 timestamp.
    pub now: &'a str,
}

/// Input for [`resolve_lesson`].
#[derive(Debug, Clone)]
pub struct ResolveLessonRecordInput<'a> {
    /// Target project identifier.
    pub project_id: &'a str,
    /// Lesson proposal identifier.
    pub lesson_id: &'a str,
    /// Human resolution action.
    pub action: LessonResolutionAction,
    /// Human principal identifier (`e.g. "client"`).
    pub resolved_by: &'a str,
    /// Optional operator note.
    pub note: Option<&'a str>,
    /// ISO-8601 timestamp.
    pub now: &'a str,
}

fn parse_target_kind(raw: &str) -> Result<LessonTargetKind, WorkbenchRepoError> {
    match raw {
        "agents_md" => Ok(LessonTargetKind::AgentsMd),
        "oxlint_rule" => Ok(LessonTargetKind::OxlintRule),
        "aegis_policy" => Ok(LessonTargetKind::AegisPolicy),
        "aegis_fixture" => Ok(LessonTargetKind::AegisFixture),
        "skill" => Ok(LessonTargetKind::Skill),
        "eval_case" => Ok(LessonTargetKind::EvalCase),
        other => Err(WorkbenchRepoError::InvalidInput(format!(
            "unrecognized lesson target_kind '{other}'"
        ))),
    }
}

fn parse_lesson_status(raw: &str) -> Result<LessonProposalStatus, WorkbenchRepoError> {
    match raw {
        "proposed" => Ok(LessonProposalStatus::Proposed),
        "approved" => Ok(LessonProposalStatus::Approved),
        "dismissed" => Ok(LessonProposalStatus::Dismissed),
        "applied" => Ok(LessonProposalStatus::Applied),
        other => Err(WorkbenchRepoError::InvalidInput(format!(
            "unrecognized lesson status '{other}'"
        ))),
    }
}

#[expect(clippy::type_complexity, reason = "14-column SQLite tuple decode")]
fn decode_lesson_row(
    row: &Row<'_>,
) -> rusqlite::Result<(
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    i64,
    String,
    Option<String>,
    Option<String>,
    (String, String),
)> {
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
        row.get(9)?,
        row.get(10)?,
        row.get(11)?,
        row.get(12)?,
        (row.get(13)?, row.get(14)?),
    ))
}

#[expect(
    clippy::type_complexity,
    reason = "converts 14-column SQLite tuple into LessonProposal"
)]
fn build_lesson_proposal(
    tuple: (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        i64,
        String,
        Option<String>,
        Option<String>,
        (String, String),
    ),
) -> Result<LessonProposal, WorkbenchRepoError> {
    let (
        lesson_id_str,
        project_id_str,
        title,
        summary,
        target_kind_str,
        target_path,
        proposed_diff,
        source_refs_json,
        incident_ids_json,
        recurrence_count,
        status_str,
        resolved_by,
        resolution_note,
        (created_at, updated_at),
    ) = tuple;

    let lesson_id = WorkbenchLessonId::new(&lesson_id_str)
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;
    let project_id = ProjectId::new(&project_id_str)
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;
    let target_kind = parse_target_kind(&target_kind_str)?;
    let status = parse_lesson_status(&status_str)?;
    let source_refs: Vec<String> =
        serde_json::from_str(&source_refs_json).map_err(|source| WorkbenchRepoError::Json {
            operation: "parse_lesson_source_refs",
            source,
        })?;
    let incident_ids: Vec<String> =
        serde_json::from_str(&incident_ids_json).map_err(|source| WorkbenchRepoError::Json {
            operation: "parse_lesson_incident_ids",
            source,
        })?;

    Ok(LessonProposal {
        lesson_id,
        project_id: Some(project_id),
        title,
        summary,
        target_kind,
        target_path,
        proposed_diff,
        source_refs,
        incident_ids,
        recurrence_count: u64::try_from(recurrence_count.max(1)).unwrap_or(1),
        status,
        resolved_by,
        resolution_note,
        created_at,
        updated_at,
    })
}

/// Inserts a new [`LessonProposal`] or updates an existing `proposed` row with matching `lesson_id`.
pub fn upsert_or_create_lesson(
    conn: &Connection,
    input: &ProposeLessonRecordInput<'_>,
) -> Result<LessonProposal, WorkbenchRepoError> {
    let lesson_id = require_non_empty(input.lesson_id, "lesson_id")?;
    let project_id = require_non_empty(input.project_id, "project_id")?;
    let title = require_non_empty(input.title, "title")?;
    let target_path = require_non_empty(input.target_path, "target_path")?;
    let now = require_non_empty(input.now, "now")?;
    if !is_valid_workbench_relative_path(target_path) {
        return Err(WorkbenchRepoError::InvalidInput(format!(
            "target_path '{target_path}' must be a safe relative path"
        )));
    }
    if input.recurrence_count == 0 {
        return Err(WorkbenchRepoError::InvalidInput(
            "recurrence_count must be >= 1".into(),
        ));
    }
    let recurrence = i64::try_from(input.recurrence_count).map_err(|_| {
        WorkbenchRepoError::InvalidInput("recurrence_count exceeds i64::MAX".into())
    })?;
    let refs_json =
        serde_json::to_string(input.source_refs).map_err(|source| WorkbenchRepoError::Json {
            operation: "serialize_lesson_source_refs",
            source,
        })?;
    let incidents_json =
        serde_json::to_string(input.incident_ids).map_err(|source| WorkbenchRepoError::Json {
            operation: "serialize_lesson_incident_ids",
            source,
        })?;

    let tx = WriteTx::begin(conn)?;
    conn.execute(
        "INSERT INTO workbench_lessons (
           lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
           source_refs_json, incident_ids_json, recurrence_count, status, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'proposed', ?11, ?11)
         ON CONFLICT(lesson_id) DO UPDATE SET
           title = excluded.title,
           summary = excluded.summary,
           target_kind = excluded.target_kind,
           target_path = excluded.target_path,
           proposed_diff = excluded.proposed_diff,
           source_refs_json = excluded.source_refs_json,
           incident_ids_json = excluded.incident_ids_json,
           recurrence_count = excluded.recurrence_count,
           updated_at = excluded.updated_at
         WHERE workbench_lessons.project_id = excluded.project_id
           AND workbench_lessons.status = 'proposed'",
        params![
            lesson_id,
            project_id,
            title,
            input.summary,
            input.target_kind.as_str(),
            target_path,
            input.proposed_diff,
            refs_json,
            incidents_json,
            recurrence,
            now,
        ],
    )
    .map_err(|source| WorkbenchRepoError::Sqlite {
        operation: "upsert_or_create_lesson",
        source,
    })?;
    tx.commit()?;

    get_lesson(conn, project_id, lesson_id)?.ok_or_else(|| WorkbenchRepoError::LessonNotFound {
        project_id: project_id.to_owned(),
        lesson_id: lesson_id.to_owned(),
    })
}

/// Reads a single [`LessonProposal`] by `(project_id, lesson_id)`.
pub fn get_lesson(
    conn: &Connection,
    project_id: &str,
    lesson_id: &str,
) -> Result<Option<LessonProposal>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let lesson_id = require_non_empty(lesson_id, "lesson_id")?;
    let tuple = conn
        .query_row(
            "SELECT lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
                    source_refs_json, incident_ids_json, recurrence_count, status, resolved_by,
                    resolution_note, created_at, updated_at
             FROM workbench_lessons
             WHERE project_id = ?1 AND lesson_id = ?2",
            params![project_id, lesson_id],
            decode_lesson_row,
        )
        .optional()
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "get_lesson",
            source,
        })?;
    tuple.map(build_lesson_proposal).transpose()
}

/// Lists [`LessonProposal`] rows for `project_id`, optionally filtered by `status`, newest first.
pub fn list_lessons(
    conn: &Connection,
    project_id: &str,
    status: Option<LessonProposalStatus>,
) -> Result<Vec<LessonProposal>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let status_filter = status.map(LessonProposalStatus::as_str);
    let mut stmt = conn
        .prepare(
            "SELECT lesson_id, project_id, title, summary, target_kind, target_path, proposed_diff,
                    source_refs_json, incident_ids_json, recurrence_count, status, resolved_by,
                    resolution_note, created_at, updated_at
             FROM workbench_lessons
             WHERE project_id = ?1 AND (?2 IS NULL OR status = ?2)
             ORDER BY updated_at DESC, lesson_id ASC",
        )
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "prepare_list_lessons",
            source,
        })?;
    let rows = stmt
        .query_map(params![project_id, status_filter], decode_lesson_row)
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "query_list_lessons",
            source,
        })?;
    let mut out = Vec::new();
    for row in rows {
        let tuple = row.map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "read_lesson_row",
            source,
        })?;
        out.push(build_lesson_proposal(tuple)?);
    }
    Ok(out)
}

/// Applies a human operator resolution (`approve`, `dismiss`, or `apply`) to a [`LessonProposal`].
pub fn resolve_lesson(
    conn: &Connection,
    input: &ResolveLessonRecordInput<'_>,
) -> Result<LessonProposal, WorkbenchRepoError> {
    let project_id = require_non_empty(input.project_id, "project_id")?;
    let lesson_id = require_non_empty(input.lesson_id, "lesson_id")?;
    let resolved_by = require_non_empty(input.resolved_by, "resolved_by")?;
    let now = require_non_empty(input.now, "now")?;
    let note = input.note.map(str::trim).filter(|s| !s.is_empty());

    let tx = WriteTx::begin(conn)?;
    let existing = get_lesson(conn, project_id, lesson_id)?.ok_or_else(|| {
        WorkbenchRepoError::LessonNotFound {
            project_id: project_id.to_owned(),
            lesson_id: lesson_id.to_owned(),
        }
    })?;

    let next_status = match (existing.status, input.action) {
        (
            LessonProposalStatus::Proposed | LessonProposalStatus::Approved,
            LessonResolutionAction::Approve,
        ) => LessonProposalStatus::Approved,
        (
            LessonProposalStatus::Proposed
            | LessonProposalStatus::Approved
            | LessonProposalStatus::Dismissed,
            LessonResolutionAction::Dismiss,
        ) => LessonProposalStatus::Dismissed,
        (
            LessonProposalStatus::Proposed
            | LessonProposalStatus::Approved
            | LessonProposalStatus::Applied,
            LessonResolutionAction::Apply,
        ) => LessonProposalStatus::Applied,
        (current, action) => {
            return Err(WorkbenchRepoError::InvalidStateTransition(format!(
                "cannot apply action '{action:?}' to lesson '{lesson_id}' in status '{}'",
                current.as_str()
            )));
        }
    };

    conn.execute(
        "UPDATE workbench_lessons
         SET status = ?1, resolved_by = ?2, resolution_note = ?3, updated_at = ?4
         WHERE project_id = ?5 AND lesson_id = ?6",
        params![
            next_status.as_str(),
            resolved_by,
            note,
            now,
            project_id,
            lesson_id,
        ],
    )
    .map_err(|source| WorkbenchRepoError::Sqlite {
        operation: "resolve_lesson",
        source,
    })?;
    tx.commit()?;

    get_lesson(conn, project_id, lesson_id)?.ok_or_else(|| WorkbenchRepoError::LessonNotFound {
        project_id: project_id.to_owned(),
        lesson_id: lesson_id.to_owned(),
    })
}
