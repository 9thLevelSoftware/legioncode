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

#[test]
fn explicit_defect_retry_requires_a_nonempty_reason() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "defect-reason")?;
    conn.execute("UPDATE workflow_board_tasks SET status='failed' WHERE card_id='defect-reason' AND task_id='TSK-1'",[])?;
    for reason in [None, Some("  ")] {
        let mut request = retry(
            "defect-reason",
            revision,
            "task",
            Some("TSK-1"),
            Some("defect"),
        );
        request.reason = reason;
        assert!(
            retry_step(conn, &request, NOW).is_err(),
            "an explicitly classified defect correction requires a reason"
        );
    }
    assert_eq!(
        conn.query_row(
            "SELECT revision FROM workflow_board_cards WHERE card_id='defect-reason'",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        revision
    );
    Ok(())
}

#[test]
fn defect_task_correction_stales_only_own_downstream_evidence_without_dispatch() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    setup_approved_execute_card(conn, "unrelated")?;
    seed_evidence(conn, "change")?;
    seed_evidence(conn, "unrelated")?;
    conn.execute("UPDATE workflow_board_tasks SET status='failed' WHERE card_id='change' AND task_id='TSK-1'",[])?;
    retry_step(
        conn,
        &retry("change", revision, "task", Some("TSK-1"), Some("defect")),
        NOW,
    )?;
    assert_eq!(
        status(conn, "workflow_board_tasks", "task_id", "change", "TSK-1")?,
        "todo"
    );
    for check in ["chk-1", "chk-2"] {
        assert_eq!(
            status(
                conn,
                "workflow_board_planned_checks",
                "check_id",
                "change",
                check
            )?,
            "stale"
        );
        assert_eq!(
            status(
                conn,
                "workflow_board_check_receipts",
                "check_id",
                "change",
                check
            )?,
            "stale"
        );
        assert_eq!(
            status(
                conn,
                "workflow_board_check_receipts",
                "check_id",
                "unrelated",
                check
            )?,
            "passed"
        );
    }
    for criterion in ["AC-01", "AC-02", "AC-command", "AC-unrelated"] {
        assert_eq!(
            status(
                conn,
                "workflow_board_ac_evidence",
                "criterion_id",
                "change",
                criterion
            )?,
            "stale"
        );
    }

    for gate in ["spec", "plan"] {
        assert_eq!(
            status(conn, "workflow_board_approvals", "gate", "change", gate)?,
            "valid"
        );
    }
    assert_eq!(
        status(
            conn,
            "workflow_board_delivery_receipts",
            "id",
            "unrelated",
            "delivery-unrelated"
        )?,
        "valid"
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_stage_runs",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    let payload: String = conn.query_row(
        "SELECT payload_json FROM workflow_board_revisions WHERE id='revision-retry'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        serde_json::from_str::<Value>(&payload)?["changeDisposition"],
        "defect"
    );
    assert_downstream_stale(conn, "change")?;
    Ok(())
}

#[test]
fn defect_check_retry_preserves_unrelated_checks_and_observations() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    seed_evidence(conn, "change")?;
    retry_step(
        conn,
        &retry("change", revision, "check", Some(" chk-1 "), Some("defect")),
        NOW,
    )?;
    assert_eq!(
        status(
            conn,
            "workflow_board_planned_checks",
            "check_id",
            "change",
            "chk-1"
        )?,
        "pending"
    );
    assert_eq!(
        status(
            conn,
            "workflow_board_check_receipts",
            "check_id",
            "change",
            "chk-1"
        )?,
        "stale"
    );

    assert_eq!(
        status(
            conn,
            "workflow_board_planned_checks",
            "check_id",
            "change",
            "chk-2"
        )?,
        "passed"
    );
    assert_eq!(
        status(
            conn,
            "workflow_board_check_receipts",
            "check_id",
            "change",
            "chk-2"
        )?,
        "passed"
    );
    for criterion in ["AC-01", "AC-command"] {
        assert_eq!(
            status(
                conn,
                "workflow_board_ac_evidence",
                "criterion_id",
                "change",
                criterion
            )?,
            "stale"
        );
    }
    for criterion in ["AC-02", "AC-unrelated"] {
        assert_eq!(
            status(
                conn,
                "workflow_board_ac_evidence",
                "criterion_id",
                "change",
                criterion
            )?,
            "pass"
        );
    }

    assert_downstream_stale(conn, "change")?;
    Ok(())
}

