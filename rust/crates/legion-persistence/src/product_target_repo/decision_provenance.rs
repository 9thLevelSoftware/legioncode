#[path = "decision_settled_history.rs"]
mod settled;
use std::collections::{BTreeMap, BTreeSet};

use legion_contracts::workflow_board::product::{
    ProductDecisionProvenance, ProductDecisionProvenanceRecord, ProductRequirementDecisionLink,
    ProductTargetContent,
};
use legion_contracts::workflow_board::release::ProductRequirementDecisionStatus;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{PortableBaseline, PortableIntent, Result, append_member, canonical_digest, invalid};
use crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256;

const MAX_RECORDS: usize = 2048;
const MAX_BYTES: usize = 512 * 1024;
const OMITTED: [&str; 4] = ["decisionText", "chat", "credentials", "liveAuthority"];
type ScopeKey = (String, String, String, String, String, String);

struct Scope {
    key: ScopeKey,
    current_local: bool,
    local: bool,
}

fn record_key(record: &ProductDecisionProvenanceRecord) -> ScopeKey {
    (
        record.source_project_id.clone(),
        record.baseline_id.clone(),
        record.baseline_digest.clone(),
        record.requirement_id.clone(),
        record.card_id.clone(),
        record.decision_id.clone(),
    )
}

fn scopes(
    intent: &PortableIntent,
    project: &str,
    conn: Option<&Connection>,
) -> Result<BTreeMap<ScopeKey, Scope>> {
    let mut scopes = BTreeMap::new();
    for baseline in intent.accepted_history.iter().chain(intent.draft.iter()) {
        let mut target: ProductTargetContent = serde_json::from_str(&baseline.header_json)?;
        for member in &baseline.members {
            append_member(&mut target, &member.kind, &member.content_json)?;
        }
        let current = intent.accepted_baseline_id.as_deref() == Some(&baseline.baseline_id)
            || intent
                .draft
                .as_ref()
                .is_some_and(|draft| draft.baseline_id == baseline.baseline_id);
        let local = if let Some(conn) = conn {
            baseline.source_project_id == project
                && !super::super::decision_links::is_portable_restore(
                    conn,
                    project,
                    &baseline.baseline_id,
                )?
        } else {
            false
        };
        add_baseline_scopes(&mut scopes, baseline, target, current && local, local);
    }
    Ok(scopes)
}

fn add_baseline_scopes(
    scopes: &mut BTreeMap<ScopeKey, Scope>,
    baseline: &PortableBaseline,
    target: ProductTargetContent,
    current_local: bool,
    local: bool,
) {
    for requirement in target.requirements {
        for link in requirement.decision_links {
            let key = (
                baseline.source_project_id.clone(),
                baseline.baseline_id.clone(),
                baseline.digest.clone(),
                requirement.id.clone(),
                link.card_id,
                link.decision_id,
            );
            scopes.insert(
                key.clone(),
                Scope {
                    key,
                    current_local,
                    local,
                },
            );
        }
    }
}

pub(super) fn export(
    conn: &Connection,
    project: &str,
    intent: &PortableIntent,
) -> Result<Option<ProductDecisionProvenance>> {
    let scopes = scopes(intent, project, Some(conn))?;
    if scopes.is_empty() {
        return Ok(None);
    }
    let archive = read_archive(conn, project)?;
    let settled_revisions = settled::export(
        conn,
        project,
        &scopes,
        archive
            .as_ref()
            .and_then(|archive| archive.settled_revisions.as_ref()),
    )?;
    let mut bytes = settled_revisions
        .as_ref()
        .map(serde_json::to_vec)
        .transpose()?
        .map_or(0, |bytes| bytes.len());
    let mut records = BTreeMap::new();
    if let Some(archive) = archive {
        for record in archive.records {
            let key = record_key(&record);
            if scopes.contains_key(&key) {
                retain(&mut records, &mut bytes, record)?;
            }
        }
    }
    for scope in scopes.values().filter(|scope| scope.current_local) {
        if records.len() >= MAX_RECORDS || bytes >= MAX_BYTES - 4096 {
            break;
        }
        if !records.contains_key(&scope.key)
            && let Some(record) = capture_record(conn, project, scope)?
        {
            retain(&mut records, &mut bytes, record)?;
        }
    }
    let omitted_link_count = u64::try_from(scopes.len().saturating_sub(records.len()))
        .map_err(|error| invalid(&error.to_string()))?;
    Ok(Some(ProductDecisionProvenance {
        settled_revisions,
        historical_only: true,
        observation_boundary: "exportSnapshot".into(),
        record_count: u64::try_from(records.len()).map_err(|error| invalid(&error.to_string()))?,
        records_truncated: false,
        truncated: omitted_link_count > 0,
        omitted_link_count,
        omitted: OMITTED.map(str::to_owned).to_vec(),
        records: records.into_values().collect(),
    }))
}

