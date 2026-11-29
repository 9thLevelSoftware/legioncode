//! Bounded project decision pages over the owning card rows.

use legion_contracts::workflow_board::WorkflowBoardExplorationDecisionStatus;
use legion_contracts::workflow_board::WorkflowBoardListDecisionsInput;
use rusqlite::{Connection, params};

use super::WorkflowBoardRepoError;
use super::types_m2::DecisionRow;

pub const DECISION_PAGE_SIZE: usize = 50;

#[derive(Debug, Clone)]
pub struct ProjectDecisionRow {
    pub card_title: String,
    pub stage: String,
    pub decision: DecisionRow,
}

/// Returns one lookahead row beyond the visible page for a continuation decision.
pub fn list_project_decisions(
    conn: &Connection,
    input: &WorkflowBoardListDecisionsInput,
) -> Result<Vec<ProjectDecisionRow>, WorkflowBoardRepoError> {
    let status = match input.status {
        WorkflowBoardExplorationDecisionStatus::Unresolved => "unresolved",
        WorkflowBoardExplorationDecisionStatus::Resolved => "resolved",
    };
    let cursor = input.cursor.as_ref();
    let query = || -> rusqlite::Result<Vec<ProjectDecisionRow>> {
        conn.prepare_cached(
            "SELECT d.card_id, d.decision_id, d.round_index, d.prompt, d.recommendation,
                    d.depends_on_json, d.last_action, d.status, d.answer, d.rationale,
                    d.created_at, d.updated_at, d.followup_json, c.title, c.stage
             FROM workflow_board_decisions d
             JOIN workflow_board_cards c ON c.card_id = d.card_id
             WHERE c.project_id = ?1 AND c.archived_at IS NULL
               AND (d.status = ?2 OR (?2 = 'resolved' AND d.status = 'accepted'))
               AND (?3 IS NULL OR d.updated_at < ?3
                    OR (d.updated_at = ?3 AND d.card_id > ?4)
                    OR (d.updated_at = ?3 AND d.card_id = ?4 AND d.decision_id > ?5))
             ORDER BY d.updated_at DESC, d.card_id ASC, d.decision_id ASC LIMIT 51",
        )?
        .query_map(
            params![
                input.project_id.as_str(),
                status,
                cursor.map(|value| value.updated_at.as_str()),
                cursor.map(|value| value.card_id.as_str()),
                cursor.map(|value| value.decision_id.as_str())
            ],
            |row| {
                Ok(ProjectDecisionRow {
                    card_title: row.get(13)?,
                    stage: row.get(14)?,
                    decision: super::planning_queries::map_decision(row)?,
                })
            },
        )?
        .collect()
    };
    query().map_err(|source| WorkflowBoardRepoError::Sqlite {
        operation: "list_project_decisions",
        source,
    })
}
