#![forbid(unsafe_code)]
//! Phase 5 Compound Engineering ("Codify"):
//! Synthesizes `LessonProposal` rows from recurring `.harness/metrics.jsonl` incidents (`>= 2`),
//! `BUG-*.yaml` memories, and repeated check/review failures, and enforces human-only
//! `resolveLesson` (`approve` / `dismiss` / `apply`).

use std::path::{Path, PathBuf};

use legion_contracts::ids::ProjectId;
use legion_contracts::permissions::RpcCallerKind;
use legion_contracts::workbench::{
    LessonProposal, LessonProposalStatus, LessonResolutionAction, LessonTargetKind,
    WorkbenchListLessonsInput, WorkbenchListLessonsResult, WorkbenchProposeLessonInput,
    WorkbenchRequestError, WorkbenchRequestErrorCode, WorkbenchResolveLessonInput,
    WorkbenchResolveLessonResult,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::{
    ProposeLessonRecordInput, ResolveLessonRecordInput, ensure_workbench_schema, get_lesson,
    list_lessons, resolve_lesson, upsert_or_create_lesson,
};
use rusqlite::Connection;
use uuid::Uuid;

use crate::aegis_bridge::inspect_workspace_harness;
use crate::codify_board_synthesis::synthesize_board_sensor_lessons;
use crate::codify_templates::{
    apply_approved_lesson_to_workspace, default_target_path, ensure_unified_diff_format,
    render_lesson_unified_diff, slugify_lesson_key, validate_codify_target_path,
};
use crate::context_pack::{internal_wb, invalid_in, map_wb_repo_err};
use crate::outbox_state::utc_now_iso;

pub(crate) const MIN_RECURRENCE_FOR_AUTO_SYNTHESIS: u64 = 2;

/// Synthesizes recurring `.harness/` and board sensor failures into `workbench_lessons`
/// and returns matching [`LessonProposal`] records (`workbench.listLessons`).
pub fn list_lessons_with_synthesis(
    conn: &Connection,
    input: &WorkbenchListLessonsInput,
) -> Result<WorkbenchListLessonsResult, WorkbenchRequestError> {
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let (project_id, ws_root) = resolve_project_workspace(conn, &input.project_id)?;
    synthesize_recurring_lessons(conn, &project_id, &ws_root);
    let lessons = list_lessons(conn, &project_id, input.status).map_err(map_wb_repo_err)?;
    Ok(WorkbenchListLessonsResult {
        project_id: ProjectId::new(&project_id).map_err(invalid_in)?,
        lessons,
    })
}

/// Proposes a new or updated `proposed` [`LessonProposal`] (`workbench.proposeLesson` & MCP).
pub fn propose_lesson(
    conn: &Connection,
    input: &WorkbenchProposeLessonInput,
) -> Result<LessonProposal, WorkbenchRequestError> {
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let (project_id, _) = resolve_project_workspace(conn, &input.project_id)?;
    validate_codify_target_path(&input.target_path)?;

    let lesson_id = input.lesson_id.as_ref().map_or_else(
        || format!("lesson-{}", Uuid::new_v4().simple()),
        |id| id.as_str().to_owned(),
    );
    let diff = if input.proposed_diff.trim().is_empty() {
        render_lesson_unified_diff(
            input.target_kind,
            &input.target_path,
            &lesson_id,
            &input.title,
            &input.summary,
        )
    } else {
        ensure_unified_diff_format(&input.target_path, &input.proposed_diff)
    };
    let source_refs = input.source_refs.clone().unwrap_or_default();
    let incident_ids = input.incident_ids.clone().unwrap_or_default();
    let recurrence_count = input.recurrence_count.unwrap_or(1).max(1);
    let now_iso = utc_now_iso();

    if let Some(existing) = get_lesson(conn, &project_id, &lesson_id).map_err(map_wb_repo_err)?
        && existing.status != LessonProposalStatus::Proposed
    {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::InvalidStateTransition,
            format!(
                "Lesson `{lesson_id}` is already `{}` and cannot be overwritten by a proposal",
                existing.status.as_str()
            ),
        ));
    }

    upsert_or_create_lesson(
        conn,
        &ProposeLessonRecordInput {
            lesson_id: &lesson_id,
            project_id: &project_id,
            title: &input.title,
            summary: &input.summary,
            target_kind: input.target_kind,
            target_path: &input.target_path,
            proposed_diff: &diff,
            source_refs: &source_refs,
            incident_ids: &incident_ids,
            recurrence_count,
            now: &now_iso,
        },
    )
    .map_err(map_wb_repo_err)
}

