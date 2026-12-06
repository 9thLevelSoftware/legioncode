#![forbid(unsafe_code)]

use std::fmt::Write as _;

use legion_contracts::workflow_board::{
    WorkflowBoardCliImportHistoricalReceipt as Receipt,
    WorkflowBoardCliImportHistoricalReceiptKind as Kind,
    WorkflowBoardCliImportHistoricalStatus as Status,
};
use serde_json::Value;

use super::str_field;
use crate::workflow_board_cli_scan::ScannedApproval;

pub(crate) fn build_historical_approvals(
    spec_rel: &str,
    spec: Option<&Value>,
    plan_rel: &str,
    plan: Option<&Value>,
) -> (Vec<ScannedApproval>, Vec<Receipt>) {
    let mut approvals = Vec::new();
    let mut receipts = Vec::new();
    for (gate, path, source, key, kind) in [
        (
            "spec",
            spec_rel,
            spec,
            "specFingerprint",
            Kind::SpecApproval,
        ),
        (
            "plan",
            plan_rel,
            plan,
            "planFingerprint",
            Kind::PlanApproval,
        ),
    ] {
        let Some(source) = source else { continue };
        let digest = fingerprint(source, key);
        let at = str_field(Some(source), "approvedAt").filter(|value| valid_timestamp(value));
        let actor = str_field(Some(source), "approvedBy")
            .filter(|value| value.len() <= 512 && !value.chars().any(char::is_control));
        let missing: Vec<_> = [
            (key, digest.is_none()),
            ("approvedAt", at.is_none()),
            ("approvedBy", actor.is_none()),
        ]
        .into_iter()
        .filter_map(|(field, missing)| missing.then_some(field))
        .collect();
        if let (Some(digest), Some(at), Some(actor)) = (&digest, &at, &actor) {
            approvals.push(ScannedApproval {
                id: format!("apr-{gate}"),
                gate: gate.to_owned(),
                artifact_digest: digest.clone(),
                spec_digest: fingerprint(source, "specFingerprint"),
                plan_digest: (gate == "plan").then(|| digest.clone()),
                tasks_digest: (gate == "plan")
                    .then(|| fingerprint(source, "taskFingerprint"))
                    .flatten(),
                approved_by: format!("legion-cli:{actor}"),
                approved_at: at.clone(),
                metadata_json: source.to_string(),
            });
        }
        let mut summary =
            format!("Historical CLI {gate} approval (requires native revalidation before Ship)");
        if !missing.is_empty() {
            let _ = write!(
                summary,
                "; {path}: missing or invalid proof: {}",
                missing.join(", ")
            );
        }
        receipts.push(Receipt {
            execution_evidence: None,
            id: format!("hist-apr-{gate}"),
            kind,
            status: Status::Historical,
            source_path: path.to_owned(),
            recorded_at: at,
            recorded_by: actor,
            summary,
            requires_native_revalidation: true,
        });
    }
    (approvals, receipts)
}

pub(crate) fn fingerprint(source: &Value, key: &str) -> Option<String> {
    str_field(Some(source), key).filter(|value| {
        let hex = value.strip_prefix("sha256:").unwrap_or(value);
        hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

pub(crate) fn valid_timestamp(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() < 20 || bytes.get(4) != Some(&b'-') || !bytes[..4].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    legion_workflows::time::parse_iso_millis(value).is_some_and(|millis| {
        legion_workflows::time::format_millis_iso(millis).get(..10) == value.get(..10)
    })
}

#[path = "workflow_board_cli_execution_history.rs"]
mod execution;
pub(crate) use execution::attach_execution_evidence;
