use super::*;

fn pending(
    conn: &Connection,
) -> TestResult<(
    String,
    legion_contracts::workflow_board::design::ProductDesignRevision,
)> {
    let baseline = accept_target(conn)?;
    let accepted = accept_design(conn, &baseline, "impact-origin")?;
    conn.execute("UPDATE product_design_revisions SET review_json=json_remove(review_json,'$.downstreamImpactDigest') WHERE design_id=?1",[&accepted])?;
    let legacy = get_design(conn, "project")?
        .accepted
        .ok_or("accepted legacy")?;
    assert!(
        legacy
            .review
            .ok_or("legacy review")?
            .downstream_impact_digest
            .is_none()
    );
    conn.execute_batch("CREATE TRIGGER hold_impact_accept BEFORE UPDATE OF accepted_at ON product_design_revisions WHEN NEW.accepted_at IS NOT NULL BEGIN SELECT RAISE(ABORT,'hold reviewed draft'); END;")?;
    assert!(accept_design(conn, &baseline, "impact-next").is_err());
    conn.execute_batch("DROP TRIGGER hold_impact_accept;")?;
    Ok((
        baseline,
        get_design(conn, "project")?.draft.ok_or("pending")?,
    ))
}

fn review_command(
    conn: &Connection,
    baseline: &str,
    draft: &legion_contracts::workflow_board::design::ProductDesignRevision,
    expected: Option<String>,
) -> TestResult<ProductDesignCommandInput> {
    Ok(ProductDesignCommandInput {
        project_id: ProjectId::new("project")?,
        command_id: "inspect-impact".into(),
        expected_revision: get_design(conn, "project")?.revision,
        expected_baseline_id: Some(baseline.into()),
        action: ProductDesignAction::RecordReview {
            design_id: draft.design_id.clone(),
            digest: draft.digest.clone(),
            expected_downstream_impact_digest: expected,
            review: draft.review.as_ref().ok_or("review")?.content.clone(),
        },
    })
}

#[test]
fn pending_design_review_binds_inspected_plan_and_refuses_unbound_legacy_review() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let (baseline, draft) = pending(conn)?;
    let empty = get_design(conn, "project")?
        .downstream_impact
        .ok_or("impact")?
        .digest;
    let stale_empty = review_command(
        conn,
        &baseline,
        &draft,
        Some(format!("sha256:{}", "0".repeat(64))),
    )?;
    assert!(apply_design_command(conn, &stale_empty, "reviewer", "session", NOW).is_err());
    seed_plan(conn, "impact-work", true)?;
    for expected in [None, empty] {
        let command = review_command(conn, &baseline, &draft, expected)?;
        assert!(apply_design_command(conn, &command, "reviewer", "session", NOW).is_err());
    }
    let impact = get_design(conn, "project")?
        .downstream_impact
        .ok_or("impact")?;
    assert!(impact.complete);
    assert_eq!(impact.affected_work[0].card_id, "impact-work");
    assert_eq!(impact.affected_work[0].capability_ids, vec!["itinerary"]);
    let command = review_command(conn, &baseline, &draft, impact.digest)?;
    let refreshed = apply_design_command(conn, &command, "reviewer", "session", NOW)?;
    conn.execute("UPDATE workflow_board_cards SET plan_json='{\"changed\":true}' WHERE card_id='impact-work'",[])?;
    let accept = ProductDesignCommandInput {
        command_id: "accept-impact".into(),
        expected_revision: refreshed.revision,
        action: ProductDesignAction::AcceptDesign {
            design_id: draft.design_id.clone(),
            digest: draft.digest.clone(),
        },
        ..command.clone()
    };
    assert!(apply_design_command(conn, &accept, "reviewer", "session", NOW).is_err());
    conn.execute("UPDATE product_design_revisions SET review_json=json_remove(review_json,'$.downstreamImpactDigest') WHERE design_id=?1",[&draft.design_id])?;
    assert!(apply_design_command(conn, &accept, "reviewer", "session", NOW).is_err());
    let mut refresh = review_command(
        conn,
        &baseline,
        &draft,
        get_design(conn, "project")?
            .downstream_impact
            .and_then(|value| value.digest),
    )?;
    refresh.command_id = "refresh-impact".into();
    let current = apply_design_command(conn, &refresh, "reviewer", "session", NOW)?;
    let accepted = apply_design_command(
        conn,
        &ProductDesignCommandInput {
            expected_revision: current.revision,
            ..accept
        },
        "reviewer",
        "session",
        NOW,
    )?;
    assert_eq!(
        accepted.accepted.ok_or("accepted")?.design_id,
        draft.design_id
    );
    assert_eq!(
        plan_and_check(conn, "impact-work")?,
        ("stale".into(), "stale".into())
    );
    let mut collision = refresh;
    if let ProductDesignAction::RecordReview { review, .. } = &mut collision.action {
        review.scope = "different scope".into();
    }
    assert!(apply_design_command(conn, &collision, "reviewer", "session", NOW).is_err());
    Ok(())
}

