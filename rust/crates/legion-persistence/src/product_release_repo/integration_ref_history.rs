use super::integration_ref_journal as journal;
use super::{Result, digest, invalid};
use legion_contracts::workflow_board::{
    ProductIntegrationRefHistoricalReceipt as Record,
    ProductIntegrationRefHistoricalReconciliation as Fact, ProductIntegrationRefHistory as History,
    ProductIntegrationRefPhase as Phase, ProductIntegrationRefReceipt as Receipt,
};
use rusqlite::Connection;
use std::collections::BTreeSet;
const OMITTED: [&str; 6] = [
    "canonicalRepositoryPaths",
    "sessions",
    "privateOwnerTokens",
    "credentials",
    "rawNotes",
    "liveRefWriteAuthority",
];
const LIMIT: usize = 64;
fn commitment(history: &History) -> Result<String> {
    let mut copy = history.clone();
    copy.digest.clear();
    digest(&copy)
}
fn safe(project: &str, receipt: &Receipt) -> Record {
    Record {
        source_project_id: project.into(),
        claim_id: receipt.claim_id.clone(),
        receipt_digest: receipt.receipt_digest.clone(),
        subject: receipt.subject.clone(),
        phase: receipt.phase,
        observed_commit: receipt.observed_commit.clone(),
        claimed_at: receipt.claimed_at.clone(),
        settled_at: receipt.settled_at.clone(),
        note_digest: receipt
            .note
            .as_ref()
            .map(|note| super::compute_prefixed_sha256(note.as_bytes())),
    }
}
fn insert_record(history: &mut History, record: Record) -> Result<()> {
    if let Some(prior) = history.receipts.iter().find(|r| {
        r.source_project_id == record.source_project_id
            && r.claim_id == record.claim_id
            && r.receipt_digest == record.receipt_digest
    }) {
        if prior != &record {
            return Err(invalid("Integration historical receipt identity conflicts"));
        }
    } else {
        history.receipts.push(record);
    }
    Ok(())
}
pub(crate) fn append(
    conn: &Connection,
    project: &str,
    history: &mut Option<History>,
) -> Result<()> {
    let mut statement=conn.prepare_cached("SELECT claim_id FROM product_integration_ref_journal WHERE project_id=?1 AND phase!='claimed' ORDER BY rowid LIMIT 65")?;
    let ids = statement
        .query_map([project], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if ids.is_empty() {
        return Ok(());
    }
    if ids.len() > LIMIT {
        return Err(invalid("Integration history exceeds its record bound"));
    }
    let archive = history.get_or_insert_with(|| History {
        schema_version: "legioncode-integration-ref-history/v1".into(),
        historical_only: true,
        observation_boundary: "exportSnapshot".into(),
        restored_authority: "none".into(),
        omitted: OMITTED.map(str::to_owned).to_vec(),
        receipts: vec![],
        reconciliations: vec![],
        digest: String::new(),
    });
    for id in ids {
        let receipt = journal::get_for_project(conn, project, &id)?
            .ok_or_else(|| invalid("Integration receipt disappeared"))?;
        insert_record(archive, safe(project, &receipt))?;
        if receipt.phase == Phase::Reconciled {
            append_fact(conn, project, archive, &receipt)?;
        }
    }
    archive.receipts.sort_by(|a, b| {
        (&a.source_project_id, &a.claim_id, &a.receipt_digest).cmp(&(
            &b.source_project_id,
            &b.claim_id,
            &b.receipt_digest,
        ))
    });
    archive.reconciliations.sort_by(|a, b| {
        (&a.source_project_id, &a.claim_id, &a.reconciliation_digest).cmp(&(
            &b.source_project_id,
            &b.claim_id,
            &b.reconciliation_digest,
        ))
    });
    archive.digest = commitment(archive)?;
    validate(conn, project, archive)
}
fn append_fact(
    conn: &Connection,
    project: &str,
    history: &mut History,
    current: &Receipt,
) -> Result<()> {
    let (prior,raw):(String,String)=conn.query_row("SELECT prior_receipt_json,record_json FROM product_integration_ref_reconciliations WHERE claim_id=?1 AND length(CAST(prior_receipt_json AS BLOB))<=32768 AND length(CAST(record_json AS BLOB))<=32768",[&current.claim_id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let prior: Receipt = serde_json::from_str(&prior)?;
    let mut unsigned = prior.clone();
    unsigned.receipt_digest.clear();
    if digest(&unsigned)? != prior.receipt_digest {
        return Err(invalid("Original reconciliation receipt digest changed"));
    }
    let value: serde_json::Value = serde_json::from_str(&raw)?;
    let field = |name: &str| {
        value[name]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| invalid("Integration reconciliation history is malformed"))
    };
    if prior.claim_id != current.claim_id
        || prior.subject != current.subject
        || value["projectId"] != project
        || value["priorReceiptDigest"] != prior.receipt_digest
        || value["receiptDigest"] != current.receipt_digest
    {
        return Err(invalid("Integration reconciliation provenance changed"));
    }
    insert_record(history, safe(project, &prior))?;
    let fact = Fact {
        source_project_id: project.into(),
        claim_id: current.claim_id.clone(),
        reconciliation_digest: super::compute_prefixed_sha256(raw.as_bytes()),
        prior_receipt_digest: prior.receipt_digest,
        receipt_digest: current.receipt_digest.clone(),
        prior_phase: prior.phase,
        observed_commit: field("observedCommit")?,
        observed_by: field("observedBy")?,
        observed_at: field("observedAt")?,
        note_digest: super::compute_prefixed_sha256(field("note")?.as_bytes()),
    };
    if let Some(prior) = history
        .reconciliations
        .iter()
        .find(|r| r.source_project_id == fact.source_project_id && r.claim_id == fact.claim_id)
    {
        if prior != &fact {
            return Err(invalid("Integration reconciliation history conflicts"));
        }
    } else {
        history.reconciliations.push(fact);
    }
    Ok(())
}
pub(crate) fn validate(conn: &Connection, project: &str, history: &History) -> Result<()> {
    if history.schema_version != "legioncode-integration-ref-history/v1"
        || !history.historical_only
        || history.observation_boundary != "exportSnapshot"
        || history.restored_authority != "none"
        || history.omitted != OMITTED.map(str::to_owned)
        || history.receipts.is_empty()
        || history.receipts.len() > LIMIT
        || history.reconciliations.len() > LIMIT
        || serde_json::to_vec(history)?.len() > 256 * 1024
        || commitment(history)? != history.digest
    {
        return Err(invalid(
            "Integration history boundary, commitment or bounds are invalid",
        ));
    }
    let mut ids = BTreeSet::new();
    for row in &history.receipts {
        if !ids.insert((&row.source_project_id, &row.claim_id, &row.receipt_digest)) {
            return Err(invalid("Duplicate integration receipt history"));
        }
        validate_record(conn, project, row)?;
    }
    validate_facts(history)
}
fn sha(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|v| {
        v.len() == 64
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn validate_record(conn: &Connection, project: &str, row: &Record) -> Result<()> {
    for value in [&row.source_project_id, &row.claim_id, &row.claimed_at] {
        super::text(value)?;
    }
    let subject = &row.subject;
    if !sha(&row.receipt_digest)
        || row.note_digest.as_deref().is_some_and(|v| !sha(v))
        || [
            &subject.authority.candidate_digest,
            &subject.authority.baseline_digest,
            &subject.authority.evidence_digest,
            &subject.repository_digest,
            &subject.checkout_digest,
            &subject.source_digest,
            &subject.git_runner_digest,
        ]
        .iter()
        .any(|v| !sha(v))
        || !super::git_integration::exact_commit(&subject.desired_commit)
        || subject.target_ref
            != format!(
                "refs/legioncode/integration/{}",
                super::compute_prefixed_sha256(row.source_project_id.as_bytes())
                    .trim_start_matches("sha256:")
            )
        || row
            .observed_commit
            .as_deref()
            .is_some_and(|v| !super::git_integration::exact_commit(v))
        || matches!(row.phase, Phase::Advanced | Phase::Reconciled)
            && row.observed_commit.as_deref() != Some(subject.desired_commit.as_str())
    {
        return Err(invalid("Historical integration receipt scope is invalid"));
    }
    if super::get_accepted_product_baseline(conn, project, &subject.authority.baseline_id)?
        .is_none_or(|b| b.digest != subject.authority.baseline_digest)
    {
        return Err(invalid(
            "Historical integration receipt baseline is outside portable intent",
        ));
    }
    validate_outcome(row)?;
    Ok(())
}
fn validate_outcome(row: &Record) -> Result<()> {
    let desired = &row.subject.desired_commit;
    if row
        .subject
        .expected_old_commit
        .as_deref()
        .is_some_and(|v| !super::git_integration::exact_commit(v) || v.len() != desired.len())
        || row
            .observed_commit
            .as_deref()
            .is_some_and(|v| v.len() != desired.len())
        || (row.phase == Phase::Claimed
            && (row.observed_commit.is_some()
                || row.settled_at.is_some()
                || row.note_digest.is_some()))
        || (row.phase != Phase::Claimed
            && row
                .settled_at
                .as_deref()
                .is_none_or(|v| super::text(v).is_err()))
        || (row.phase == Phase::RefChanged && row.observed_commit.as_ref() == Some(desired))
    {
        return Err(invalid("Historical integration result boundary is invalid"));
    }
    Ok(())
}
fn validate_facts(history: &History) -> Result<()> {
    let mut ids = BTreeSet::new();
    for fact in &history.reconciliations {
        let prior = history.receipts.iter().find(|r| {
            r.source_project_id == fact.source_project_id
                && r.claim_id == fact.claim_id
                && r.receipt_digest == fact.prior_receipt_digest
        });
        let settled = history.receipts.iter().find(|r| {
            r.source_project_id == fact.source_project_id
                && r.claim_id == fact.claim_id
                && r.receipt_digest == fact.receipt_digest
        });
        if !ids.insert((&fact.source_project_id, &fact.claim_id))
            || !sha(&fact.reconciliation_digest)
            || !sha(&fact.note_digest)
            || prior.is_none_or(|r| {
                r.phase != fact.prior_phase || !matches!(r.phase, Phase::Claimed | Phase::InDoubt)
            })
            || settled.is_none_or(|r| {
                r.phase != Phase::Reconciled
                    || r.observed_commit.as_deref() != Some(fact.observed_commit.as_str())
                    || r.settled_at.as_deref() != Some(fact.observed_at.as_str())
                    || r.note_digest.as_ref() != Some(&fact.note_digest)
            })
            || prior
                .zip(settled)
                .is_none_or(|(a, b)| a.subject != b.subject || a.claimed_at != b.claimed_at)
        {
            return Err(invalid(
                "Historical reconciliation lacks its exact immutable receipt lineage",
            ));
        }
        super::text(&fact.observed_by)?;
        super::text(&fact.observed_at)?;
    }
    if history.receipts.iter().any(|r| {
        r.phase == Phase::Reconciled
            && !history.reconciliations.iter().any(|f| {
                f.source_project_id == r.source_project_id
                    && f.claim_id == r.claim_id
                    && f.receipt_digest == r.receipt_digest
            })
    }) {
        return Err(invalid("Historical reconciliation evidence is missing"));
    }
    Ok(())
}
pub fn historical(conn: &Connection, project: &str) -> Result<Option<History>> {
    super::portability::historical_integration_refs(conn, project)
}
