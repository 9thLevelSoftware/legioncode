use super::{Result, digest, invalid};
use legion_contracts::workflow_board::design::{
    ProductDesignAffectedWork, ProductDesignDownstreamImpact, ProductDesignReview,
};
use rusqlite::{Connection, params};

const MAX_WORK: usize = 100;
const MAX_LINKS: usize = 100;
const MAX_APPROVALS: usize = 32;
const MAX_SUBJECT_BYTES: usize = 131_072;
const MAX_PRIVATE_BYTES: u64 = 16 * 1024 * 1024;

pub(super) fn capture(
    conn: &Connection,
    project: &str,
    design: &str,
) -> Result<ProductDesignDownstreamImpact> {
    let identity: (String, String, String, Option<String>) = conn.query_row(
        "SELECT r.digest,r.baseline_id,r.baseline_digest,s.accepted_design_id FROM product_design_revisions r JOIN product_design_state s ON s.project_id=r.project_id WHERE r.project_id=?1 AND r.design_id=?2",
        params![project, design], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
    )?;
    let mut result = ProductDesignDownstreamImpact {
        digest: None,
        complete: false,
        replaces_accepted_design: identity
            .3
            .as_deref()
            .is_some_and(|accepted| accepted != design),
        affected_work: Vec::new(),
        artifact_impact: None,
        diagnostic: None,
    };
    if !result.replaces_accepted_design {
        result.digest = Some(digest(&(
            "productDesignDownstreamImpact/v1",
            project,
            design,
            identity,
            &result.affected_work,
        ))?);
        result.complete = true;
        return Ok(result);
    }
    result.artifact_impact = Some(super::artifact_impact::capture(
        conn,
        project,
        design,
        identity
            .3
            .as_deref()
            .ok_or_else(|| invalid("Accepted Design identity unavailable"))?,
    )?);
    let cards = conn.prepare_cached(
        "SELECT CASE WHEN length(CAST(c.card_id AS BLOB))<=256 THEN c.card_id ELSE '' END FROM workflow_board_cards c WHERE c.project_id=?1 AND c.archived_at IS NULL AND (c.system_design_required=1 OR EXISTS(SELECT 1 FROM product_card_capabilities l WHERE l.card_id=c.card_id AND l.project_id=c.project_id)) ORDER BY c.card_id LIMIT 101",
    )?.query_map([project], |row| row.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if cards.len() > MAX_WORK {
        result.diagnostic =
            Some("Design impact exceeds 100 affected cards; review cannot be committed".into());
        return Ok(result);
    }
    if !private_bytes_fit(conn, project, &cards)? {
        result.diagnostic = Some("Design impact exceeds the conservative 16 MiB aggregate private evidence budget; review cannot be committed".into());
        return Ok(result);
    }
    for card in cards {
        let Some(work) = capture_work(conn, project, &card)? else {
            result.diagnostic = Some("Design impact contains unavailable or oversized dependency evidence; review cannot be committed".into());
            return Ok(result);
        };
        result.affected_work.push(work);
        if serde_json::to_vec(&result.affected_work)?.len() > MAX_SUBJECT_BYTES {
            result.affected_work.pop();
            result.diagnostic = Some(
                "Design impact exceeds the bounded review payload; review cannot be committed"
                    .into(),
            );
            return Ok(result);
        }
    }
    result.digest = Some(digest(&(
        "productDesignDownstreamImpact/v1",
        project,
        design,
        identity,
        &result.affected_work,
    ))?);
    result.complete = true;
    Ok(result)
}
fn private_bytes_fit(conn: &Connection, project: &str, cards: &[String]) -> Result<bool> {
    let mut remaining = MAX_PRIVATE_BYTES;
    for card in cards {
        if card.is_empty() {
            return Ok(false);
        }
        // Direct octet_length(column) avoids loading bodies; approvals encode strings twice.
        let estimate: u64 = conn.query_row(
            "SELECT 256 + 6*(COALESCE(octet_length(c.card_id),0)+COALESCE(octet_length(c.plan_digest),0)+COALESCE(octet_length(c.plan_json),4))
             + COALESCE((SELECT SUM(32+6*byte_count) FROM
                 (SELECT COALESCE(octet_length(capability_id),0)+COALESCE(octet_length(capability_digest),0) AS byte_count
                  FROM product_card_capabilities WHERE project_id=?1 AND card_id=?2 LIMIT 101)),0)
             + COALESCE((SELECT SUM(512+36*byte_count) FROM
                 (SELECT COALESCE(octet_length(id),0)+COALESCE(octet_length(gate),0)+COALESCE(octet_length(status),0)
                  +COALESCE(octet_length(revision),0)+COALESCE(octet_length(artifact_digest),0)+COALESCE(octet_length(spec_digest),0)
                  +COALESCE(octet_length(plan_digest),0)+COALESCE(octet_length(tasks_digest),0)
                  +COALESCE(octet_length(product_snapshot_digest),0)+COALESCE(octet_length(metadata_json),0) AS byte_count
                  FROM workflow_board_approvals WHERE card_id=?2 AND gate IN ('plan','delivery') AND status='valid' LIMIT 33)),0)
             FROM workflow_board_cards c WHERE c.project_id=?1 AND c.card_id=?2",
            params![project,card], |row| row.get(0),
        )?;
        let Some(next) = remaining.checked_sub(estimate) else {
            return Ok(false);
        };
        remaining = next;
    }
    Ok(true)
}

fn capture_work(
    conn: &Connection,
    project: &str,
    card: &str,
) -> Result<Option<ProductDesignAffectedWork>> {
    if card.is_empty() {
        return Ok(None);
    }
    let (required, plan_digest, plan): (bool, Option<String>, Option<String>) = conn.query_row(
        "SELECT system_design_required,CASE WHEN length(CAST(plan_digest AS BLOB))<=256 THEN plan_digest WHEN plan_digest IS NULL THEN NULL ELSE '' END,CASE WHEN length(CAST(COALESCE(plan_json,'null') AS BLOB))<=1048576 THEN COALESCE(plan_json,'null') END FROM workflow_board_cards WHERE project_id=?1 AND card_id=?2",
        params![project,card], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
    )?;
    let links = conn.prepare_cached("SELECT CASE WHEN length(CAST(capability_id AS BLOB))<=256 THEN capability_id ELSE '' END,CASE WHEN length(CAST(capability_digest AS BLOB))<=256 THEN capability_digest ELSE '' END FROM product_card_capabilities WHERE project_id=?1 AND card_id=?2 ORDER BY capability_id LIMIT 101")?
        .query_map(params![project,card], |row| Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let approvals = conn.prepare_cached("SELECT CASE WHEN length(CAST(id AS BLOB))<=256 THEN id ELSE '' END,CASE WHEN length(CAST(json_array(gate,status,revision,artifact_digest,spec_digest,plan_digest,tasks_digest,product_snapshot_digest,metadata_json) AS BLOB))<=131072 THEN json_array(gate,status,revision,artifact_digest,spec_digest,plan_digest,tasks_digest,product_snapshot_digest,metadata_json) END FROM workflow_board_approvals WHERE card_id=?1 AND gate IN ('plan','delivery') AND status='valid' ORDER BY id LIMIT 33")?
        .query_map([card], |row| Ok((row.get::<_,String>(0)?,row.get::<_,Option<String>>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if plan.is_none()
        || links.len() > MAX_LINKS
        || approvals.len() > MAX_APPROVALS
        || approvals
            .iter()
            .any(|(id, value)| id.is_empty() || value.is_none())
        || links.windows(2).any(|pair| pair[0].0 == pair[1].0)
        || links.iter().any(|(id, value)| {
            id.is_empty() || id.len() > 256 || value.is_empty() || value.len() > 256
        })
        || card.is_empty()
        || card.len() > 256
        || plan_digest
            .as_ref()
            .is_some_and(|value| value.is_empty() || value.len() > 256)
    {
        return Ok(None);
    }
    let subject_digest = digest(&(
        "productDesignAffectedWork/v1",
        card,
        required,
        &plan_digest,
        plan,
        &links,
        &approvals,
    ))?;
    Ok(Some(ProductDesignAffectedWork {
        card_id: card.into(),
        system_design_required: required,
        capability_ids: links.into_iter().map(|(id, _)| id).collect(),
        plan_digest,
        approval_ids: approvals.into_iter().map(|(id, _)| id).collect(),
        subject_digest,
    }))
}

pub(super) fn require_complete(conn: &Connection, project: &str, design: &str) -> Result<String> {
    let impact = capture(conn, project, design)?;
    impact.digest.ok_or_else(|| {
        invalid(
            impact
                .diagnostic
                .as_deref()
                .unwrap_or("Design impact is unavailable"),
        )
    })
}

pub(super) fn require_review_current(
    conn: &Connection,
    project: &str,
    design: &str,
    review: &ProductDesignReview,
) -> Result<()> {
    let current = require_complete(conn, project, design)?;
    if review.downstream_impact_digest.as_ref() != Some(&current) {
        return Err(invalid(
            "downstream Design impact changed or was not bound; record a fresh scoped review",
        ));
    }
    Ok(())
}

pub(super) fn require_inspected(
    conn: &Connection,
    project: &str,
    design: &str,
    expected: Option<&str>,
) -> Result<String> {
    let impact = capture(conn, project, design)?;
    let current = impact
        .digest
        .ok_or_else(|| invalid("complete downstream Design impact is required before review"))?;
    if expected.is_some_and(|expected| expected != current)
        || (expected.is_none() && !impact.affected_work.is_empty())
    {
        return Err(invalid(
            "downstream Design impact changed or was not inspected; refresh its preview before recording review",
        ));
    }
    Ok(current)
}
