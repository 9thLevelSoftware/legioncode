use std::collections::BTreeSet;

use legion_contracts::workflow_board::product::ProductTargetContent;
use rusqlite::{Connection, params};
use serde::Serialize;

use crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256;

use super::{ProductTargetCommand, ProductTargetError, Result, invalid_transition, require_text};

pub(super) fn canonical_digest(value: &impl Serialize) -> Result<String> {
    Ok(compute_prefixed_sha256(&serde_json::to_vec(value)?))
}

fn member(kind: &'static str, member_id: &str, content: &impl Serialize) -> Result<PreparedMember> {
    require_text("member ID", member_id)?;
    let content_json = serde_json::to_string(content)?;
    let digest = compute_prefixed_sha256(content_json.as_bytes());
    Ok(PreparedMember {
        kind,
        member_id: member_id.to_owned(),
        digest,
        content_json,
    })
}

pub(super) fn store_draft(
    conn: &Connection,
    command: &ProductTargetCommand,
    parent_baseline_id: Option<&str>,
    target: &ProductTargetContent,
    now_iso: &str,
) -> Result<String> {
    let manifest = prepare_manifest(parent_baseline_id, target)?;
    super::decision_links::validate_draft(conn, &command.project_id, target)?;
    let draft_id = format!("intent:{}", command.command_id);
    store_manifest(
        conn,
        &command.project_id,
        &draft_id,
        parent_baseline_id,
        &command.actor_id,
        now_iso,
        manifest,
    )?;
    Ok(draft_id)
}

pub(super) const MANIFEST_SCHEMA_VERSION: i64 = 1;

