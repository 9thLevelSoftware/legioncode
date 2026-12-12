use super::*;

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
