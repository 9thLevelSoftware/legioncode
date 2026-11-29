use std::collections::BTreeSet;

use legion_contracts::workflow_board::product::ProductTargetContent;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::manifest::canonical_digest;
use super::{ProductTargetError, Result};

pub(super) fn validate_scope_consistency(target: &ProductTargetContent) -> Result<()> {
    let excluded: BTreeSet<_> = target
        .exclusions
        .iter()
        .map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .collect();
    let check = |text: &str, subject: &str| {
        if excluded.contains(text.trim()) {
            Err(ProductTargetError::InvalidInput(format!(
                "The {subject} is also explicitly excluded. Revise the included scope or the exclusion before review."
            )))
        } else {
            Ok(())
        }
    };
    for capability in &target.capabilities {
        let subject = format!("capability `{}`", capability.id);
        check(&capability.title, &subject)?;
        check(&capability.outcome, &subject)?;
    }
    for requirement in &target.requirements {
        check(
            &requirement.statement,
            &format!("requirement `{}`", requirement.id),
        )?;
    }
    for (index, text) in target.outcomes.iter().enumerate() {
        check(text, &format!("product outcome {}", index + 1))?;
    }
    for (index, text) in target.finish_conditions.iter().enumerate() {
        check(text, &format!("finish condition {}", index + 1))?;
    }
    Ok(())
}

pub(super) fn capture_impact(conn: &Connection, project: &str, baseline: &str) -> Result<String> {
    let links = conn
        .prepare_cached(
            "SELECT l.card_id, l.capability_id, l.capability_digest
         FROM product_card_capabilities l
         JOIN workflow_board_cards c ON c.card_id = l.card_id AND c.project_id = l.project_id
         WHERE l.project_id = ?1 AND c.archived_at IS NULL
         ORDER BY l.card_id, l.capability_id",
        )?
        .query_map([project], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let approvals = conn
        .prepare_cached(
            "SELECT a.card_id, a.gate, a.id, a.status
         FROM workflow_board_approvals a JOIN workflow_board_cards c ON c.card_id = a.card_id
         WHERE c.project_id = ?1 AND c.archived_at IS NULL AND a.gate IN ('plan', 'delivery')
           AND a.status IN ('valid', 'historical') AND EXISTS (
             SELECT 1 FROM product_card_capabilities l
             WHERE l.project_id = c.project_id AND l.card_id = c.card_id
           )
         ORDER BY a.card_id, a.gate, a.id",
        )?
        .query_map([project], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let design = crate::product_design_repo::get_current_accepted_design_identity(conn, project)?;
    let release: Option<(String, String)> = conn.query_row(
        "SELECT c.candidate_id, c.digest FROM product_release_state s
         JOIN product_release_candidates c ON c.project_id = s.project_id AND c.candidate_id = s.current_candidate_id
         WHERE s.project_id = ?1 AND c.baseline_id = ?2",
        params![project, baseline], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?;
    let operations = conn.prepare_cached(
        "SELECT operation_id, json_extract(operation_json, '$.digest'), json_extract(operation_json, '$.status')
         FROM product_release_delivery_operations
         WHERE project_id = ?1 AND (json_extract(operation_json, '$.candidateId') = ?2
            OR json_extract(operation_json, '$.status') IN ('started', 'unknown'))
         ORDER BY operation_id",
    )?.query_map(params![project, release.as_ref().map(|(id, _)| id)], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    canonical_digest(&(1, baseline, links, approvals, design, release, operations))
}