/// Resolves a [`LessonProposal`] (`approve` / `dismiss` / `apply`) via `workbench.resolveLesson`.
pub fn resolve_lesson_human(
    conn: &Connection,
    caller_kind: RpcCallerKind,
    resolved_by: &str,
    input: &WorkbenchResolveLessonInput,
) -> Result<WorkbenchResolveLessonResult, WorkbenchRequestError> {
    if caller_kind != RpcCallerKind::Client {
        return Err(WorkbenchRequestError::new(
            WorkbenchRequestErrorCode::HumanGateRequired,
            "Resolving or promoting Codify lessons requires an authenticated human client session; agent tokens can only call proposeLesson.",
        ));
    }
    ensure_workbench_schema(conn).map_err(map_wb_repo_err)?;
    let (project_id, ws_root) = resolve_project_workspace(conn, &input.project_id)?;
    let lesson_id = input.lesson_id.as_str();
    let existing = get_lesson(conn, &project_id, lesson_id)
        .map_err(map_wb_repo_err)?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::LessonNotFound,
                format!("Lesson `{lesson_id}` was not found in project `{project_id}`"),
            )
        })?;

    if input.action == LessonResolutionAction::Apply {
        match existing.status {
            LessonProposalStatus::Proposed => {
                return Err(WorkbenchRequestError::new(
                    WorkbenchRequestErrorCode::InvalidStateTransition,
                    format!(
                        "Lesson `{lesson_id}` must be explicitly approved by a human operator before applying to `{}`",
                        existing.target_path
                    ),
                ));
            }
            LessonProposalStatus::Dismissed => {
                return Err(WorkbenchRequestError::new(
                    WorkbenchRequestErrorCode::InvalidStateTransition,
                    format!("Dismissed lesson `{lesson_id}` cannot be applied"),
                ));
            }
            LessonProposalStatus::Approved => {
                apply_approved_lesson_to_workspace(
                    &ws_root,
                    existing.target_kind,
                    &existing.target_path,
                    &existing.proposed_diff,
                )?;
            }
            LessonProposalStatus::Applied => {}
        }
    }

    let now_iso = utc_now_iso();
    let updated = resolve_lesson(
        conn,
        &ResolveLessonRecordInput {
            project_id: &project_id,
            lesson_id,
            action: input.action,
            resolved_by,
            note: input.note.as_deref(),
            now: &now_iso,
        },
    )
    .map_err(map_wb_repo_err)?;

    Ok(WorkbenchResolveLessonResult { lesson: updated })
}

pub(crate) struct SynthesizedSpec<'a> {
    pub lesson_id: String,
    pub slug: String,
    pub title: String,
    pub summary: String,
    pub do_instead: &'a str,
    pub target_kind: LessonTargetKind,
    pub source_refs: Vec<String>,
    pub incident_ids: Vec<String>,
    pub recurrence_count: u64,
}

