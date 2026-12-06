//! Project-scoped product intent, approval receipts, and card coverage.

pub(crate) mod decision_links;
mod manifest;
mod portability;
mod review;

pub use self::portability::{ProductIntentBundle, export_product_intent, restore_product_intent};

use std::collections::BTreeSet;

use legion_contracts::workflow_board::product::{
    ProductCapabilityCoverage, ProductTargetAction, ProductTargetRevision, ProductTargetSnapshot,
    ProductTargetStatus,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::workflow_board_repo::product_governance::invalidate_linked_product_governance;
use crate::workflow_board_repo::{WorkflowBoardRepoError, WriteTx, invalidate_plan_approval};

use self::manifest::{canonical_digest, load_target, store_draft, submit_draft};

/// A product mutation with identity from the authenticated session.
#[derive(Debug, Clone, Serialize)]
pub struct ProductTargetCommand {
    pub project_id: String,
    pub command_id: String,
    pub actor_id: String,
    pub session_id: String,
    pub expected_revision: u64,
    pub expected_baseline_id: Option<String>,
    pub action: ProductTargetAction,
}

#[derive(Debug, Error)]
pub enum ProductTargetError {
    #[error("product revision changed from {expected_revision} to {actual_revision}")]
    RevisionConflict {
        expected_revision: u64,
        actual_revision: u64,
    },
    #[error("accepted baseline changed from {expected_baseline_id:?} to {actual_baseline_id:?}")]
    BaselineConflict {
        expected_baseline_id: Option<String>,
        actual_baseline_id: Option<String>,
    },
    #[error("product command {command_id} already has a different request")]
    CommandConflict { command_id: String },
    #[error("invalid product input: {0}")]
    InvalidInput(String),
    #[error("invalid product transition: {0}")]
    InvalidTransition(String),
    #[error("workflow card {card_id} was not found in this project")]
    CardNotFound { card_id: String },
    #[error("product SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("product JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("product transaction error: {0}")]
    Transaction(#[from] WorkflowBoardRepoError),
}

type Result<T> = std::result::Result<T, ProductTargetError>;

#[derive(Default)]
struct State {
    revision: u64,
    accepted: Option<String>,
    draft: Option<String>,
}

fn state(conn: &Connection, project_id: &str) -> Result<State> {
    Ok(conn
        .query_row(
            "SELECT revision, accepted_baseline_id, draft_baseline_id
             FROM product_target_state WHERE project_id = ?1",
            [project_id],
            |row| {
                Ok(State {
                    revision: row.get(0)?,
                    accepted: row.get(1)?,
                    draft: row.get(2)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// Reads the compact revision used to invalidate cached product projections.
pub fn get_product_revision(conn: &Connection, project_id: &str) -> Result<u64> {
    Ok(state(conn, project_id)?.revision)
}

/// Reads accepted intent, the working draft, and current capability coverage consistently.
pub fn get_product(conn: &Connection, project_id: &str) -> Result<ProductTargetSnapshot> {
    if !conn.is_autocommit() {
        return read_snapshot(conn, project_id, &state(conn, project_id)?);
    }
    let tx = conn.unchecked_transaction()?;
    let snapshot = read_snapshot(&tx, project_id, &state(&tx, project_id)?)?;
    tx.commit()?;
    Ok(snapshot)
}

/// Reads an accepted baseline by ID, including baselines superseded by later acceptance.
pub fn get_accepted_product_baseline(
    conn: &Connection,
    project_id: &str,
    baseline_id: &str,
) -> Result<Option<ProductTargetRevision>> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM product_baseline_acceptances
         WHERE project_id = ?1 AND baseline_id = ?2)",
        params![project_id, baseline_id],
        |row| row.get(0),
    )?;
    exists
        .then(|| read_revision(conn, project_id, baseline_id))
        .transpose()
}

fn read_snapshot(
    conn: &Connection,
    project_id: &str,
    state: &State,
) -> Result<ProductTargetSnapshot> {
    let accepted = state
        .accepted
        .as_deref()
        .map(|id| read_revision(conn, project_id, id))
        .transpose()?;
    let draft = state
        .draft
        .as_deref()
        .map(|id| read_revision(conn, project_id, id))
        .transpose()?;
    let mut coverage = Vec::<ProductCapabilityCoverage>::new();
    let mut stmt = conn.prepare_cached(
        "SELECT m.member_id, c.card_id
         FROM product_baseline_members m
         LEFT JOIN product_card_capabilities l ON l.project_id = m.project_id
             AND l.capability_id = m.member_id AND l.capability_digest = m.digest
         LEFT JOIN workflow_board_cards c ON c.card_id = l.card_id AND c.project_id = m.project_id
             AND c.archived_at IS NULL
         WHERE m.project_id = ?1 AND m.baseline_id = ?2 AND m.kind = 'capability'
         ORDER BY m.member_id, c.card_id",
    )?;
    let mut rows = stmt.query(params![project_id, state.accepted])?;
    while let Some(row) = rows.next()? {
        let capability_id: String = row.get(0)?;
        let card_id: Option<String> = row.get(1)?;
        if coverage
            .last()
            .is_none_or(|item| item.capability_id != capability_id)
        {
            coverage.push(ProductCapabilityCoverage {
                capability_id,
                card_ids: Vec::new(),
            });
        }
        if let (Some(card_id), Some(item)) = (card_id, coverage.last_mut()) {
            item.card_ids.push(card_id);
        }
    }
    let mut stmt = conn.prepare_cached(
        "SELECT c.card_id FROM workflow_board_cards c
         WHERE c.project_id = ?1 AND c.archived_at IS NULL AND NOT EXISTS (
             SELECT 1 FROM product_card_capabilities l
             JOIN product_baseline_members m ON m.project_id = l.project_id
                 AND m.baseline_id = ?2 AND m.kind = l.kind
                 AND m.member_id = l.capability_id AND m.digest = l.capability_digest
             WHERE l.project_id = c.project_id AND l.card_id = c.card_id
         ) ORDER BY c.card_id",
    )?;
    let legacy_card_ids = stmt
        .query_map(params![project_id, state.accepted], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ProductTargetSnapshot {
        cli_adoption_history_summary: portability::cli_adoption_history::read_summary(
            conn, project_id,
        )?,
        acceptance_history: portability::acceptance_history::read_preview(conn, project_id)?,
        decision_provenance: portability::decision_provenance::read_preview(conn, project_id)?,
        project_id: project_id.to_owned(),
        revision: state.revision,
        accepted,
        draft,
        coverage,
        legacy_card_ids,
    })
}

fn read_revision(
    conn: &Connection,
    project_id: &str,
    baseline_id: &str,
) -> Result<ProductTargetRevision> {
    let (parent_baseline_id, digest, is_submitted, accepted_by, accepted_at) = conn.query_row(
        "SELECT b.parent_baseline_id, b.digest, s.baseline_id IS NOT NULL, a.actor_id, a.accepted_at
         FROM product_intent_baselines b
         LEFT JOIN product_baseline_submissions s USING (project_id, baseline_id)
         LEFT JOIN product_baseline_acceptances a USING (project_id, baseline_id)
         WHERE b.project_id = ?1 AND b.baseline_id = ?2",
        params![project_id, baseline_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, bool>(2)?, row.get::<_, Option<String>>(3)?, row.get(4)?)),
    )?;
    let status = if accepted_by.is_some() {
        ProductTargetStatus::Accepted
    } else if is_submitted {
        ProductTargetStatus::InReview
    } else {
        ProductTargetStatus::Draft
    };
    Ok(ProductTargetRevision {
        baseline_id: baseline_id.to_owned(),
        parent_baseline_id,
        digest,
        status,
        target: load_target(conn, project_id, baseline_id)?,
        accepted_by,
        accepted_at,
    })
}

/// Applies one authenticated mutation and records its exact replay response in the same transaction.
pub fn apply_product_command(
    conn: &Connection,
    command: &ProductTargetCommand,
    now_iso: &str,
) -> Result<ProductTargetSnapshot> {
    let ProductTargetCommand {
        project_id,
        command_id,
        actor_id,
        session_id,
        ..
    } = command;
    for (name, value) in [
        ("project ID", project_id),
        ("command ID", command_id),
        ("actor ID", actor_id),
        ("session ID", session_id),
    ] {
        require_text(name, value)?;
    }
    let request_digest = canonical_digest(command)?;
    let tx = WriteTx::begin(conn)?;
    let receipt = conn
        .query_row(
            "SELECT request_digest, response_json FROM product_command_receipts
         WHERE project_id = ?1 AND command_id = ?2",
            params![project_id, command_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    if let Some((stored_digest, response)) = receipt {
        if stored_digest != request_digest {
            return Err(ProductTargetError::CommandConflict {
                command_id: command_id.clone(),
            });
        }
        let snapshot = serde_json::from_str(&response)?;
        tx.commit()?;
        return Ok(snapshot);
    }

    let mut state = state(conn, project_id)?;
    if state.revision != command.expected_revision {
        return Err(ProductTargetError::RevisionConflict {
            expected_revision: command.expected_revision,
            actual_revision: state.revision,
        });
    }
    if state.accepted != command.expected_baseline_id {
        return Err(ProductTargetError::BaselineConflict {
            expected_baseline_id: command.expected_baseline_id.clone(),
            actual_baseline_id: state.accepted,
        });
    }
    let snapshot = if let Some(snapshot) = apply_action(conn, command, &mut state, now_iso)? {
        snapshot
    } else {
        state.revision += 1;
        conn.execute(
            "INSERT INTO product_target_state
            (project_id, revision, accepted_baseline_id, draft_baseline_id)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (project_id) DO UPDATE SET revision = excluded.revision,
            accepted_baseline_id = excluded.accepted_baseline_id,
            draft_baseline_id = excluded.draft_baseline_id",
            params![project_id, state.revision, state.accepted, state.draft],
        )?;
        read_snapshot(conn, project_id, &state)?
    };
    conn.execute(
        "INSERT INTO product_command_receipts
            (project_id, command_id, request_digest, response_json) VALUES (?1, ?2, ?3, ?4)",
        params![
            project_id,
            command_id,
            request_digest,
            serde_json::to_string(&snapshot)?
        ],
    )?;
    tx.commit()?;
    Ok(snapshot)
}

fn apply_action(
    conn: &Connection,
    command: &ProductTargetCommand,
    state: &mut State,
    now_iso: &str,
) -> Result<Option<ProductTargetSnapshot>> {
    let project_id = &command.project_id;
    Ok(match &command.action {
        ProductTargetAction::SaveDraft { target } => {
            state.draft = Some(store_draft(
                conn,
                command,
                state.accepted.as_deref(),
                target,
                now_iso,
            )?);
            None
        }
        ProductTargetAction::SubmitDraft { baseline_id } => {
            if state.draft.as_deref() != Some(baseline_id) {
                return Err(invalid_transition(
                    "only the current draft can be submitted",
                ));
            }
            submit_draft(conn, command, baseline_id, now_iso)?;
            None
        }
        ProductTargetAction::AcceptBaseline {
            baseline_id,
            digest,
        } => {
            let baseline_changed = state.accepted.as_deref() != Some(baseline_id.as_str());
            accept_baseline(conn, command, state, baseline_id, digest, now_iso)?;
            if baseline_changed {
                invalidate_linked_product_governance(conn, project_id, now_iso)?;
            }
            state.accepted = Some(baseline_id.clone());
            state.draft = None;
            None
        }
        ProductTargetAction::LinkCard {
            card_id,
            capability_ids,
        } => {
            link_card(conn, project_id, state, card_id, capability_ids, now_iso)?;
            None
        }
        ProductTargetAction::RestoreIntent { bundle } => {
            Some(restore_intent_from_command(conn, project_id, bundle)?)
        }
    })
}

fn restore_intent_from_command(
    conn: &Connection,
    project_id: &str,
    bundle: &serde_json::Value,
) -> Result<ProductTargetSnapshot> {
    let invalid_bundle =
        || ProductTargetError::InvalidInput("invalid intent bundle data".to_owned());
    let bundle = ProductIntentBundle::deserialize(bundle).map_err(|_| invalid_bundle())?;
    restore_product_intent(conn, project_id, &bundle).map_err(|error| match error {
        ProductTargetError::Json(_) => invalid_bundle(),
        other => other,
    })
}

fn accept_baseline(
    conn: &Connection,
    command: &ProductTargetCommand,
    state: &State,
    baseline_id: &str,
    digest: &str,
    now_iso: &str,
) -> Result<()> {
    if state.draft.as_deref() != Some(baseline_id) {
        return Err(invalid_transition(
            "only the current proposal can be accepted",
        ));
    }
    let reviewed_impact: Option<String> = conn
        .query_row(
            "SELECT s.impact_digest FROM product_intent_baselines b
         JOIN product_baseline_submissions s USING (project_id, baseline_id)
         WHERE b.project_id = ?1 AND b.baseline_id = ?2 AND b.digest = ?3",
            params![command.project_id, baseline_id, digest],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            invalid_transition("acceptance must bind the exact submitted baseline digest")
        })?;
    let target = load_target(conn, &command.project_id, baseline_id)?;
    review::validate_scope_consistency(&target)?;
    decision_links::validate_local_proposal(conn, &command.project_id, baseline_id, &target)?;
    crate::workflow_board_repo::product_decision_dependencies::require_submission(
        conn,
        &command.project_id,
        baseline_id,
    )
    .map_err(requirement_source_error)?;
    if let Some(parent) = state.accepted.as_deref()
        && reviewed_impact.as_deref()
            != Some(review::capture_impact(conn, &command.project_id, parent)?.as_str())
    {
        return Err(invalid_transition(
            "Product impact changed or was not captured locally. Save and submit the proposal again before accepting.",
        ));
    }
    conn.execute(
        "INSERT INTO product_baseline_acceptances
            (project_id, baseline_id, digest, actor_id, session_id, command_id, accepted_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            command.project_id,
            baseline_id,
            digest,
            command.actor_id,
            command.session_id,
            command.command_id,
            now_iso
        ],
    )?;
    Ok(())
}

fn link_card(
    conn: &Connection,
    project_id: &str,
    state: &State,
    card_id: &str,
    capability_ids: &[String],
    now_iso: &str,
) -> Result<()> {
    let baseline_id = state
        .accepted
        .as_deref()
        .ok_or_else(|| invalid_transition("accept a product baseline before linking cards"))?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM workflow_board_cards
         WHERE project_id = ?1 AND card_id = ?2 AND archived_at IS NULL)",
        params![project_id, card_id],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(ProductTargetError::CardNotFound {
            card_id: card_id.to_owned(),
        });
    }
    let existing = conn
        .prepare_cached(
            "SELECT capability_id, capability_digest FROM product_card_capabilities
         WHERE project_id = ?1 AND card_id = ?2 ORDER BY capability_id",
        )?
        .query_map(params![project_id, card_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut member_digest = conn.prepare_cached(
        "SELECT digest FROM product_baseline_members
         WHERE project_id = ?1 AND baseline_id = ?2 AND kind = 'capability' AND member_id = ?3",
    )?;
    let mut next = Vec::new();
    for capability_id in capability_ids.iter().collect::<BTreeSet<_>>() {
        let digest = member_digest
            .query_row(params![project_id, baseline_id, capability_id], |row| {
                row.get::<_, String>(0)
            })
            .optional()?
            .ok_or_else(|| {
                ProductTargetError::InvalidInput(format!(
                    "capability {capability_id} is outside the accepted baseline"
                ))
            })?;
        next.push((capability_id.clone(), digest));
    }
    if existing == next {
        return Ok(());
    }
    conn.execute(
        "DELETE FROM product_card_capabilities WHERE project_id = ?1 AND card_id = ?2",
        params![project_id, card_id],
    )?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO product_card_capabilities (project_id, card_id, capability_id, capability_digest)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (capability_id, digest) in next {
        insert.execute(params![project_id, card_id, capability_id, digest])?;
    }
    invalidate_plan_approval(conn, card_id, "product_capability_links_changed", now_iso)?;
    Ok(())
}

fn invalid_transition(message: &str) -> ProductTargetError {
    ProductTargetError::InvalidTransition(message.to_owned())
}

fn requirement_source_error(error: WorkflowBoardRepoError) -> ProductTargetError {
    match error {
        WorkflowBoardRepoError::PreconditionFailed(message) => {
            ProductTargetError::InvalidTransition(message)
        }
        other => ProductTargetError::Transaction(other),
    }
}

fn require_text(name: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(ProductTargetError::InvalidInput(format!(
            "{name} is required"
        )));
    }
    Ok(())
}