#[test]
fn oversized_design_impact_is_visible_but_cannot_be_reviewed_or_accepted() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let (baseline, draft) = pending(conn)?;
    conn.execute_batch("WITH RECURSIVE n(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<101) INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,revision,created_at,updated_at,system_design_required) SELECT 'impact-'||x,'project','bounded','plan','active',1,'2026-11-28T21:00:00Z','2026-11-28T21:00:00Z',1 FROM n;")?;
    let before = get_design(conn, "project")?;
    let impact = before.downstream_impact.ok_or("impact")?;
    assert!(!impact.complete);
    assert!(impact.digest.is_none());
    assert_eq!(impact.affected_work.len(), 0);
    assert!(
        impact
            .diagnostic
            .ok_or("diagnostic")?
            .contains("100 affected cards")
    );
    let command = review_command(conn, &baseline, &draft, None)?;
    assert!(apply_design_command(conn, &command, "reviewer", "session", NOW).is_err());
    let accept = ProductDesignCommandInput {
        action: ProductDesignAction::AcceptDesign {
            design_id: draft.design_id,
            digest: draft.digest,
        },
        ..command
    };
    assert!(apply_design_command(conn, &accept, "reviewer", "session", NOW).is_err());
    assert_eq!(get_design(conn, "project")?.revision, before.revision);
    Ok(())
}

#[test]
fn oversized_plan_dependency_does_not_become_a_partial_design_review() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let (baseline, draft) = pending(conn)?;
    seed_plan(conn, "oversized-work", true)?;
    conn.execute(
        "UPDATE workflow_board_cards SET plan_json=?1 WHERE card_id='oversized-work'",
        ["x".repeat(1_048_577)],
    )?;
    let impact = get_design(conn, "project")?
        .downstream_impact
        .ok_or("impact")?;
    assert!(!impact.complete);
    assert!(impact.digest.is_none());
    assert_eq!(impact.affected_work.len(), 0);
    assert!(
        apply_design_command(
            conn,
            &review_command(conn, &baseline, &draft, None)?,
            "reviewer",
            "session",
            NOW
        )
        .is_err()
    );
    Ok(())
}
#[test]
fn aggregate_private_impact_is_refused_before_materializing_work() -> TestResult {
    for (field, count, bytes) in [("plan", 3, 1_000_000), ("approval", 5, 110_000)] {
        let store = SqliteStore::open_in_memory()?;
        let conn = store.connection();
        let (baseline, draft) = pending(conn)?;
        for index in 0..count {
            let card = format!("private-{index}");
            seed_plan(conn, &card, true)?;
            if field == "plan" {
                conn.execute(
                    "UPDATE workflow_board_cards SET plan_json=?1 WHERE card_id=?2",
                    params![
                        serde_json::to_string(&json!({"strategyRationale":"x".repeat(bytes)}))?,
                        card
                    ],
                )?;
            } else {
                conn.execute(
                    "UPDATE workflow_board_approvals SET metadata_json=?1 WHERE card_id=?2",
                    params![
                        serde_json::to_string(&json!({"review":"x".repeat(bytes)}))?,
                        card
                    ],
                )?;
            }
        }
        let impact = get_design(conn, "project")?
            .downstream_impact
            .ok_or("impact")?;
        assert!(!impact.complete, "{field} aggregate must be bounded");
        assert!(impact.digest.is_none());
        assert!(
            impact.affected_work.is_empty(),
            "No private work payload should be fetched first"
        );
        assert!(impact.diagnostic.ok_or("diagnostic")?.contains("private"));
        assert!(
            apply_design_command(
                conn,
                &review_command(conn, &baseline, &draft, None)?,
                "reviewer",
                "session",
                NOW
            )
            .is_err()
        );
        conn.execute(
            "UPDATE workflow_board_cards SET plan_json=NULL WHERE project_id='project'",
            [],
        )?;
        conn.execute("UPDATE workflow_board_approvals SET metadata_json='{}'", [])?;
        let restored = get_design(conn, "project")?
            .downstream_impact
            .ok_or("restored")?;
        assert!(restored.complete);
        assert_eq!(restored.affected_work.len(), count);
        apply_design_command(
            conn,
            &review_command(conn, &baseline, &draft, restored.digest)?,
            "reviewer",
            "session",
            NOW,
        )?;
    }
    Ok(())
}
