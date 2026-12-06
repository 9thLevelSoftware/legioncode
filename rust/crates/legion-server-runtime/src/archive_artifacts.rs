#![forbid(unsafe_code)]
//! Normalized run/card artifact builders (`contract.json`, `context-pack.json`, `baseline.json`,
//! `checks/*.json`, `review.md`, `eval.json`, `candidate.patch`, `delivery-receipt.json`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use serde::Serialize;
use serde_json::{Value, json};

use crate::git_checkpoints_cli::{is_git_workspace, run_git};
use crate::protected_inputs::collect_protected_verification_inputs;
use crate::workflow_board_fs::ensure_confined_card_dir;
use crate::workflow_board_journal::ensure_confined_deliverable_target;
use crate::workflow_board_render::parse_stored_spec_fields;
use crate::workflow_board_snapshot::{compute_product_snapshot_digest, resolve_head_commit_sha};

pub(crate) fn build_normalized_artifacts(
    ws_root: &Path,
    card_exec: Option<&CardExecutionDetail>,
    run_json: Option<&Value>,
    context_pack: &legion_contracts::workbench::ContextPackReport,
    archived_at: &str,
) -> BTreeMap<String, Vec<u8>> {
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let planning_opt = card_exec.map(|e| &e.planning);
    let (declared_verif, verif_digests) =
        collect_protected_verification_inputs(ws_root, planning_opt, &[]);
    let product_snap = compute_product_snapshot_digest(ws_root);

    let contract_val = build_contract_json(card_exec, run_json, archived_at);
    files.insert("contract.json".to_owned(), pretty_bytes(&contract_val));
    files.insert("context-pack.json".to_owned(), pretty_bytes(context_pack));
    files.insert(
        "baseline.json".to_owned(),
        pretty_bytes(&json!({
            "headCommit": resolve_head_commit_sha(ws_root),
            "productSnapshotDigest": product_snap,
            "baselineDigest": context_pack.baseline_digest,
            "verification": { "inputs": declared_verif, "digests": verif_digests },
            "capturedAt": archived_at,
        })),
    );
    insert_check_artifact_files(&mut files, card_exec, archived_at);

    files.insert(
        "review.md".to_owned(),
        render_review_markdown(card_exec, archived_at).into_bytes(),
    );
    files.insert(
        "eval.json".to_owned(),
        pretty_bytes(&build_eval_json(card_exec, archived_at)),
    );
    files.insert(
        "candidate.patch".to_owned(),
        capture_candidate_patch(ws_root).into_bytes(),
    );
    files.insert(
        "delivery-receipt.json".to_owned(),
        pretty_bytes(&build_delivery_json(card_exec, &product_snap, archived_at)),
    );
    files
}

fn build_contract_json(
    card_exec: Option<&CardExecutionDetail>,
    run_json: Option<&Value>,
    archived_at: &str,
) -> Value {
    if let Some(exec) = card_exec {
        let card = &exec.planning.card_detail.card;
        let fields = parse_stored_spec_fields(&card.spec_json);
        let tasks: Vec<Value> = exec
            .planning
            .tasks
            .iter()
            .map(|t| {
                json!({
                    "taskId": t.task_id,
                    "title": t.title,
                    "status": t.status,
                    "filesAllowed": serde_json::from_str::<Value>(&t.files_allowed_json).unwrap_or_else(|_| json!([])),
                    "filesForbidden": serde_json::from_str::<Value>(&t.files_forbidden_json).unwrap_or_else(|_| json!([])),
                })
            })
            .collect();
        json!({
            "cardId": card.card_id,
            "title": card.title,
            "goal": card.intake_goal,
            "brief": card.brief,
            "stage": card.stage,
            "status": card.status,
            "revision": card.revision,
            "acceptanceCriteria": fields.acceptance_criteria,
            "constraints": fields.constraints,
            "tasks": tasks,
        })
    } else {
        run_json
            .cloned()
            .unwrap_or_else(|| json!({ "archivedAt": archived_at }))
    }
}

