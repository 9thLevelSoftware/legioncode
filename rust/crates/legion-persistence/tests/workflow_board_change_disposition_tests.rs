#[path = "workflow_board_change_disposition_tests/explicit_defect_retry_requires_cases.rs"]
mod explicit_defect_retry_requires_cases;
#[path = "workflow_board_change_disposition_tests/newly_governed_unlinked_intent_cases.rs"]
mod newly_governed_unlinked_intent_cases;

#[path = "workflow_board_m3_support/mod.rs"]
mod support;

use legion_persistence::SqliteStore;
use legion_persistence::workflow_board_repo::{
    ProposeAmendmentInput, RetryStepInput, propose_amendment, retry_step,
};
use serde_json::{Value, json};
use support::setup_approved_execute_card;

type R<T = ()> = Result<T, Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-28T23:00:00Z";

fn retry<'a>(
    card: &'a str,
    revision: i64,
    kind: &'a str,
    target: Option<&'a str>,
    disposition: Option<&'a str>,
) -> RetryStepInput<'a> {
    RetryStepInput {
        change_disposition: disposition,
        card_id: card,
        revision_id: "revision-retry",
        expected_revision: revision,
        step_kind: kind,
        target_id: target,
        reason: Some("Correct the approved implementation defect"),
    }
}

fn amendment<'a>(
    revision: i64,
    target: &'a str,
    disposition: &'a str,
) -> ProposeAmendmentInput<'a> {
    ProposeAmendmentInput {
        change_disposition: Some(disposition),
        card_id: "change",
        revision_id: "revision-amendment",
        amendment_id: "amendment",
        expected_revision: revision,
        target_stage: target,
        reason: "Clarify the classified change",
        summary: None,
        source_task_id: None,
        unexpected_files: &[],
        proposed_changes_json: "{}",
        proposed_by: "human-reviewer",
    }
}

fn seed_evidence(conn: &rusqlite::Connection, card: &str) -> R {
    conn.execute("UPDATE workflow_board_planned_checks SET status='passed',product_snapshot_digest='sha256:current' WHERE card_id=?1",[card])?;
    conn.execute("INSERT INTO workflow_board_planned_checks(card_id,check_id,owner_task_id,argv_json,status,product_snapshot_digest,updated_at) VALUES(?1,'chk-2','TSK-2','[\"cargo\",\"clippy\"]','passed','sha256:current',?2)",rusqlite::params![card,NOW])?;
    for (check, argv) in [
        ("chk-1", "[\"cargo\",\"test\"]"),
        ("chk-2", "[\"cargo\",\"clippy\"]"),
    ] {
        conn.execute("INSERT INTO workflow_board_check_receipts(id,card_id,check_id,card_revision,argv_json,snapshot_digest,status,exit_code,updated_at) VALUES(?1,?2,?3,4,?4,'sha256:current','passed',0,?5)",rusqlite::params![format!("receipt-{card}-{check}"),card,check,argv,NOW])?;
    }
    conn.execute("UPDATE workflow_board_ac_evidence SET status='pass',product_snapshot_digest='sha256:current',observed_by='human',observed_at=?2 WHERE card_id=?1",rusqlite::params![card,NOW])?;
    conn.execute("INSERT INTO workflow_board_ac_evidence(card_id,criterion_id,method,check_ids_json,status,updated_at) VALUES(?1,'AC-unrelated','automated','[\"chk-2\"]','pass',?2)",rusqlite::params![card,NOW])?;
    conn.execute("INSERT INTO workflow_board_ac_evidence(card_id,criterion_id,method,command_argv_json,status,updated_at) VALUES(?1,'AC-command','automated','[ \"cargo\", \"test\" ]','pass',?2)",rusqlite::params![card,NOW])?;
    conn.execute("INSERT INTO workflow_board_review_runs(id,card_id,card_revision,snapshot_digest,status,verdict,created_at,updated_at) VALUES(?1,?2,4,'sha256:current','completed','pass',?3,?3)",rusqlite::params![format!("review-{card}"),card,NOW])?;
    conn.execute("INSERT INTO workflow_board_review_findings(id,card_id,review_run_id,severity,message,status,created_at,updated_at) VALUES(?1,?2,?3,'major','Existing finding requires resolution','open',?4,?4)",rusqlite::params![format!("finding-{card}"),card,format!("review-{card}"),NOW])?;
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,approved_by,approved_at) VALUES(?1,?2,'delivery','valid',4,'sha256:current','human',?3)",rusqlite::params![format!("delivery-approval-{card}"),card,NOW])?;
    conn.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES(?1,?2,'valid',4,'sha256:current','human',?3,?3,?3)",rusqlite::params![format!("delivery-{card}"),card,NOW])?;
    Ok(())
}

fn status(
    conn: &rusqlite::Connection,
    table: &str,
    column: &str,
    card: &str,
    id: &str,
) -> R<String> {
    Ok(conn.query_row(
        &format!("SELECT status FROM {table} WHERE card_id=?1 AND {column}=?2"),
        [card, id],
        |row| row.get(0),
    )?)
}

fn assert_downstream_stale(conn: &rusqlite::Connection, card: &str) -> R {
    for (table, prefix, expected) in [
        ("workflow_board_review_runs", "review", "stale"),
        ("workflow_board_delivery_receipts", "delivery", "stale"),
        ("workflow_board_review_findings", "finding", "open"),
    ] {
        assert_eq!(
            status(conn, table, "id", card, &format!("{prefix}-{card}"))?,
            expected
        );
    }
    assert_eq!(
        status(conn, "workflow_board_approvals", "gate", card, "delivery")?,
        "stale"
    );
    Ok(())
}

fn link_current_product(conn: &rusqlite::Connection) -> R {
    use legion_contracts::workflow_board::product::ProductTargetAction;
    use legion_persistence::product_target_repo::{ProductTargetCommand, apply_product_command};
    let command = |id: &str, revision, baseline, action| ProductTargetCommand {
        project_id: "proj-1".into(),
        command_id: id.into(),
        actor_id: "product-owner".into(),
        session_id: "product-session".into(),
        expected_revision: revision,
        expected_baseline_id: baseline,
        action,
    };
    let target = serde_json::from_value(
        json!({"title":"Accepted product","purpose":"Preserve accepted intent","users":["Operators"],"outcomes":["Current behavior"],"constraints":[],"exclusions":[],"finishConditions":["Current behavior works"],"capabilities":[{"id":"cap","title":"Current capability","outcome":"Current behavior"}],"journeys":[],"requirements":[{"id":"req","capabilityId":"cap","statement":"Keep approved behavior","expectedObservation":"Current behavior remains"}]}),
    )?;
    let draft = apply_product_command(
        conn,
        &command(
            "product-save",
            0,
            None,
            ProductTargetAction::SaveDraft { target },
        ),
        NOW,
    )?
    .draft
    .ok_or("draft")?;
    apply_product_command(
        conn,
        &command(
            "product-submit",
            1,
            None,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        conn,
        &command(
            "product-accept",
            2,
            None,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            },
        ),
        NOW,
    )?;
    apply_product_command(
        conn,
        &command(
            "product-link",
            3,
            Some(draft.baseline_id),
            ProductTargetAction::LinkCard {
                card_id: "change".into(),
                capability_ids: vec!["cap".into()],
            },
        ),
        NOW,
    )?;
    Ok(())
}
