use legion_contracts::workflow_board::{
    WorkflowBoardCliAcceptanceEntryPreview as Entry,
    WorkflowBoardCliAcceptanceReceiptHeader as Header,
    WorkflowBoardCliAcceptanceReceiptPreview as Preview,
    WorkflowBoardCliAcceptanceStatus as Status, WorkflowBoardCliImportHistoricalStatus,
    WorkflowBoardCliImportPreparationMapping as Mapping, WorkflowBoardCliReceiptBoundary,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SourceEntry {
    id: String,
    status: Status,
    note: Option<String>,
    method_id: Option<String>,
    evidence_ref: Option<String>,
    evidence_digest: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SourceReceipt {
    schema_version: String,
    spec_id: String,
    plan_fingerprint: String,
    approval_id: String,
    product_fingerprint: String,
    recorded_at: String,
    recorded_by: String,
    entries: Vec<SourceEntry>,
}

pub(crate) fn inspect(
    value: Value,
    path: &str,
    digest: String,
    spec: &str,
    mappings: Option<&[Mapping]>,
    plan: Option<&Value>,
) -> Preview {
    let mut preview = Preview {
        source_path: path.into(),
        source_digest: digest,
        status: WorkflowBoardCliImportHistoricalStatus::Historical,
        receipt: None,
        entries: vec![],
        truncated: false,
        diagnostics: vec![],
        source_document: value.clone(),
    };
    let receipt = match serde_json::from_value::<SourceReceipt>(value) {
        Ok(value) => value,
        Err(error) => {
            preview.diagnostics.push(format!("[receipt_structure] Original receipt retained without typed interpretation: {error}"));
            return preview;
        }
    };
    let valid_digest = |value: &str| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    if receipt.schema_version != "legion-cli-acceptance-receipt/v1"
        || !valid_digest(&receipt.plan_fingerprint)
        || !valid_digest(&receipt.product_fingerprint)
        || [
            &receipt.spec_id,
            &receipt.approval_id,
            &receipt.recorded_at,
            &receipt.recorded_by,
        ]
        .iter()
        .any(|value| value.trim().is_empty() || value.len() > 8192)
    {
        preview.diagnostics.push("[receipt_identity] Unsupported or malformed original receipt identity; source retained without typed interpretation".into());
        return preview;
    }
    let same_spec = receipt.spec_id == spec;
    if !same_spec {
        preview.diagnostics.push("[spec_mismatch] Receipt belongs to another specification; no prepared method definition is joined".into());
    }
    if !plan.is_some_and(|plan| {
        plan.get("approvalId").and_then(Value::as_str) == Some(receipt.approval_id.as_str())
            && plan.get("planFingerprint").and_then(Value::as_str)
                == Some(receipt.plan_fingerprint.as_str())
            && plan.get("specId").and_then(Value::as_str) == Some(receipt.spec_id.as_str())
    }) {
        preview.diagnostics.push("[approval_binding_unverified] Receipt identity does not match the inspected source plan approval; no approval or freshness is inferred".into());
    }
    inspect_entries(receipt.entries, same_spec, mappings, &mut preview);
    preview.receipt = Some(Header {
        schema_version: receipt.schema_version,
        spec_id: receipt.spec_id,
        plan_fingerprint: receipt.plan_fingerprint,
        approval_id: receipt.approval_id,
        product_fingerprint: receipt.product_fingerprint,
        recorded_at: receipt.recorded_at,
        recorded_by: receipt.recorded_by,
    });
    preview
}

fn inspect_entries(
    entries: Vec<SourceEntry>,
    same_spec: bool,
    mappings: Option<&[Mapping]>,
    preview: &mut Preview,
) {
    preview.truncated = entries.len() > 64;
    if preview.truncated {
        preview.diagnostics.push("[entry_limit] Only the first 64 receipt entries are interpreted; original source is retained".into());
    }
    let mut criteria = BTreeSet::new();
    for source in entries.into_iter().take(64) {
        let mapping = mappings.and_then(|rows| {
            rows.iter()
                .find(|mapping| same_spec && mapping.criterion_id == source.id)
        });
        let selected = mapping
            .and_then(|mapping| {
                source
                    .method_id
                    .as_ref()
                    .and_then(|id| mapping.methods.iter().find(|method| method.id == *id))
            })
            .filter(|method| serde_json::to_vec(method).is_ok_and(|bytes| bytes.len() <= 16384))
            .cloned();
        diagnose_entry(&source, selected.as_ref(), &mut preview.diagnostics);
        if !criteria.insert(source.id.clone()) {
            preview.diagnostics.push(format!(
                "{}: [duplicate_criterion] Repeated original receipt entry",
                source.id
            ));
        }
        if selected.is_none() {
            preview.diagnostics.push(format!("{}: [selection_unresolved] Exact recorded methodId is absent, unknown or outside the inspected preparation; no method is inferred",source.id));
        }
        if source.status == Status::NotApplicable
            && mapping
                .and_then(|mapping| mapping.not_applicable_when.as_ref())
                .is_none()
        {
            preview.diagnostics.push(format!("{}: [applicability_unresolved] No inspected non-applicability condition is available",source.id));
        }
        preview.entries.push(Entry {
            criterion_id: source.id,
            source_status: source.status,
            note: source.note,
            method_id: source.method_id,
            selected_method: selected,
            not_applicable_when: mapping.and_then(|mapping| mapping.not_applicable_when.clone()),
            evidence_ref: source.evidence_ref,
            evidence_digest: source.evidence_digest,
            boundary: WorkflowBoardCliReceiptBoundary::Unrecorded,
        });
    }
    if preview.diagnostics.len() > 64 {
        preview.diagnostics.truncate(64);
        preview
            .diagnostics
            .push("[diagnostic_limit] Additional receipt diagnostics omitted".into());
    }
}

fn diagnose_entry(
    source: &SourceEntry,
    selected: Option<&legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethod>,
    diagnostics: &mut Vec<String>,
) {
    if source.id.trim().is_empty()
        || source.id.len() > 8192
        || source
            .note
            .as_deref()
            .is_none_or(|note| note.trim().is_empty() || note.len() > 8192)
    {
        diagnostics.push(format!("{}: [observation_unresolved] Policy-2 acceptance requires an exact criterion and a concrete recorded observation note",source.id));
    }
    let needs_reference = source.status != Status::Failed && (source.status == Status::NotApplicable || selected.is_some_and(|method|matches!(method.kind,legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethodKind::Manual|legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethodKind::External)));
    if needs_reference
        && source
            .evidence_ref
            .as_deref()
            .is_none_or(|value| value.trim().is_empty())
    {
        diagnostics.push(format!("{}: [evidence_reference_missing] Source manual, external or non-applicable acceptance requires an evidence reference",source.id));
    }
    if source.evidence_digest.as_ref().is_some_and(|digest| {
        digest.len() != 64
            || !digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }) {
        diagnostics.push(format!("{}: [evidence_digest_invalid] Original evidence digest is not a source SHA-256 identity",source.id));
    }
}