fn insert_check_artifact_files(
    files: &mut BTreeMap<String, Vec<u8>>,
    card_exec: Option<&CardExecutionDetail>,
    archived_at: &str,
) {
    if let Some(exec) = card_exec {
        for rcpt in &exec.check_receipts {
            let safe_chk: String = rcpt
                .check_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            files.insert(
                format!("checks/{safe_chk}.json"),
                pretty_bytes(&json!({
                    "receiptId": rcpt.id,
                    "checkId": rcpt.check_id,
                    "status": rcpt.status,
                    "exitCode": rcpt.exit_code,
                    "snapshotDigest": rcpt.snapshot_digest,
                    "stdoutExcerpt": rcpt.stdout_excerpt,
                    "stderrExcerpt": rcpt.stderr_excerpt,
                    "executedAt": rcpt.executed_at,
                })),
            );
        }
    }
    if !files.keys().any(|k| k.starts_with("checks/")) {
        files.insert(
            "checks/summary.json".to_owned(),
            pretty_bytes(&json!({ "checks": [], "capturedAt": archived_at })),
        );
    }
}

pub(crate) fn write_normalized_workflow_dir(
    ws_root: &Path,
    scope_id: &str,
    artifacts: &BTreeMap<String, Vec<u8>>,
) {
    let safe_scope: String = scope_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let Ok(dir) = ensure_confined_card_dir(ws_root, &safe_scope) else {
        return;
    };
    for (rel, bytes) in artifacts {
        let target = rel.split('/').fold(dir.clone(), |acc, s| acc.join(s));
        if let Ok(safe) = ensure_confined_deliverable_target(&dir, &target, true) {
            let _ = fs::write(safe, bytes);
        }
    }
}

pub(crate) fn pretty_bytes<T: Serialize>(value: &T) -> Vec<u8> {
    let mut b = serde_json::to_vec_pretty(value).unwrap_or_else(|_| b"{}".to_vec());
    b.push(b'\n');
    b
}

fn render_review_markdown(card_exec: Option<&CardExecutionDetail>, archived_at: &str) -> String {
    let mut md = format!("# Review Evidence\n\n- Archived At: `{archived_at}`\n\n");
    let Some(exec) = card_exec else {
        md.push_str("_Standalone workflow run archive (no board review runs recorded)._\n");
        return md;
    };
    if exec.review_runs.is_empty() {
        md.push_str("_No review runs recorded._\n");
        return md;
    }
    for run in &exec.review_runs {
        let _ = writeln!(
            md,
            "## Review `{}` (`{}`)\n\n{}\n",
            run.id,
            run.verdict,
            run.summary.as_deref().unwrap_or("_No summary._")
        );
    }
    for f in &exec.review_findings {
        let _ = writeln!(
            md,
            "- **[{}]** `{}` ({}): {}",
            f.severity, f.id, f.disposition, f.message
        );
    }
    md
}

fn build_eval_json(card_exec: Option<&CardExecutionDetail>, archived_at: &str) -> Value {
    let (passed_checks, failed_checks, review_count) = card_exec.map_or((0, 0, 0), |e| {
        let p = e
            .check_receipts
            .iter()
            .filter(|r| r.status == "passed")
            .count();
        let f = e
            .check_receipts
            .iter()
            .filter(|r| r.status == "failed")
            .count();
        (p, f, e.review_runs.len())
    });
    json!({
        "passedChecks": passed_checks,
        "failedChecks": failed_checks,
        "reviewRuns": review_count,
        "evaluatedAt": archived_at,
    })
}

fn build_delivery_json(
    card_exec: Option<&CardExecutionDetail>,
    product_snap: &str,
    archived_at: &str,
) -> Value {
    if let Some(exec) = card_exec
        && let Some(dr) = exec.delivery_receipts.first()
    {
        return json!({
            "receiptId": dr.id,
            "status": dr.status,
            "productSnapshotDigest": dr.product_snapshot_digest,
            "commitSha": dr.commit_sha,
            "approvedBy": dr.approved_by,
            "approvedAt": dr.approved_at,
        });
    }
    json!({
        "status": "archived_proposal",
        "productSnapshotDigest": product_snap,
        "autoMerged": false,
        "archivedAt": archived_at,
    })
}

fn capture_candidate_patch(ws_root: &Path) -> String {
    if !ws_root.is_dir() || !is_git_workspace(ws_root) {
        return String::new();
    }
    run_git(
        ws_root,
        &["diff", "HEAD", "--", ".", ":(exclude).legion"],
        &[],
    )
    .ok()
    .map(|b| String::from_utf8_lossy(&b).into_owned())
    .unwrap_or_default()
}
