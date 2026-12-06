use std::collections::BTreeSet;

use legion_contracts::workflow_board::product::{
    ProductRequirementDecisionLink, ProductTargetContent,
};
use legion_contracts::workflow_board::release::{
    ProductRequirementDecisionStatus as Status, ProductRequirementDecisionTrace,
};
use rusqlite::{Connection, OptionalExtension, params};

use super::{ProductTargetError, Result, manifest::load_target};

pub(super) fn normalize(links: &mut [ProductRequirementDecisionLink]) -> Result<()> {
    if links.len() > 8
        || links
            .iter()
            .any(|link| !valid_id(&link.card_id) || !valid_id(&link.decision_id))
    {
        return Err(invalid(
            "A requirement may link at most eight decisions with exact IDs.",
        ));
    }
    links.sort_unstable();
    if links.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(invalid(
            "A requirement cannot link the same decision twice.",
        ));
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && id.trim() == id && !id.chars().any(char::is_control)
}

fn invalid(message: &str) -> ProductTargetError {
    ProductTargetError::InvalidInput(message.to_owned())
}

fn all_links(
    target: &ProductTargetContent,
) -> impl Iterator<Item = &ProductRequirementDecisionLink> {
    target
        .requirements
        .iter()
        .flat_map(|requirement| &requirement.decision_links)
}

pub(super) fn validate_draft(
    conn: &Connection,
    project: &str,
    target: &ProductTargetContent,
) -> Result<()> {
    if all_links(target).next().is_none() {
        return Ok(());
    }
    let historical: Option<(Option<String>, Option<String>)> = conn.query_row(
        "SELECT accepted_baseline_id, draft_baseline_id FROM product_target_state WHERE project_id = ?1",
        [project], |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?;
    let mut passive_links = BTreeSet::new();
    if let Some((accepted, draft)) = historical {
        for baseline in accepted.iter().chain(draft.iter()) {
            if is_portable_restore(conn, project, baseline)? {
                passive_links.extend(all_links(&load_target(conn, project, baseline)?).cloned());
            }
        }
    }
    if all_links(target).any(|link| passive_links.contains(link)) {
        return Err(invalid(
            "A restored decision link is historical. Remove it or replace it with a different local decision link.",
        ));
    }
    validate_local_links(conn, project, target)
}

pub(super) fn validate_local_proposal(
    conn: &Connection,
    project: &str,
    baseline: &str,
    target: &ProductTargetContent,
) -> Result<()> {
    if all_links(target).next().is_some() && is_portable_restore(conn, project, baseline)? {
        return Err(invalid(
            "Save a local draft before submitting or accepting restored decision links.",
        ));
    }
    validate_local_links(conn, project, target)
}

fn validate_local_links(
    conn: &Connection,
    project: &str,
    target: &ProductTargetContent,
) -> Result<()> {
    for link in all_links(target).collect::<BTreeSet<_>>() {
        if read_status(conn, project, link)?.is_none() {
            return Err(invalid(
                "Each newly authored decision link must identify an existing decision on a card in this project.",
            ));
        }
    }
    Ok(())
}

pub(crate) fn is_portable_restore(
    conn: &Connection,
    project: &str,
    baseline: &str,
) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM product_intent_origins WHERE project_id = ?1 AND baseline_id = ?2 AND record_kind = 'creation')",
        params![project, baseline], |row| row.get(0),
    )?)
}

pub(super) fn read_status(
    conn: &Connection,
    project: &str,
    link: &ProductRequirementDecisionLink,
) -> Result<Option<Status>> {
    Ok(conn
        .prepare_cached(
            "SELECT CASE
           WHEN i.card_id IS NOT NULL AND NOT coalesce(
                d.last_action = 'edit' AND d.round_index IS NOT NULL
                AND julianday(d.updated_at) > julianday(i.last_synced_at), 0) THEN 'unavailable'
           WHEN d.status = 'accepted' OR (d.status = 'resolved' AND d.last_action IS NOT 'recommend'
                AND length(trim(d.answer)) > 0) THEN 'accepted'
           WHEN d.status IN ('unresolved', 'resolved') THEN 'open'
           ELSE 'unavailable' END
         FROM workflow_board_decisions d JOIN workflow_board_cards c USING(card_id)
         LEFT JOIN workflow_board_cli_imports i ON i.card_id = c.card_id
         WHERE c.project_id = ?1 AND d.card_id = ?2 AND d.decision_id = ?3",
        )?
        .query_row(params![project, link.card_id, link.decision_id], |row| {
            Ok(match row.get_ref(0)?.as_str()? {
                "accepted" => Status::Accepted,
                "open" => Status::Open,
                _ => Status::Unavailable,
            })
        })
        .optional()?)
}

pub(crate) fn trace(
    conn: &Connection,
    project: &str,
    links: &[ProductRequirementDecisionLink],
    passive: bool,
) -> Result<Vec<ProductRequirementDecisionTrace>> {
    links
        .iter()
        .map(|link| {
            let status = if passive {
                None
            } else {
                read_status(conn, project, link)?
            };
            Ok(ProductRequirementDecisionTrace {
                card_id: link.card_id.clone(),
                decision_id: link.decision_id.clone(),
                status: status.unwrap_or(Status::Unavailable),
            })
        })
        .collect()
}