fn retain(
    records: &mut BTreeMap<ScopeKey, ProductDecisionProvenanceRecord>,
    bytes: &mut usize,
    record: ProductDecisionProvenanceRecord,
) -> Result<()> {
    let size = serde_json::to_vec(&record)?.len() + 1;
    if records.len() < MAX_RECORDS && bytes.saturating_add(size) <= MAX_BYTES - 2048 {
        *bytes += size;
        records.insert(record_key(&record), record);
    }
    Ok(())
}

struct DecisionContents {
    revision: i64,
    prompt: String,
    answer: Option<String>,
    rationale: Option<String>,
    updated_at: String,
    last_action: Option<String>,
    round_index: Option<i64>,
}

fn capture_record(
    conn: &Connection,
    project: &str,
    scope: &Scope,
) -> Result<Option<ProductDecisionProvenanceRecord>> {
    let (source_project_id, baseline_id, baseline_digest, requirement_id, card_id, decision_id) =
        scope.key.clone();
    let status = super::super::decision_links::read_status(
        conn,
        project,
        &ProductRequirementDecisionLink {
            card_id: card_id.clone(),
            decision_id: decision_id.clone(),
        },
    )?;
    let contents=conn.query_row("SELECT c.revision,d.prompt,d.answer,d.rationale,d.updated_at,d.last_action,d.round_index FROM workflow_board_decisions d JOIN workflow_board_cards c USING(card_id) WHERE c.project_id=?1 AND d.card_id=?2 AND d.decision_id=?3 AND length(CAST(d.prompt AS BLOB))<=131072 AND coalesce(length(CAST(d.answer AS BLOB)),0)<=131072 AND coalesce(length(CAST(d.rationale AS BLOB)),0)<=131072 AND length(d.updated_at)<=128",params![project,card_id,decision_id],|row|Ok(DecisionContents {revision:row.get(0)?,prompt:row.get(1)?,answer:row.get(2)?,rationale:row.get(3)?,updated_at:row.get(4)?,last_action:row.get(5)?,round_index:row.get(6)?})).optional()?;
    if status.is_some() && contents.is_none() {
        return Ok(None);
    }
    let mut record = ProductDecisionProvenanceRecord {
        source_project_id,
        baseline_id,
        baseline_digest,
        requirement_id,
        card_id,
        decision_id,
        status: status.unwrap_or(ProductRequirementDecisionStatus::Unavailable),
        card_revision: None,
        decision_updated_at: None,
        round_index: None,
        last_action: None,
        prompt_digest: None,
        answer_digest: None,
        rationale_digest: None,
        selection_digest: None,
    };
    if let Some(contents) = contents {
        record.card_revision = u64::try_from(contents.revision).ok();
        record.prompt_digest = Some(compute_prefixed_sha256(contents.prompt.as_bytes()));
        record.answer_digest = contents
            .answer
            .as_deref()
            .map(str::as_bytes)
            .map(compute_prefixed_sha256);
        record.rationale_digest = contents
            .rationale
            .as_deref()
            .map(str::as_bytes)
            .map(compute_prefixed_sha256);
        record.decision_updated_at = Some(contents.updated_at);
        record.last_action = contents.last_action;
        record.round_index = contents.round_index;
        record.selection_digest = Some(selection_digest(&record)?);
    }
    Ok(Some(record))
}

fn selection_digest(record: &ProductDecisionProvenanceRecord) -> Result<String> {
    canonical_digest(&(
        record.status,
        record.round_index,
        &record.last_action,
        &record.answer_digest,
        &record.rationale_digest,
    ))
}

