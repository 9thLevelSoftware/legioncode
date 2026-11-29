use super::{
    History, MAX_BYTES, MAX_RECORDS, Record, Result, Scope, ScopeKey, Status, canonical_digest,
    identity, invalid, scoped, validate, validate_record,
};
use legion_contracts::workflow_board::{
    WorkflowDecisionRevisionReceipt as Receipt, WorkflowDecisionRevisionStatus as LiveStatus,
};
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, BTreeSet};
const MAX_SCAN: usize = 512;
const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_NATIVE_ROW: i64 = 256 * 1024;

type Key = (String, String);
struct Capture {
    records: BTreeMap<Key, Record>,
    omitted: u64,
    bytes: usize,
    scanned: usize,
    input_bytes: usize,
}

pub(in crate::product_target_repo::portability::decision_provenance) fn export(
    conn: &Connection,
    project: &str,
    scopes: &BTreeMap<ScopeKey, Scope>,
    previous: Option<&History>,
) -> Result<Option<History>> {
    if let Some(previous) = previous {
        validate(previous, scopes)?;
    }
    let mut capture = Capture {
        records: BTreeMap::new(),
        omitted: previous.map_or(0, |value| value.omitted_record_count),
        bytes: 0,
        scanned: 0,
        input_bytes: 0,
    };
    if let Some(previous) = previous {
        for record in &previous.records {
            capture.bytes += serde_json::to_vec(record)?.len() + 1;
            capture.records.insert(
                (record.source_project_id.clone(), record.proposal_id.clone()),
                record.clone(),
            );
        }
    }
    let sources: BTreeSet<_> = scopes
        .values()
        .filter(|scope| scope.local)
        .map(|scope| (scope.key.4.clone(), scope.key.5.clone()))
        .collect();
    for (card, decision) in sources {
        capture_source(conn, project, &card, &decision, scopes, &mut capture)?;
    }
    if capture.records.is_empty() && capture.omitted == 0 {
        return Ok(None);
    }
    let history = History {
        schema_version: 1,
        record_count: capture.records.len() as u64,
        records_truncated: false,
        omitted_record_count: capture.omitted,
        records: capture.records.into_values().collect(),
    };
    validate(&history, scopes)?;
    Ok(Some(history))
}

