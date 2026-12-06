#![forbid(unsafe_code)]
//! Board check-failure and review-finding recurrence synthesis for [`crate::codify_service`].

use std::collections::BTreeMap;

use legion_contracts::workbench::LessonTargetKind;
use legion_persistence::workflow_board_repo::{get_board_snapshot, get_card_execution_detail};
use rusqlite::Connection;

use crate::codify_service::{
    MIN_RECURRENCE_FOR_AUTO_SYNTHESIS, SynthesizedSpec, upsert_synthesized,
};
use crate::codify_templates::slugify_lesson_key;

pub(crate) fn synthesize_board_sensor_lessons(conn: &Connection, project_id: &str, now_iso: &str) {
    let Ok(board) = get_board_snapshot(conn, project_id, now_iso) else {
        return;
    };
    let mut check_failures: BTreeMap<String, (u64, Option<String>, Vec<String>)> = BTreeMap::new();
    let mut review_clusters: BTreeMap<String, (u64, String, Vec<String>)> = BTreeMap::new();

    for card_item in &board.cards {
        let Ok(exec) = get_card_execution_detail(conn, &card_item.card_id) else {
            continue;
        };
        for rcpt in exec.check_receipts.iter().filter(|r| r.status == "failed") {
            let entry = check_failures
                .entry(rcpt.check_id.clone())
                .or_insert_with(|| (0, rcpt.stderr_excerpt.clone(), Vec::new()));
            entry.0 += 1;
            if entry.2.len() < 6
                && let Some(ref lr) = rcpt.log_ref
            {
                entry
                    .2
                    .push(format!(".legion/workflows/{}/{lr}", rcpt.card_id));
            }
        }
        for finding in exec
            .review_findings
            .iter()
            .filter(|f| f.disposition == "unresolved")
        {
            let key = finding
                .criterion_id
                .clone()
                .or_else(|| finding.file_path.clone())
                .unwrap_or_else(|| "general-review".to_owned());
            let entry = review_clusters
                .entry(key)
                .or_insert_with(|| (0, finding.message.clone(), Vec::new()));
            entry.0 += 1;
            if entry.2.len() < 6 {
                entry.2.push(finding.id.clone());
            }
        }
    }

    for (check_id, (count, excerpt, refs)) in check_failures {
        if count < MIN_RECURRENCE_FOR_AUTO_SYNTHESIS {
            continue;
        }
        let slug = slugify_lesson_key(&check_id);
        let do_instead = excerpt
            .as_deref()
            .and_then(|s| s.lines().next())
            .unwrap_or("run the scoped verification check locally and satisfy the rule contract");
        upsert_synthesized(
            conn,
            project_id,
            &SynthesizedSpec {
                lesson_id: format!("lesson-check-{slug}"),
                slug,
                title: format!("Prevent recurring `{check_id}` check failures"),
                summary: format!("Check `{check_id}` failed {count} times across loop attempts."),
                do_instead,
                target_kind: LessonTargetKind::OxlintRule,
                source_refs: if refs.is_empty() {
                    vec![format!("check:{check_id}")]
                } else {
                    refs
                },
                incident_ids: Vec::new(),
                recurrence_count: count,
            },
            now_iso,
        );
    }

    for (cluster_key, (count, sample_msg, finding_ids)) in review_clusters {
        if count < MIN_RECURRENCE_FOR_AUTO_SYNTHESIS {
            continue;
        }
        let slug = slugify_lesson_key(&cluster_key);
        upsert_synthesized(
            conn,
            project_id,
            &SynthesizedSpec {
                lesson_id: format!("lesson-review-{slug}"),
                slug,
                title: format!("Codify eval regression for `{cluster_key}` review findings"),
                summary: format!(
                    "Reviewer flagged `{cluster_key}` {count} times: {}",
                    sample_msg.lines().next().unwrap_or(&sample_msg)
                ),
                do_instead: &sample_msg,
                target_kind: LessonTargetKind::EvalCase,
                source_refs: vec![format!("review:{cluster_key}")],
                incident_ids: finding_ids,
                recurrence_count: count,
            },
            now_iso,
        );
    }
}
