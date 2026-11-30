use super::{PortableIntent, Result, canonical_digest, invalid};
use crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256;
use legion_contracts::workflow_board::product::{
    ProductAcceptanceHistory, ProductAcceptanceHistoryEvent as Event,
    ProductAcceptanceHistoryRecord as HistoricalEvent,
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_RECORDS: usize = 512;
const MAX_BYTES: usize = 512 * 1024;
const OMITTED: [&str; 7] = [
    "fullPlanDefinitions",
    "rawObservations",
    "sessions",
    "taskRuns",
    "providerRuns",
    "logs",
    "liveAuthority",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Manifest {
    historical_only: bool,
    observation_boundary: String,
    omitted: Vec<String>,
    omitted_record_count: u64,
    plans: Vec<PlanIdentity>,
    records: Vec<HistoricalEvent>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlanIdentity {
    source_project_id: String,
    baseline_id: String,
    baseline_digest: String,
    link_set_digest: String,
    card_id: String,
    plan_approval_id: String,
    plan_digest: String,
    spec_digest: String,
}
fn plan_identity(record: &HistoricalEvent) -> PlanIdentity {
    PlanIdentity {
        source_project_id: record.source_project_id.clone(),
        baseline_id: record.baseline_id.clone(),
        baseline_digest: record.baseline_digest.clone(),
        link_set_digest: record.link_set_digest.clone(),
        card_id: record.card_id.clone(),
        plan_approval_id: record.plan_approval_id.clone(),
        plan_digest: record.plan_digest.clone(),
        spec_digest: record.spec_digest.clone(),
    }
}
fn commitment(record: &HistoricalEvent) -> Result<String> {
    let mut copy = record.clone();
    copy.identity_digest.clear();
    canonical_digest(&copy)
}
fn digest(value: &str) -> bool {
    value
        .strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256
}
fn scoped(intent: &PortableIntent, record: &HistoricalEvent) -> bool {
    intent
        .accepted_history
        .iter()
        .chain(intent.draft.iter())
        .any(|b| {
            b.source_project_id == record.source_project_id
                && b.baseline_id == record.baseline_id
                && b.digest == record.baseline_digest
        })
}
pub(super) fn validate(intent: &PortableIntent, manifest: &Manifest) -> Result<()> {
    if !manifest.historical_only
        || manifest.observation_boundary != "exportSnapshot"
        || manifest.omitted != OMITTED.map(str::to_owned)
        || manifest.records.len() + manifest.plans.len() > MAX_RECORDS
        || serde_json::to_vec(manifest)?.len() > MAX_BYTES
    {
        return Err(invalid("invalid acceptance history boundary or bounds"));
    }
    let mut plan_ids = BTreeSet::new();
    for plan in &manifest.plans {
        if !plan_ids.insert((
            &plan.source_project_id,
            &plan.card_id,
            &plan.plan_approval_id,
        )) || !manifest.records.iter().any(|r| plan_identity(r) == *plan)
        {
            return Err(invalid("unbound or duplicate acceptance Plan identity"));
        }
    }
    let mut seen = BTreeSet::new();
    for r in &manifest.records {
        if !manifest.plans.contains(&plan_identity(r))
            || !scoped(intent, r)
            || !seen.insert((&r.source_project_id, &r.card_id, &r.event_id))
            || [
                &r.source_project_id,
                &r.baseline_id,
                &r.card_id,
                &r.plan_approval_id,
                &r.criterion_id,
                &r.event_id,
            ]
            .into_iter()
            .any(|v| !text(v))
            || [
                &r.baseline_digest,
                &r.link_set_digest,
                &r.plan_digest,
                &r.spec_digest,
                &r.record_digest,
                &r.identity_digest,
            ]
            .into_iter()
            .any(|v| !digest(v))
            || r.identity_digest != commitment(r)?
        {
            return Err(invalid("unbound acceptance history identity"));
        }
        match &r.event {
            Event::ProcedureObservation { procedure_digest } if digest(procedure_digest) => {}
            Event::MethodSelection {
                method_id,
                catalog_digest,
                method_digest,
            } if text(method_id) && digest(catalog_digest) && digest(method_digest) => {}
            _ => return Err(invalid("invalid acceptance history event")),
        }
    }
    Ok(())
}
pub(super) fn read_archive(conn: &Connection, project: &str) -> Result<Option<Manifest>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT manifest_json FROM product_acceptance_history_archives WHERE project_id=?1",
            [project],
            |r| r.get(0),
        )
        .optional()?;
    raw.map(|raw| {
        if raw.len() > MAX_BYTES {
            return Err(invalid("acceptance archive exceeds bounds"));
        }
        Ok(serde_json::from_str(&raw)?)
    })
    .transpose()
}
pub(super) fn restore(conn: &Connection, project: &str, manifest: &Manifest) -> Result<()> {
    conn.execute(
        "INSERT INTO product_acceptance_history_archives VALUES(?1,?2)",
        params![project, serde_json::to_string(manifest)?],
    )?;
    Ok(())
}

pub(super) fn export(
    conn: &Connection,
    project: &str,
    intent: &PortableIntent,
) -> Result<Option<Manifest>> {
    let mut manifest = read_archive(conn, project)?.unwrap_or(Manifest {
        historical_only: true,
        observation_boundary: "exportSnapshot".into(),
        omitted: OMITTED.map(str::to_owned).to_vec(),
        omitted_record_count: 0,
        plans: Vec::new(),
        records: Vec::new(),
    });
    validate(intent, &manifest)?;
    for baseline in intent.accepted_history.iter().chain(intent.draft.iter()) {
        if baseline.source_project_id != project
            || super::super::decision_links::is_portable_restore(
                conn,
                project,
                &baseline.baseline_id,
            )?
        {
            continue;
        }
        capture_baseline(conn, project, baseline, &mut manifest)?;
    }
    if manifest.records.is_empty() && manifest.omitted_record_count == 0 {
        return Ok(None);
    }
    validate(intent, &manifest)?;
    Ok(Some(manifest))
}
fn capture_baseline(
    conn: &Connection,
    project: &str,
    baseline: &super::PortableBaseline,
    manifest: &mut Manifest,
) -> Result<()> {
    let query = "SELECT a.card_id,a.id,a.plan_digest,a.spec_digest,json_extract(a.metadata_json,'$.productGovernance.linkSetDigest'),e.kind,e.id,e.criterion,CASE WHEN length(CAST(e.raw AS BLOB))<=262144 THEN e.raw ELSE NULL END,e.procedure FROM workflow_board_approvals a JOIN workflow_board_cards c ON c.card_id=a.card_id JOIN (SELECT card_id,'observation' AS kind,observation_id AS id,criterion_id AS criterion,record_json AS raw,procedure_digest AS procedure FROM workflow_board_acceptance_observations UNION ALL SELECT card_id,'selection',selection_id,json_extract(record_json,'$.criterionId'),record_json,NULL FROM workflow_board_method_selection_receipts) e ON e.card_id=a.card_id AND json_extract(e.raw,'$.planApprovalId')=a.id WHERE c.project_id=?1 AND a.gate='plan' AND json_extract(a.metadata_json,'$.productGovernance.baselineId')=?2 ORDER BY a.id,e.kind,e.id";
    let mut stmt = conn.prepare(query)?;
    let mut rows = stmt.query(params![project, baseline.baseline_id])?;
    while let Some(row) = rows.next()? {
        let Some(raw): Option<String> = row.get(8)? else {
            manifest.omitted_record_count += 1;
            continue;
        };
        let value: serde_json::Value = serde_json::from_str(&raw)?;
        let read = |name: &str| -> Result<String> {
            value
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| invalid("incomplete retained acceptance event"))
        };
        let kind: String = row.get(5)?;
        let event_id: String = row.get(6)?;
        let criterion_id: String = row.get(7)?;
        let plan_digest: String = row.get(2)?;
        let spec_digest: String = row.get(3)?;
        if read("criterionId")? != criterion_id {
            return Err(invalid("acceptance criterion mismatch"));
        }
        let event = if kind == "observation" {
            if read("planDigest")? != plan_digest || read("specDigest")? != spec_digest {
                return Err(invalid("acceptance Plan mismatch"));
            }
            let procedure_digest = read("procedureDigest")?;
            if row.get::<_, String>(9)? != procedure_digest {
                return Err(invalid("acceptance procedure mismatch"));
            }
            Event::ProcedureObservation { procedure_digest }
        } else {
            if read("selectionId")? != event_id {
                return Err(invalid("selection identity mismatch"));
            }
            Event::MethodSelection {
                method_id: read("methodId")?,
                catalog_digest: read("catalogDigest")?,
                method_digest: read("methodDigest")?,
            }
        };
        let mut record = HistoricalEvent {
            source_project_id: project.into(),
            baseline_id: baseline.baseline_id.clone(),
            baseline_digest: baseline.digest.clone(),
            link_set_digest: row.get(4)?,
            card_id: row.get(0)?,
            plan_approval_id: row.get(1)?,
            plan_digest,
            spec_digest,
            criterion_id,
            event_id,
            record_digest: compute_prefixed_sha256(raw.as_bytes()),
            identity_digest: String::new(),
            event,
        };
        record.identity_digest = commitment(&record)?;
        let plan = plan_identity(&record);
        let new_plan = !manifest.plans.contains(&plan);
        if manifest.records.len() + manifest.plans.len() + usize::from(new_plan) >= MAX_RECORDS
            || serde_json::to_vec(manifest)?.len()
                + serde_json::to_vec(&record)?.len()
                + serde_json::to_vec(&plan)?.len()
                > MAX_BYTES - 2048
        {
            manifest.omitted_record_count += 1;
            continue;
        }
        if new_plan {
            manifest.plans.push(plan);
        }
        manifest.records.push(record);
    }
    Ok(())
}

pub(in crate::product_target_repo) fn read_preview(
    conn: &Connection,
    project: &str,
) -> Result<Option<ProductAcceptanceHistory>> {
    let Some(archive) = read_archive(conn, project)? else {
        return Ok(None);
    };
    let count = archive.records.len();
    let mut preview = ProductAcceptanceHistory {
        historical_only: archive.historical_only,
        observation_boundary: archive.observation_boundary,
        omitted: archive.omitted,
        omitted_record_count: archive.omitted_record_count,
        record_count: u64::try_from(count).map_err(|error| invalid(&error.to_string()))?,
        records_truncated: false,
        records: archive.records,
    };
    preview.records.truncate(32);
    while serde_json::to_vec(&preview)?.len() > 32 * 1024 && !preview.records.is_empty() {
        preview.records.pop();
    }
    preview.records_truncated = preview.records.len() < count;
    Ok(Some(preview))
}