pub(crate) fn upsert_synthesized(
    conn: &Connection,
    project_id: &str,
    spec: &SynthesizedSpec<'_>,
    now: &str,
) {
    if get_lesson(conn, project_id, &spec.lesson_id)
        .ok()
        .flatten()
        .is_some_and(|l| l.status != LessonProposalStatus::Proposed)
    {
        return;
    }
    let target_path = default_target_path(spec.target_kind, &spec.slug);
    let diff = render_lesson_unified_diff(
        spec.target_kind,
        &target_path,
        &spec.slug,
        &spec.title,
        spec.do_instead,
    );
    let _ = upsert_or_create_lesson(
        conn,
        &ProposeLessonRecordInput {
            lesson_id: &spec.lesson_id,
            project_id,
            title: &spec.title,
            summary: &spec.summary,
            target_kind: spec.target_kind,
            target_path: &target_path,
            proposed_diff: &diff,
            source_refs: &spec.source_refs,
            incident_ids: &spec.incident_ids,
            recurrence_count: spec.recurrence_count,
            now,
        },
    );
}

/// Synthesizes recurring `.harness/metrics.jsonl`, `BUG-*.yaml`, check failures, and review findings.
pub fn synthesize_recurring_lessons(conn: &Connection, project_id: &str, ws_root: &Path) {
    let now_iso = utc_now_iso();
    let harness = inspect_workspace_harness(ws_root);

    for m in harness
        .rule_metrics
        .iter()
        .filter(|m| m.count >= MIN_RECURRENCE_FOR_AUTO_SYNTHESIS)
    {
        let slug = slugify_lesson_key(&m.rule_id);
        let suffix = m
            .sample_target
            .as_deref()
            .map_or_else(String::new, |t| format!(" (e.g. `{t}`)"));
        upsert_synthesized(
            conn,
            project_id,
            &SynthesizedSpec {
                lesson_id: format!("lesson-metric-{slug}"),
                slug,
                title: format!(
                    "Codify PreToolUse fixture for recurring rule `{}`",
                    m.rule_id
                ),
                summary: format!(
                    "Rule `{}` fired {} times (`{}`) in .harness/metrics.jsonl{suffix}",
                    m.rule_id, m.count, m.verdict
                ),
                do_instead: m
                    .sample_reason
                    .as_deref()
                    .unwrap_or("use sanctioned workspace-scoped commands and tools"),
                target_kind: LessonTargetKind::AegisFixture,
                source_refs: vec![".harness/metrics.jsonl".to_owned()],
                incident_ids: m.incident_refs.clone(),
                recurrence_count: m.count,
            },
            &now_iso,
        );
    }

    for bug in harness
        .bug_memories
        .iter()
        .filter(|b| b.occurrences >= MIN_RECURRENCE_FOR_AUTO_SYNTHESIS)
    {
        let slug = slugify_lesson_key(bug.rule_id.as_deref().unwrap_or(&bug.bug_id));
        upsert_synthesized(
            conn,
            project_id,
            &SynthesizedSpec {
                lesson_id: format!("lesson-bug-{}", slugify_lesson_key(&bug.bug_id)),
                slug,
                title: bug.title.clone(),
                summary: bug.summary.clone(),
                do_instead: bug
                    .do_instead
                    .as_deref()
                    .unwrap_or("follow the documented repository contract"),
                target_kind: if bug.rule_id.is_some() {
                    LessonTargetKind::OxlintRule
                } else {
                    LessonTargetKind::AgentsMd
                },
                source_refs: vec![bug.relative_path.clone()],
                incident_ids: vec![bug.bug_id.clone()],
                recurrence_count: bug.occurrences,
            },
            &now_iso,
        );
    }

    synthesize_board_sensor_lessons(conn, project_id, &now_iso);
}

fn resolve_project_workspace(
    conn: &Connection,
    project_id: &ProjectId,
) -> Result<(String, PathBuf), WorkbenchRequestError> {
    let proj = find_project_by_id_or_workspace(conn, project_id.as_str())
        .map_err(|e| internal_wb(e.to_string()))?
        .ok_or_else(|| {
            WorkbenchRequestError::new(
                WorkbenchRequestErrorCode::ProjectNotFound,
                format!("Project `{}` was not found", project_id.as_str()),
            )
        })?;
    Ok((proj.id, PathBuf::from(proj.workspace_root)))
}