pub(super) struct PreparedManifest {
    pub(super) digest: String,
    pub(super) header_json: String,
    pub(super) members: Vec<PreparedMember>,
    edges: Vec<(&'static str, String, String)>,
}

#[derive(Serialize)]
pub(super) struct PreparedMember {
    pub(super) kind: &'static str,
    pub(super) member_id: String,
    pub(super) digest: String,
    #[serde(skip)]
    pub(super) content_json: String,
}

pub(super) fn prepare_manifest(
    parent_baseline_id: Option<&str>,
    target: &ProductTargetContent,
) -> Result<PreparedManifest> {
    let mut header = target.clone();
    let capabilities = std::mem::take(&mut header.capabilities);
    let mut journeys = std::mem::take(&mut header.journeys);
    let mut requirements = std::mem::take(&mut header.requirements);
    let mut milestones = std::mem::take(&mut header.milestones);
    let capability_ids: BTreeSet<_> = capabilities
        .iter()
        .map(|capability| capability.id.as_str())
        .collect();
    let mut members = Vec::new();
    for capability in &capabilities {
        members.push(member("capability", &capability.id, capability)?);
    }
    for journey in &mut journeys {
        normalize_capability_ids(&capability_ids, &mut journey.capability_ids)?;
        members.push(member("journey", &journey.id, journey)?);
    }
    for requirement in &mut requirements {
        require_capability(&capability_ids, &requirement.capability_id)?;
        super::decision_links::normalize(&mut requirement.decision_links)?;
        members.push(member("requirement", &requirement.id, requirement)?);
    }
    for milestone in &mut milestones {
        normalize_capability_ids(&capability_ids, &mut milestone.capability_ids)?;
        members.push(member("milestone", &milestone.id, milestone)?);
    }
    // Member collections are sets by kind and stable ID. Narrative lists stay in author order.
    members.sort_unstable_by(|a, b| (a.kind, &a.member_id).cmp(&(b.kind, &b.member_id)));
    if let Some(duplicate) = members
        .windows(2)
        .find(|pair| (pair[0].kind, &pair[0].member_id) == (pair[1].kind, &pair[1].member_id))
    {
        return Err(ProductTargetError::InvalidInput(format!(
            "duplicate {} ID {}",
            duplicate[0].kind, duplicate[0].member_id,
        )));
    }
    let digest = canonical_digest(&(
        MANIFEST_SCHEMA_VERSION,
        parent_baseline_id,
        &header,
        &members,
    ))?;
    let header_json = serde_json::to_string(&header)?;
    let journey_edges = journeys.iter().flat_map(|journey| {
        journey
            .capability_ids
            .iter()
            .map(|id| ("journey", journey.id.clone(), id.clone()))
    });
    let requirement_edges = requirements
        .into_iter()
        .map(|item| ("requirement", item.id, item.capability_id));
    let milestone_edges = milestones.iter().flat_map(|milestone| {
        milestone
            .capability_ids
            .iter()
            .map(|id| ("milestone", milestone.id.clone(), id.clone()))
    });
    let edges = journey_edges
        .chain(requirement_edges)
        .chain(milestone_edges)
        .collect();
    Ok(PreparedManifest {
        digest,
        header_json,
        members,
        edges,
    })
}

pub(super) fn store_manifest(
    conn: &Connection,
    project_id: &str,
    baseline_id: &str,
    parent_baseline_id: Option<&str>,
    actor_id: &str,
    now_iso: &str,
    manifest: PreparedManifest,
) -> Result<()> {
    conn.execute(
        "INSERT INTO product_intent_baselines
         (project_id, baseline_id, parent_baseline_id, schema_version, target_json,
          digest, created_by, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            project_id,
            baseline_id,
            parent_baseline_id,
            MANIFEST_SCHEMA_VERSION,
            manifest.header_json,
            manifest.digest,
            actor_id,
            now_iso
        ],
    )?;
    for member in manifest.members {
        conn.execute(
            "INSERT INTO product_member_versions
             (project_id, kind, member_id, digest, content_json, created_by, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (project_id, kind, member_id, digest) DO NOTHING",
            params![
                project_id,
                member.kind,
                member.member_id,
                member.digest,
                member.content_json,
                actor_id,
                now_iso
            ],
        )?;
        conn.execute(
            "INSERT INTO product_baseline_members (project_id, baseline_id, kind, member_id, digest)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![project_id, baseline_id, member.kind, member.member_id, member.digest],
        )?;
    }
    for (kind, member_id, capability_id) in manifest.edges {
        conn.execute(
            "INSERT INTO product_baseline_capability_references
             (project_id, baseline_id, member_kind, member_id, capability_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![project_id, baseline_id, kind, member_id, capability_id],
        )?;
    }
    Ok(())
}

fn require_capability(ids: &BTreeSet<&str>, id: &str) -> Result<()> {
    if !ids.contains(id) {
        return Err(ProductTargetError::InvalidInput(format!(
            "capability {id} is outside this target"
        )));
    }
    Ok(())
}

fn normalize_capability_ids(known: &BTreeSet<&str>, ids: &mut Vec<String>) -> Result<()> {
    for id in ids.iter() {
        require_capability(known, id)?;
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(())
}

pub(super) fn submit_draft(
    conn: &Connection,
    command: &ProductTargetCommand,
    baseline_id: &str,
    now_iso: &str,
) -> Result<()> {
    let target = load_target(conn, &command.project_id, baseline_id)?;
    validate_submission(&target)?;
    super::review::validate_scope_consistency(&target)?;
    super::decision_links::validate_local_proposal(
        conn,
        &command.project_id,
        baseline_id,
        &target,
    )?;
    let impact_digest = command
        .expected_baseline_id
        .as_deref()
        .map(|parent| super::review::capture_impact(conn, &command.project_id, parent))
        .transpose()?;
    let inserted = conn.execute(
        "INSERT INTO product_baseline_submissions
         (project_id, baseline_id, actor_id, session_id, command_id, submitted_at, impact_digest)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (project_id, baseline_id) DO NOTHING",
        params![
            command.project_id,
            baseline_id,
            command.actor_id,
            command.session_id,
            command.command_id,
            now_iso,
            impact_digest
        ],
    )?;
    if inserted == 0 {
        return Err(invalid_transition(
            "the current proposal is already in review",
        ));
    }
    crate::workflow_board_repo::product_decision_dependencies::freeze_submission(
        conn,
        &command.project_id,
        baseline_id,
    )
    .map_err(super::requirement_source_error)?;
    Ok(())
}

pub(super) fn validate_submission(target: &ProductTargetContent) -> Result<()> {
    require_text("product title", &target.title)?;
    require_text("product purpose", &target.purpose)?;
    if target.capabilities.is_empty() || target.finish_conditions.is_empty() {
        return Err(ProductTargetError::InvalidInput(
            "submission requires capabilities and finish conditions".to_owned(),
        ));
    }
    for capability in &target.capabilities {
        require_text("capability title", &capability.title)?;
        require_text("capability outcome", &capability.outcome)?;
    }
    for requirement in &target.requirements {
        require_text("requirement statement", &requirement.statement)?;
        require_text(
            "requirement expected observation",
            &requirement.expected_observation,
        )?;
    }
    for milestone in &target.milestones {
        require_text("milestone title", &milestone.title)?;
        if milestone.capability_ids.is_empty() {
            return Err(ProductTargetError::InvalidInput(format!(
                "milestone {} requires at least one capability",
                milestone.id
            )));
        }
    }
    for condition in &target.finish_conditions {
        require_text("finish condition", condition)?;
    }
    Ok(())
}

pub(super) fn load_target(
    conn: &Connection,
    project_id: &str,
    baseline_id: &str,
) -> Result<ProductTargetContent> {
    let header: String = conn.query_row(
        "SELECT target_json FROM product_intent_baselines WHERE project_id = ?1 AND baseline_id = ?2",
        params![project_id, baseline_id],
        |row| row.get(0),
    )?;
    let mut target: ProductTargetContent = serde_json::from_str(&header)?;
    let mut stmt = conn.prepare_cached(
        "SELECT m.kind, v.content_json FROM product_baseline_members m
         JOIN product_member_versions v USING (project_id, kind, member_id, digest)
         WHERE m.project_id = ?1 AND m.baseline_id = ?2 ORDER BY m.kind, m.member_id",
    )?;
    let mut rows = stmt.query(params![project_id, baseline_id])?;
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let content: String = row.get(1)?;
        append_member(&mut target, &kind, &content)?;
    }
    Ok(target)
}

pub(super) fn append_member(
    target: &mut ProductTargetContent,
    kind: &str,
    content: &str,
) -> Result<()> {
    match kind {
        "capability" => target.capabilities.push(serde_json::from_str(content)?),
        "journey" => target.journeys.push(serde_json::from_str(content)?),
        "milestone" => target.milestones.push(serde_json::from_str(content)?),
        "requirement" => target.requirements.push(serde_json::from_str(content)?),
        _ => {
            return Err(ProductTargetError::InvalidInput(format!(
                "unknown member kind {kind}"
            )));
        }
    }
    Ok(())
}