#[test]
fn implementation_refinement_requires_plan_reapproval_and_records_its_classification() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    assert!(
        propose_amendment(
            conn,
            &amendment(revision, "spec", "implementationRefinement"),
            NOW
        )
        .is_err()
    );
    assert!(
        retry_step(
            conn,
            &retry(
                "change",
                revision,
                "check",
                Some("chk-1"),
                Some("implementationRefinement")
            ),
            NOW
        )
        .is_err()
    );
    let updated = propose_amendment(
        conn,
        &amendment(revision, "plan", "implementationRefinement"),
        NOW,
    )?;
    assert_eq!(updated.planning.card_detail.card.stage, "plan");
    assert_eq!(
        status(conn, "workflow_board_approvals", "gate", "change", "spec")?,
        "valid"
    );
    assert_eq!(
        status(conn, "workflow_board_approvals", "gate", "change", "plan")?,
        "stale"
    );
    for (table, column, id) in [
        (
            "workflow_board_amendments",
            "proposed_changes_json",
            "amendment",
        ),
        (
            "workflow_board_revisions",
            "payload_json",
            "revision-amendment",
        ),
    ] {
        let payload: String = conn.query_row(
            &format!("SELECT {column} FROM {table} WHERE id=?1"),
            [id],
            |row| row.get(0),
        )?;
        assert_eq!(
            serde_json::from_str::<Value>(&payload)?["changeDisposition"],
            "implementationRefinement"
        );
    }
    Ok(())
}

#[test]
fn classification_routes_are_not_interchangeable_and_unlinked_intent_requires_spec() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    assert!(propose_amendment(conn, &amendment(revision, "plan", "defect"), NOW).is_err());
    assert!(propose_amendment(conn, &amendment(revision, "plan", "intentChange"), NOW).is_err());
    assert!(
        retry_step(
            conn,
            &retry("change", revision, "review", None, Some("defect")),
            NOW
        )
        .is_err()
    );
    let updated = propose_amendment(conn, &amendment(revision, "spec", "intentChange"), NOW)?;
    assert_eq!(updated.planning.card_detail.card.stage, "spec");
    assert_eq!(
        status(conn, "workflow_board_approvals", "gate", "change", "spec")?,
        "stale"
    );
    Ok(())
}

#[test]
fn defect_retry_preserves_contract_violation_and_completed_card_guards() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    conn.execute("UPDATE workflow_board_tasks SET status='failed' WHERE card_id='change' AND task_id='TSK-1'",[])?;
    conn.execute("INSERT INTO workflow_board_contract_violations(id,card_id,task_id,card_revision,status,created_at,updated_at) VALUES('violation','change','TSK-1',4,'violation_pending',?1,?1)",[NOW])?;
    assert!(
        retry_step(
            conn,
            &retry("change", revision, "task", Some("TSK-1"), Some("defect")),
            NOW
        )
        .is_err()
    );
    assert_eq!(
        status(
            conn,
            "workflow_board_contract_violations",
            "id",
            "change",
            "violation"
        )?,
        "violation_pending"
    );
    for card_status in ["completed", "shipped"] {
        conn.execute(
            "UPDATE workflow_board_cards SET status=?1 WHERE card_id='change'",
            [card_status],
        )?;
        assert!(
            retry_step(
                conn,
                &retry("change", revision, "check", Some("chk-1"), Some("defect")),
                NOW
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn omitted_classification_retains_legacy_retry_evidence_behavior() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    seed_evidence(conn, "change")?;
    conn.execute("UPDATE workflow_board_tasks SET status='failed' WHERE card_id='change' AND task_id='TSK-1'",[])?;
    let mut request = retry("change", revision, "task", Some("TSK-1"), None);
    request.reason = None;
    retry_step(conn, &request, NOW)?;
    assert_eq!(
        status(
            conn,
            "workflow_board_check_receipts",
            "check_id",
            "change",
            "chk-1"
        )?,
        "passed"
    );
    assert_eq!(
        status(conn, "workflow_board_approvals", "gate", "change", "plan")?,
        "valid"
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

#[test]
fn product_linked_intent_change_requires_product_revision_without_local_mutation() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    setup_approved_execute_card(conn, "change")?;
    link_current_product(conn)?;
    let revision: i64 = conn.query_row(
        "SELECT revision FROM workflow_board_cards WHERE card_id='change'",
        [],
        |row| row.get(0),
    )?;
    let product_before = legion_persistence::product_target_repo::get_product(conn, "proj-1")?;
    let error = propose_amendment(conn, &amendment(revision, "spec", "intentChange"), NOW)
        .expect_err("linked intent must use Product authority");
    assert!(
        error.to_string().to_ascii_lowercase().contains("product"),
        "{error}"
    );
    assert_eq!(
        legion_persistence::product_target_repo::get_product(conn, "proj-1")?,
        product_before
    );
    assert_eq!(
        conn.query_row(
            "SELECT revision FROM workflow_board_cards WHERE card_id='change'",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        revision
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_amendments WHERE card_id='change'",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}

#[test]
fn newly_governed_unlinked_intent_change_also_requires_product_authority() -> R {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let revision = setup_approved_execute_card(conn, "change")?;
    conn.execute(
        "UPDATE workflow_board_cards SET system_design_required=1 WHERE card_id='change'",
        [],
    )?;
    let error = propose_amendment(conn, &amendment(revision, "spec", "intentChange"), NOW)
        .expect_err("governed unlinked cards require Product authority");
    assert!(
        error.to_string().to_ascii_lowercase().contains("product"),
        "{error}"
    );
    assert_eq!(
        conn.query_row(
            "SELECT revision FROM workflow_board_cards WHERE card_id='change'",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        revision
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_amendments WHERE card_id='change'",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}
