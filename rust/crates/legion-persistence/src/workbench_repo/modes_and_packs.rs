//! CRUD helpers for `workbench_project_modes` and `workbench_context_packs`.

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::workbench::{AutonomyMode, ContextPackReport, HarnessRuleOverride};
use rusqlite::{Connection, OptionalExtension, params};

use super::{WorkbenchRepoError, WriteTx, require_non_empty};

/// Persisted per-project workspace autonomy mode and human policy overrides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkbenchProjectModeState {
    /// Owning project identifier.
    pub project_id: String,
    /// Active workspace autonomy mode.
    pub autonomy_mode: AutonomyMode,
    /// Human-authored harness policy overrides.
    pub policy_overrides: Vec<HarnessRuleOverride>,
    /// Last update ISO-8601 timestamp.
    pub updated_at: String,
}

fn parse_autonomy_mode(raw: &str) -> Result<AutonomyMode, WorkbenchRepoError> {
    match raw {
        "manual" => Ok(AutonomyMode::Manual),
        "assist" => Ok(AutonomyMode::Assist),
        "delegate" => Ok(AutonomyMode::Delegate),
        "automate" => Ok(AutonomyMode::Automate),
        other => Err(WorkbenchRepoError::InvalidInput(format!(
            "unrecognized autonomy_mode '{other}'"
        ))),
    }
}

/// Reads the persisted [`WorkbenchProjectModeState`] for `project_id`, or `Ok(None)` if unset.
pub fn get_project_mode_state(
    conn: &Connection,
    project_id: &str,
) -> Result<Option<WorkbenchProjectModeState>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT autonomy_mode, policy_overrides_json, updated_at
             FROM workbench_project_modes
             WHERE project_id = ?1",
            params![project_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "get_project_mode_state",
            source,
        })?;

    let Some((mode_str, overrides_json, updated_at)) = row else {
        return Ok(None);
    };
    let autonomy_mode = parse_autonomy_mode(&mode_str)?;
    let policy_overrides: Vec<HarnessRuleOverride> = serde_json::from_str(&overrides_json)
        .map_err(|source| WorkbenchRepoError::Json {
            operation: "parse_policy_overrides",
            source,
        })?;
    Ok(Some(WorkbenchProjectModeState {
        project_id: project_id.to_owned(),
        autonomy_mode,
        policy_overrides,
        updated_at,
    }))
}

/// Upserts `autonomy_mode` for `project_id` while preserving any stored `policy_overrides`.
pub fn set_project_autonomy_mode(
    conn: &Connection,
    project_id: &str,
    autonomy_mode: AutonomyMode,
    updated_at: &str,
) -> Result<WorkbenchProjectModeState, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let updated_at = require_non_empty(updated_at, "updated_at")?;
    let tx = WriteTx::begin(conn)?;
    conn.execute(
        "INSERT INTO workbench_project_modes (project_id, autonomy_mode, policy_overrides_json, updated_at)
         VALUES (?1, ?2, '[]', ?3)
         ON CONFLICT(project_id) DO UPDATE SET
           autonomy_mode = excluded.autonomy_mode,
           updated_at = excluded.updated_at",
        params![project_id, autonomy_mode.as_str(), updated_at],
    )
    .map_err(|source| WorkbenchRepoError::Sqlite {
        operation: "set_project_autonomy_mode",
        source,
    })?;
    tx.commit()?;
    get_project_mode_state(conn, project_id)?.ok_or_else(|| {
        WorkbenchRepoError::InvalidInput("missing workbench_project_modes row after upsert".into())
    })
}

