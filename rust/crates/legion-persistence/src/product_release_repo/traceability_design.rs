use legion_contracts::workflow_board::{
    design::{ProductDesignContent, design_artifact_dependency_closure},
    product::ProductTargetRevision,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::Result;

const CONTENT_LIMIT: usize = 2 * 1024 * 1024;

pub(super) struct Dependencies(Option<ProductDesignContent>);

pub(super) fn read(
    conn: &Connection,
    project: &str,
    baseline: &ProductTargetRevision,
) -> Result<Dependencies> {
    let content: Option<String> = conn
        .query_row(
            "SELECT substr(design.content_json, 1, ?4) FROM product_design_state state
         JOIN product_design_revisions design ON design.project_id=state.project_id
             AND design.design_id=state.accepted_design_id
         JOIN product_target_state target ON target.project_id=state.project_id
             AND target.accepted_baseline_id=design.baseline_id
         WHERE state.project_id=?1 AND design.baseline_id=?2
             AND design.baseline_digest=?3 AND design.accepted_at IS NOT NULL",
            params![
                project,
                baseline.baseline_id,
                baseline.digest,
                CONTENT_LIMIT + 1
            ],
            |row| row.get(0),
        )
        .optional()?;
    Ok(Dependencies(
        content
            .filter(|raw| raw.len() <= CONTENT_LIMIT)
            .and_then(|raw| serde_json::from_str(&raw).ok()),
    ))
}

impl Dependencies {
    pub(super) fn project(&self, direct: &[String], direct_truncated: bool) -> (Vec<String>, bool) {
        if direct.is_empty() {
            return (Vec::new(), direct_truncated);
        }
        let Some(content) = &self.0 else {
            return (Vec::new(), true);
        };
        let Ok(closure) = design_artifact_dependency_closure(&content.artifacts, direct) else {
            return (Vec::new(), true);
        };
        let ids = closure
            .into_iter()
            .map(|index| &content.artifacts[index].id)
            .filter(|id| !direct.contains(id))
            .cloned()
            .collect();
        (ids, direct_truncated)
    }
}