fn capture_source(
    conn: &Connection,
    project: &str,
    card: &str,
    decision: &str,
    scopes: &BTreeMap<ScopeKey, Scope>,
    capture: &mut Capture,
) -> Result<()> {
    let total:u64=conn.query_row("SELECT COUNT(*) FROM workflow_board_decision_revision_proposals p JOIN workflow_board_decision_revision_settlements s USING(project_id,proposal_id) WHERE p.project_id=?1 AND p.card_id=?2 AND p.decision_id=?3",params![project,card,decision],|row|row.get(0))?;
    let remaining = MAX_SCAN.saturating_sub(capture.scanned);
    let mut statement=conn.prepare("SELECT CASE WHEN octet_length(p.proposal_id)<=128 THEN p.proposal_id END,octet_length(p.receipt_json),octet_length(s.receipt_json) FROM workflow_board_decision_revision_proposals p JOIN workflow_board_decision_revision_settlements s USING(project_id,proposal_id) WHERE p.project_id=?1 AND p.card_id=?2 AND p.decision_id=?3 ORDER BY p.rowid LIMIT ?4")?;
    let metadata = statement
        .query_map(params![project, card, decision, remaining], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    capture.omitted = capture
        .omitted
        .checked_add(total.saturating_sub(metadata.len() as u64))
        .ok_or_else(|| invalid("settled history omission count overflow"))?;
    capture.scanned += metadata.len();
    for (id, proposal_bytes, settlement_bytes) in metadata {
        let id = id.ok_or_else(|| invalid("invalid native settled proposal identity"))?;
        if !(1..=MAX_NATIVE_ROW).contains(&proposal_bytes)
            || !(1..=MAX_NATIVE_ROW).contains(&settlement_bytes)
        {
            return Err(invalid(
                "native settled decision receipt exceeds its supported bound",
            ));
        }
        let bytes = usize::try_from(proposal_bytes + settlement_bytes)
            .map_err(|_| invalid("native settled receipt size overflow"))?;
        if capture.input_bytes.saturating_add(bytes) > MAX_INPUT_BYTES {
            capture.omitted += 1;
            continue;
        }
        capture.input_bytes += bytes;
        let (proposal,settlement):(String,String)=conn.query_row("SELECT p.receipt_json,s.receipt_json FROM workflow_board_decision_revision_proposals p JOIN workflow_board_decision_revision_settlements s USING(project_id,proposal_id) WHERE p.project_id=?1 AND p.card_id=?2 AND p.decision_id=?3 AND p.proposal_id=?4",params![project,card,decision,id],|row|Ok((row.get(0)?,row.get(1)?)))?;
        let record = from_native(&proposal, &settlement, project, card, decision, &id)?;
        if !scoped(scopes, &record, true) {
            return Err(invalid(
                "native settled receipt is not bound to a local portable Product decision",
            ));
        }
        retain(capture, record)?;
    }
    Ok(())
}

fn retain(capture: &mut Capture, record: Record) -> Result<()> {
    let key = (record.source_project_id.clone(), record.proposal_id.clone());
    if let Some(previous) = capture.records.get(&key) {
        return if previous == &record {
            Ok(())
        } else {
            Err(invalid("settled decision history identity collision"))
        };
    }
    let bytes = serde_json::to_vec(&record)?.len() + 1;
    if capture.records.len() >= MAX_RECORDS
        || capture.bytes.saturating_add(bytes) > MAX_BYTES - 1024
    {
        capture.omitted += 1;
    } else {
        capture.bytes += bytes;
        capture.records.insert(key, record);
    }
    Ok(())
}

fn from_native(
    proposal: &str,
    settlement: &str,
    project: &str,
    card: &str,
    decision: &str,
    id: &str,
) -> Result<Record> {
    let original: Receipt = serde_json::from_str(proposal)?;
    let receipt: Receipt = serde_json::from_str(settlement)?;
    let mut unsigned = original.subject.clone();
    unsigned.proposal_digest.clear();
    if original.status != LiveStatus::Pending
        || original.settled_by.is_some()
        || original.settled_at.is_some()
        || original.accepted_revision.is_some()
        || original.subject.schema_version != 1
        || original.subject.proposal_digest != canonical_digest(&unsigned)?
        || receipt.subject != original.subject
        || receipt.proposal_id != original.proposal_id
        || receipt.proposed_by != original.proposed_by
        || receipt.proposed_at != original.proposed_at
        || receipt.proposal_id != id
        || receipt.subject.project_id != project
        || receipt.subject.card_id != card
        || receipt.subject.decision_id != decision
    {
        return Err(invalid(
            "native settled decision custody differs from its immutable proposal",
        ));
    }
    let status = match receipt.status {
        LiveStatus::Accepted => Status::Accepted,
        LiveStatus::Withdrawn => Status::Withdrawn,
        LiveStatus::Pending => {
            return Err(invalid("pending decision revision is not settled history"));
        }
    };
    let subject = &receipt.subject;
    let mut record = Record {
        source_project_id: subject.project_id.clone(),
        baseline_id: subject.accepted_baseline_id.clone(),
        baseline_digest: subject.accepted_baseline_digest.clone(),
        card_id: subject.card_id.clone(),
        decision_id: subject.decision_id.clone(),
        proposal_id: receipt.proposal_id.clone(),
        source_revision: subject.expected_revision,
        status,
        previous_answer_digest: super::super::compute_prefixed_sha256(
            subject.previous_answer.as_bytes(),
        ),
        proposed_answer_digest: super::super::compute_prefixed_sha256(
            subject.proposed_answer.as_bytes(),
        ),
        reason_digest: super::super::compute_prefixed_sha256(subject.reason.as_bytes()),
        source_binding_digest: subject.source_binding_digest.clone(),
        impact_digest: subject.impact_digest.clone(),
        proposal_digest: subject.proposal_digest.clone(),
        proposed_by: receipt.proposed_by,
        proposed_at: receipt.proposed_at,
        settled_by: receipt
            .settled_by
            .ok_or_else(|| invalid("settled decision actor is unavailable"))?,
        settled_at: receipt
            .settled_at
            .ok_or_else(|| invalid("settled decision time is unavailable"))?,
        accepted_revision: receipt.accepted_revision,
        identity_digest: String::new(),
    };
    record.identity_digest = identity(&record)?;
    validate_record(&record)?;
    Ok(record)
}