/// Upserts human-authored `overrides` for `project_id` while preserving `autonomy_mode`.
pub fn set_project_policy_overrides(
    conn: &Connection,
    project_id: &str,
    overrides: &[HarnessRuleOverride],
    updated_at: &str,
) -> Result<WorkbenchProjectModeState, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let updated_at = require_non_empty(updated_at, "updated_at")?;
    let overrides_json =
        serde_json::to_string(overrides).map_err(|source| WorkbenchRepoError::Json {
            operation: "serialize_policy_overrides",
            source,
        })?;
    let tx = WriteTx::begin(conn)?;
    conn.execute(
        "INSERT INTO workbench_project_modes (project_id, autonomy_mode, policy_overrides_json, updated_at)
         VALUES (?1, 'assist', ?2, ?3)
         ON CONFLICT(project_id) DO UPDATE SET
           policy_overrides_json = excluded.policy_overrides_json,
           updated_at = excluded.updated_at",
        params![project_id, overrides_json, updated_at],
    )
    .map_err(|source| WorkbenchRepoError::Sqlite {
        operation: "set_project_policy_overrides",
        source,
    })?;
    tx.commit()?;
    get_project_mode_state(conn, project_id)?.ok_or_else(|| {
        WorkbenchRepoError::InvalidInput("missing workbench_project_modes row after upsert".into())
    })
}

/// Computes the deterministic `(project_id, scope_key)` uniqueness key for a context pack snapshot.
#[must_use]
pub fn context_pack_scope_key(card_id: Option<&str>, run_id: Option<&str>) -> String {
    let card = card_id.map(str::trim).filter(|s| !s.is_empty());
    let run = run_id.map(str::trim).filter(|s| !s.is_empty());
    match (card, run) {
        (None, None) => "project".to_owned(),
        (Some(c), None) => format!("card:{c}"),
        (None, Some(r)) => format!("run:{r}"),
        (Some(c), Some(r)) => format!("card:{c}:run:{r}"),
    }
}

/// Input for [`upsert_context_pack`].
#[derive(Debug, Clone)]
pub struct UpsertContextPackInput<'a> {
    /// Row identifier (`id` used on initial insert).
    pub id: &'a str,
    /// Owning project identifier.
    pub project_id: &'a str,
    /// Optional card scope.
    pub card_id: Option<&'a str>,
    /// Optional workflow run scope.
    pub run_id: Option<&'a str>,
    /// Snapshot payload.
    pub report: &'a ContextPackReport,
    /// ISO-8601 timestamp.
    pub now: &'a str,
}

/// Inserts or updates a [`ContextPackReport`] snapshot in `workbench_context_packs`.
pub fn upsert_context_pack(
    conn: &Connection,
    input: &UpsertContextPackInput<'_>,
) -> Result<ContextPackReport, WorkbenchRepoError> {
    let id = require_non_empty(input.id, "id")?;
    let project_id = require_non_empty(input.project_id, "project_id")?;
    let now = require_non_empty(input.now, "now")?;
    let card_id = input.card_id.map(str::trim).filter(|s| !s.is_empty());
    let run_id = input.run_id.map(str::trim).filter(|s| !s.is_empty());
    let scope_key = context_pack_scope_key(card_id, run_id);

    let skills_json = serde_json::to_string(&input.report.skills_loaded).map_err(|source| {
        WorkbenchRepoError::Json {
            operation: "serialize_skills_loaded",
            source,
        }
    })?;
    let stale_json = serde_json::to_string(&input.report.stale_sources).map_err(|source| {
        WorkbenchRepoError::Json {
            operation: "serialize_stale_sources",
            source,
        }
    })?;
    let warnings_json =
        serde_json::to_string(&input.report.poisoning_warnings).map_err(|source| {
            WorkbenchRepoError::Json {
                operation: "serialize_poisoning_warnings",
                source,
            }
        })?;
    let repo_map_lines = i64::try_from(input.report.repo_map_lines)
        .map_err(|_| WorkbenchRepoError::InvalidInput("repo_map_lines exceeds i64::MAX".into()))?;
    let tools_count = i64::try_from(input.report.exposed_mcp_tools_count).map_err(|_| {
        WorkbenchRepoError::InvalidInput("exposed_mcp_tools_count exceeds i64::MAX".into())
    })?;
    let within_budget = i64::from(input.report.repo_map_within_budget);

    let tx = WriteTx::begin(conn)?;
    conn.execute(
        "INSERT INTO workbench_context_packs (
           id, project_id, scope_key, card_id, run_id, repo_map_path, repo_map_lines,
           repo_map_within_budget, skills_loaded_json, exposed_mcp_tools_count, baseline_digest,
           stale_sources_json, poisoning_warnings_json, created_at, updated_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)
         ON CONFLICT(project_id, scope_key) DO UPDATE SET
           card_id = excluded.card_id,
           run_id = excluded.run_id,
           repo_map_path = excluded.repo_map_path,
           repo_map_lines = excluded.repo_map_lines,
           repo_map_within_budget = excluded.repo_map_within_budget,
           skills_loaded_json = excluded.skills_loaded_json,
           exposed_mcp_tools_count = excluded.exposed_mcp_tools_count,
           baseline_digest = excluded.baseline_digest,
           stale_sources_json = excluded.stale_sources_json,
           poisoning_warnings_json = excluded.poisoning_warnings_json,
           updated_at = excluded.updated_at",
        params![
            id,
            project_id,
            scope_key,
            card_id,
            run_id,
            input.report.repo_map_path,
            repo_map_lines,
            within_budget,
            skills_json,
            tools_count,
            input.report.baseline_digest,
            stale_json,
            warnings_json,
            now
        ],
    )
    .map_err(|source| WorkbenchRepoError::Sqlite {
        operation: "upsert_context_pack",
        source,
    })?;
    tx.commit()?;

    get_context_pack(conn, project_id, card_id, run_id)?.ok_or_else(|| {
        WorkbenchRepoError::InvalidInput("missing workbench_context_packs row after upsert".into())
    })
}

