//! Checkout admission for the project dispatch lock's Execute path.

#[path = "workflow_board_cli_admission.rs"]
mod cli;

use std::path::Path;

use legion_contracts::orchestration::WorkspaceStrategy;
use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_persistence::thread_launch_store::get_thread_launch;
use legion_persistence::worktree_lookup::normalize_project_path_for_comparison;
use rusqlite::{Connection, OptionalExtension as _, params};
use serde_json::Value;
use tokio::sync::OwnedRwLockWriteGuard;

use crate::workflow_board_locks::{ProjectDispatchGuard, acquire_checkout_dispatch};
use crate::workflow_board_stage_m3_preflight::M3LaunchContext;
use crate::workflow_board_stage_prep::{ResolvedLaunchConfig, StageLaunchEnv};
use crate::workflow_board_types::{db_lock_err, internal};

const ROOT_BINDING: &str = "selectedCheckoutRoot";

pub(crate) const ACTIVE_EXECUTE_WRITERS: &str = "
    FROM workflow_board_stage_runs stage
    JOIN workflow_board_cards card ON card.card_id = stage.card_id
    JOIN projection_projects project ON project.project_id = card.project_id
    LEFT JOIN orchestration_v2_thread_launch_workflows launch
      ON launch.command_id = stage.stable_launch_key AND launch.project_id = card.project_id
    WHERE (stage.stage = 'execute' OR (stage.stage = 'review' AND
      (stage.stable_launch_key LIKE 'objective:%:review' OR stage.stable_launch_key LIKE 'objective-review-v2:%:review')))
      AND (stage.status IN ('pending','launching','running','paused')
          OR EXISTS (
              SELECT 1 FROM orchestration_v2_projection_runs run
              WHERE run.thread_id IN (stage.thread_id, launch.thread_id)
                AND run.status IN ('queued','preparing','starting','running','waiting')
          )
          OR EXISTS (
              SELECT 1 FROM orchestration_v2_effect_outbox effect
              WHERE effect.thread_id IN (stage.thread_id, launch.thread_id)
                AND effect.effect_type IN ('provider-turn.start','provider-turn.restart')
                AND effect.status IN ('pending','running')
          ))";

pub(crate) fn root_execute_owns_project(
    conn: &Connection,
    project: &str,
) -> rusqlite::Result<bool> {
    if conn.query_row("SELECT EXISTS(SELECT 1 FROM product_release_native_checks WHERE project_id=?1 AND phase='claimed')", [project], |row|row.get::<_,bool>(0))? { return Ok(true); }
    let root: Option<String> = conn
        .query_row(
            "SELECT workspace_root FROM projection_projects WHERE project_id=?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(checkout) = root.as_deref().and_then(checkout_identity)
        && native_check_claims_checkout(conn, &checkout, None)?
    {
        return Ok(true);
    }
    conn.query_row(
        &format!("SELECT EXISTS (
           SELECT 1 {ACTIVE_EXECUTE_WRITERS}
           AND card.project_id = ?1
             AND coalesce(CASE WHEN json_valid(stage.workspace_strategy_json)
                       THEN json_extract(stage.workspace_strategy_json, '$.type') END, 'root') = 'root'
         )"),
        [project],
        |row| row.get(0),
    )
}

pub(crate) fn bind_workspace_json(stage: &str, cfg: &ResolvedLaunchConfig, raw: &str) -> String {
    if stage != "execute" {
        return raw.to_owned();
    }
    let path = match &cfg.workspace_strategy {
        WorkspaceStrategy::Root { .. } => &cfg.project.workspace_root,
        WorkspaceStrategy::ExistingWorktree { worktree_path, .. } => worktree_path,
        WorkspaceStrategy::Worktree { .. } => return raw.to_owned(),
    };
    let (Ok(mut stored), Some(root)) =
        (serde_json::from_str::<Value>(raw), checkout_identity(path))
    else {
        return raw.to_owned();
    };
    stored[ROOT_BINDING] = Value::String(root);
    stored.to_string()
}

pub(crate) async fn acquire_execute_checkout(
    env: &StageLaunchEnv<'_>,
    ctx: &M3LaunchContext,
) -> Result<Option<ProjectDispatchGuard<OwnedRwLockWriteGuard<()>>>, WorkflowBoardRequestError> {
    let Some(current) = selected_checkout(env, ctx)? else {
        return Ok(None);
    };
    let permit = acquire_checkout_dispatch(env.orchestrator, &current).await;
    let expected_source = if let Some(import) = &ctx.exec.cli_import {
        let conn = env
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| crate::workflow_board_types::db_lock_err())?;
        Some(
            legion_persistence::workflow_board_repo::cli_source_revision::effective_source_digest(
                &conn,
                &ctx.exec.planning.card_detail.card.card_id,
                &import.source_digest,
            )
            .map_err(crate::workflow_board_types::map_repo_err)?,
        )
    } else {
        None
    };
    cli::reject_shared_source_marker(ctx, &current, expected_source.as_deref())?;
    reject_parallel_checkout_writer(env, &ctx.exec.planning.card_detail.card.card_id, &current)?;
    Ok(Some(permit))
}