pub(super) fn validate(
    intent: &PortableIntent,
    manifest: &ProductDecisionProvenance,
) -> Result<()> {
    if !manifest.historical_only
        || manifest.observation_boundary != "exportSnapshot"
        || manifest.records_truncated
        || manifest.record_count
            != u64::try_from(manifest.records.len()).map_err(|error| invalid(&error.to_string()))?
        || manifest.omitted != OMITTED.map(str::to_owned)
        || manifest.records.len() > MAX_RECORDS
        || serde_json::to_vec(manifest)?.len() > MAX_BYTES
    {
        return Err(invalid(
            "invalid passive decision provenance scope or bound",
        ));
    }
    let record_bytes = manifest.records.iter().try_fold(0_usize, |bytes, record| {
        serde_json::to_vec(record).map(|record| bytes.saturating_add(record.len() + 1))
    })?;
    if record_bytes > MAX_BYTES - 2048 {
        return Err(invalid(
            "decision provenance records exceed the portable capture bound",
        ));
    }
    let scopes = scopes(intent, "", None)?;
    if let Some(history) = &manifest.settled_revisions {
        settled::validate(history, &scopes)?;
    }
    let mut seen = BTreeSet::new();
    for record in &manifest.records {
        let key = record_key(record);
        if !scopes.contains_key(&key) || !seen.insert(key) {
            return Err(invalid(
                "decision provenance has an unbound or duplicate source link",
            ));
        }
        validate_record(record)?;
    }
    let omitted = u64::try_from(scopes.len().saturating_sub(seen.len()))
        .map_err(|error| invalid(&error.to_string()))?;
    if manifest.omitted_link_count != omitted || manifest.truncated != (omitted > 0) {
        return Err(invalid(
            "decision provenance omission boundary does not match manifest links",
        ));
    }
    Ok(())
}

fn validate_record(record: &ProductDecisionProvenanceRecord) -> Result<()> {
    if record.card_revision == Some(0)
        || record
            .decision_updated_at
            .as_ref()
            .is_some_and(|time| time.trim().is_empty() || time.len() > 128)
        || record.round_index.is_some_and(|round| round < 1)
        || record.last_action.as_deref().is_some_and(|action| {
            !matches!(
                action,
                "explain" | "recommend" | "edit" | "unsure" | "pause" | "resume"
            )
        })
    {
        return Err(invalid("invalid decision provenance recorded identity"));
    }
    for digest in [&record.baseline_digest]
        .into_iter()
        .chain(record.prompt_digest.iter())
        .chain(record.answer_digest.iter())
        .chain(record.rationale_digest.iter())
        .chain(record.selection_digest.iter())
    {
        if !digest
            .strip_prefix("sha256:")
            .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            return Err(invalid("invalid decision provenance content commitment"));
        }
    }
    if record.prompt_digest.is_some() {
        if record.card_revision.is_none()
            || record.decision_updated_at.is_none()
            || record.selection_digest.as_deref() != Some(selection_digest(record)?.as_str())
        {
            return Err(invalid(
                "incomplete decision provenance content commitments",
            ));
        }
    } else if record.status != ProductRequirementDecisionStatus::Unavailable
        || record.card_revision.is_some()
        || record.decision_updated_at.is_some()
        || record.round_index.is_some()
        || record.last_action.is_some()
        || record.answer_digest.is_some()
        || record.rationale_digest.is_some()
        || record.selection_digest.is_some()
    {
        return Err(invalid(
            "unavailable decision provenance has unbound metadata",
        ));
    }
    Ok(())
}

pub(super) fn read_archive(
    conn: &Connection,
    project: &str,
) -> Result<Option<ProductDecisionProvenance>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT manifest_json FROM product_decision_provenance_archives WHERE project_id=?1",
            [project],
            |row| row.get(0),
        )
        .optional()?;
    json.as_deref()
        .map(|json| {
            if json.len() > MAX_BYTES {
                return Err(invalid("decision provenance archive exceeds its bound"));
            }
            serde_json::from_str(json).map_err(Into::into)
        })
        .transpose()
}

pub(super) fn restore(
    conn: &Connection,
    project: &str,
    manifest: &ProductDecisionProvenance,
) -> Result<()> {
    conn.execute(
        "INSERT INTO product_decision_provenance_archives(project_id,manifest_json) VALUES(?1,?2)",
        params![project, serde_json::to_string(manifest)?],
    )?;
    Ok(())
}

pub(in crate::product_target_repo) fn read_preview(
    conn: &Connection,
    project: &str,
) -> Result<Option<ProductDecisionProvenance>> {
    let Some(mut archive) = read_archive(conn, project)? else {
        return Ok(None);
    };
    archive.records.truncate(32);
    if let Some(history) = &mut archive.settled_revisions {
        history.records.truncate(32);
    }
    while serde_json::to_vec(&archive)?.len() > 32 * 1024 {
        if let Some(history) = &mut archive.settled_revisions
            && !history.records.is_empty()
        {
            history.records.pop();
            continue;
        }
        if archive.records.pop().is_none() {
            return Err(invalid(
                "decision provenance preview exceeds its header bound",
            ));
        }
    }
    archive.records_truncated = (archive.records.len() as u64) < archive.record_count;
    if let Some(history) = &mut archive.settled_revisions {
        history.records_truncated = (history.records.len() as u64) < history.record_count;
    }
    Ok(Some(archive))
}