/// Reads the persisted [`ContextPackReport`] for `(project_id, card_id, run_id)`.
pub fn get_context_pack(
    conn: &Connection,
    project_id: &str,
    card_id: Option<&str>,
    run_id: Option<&str>,
) -> Result<Option<ContextPackReport>, WorkbenchRepoError> {
    let project_id = require_non_empty(project_id, "project_id")?;
    let scope_key = context_pack_scope_key(card_id, run_id);

    #[expect(clippy::type_complexity, reason = "11-column SQLite tuple decode")]
    let row: Option<(
        Option<String>,
        Option<String>,
        Option<String>,
        i64,
        i64,
        String,
        i64,
        Option<String>,
        String,
        String,
        String,
    )> = conn
        .query_row(
            "SELECT card_id, run_id, repo_map_path, repo_map_lines, repo_map_within_budget,
                    skills_loaded_json, exposed_mcp_tools_count, baseline_digest,
                    stale_sources_json, poisoning_warnings_json, updated_at
             FROM workbench_context_packs
             WHERE project_id = ?1 AND scope_key = ?2",
            params![project_id, scope_key],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()
        .map_err(|source| WorkbenchRepoError::Sqlite {
            operation: "get_context_pack",
            source,
        })?;

    let Some((
        row_card_id,
        row_run_id,
        repo_map_path,
        repo_map_lines,
        within_budget,
        skills_json,
        tools_count,
        baseline_digest,
        stale_json,
        warnings_json,
        updated_at,
    )) = row
    else {
        return Ok(None);
    };

    let parsed_project_id = ProjectId::new(project_id)
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;
    let parsed_card_id = row_card_id
        .map(WorkflowCardId::new)
        .transpose()
        .map_err(|err| WorkbenchRepoError::InvalidInput(err.to_string()))?;

    let skills_loaded: Vec<String> =
        serde_json::from_str(&skills_json).map_err(|source| WorkbenchRepoError::Json {
            operation: "parse_skills_loaded",
            source,
        })?;
    let stale_sources: Vec<String> =
        serde_json::from_str(&stale_json).map_err(|source| WorkbenchRepoError::Json {
            operation: "parse_stale_sources",
            source,
        })?;
    let poisoning_warnings: Vec<String> =
        serde_json::from_str(&warnings_json).map_err(|source| WorkbenchRepoError::Json {
            operation: "parse_poisoning_warnings",
            source,
        })?;

    Ok(Some(ContextPackReport {
        repo_map_path,
        repo_map_lines: u64::try_from(repo_map_lines.max(0)).unwrap_or(0),
        repo_map_within_budget: within_budget != 0,
        skills_loaded,
        exposed_mcp_tools_count: u64::try_from(tools_count.max(0)).unwrap_or(0),
        baseline_digest,
        stale_sources,
        poisoning_warnings,
        project_id: Some(parsed_project_id),
        card_id: parsed_card_id,
        run_id: row_run_id,
        generated_at: Some(updated_at),
    }))
}