pub(crate) fn reject_cli_source_marker_for_check(
    conn: &Connection,
    card_id: &str,
    workspace: &Path,
) -> Result<(), WorkflowBoardRequestError> {
    cli::reject_check_source_marker(conn, card_id, workspace)
}

fn selected_checkout(
    env: &StageLaunchEnv<'_>,
    ctx: &M3LaunchContext,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let attempt = ctx.reusable.as_ref().or(ctx.pending.as_ref());
    Ok(match &ctx.cfg.workspace_strategy {
        WorkspaceStrategy::Root { .. } => checkout_identity(&ctx.cfg.project.workspace_root),
        WorkspaceStrategy::ExistingWorktree { worktree_path, .. } => {
            checkout_identity(worktree_path)
        }
        WorkspaceStrategy::Worktree { .. } => match attempt {
            Some(run) => {
                let path = if let Some(path) = &run.worktree_path {
                    Some(path.clone())
                } else {
                    let conn = env
                        .orchestrator
                        .sink()
                        .db()
                        .lock()
                        .map_err(|_| db_lock_err())?;
                    let reservation = get_thread_launch(&conn, &run.stable_launch_key)
                        .map_err(|error| internal(error.to_string()))?;
                    reservation
                        .filter(|row| {
                            row.project_id == ctx.exec.planning.card_detail.card.project_id
                                && row.setup_committed
                        })
                        .and_then(|row| row.worktree_path)
                };
                path.as_deref().and_then(checkout_identity)
            }
            None => None,
        },
    })
}

fn reject_parallel_checkout_writer(
    env: &StageLaunchEnv<'_>,
    card_id: &str,
    current: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let conn = env
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| db_lock_err())?;
    check_checkout_is_unfenced(&conn, current)?;
    let active = active_writers(&conn, Some(card_id))?;
    drop(conn);
    for writer in active {
        if writer.checkout().as_deref() == Some(current) {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidStageTransition,
                format!(
                    "Card {} has an active or uncertain Execute attempt in this checkout. Settle or reconcile it before starting another writer.",
                    writer.card_id
                ),
            ));
        }
    }
    Ok(())
}

fn active_writers(
    conn: &Connection,
    card_id: Option<&str>,
) -> Result<Vec<ActiveWriter>, WorkflowBoardRequestError> {
    active_writers_excluding_key(conn, card_id, None)
}

fn active_writers_excluding_key(
    conn: &Connection,
    card_id: Option<&str>,
    stable_key: Option<&str>,
) -> Result<Vec<ActiveWriter>, WorkflowBoardRequestError> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT stage.card_id, stage.workspace_strategy_json,
                coalesce(stage.worktree_path, CASE WHEN launch.setup_committed THEN launch.worktree_path END),
                project.updated_at <= stage.created_at, project.workspace_root
         {ACTIVE_EXECUTE_WRITERS} AND (?1 IS NULL OR card.card_id <> ?1)
           AND (?2 IS NULL OR stage.stable_launch_key <> ?2)",
    )).map_err(|error| internal(error.to_string()))?;
    let active = statement
        .query_map(params![card_id, stable_key], |row| {
            Ok(ActiveWriter {
                card_id: row.get(0)?,
                workspace_json: row.get(1)?,
                worktree_path: row.get(2)?,
                legacy_root_unchanged: row.get(3)?,
                project_root: row.get(4)?,
            })
        })
        .map_err(|error| internal(error.to_string()))?;
    active
        .collect::<rusqlite::Result<_>>()
        .map_err(|error| internal(error.to_string()))
}

pub(crate) fn checkout_has_active_writer(
    conn: &Connection,
    checkout: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    Ok(unresolved_native_check(conn, checkout)?
        || active_writers(conn, None)?
            .into_iter()
            .any(|writer| writer.checkout().as_deref() == Some(checkout)))
}

pub(crate) fn checkout_has_active_writer_excluding_key(
    conn: &Connection,
    checkout: &str,
    stable_key: Option<&str>,
) -> Result<bool, WorkflowBoardRequestError> {
    Ok(unresolved_native_check(conn, checkout)?
        || active_writers_excluding_key(conn, None, stable_key)?
            .into_iter()
            .any(|writer| writer.checkout().as_deref() == Some(checkout)))
}

pub(crate) fn checkout_has_active_writer_excluding_planned_claim(
    conn: &Connection,
    checkout: &str,
    receipt_id: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    Ok(
        native_check_claims_checkout(conn, checkout, Some(receipt_id))
            .map_err(|error| internal(error.to_string()))?
            || active_writers(conn, None)?
                .into_iter()
                .any(|writer| writer.checkout().as_deref() == Some(checkout)),
    )
}

pub(crate) fn checkout_has_other_active_writer(
    conn: &Connection,
    checkout: &str,
    card_id: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    Ok(active_writers(conn, Some(card_id))?
        .into_iter()
        .any(|writer| writer.checkout().as_deref() == Some(checkout)))
}

pub(crate) fn check_checkout_is_unfenced(
    conn: &Connection,
    checkout: &str,
) -> Result<(), WorkflowBoardRequestError> {
    if unresolved_native_check(conn, checkout)? {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            "This checkout has an unresolved native Check. Establish its outcome or continue in an independently verified checkout.",
        ));
    }
    Ok(())
}

fn unresolved_native_check(
    conn: &Connection,
    checkout: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    native_check_claims_checkout(conn, checkout, None).map_err(|error| internal(error.to_string()))
}

fn native_check_claims_checkout(
    conn: &Connection,
    checkout: &str,
    excluded_planned_receipt: Option<&str>,
) -> rusqlite::Result<bool> {
    let digest = legion_workflows::sha256_prefixed(checkout.as_bytes());
    conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM product_release_native_checks WHERE checkout_digest=?1 AND phase='claimed'
            UNION ALL SELECT 1 FROM workflow_board_component_assurance_claims WHERE checkout_digest=?1 AND phase='claimed'
            UNION ALL SELECT 1 FROM workflow_board_planned_check_claims
                WHERE checkout_digest=?1 AND phase='claimed' AND (?2 IS NULL OR receipt_id<>?2)
        )",
        rusqlite::params![digest, excluded_planned_receipt],
        |row| row.get(0),
    )
}

struct ActiveWriter {
    card_id: String,
    workspace_json: String,
    worktree_path: Option<String>,
    legacy_root_unchanged: bool,
    project_root: String,
}

impl ActiveWriter {
    fn checkout(&self) -> Option<String> {
        let stored = serde_json::from_str::<Value>(&self.workspace_json).ok()?;
        if let Some(path) = stored[ROOT_BINDING].as_str() {
            return Some(path.to_owned());
        }
        match serde_json::from_value::<WorkspaceStrategy>(stored).ok()? {
            WorkspaceStrategy::Root { .. } if self.legacy_root_unchanged => {
                checkout_identity(&self.project_root)
            }
            WorkspaceStrategy::Root { .. } => None,
            WorkspaceStrategy::ExistingWorktree { worktree_path, .. } => {
                checkout_identity(&worktree_path)
            }
            WorkspaceStrategy::Worktree { .. } => {
                self.worktree_path.as_deref().and_then(checkout_identity)
            }
        }
    }
}

pub(crate) fn checkout_identity(path: &str) -> Option<String> {
    let path = Path::new(path.trim());
    let canonical = path.canonicalize().ok()?;
    let git_checkout = std::process::Command::new("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|output| Path::new(output.trim()).canonicalize().ok());
    Some(normalize_project_path_for_comparison(
        git_checkout.as_ref().unwrap_or(&canonical).to_str()?,
    ))
}
