use legion_contracts::workflow_board::product::{ProductTargetAction, ProductTargetContent};
use legion_persistence::product_target_repo::{
    ProductTargetCommand, ProductTargetError, apply_product_command, export_product_intent,
    get_accepted_product_baseline, get_product, restore_product_intent,
};
use legion_persistence::sqlite::{SqliteStore, read_recorded_migrations};
use legion_persistence::workflow_board_repo::{CreateCardInput, create_card};
use serde_json::json;

const NOW: &str = "2026-11-28T00:00:00Z";
type TestResult = Result<(), Box<dyn std::error::Error>>;

fn target() -> ProductTargetContent {
    serde_json::from_value(json!({
        "title": "Offline planner",
        "purpose": "Plan during a network outage",
        "users": ["Field staff"],
        "outcomes": ["Schedule work offline"],
        "constraints": ["Works without network"],
        "exclusions": ["Billing"],
        "finishConditions": ["Users can schedule and export offline"],
        "capabilities": [
            {"id":"schedule","title":"Schedule work","outcome":"A persistent local plan"},
            {"id":"export","title":"Export work","outcome":"A portable plan"}
        ],
        "journeys": [{
            "id":"plan","title":"Plan a shift","actor":"Field staff","trigger":"Shift starts",
            "steps":["Schedule tasks"],"successfulOutcome":"Tasks are saved",
            "failurePaths":["Retry a local write"],"capabilityIds":["schedule"]
        }],
        "requirements": [{
            "id":"offline","capabilityId":"schedule","statement":"Save offline",
            "expectedObservation":"Tasks reload offline"
        }]
    }))
    .expect("valid product fixture")
}

fn command(
    command_id: &str,
    expected_revision: u64,
    expected_baseline_id: Option<&str>,
    action: ProductTargetAction,
) -> ProductTargetCommand {
    ProductTargetCommand {
        command_id: command_id.to_owned(),
        project_id: "project".to_owned(),
        actor_id: "user".to_owned(),
        session_id: "session".to_owned(),
        expected_revision,
        expected_baseline_id: expected_baseline_id.map(str::to_owned),
        action,
    }
}

#[test]
fn target_review_requires_exact_scope_consistency_and_current_impact() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let apply = |id, rev, baseline, action| {
        apply_product_command(conn, &command(id, rev, baseline, action), NOW)
    };
    let save = |target| ProductTargetAction::SaveDraft { target };
    let submit = |id: &str| ProductTargetAction::SubmitDraft {
        baseline_id: id.to_owned(),
    };
    let accept = |draft: &legion_contracts::workflow_board::product::ProductTargetRevision| {
        ProductTargetAction::AcceptBaseline {
            baseline_id: draft.baseline_id.clone(),
            digest: draft.digest.clone(),
        }
    };
    let mut contradictory = target();
    contradictory
        .exclusions
        .push("  Schedule work  ".to_owned());
    let initial = apply("contradiction", 0, None, save(contradictory))?
        .draft
        .ok_or("draft")?;
    let error = apply(
        "contradiction-submit",
        1,
        None,
        submit(&initial.baseline_id),
    )
    .expect_err("explicitly excluded capability must not be submitted");
    assert!(matches!(error, ProductTargetError::InvalidInput(_)));
    assert!(error.to_string().contains("capability `schedule`"));

    let initial = apply("corrected", 1, None, save(target()))?
        .draft
        .ok_or("draft")?;
    apply("initial-submit", 2, None, submit(&initial.baseline_id))?;
    apply("initial-accept", 3, None, accept(&initial))?;
    let baseline = Some(initial.baseline_id.as_str());
    conn.execute(
        "INSERT INTO workflow_board_cards (card_id, project_id, title, stage, status, created_at, updated_at)
         VALUES ('impact-card', 'project', 'Implement offline', 'plan', 'active', ?1, ?1)",
        [NOW],
    )?;
    let mut revised = target();
    "Coordinate local schedules".clone_into(&mut revised.purpose);
    let proposed = apply("impact-draft", 4, baseline, save(revised.clone()))?
        .draft
        .ok_or("draft")?;
    apply("impact-submit", 5, baseline, submit(&proposed.baseline_id))?;
    let link = ProductTargetAction::LinkCard {
        card_id: "impact-card".to_owned(),
        capability_ids: vec!["schedule".to_owned()],
    };
    apply("change-impact", 6, baseline, link.clone())?;
    let error = apply("accept-stale-impact", 7, baseline, accept(&proposed))
        .expect_err("a recent CAS revision must not validate old reviewed impact");
    assert!(matches!(error, ProductTargetError::InvalidTransition(_)));
    assert!(error.to_string().contains("impact"));
    assert_eq!(
        get_product(conn, "project")?
            .accepted
            .ok_or("old acceptance")?
            .baseline_id,
        initial.baseline_id
    );

    let reviewed = apply("refresh-impact-draft", 7, baseline, save(revised))?
        .draft
        .ok_or("draft")?;
    apply(
        "refresh-impact-submit",
        8,
        baseline,
        submit(&reviewed.baseline_id),
    )?;
    apply("unchanged-link", 9, baseline, link)?;
    conn.execute(
        "UPDATE workflow_board_cards SET revision = revision + 1 WHERE card_id = 'impact-card'",
        [],
    )?;
    let result = apply("accept-current-impact", 10, baseline, accept(&reviewed))?;
    assert_eq!(
        result.accepted.ok_or("new acceptance")?.baseline_id,
        reviewed.baseline_id
    );
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises a single product lifecycle through approval, relinking, and portable recovery"
)]
fn accepted_intent_survives_new_drafts_and_reopen_with_explicit_coverage() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("statev2.sqlite");
    let store = SqliteStore::open(&path)?;
    let conn = store.connection();
    create_card(
        conn,
        &CreateCardInput {
            card_id: "card",
            revision_id: "card-rev",
            project_id: "project",
            title: "Implement scheduling",
            brief: "Make local plans durable",
            intake_goal: None,
            brief_path: None,
            brief_digest: None,
            input_paths_json: None,
            source_type: "idea",
            assistance_mode: "balanced",
            workspace_strategy_json: "{\"type\":\"root\"}",
            worktree_path: None,
            branch: None,
            model_selection_json: None,
            runtime_mode: None,
            interaction_mode: None,
            spec_json: "{}",
            spec_digest: None,
            wireframes_digest: None,
        },
        NOW,
    )?;
    assert_eq!(get_product(conn, "project")?.legacy_card_ids, ["card"]);

    let save = command(
        "save",
        0,
        None,
        ProductTargetAction::SaveDraft { target: target() },
    );
    let draft = apply_product_command(conn, &save, NOW)?
        .draft
        .expect("saved draft");
    assert_eq!(
        draft.digest,
        "sha256:f40b138cf472dcec78003956f00d04f10801dc7563d6592d686b2f18e896d31e"
    );
    let baseline_id = &draft.baseline_id;
    let submitted = apply_product_command(
        conn,
        &command(
            "submit",
            1,
            None,
            ProductTargetAction::SubmitDraft {
                baseline_id: baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    let submitted = submitted.draft.expect("submitted candidate");
    let accept = command(
        "accept",
        2,
        None,
        ProductTargetAction::AcceptBaseline {
            baseline_id: baseline_id.clone(),
            digest: submitted.digest.clone(),
        },
    );
    let accepted = apply_product_command(conn, &accept, NOW)?;
    let linked = apply_product_command(
        conn,
        &command(
            "link",
            3,
            Some(baseline_id),
            ProductTargetAction::LinkCard {
                card_id: "card".to_owned(),
                capability_ids: vec!["schedule".to_owned()],
            },
        ),
        NOW,
    )?;
    assert_eq!(linked.coverage.len(), 2);
    assert_eq!(linked.coverage[0].capability_id, "export");
    assert_eq!(linked.coverage[0].card_ids, Vec::<String>::new());
    assert_eq!(linked.coverage[1].card_ids, ["card"]);
    assert_eq!(linked.legacy_card_ids, Vec::<String>::new());

    let mut reduced = target();
    reduced.capabilities.retain(|item| item.id == "schedule");
    reduced.capabilities[0].outcome = "A synchronized local plan".to_owned();
    let revise = command(
        "revise",
        4,
        Some(baseline_id),
        ProductTargetAction::SaveDraft { target: reduced },
    );
    apply_product_command(conn, &revise, NOW)?;
    assert!(matches!(
        apply_product_command(
            conn,
            &command(
                "stale",
                4,
                Some(baseline_id),
                ProductTargetAction::SubmitDraft {
                    baseline_id: "stale".to_owned(),
                }
            ),
            NOW
        ),
        Err(ProductTargetError::RevisionConflict { .. })
    ));
    assert_eq!(apply_product_command(conn, &accept, NOW)?, accepted);
    let mut changed_replay = accept;
    changed_replay.session_id = "another-session".to_owned();
    assert!(matches!(
        apply_product_command(conn, &changed_replay, NOW),
        Err(ProductTargetError::CommandConflict { .. })
    ));

    store.close()?;
    let reopened = SqliteStore::open(&path)?;
    let conn = reopened.connection();
    let current = get_product(conn, "project")?;
    assert_eq!(current.accepted, accepted.accepted);
    assert_eq!(current.coverage, linked.coverage);
    let revised = current.draft.expect("unreviewed draft");
    assert_eq!(revised.target.capabilities.len(), 1);
    assert_eq!(revised.parent_baseline_id.as_ref(), Some(baseline_id));

    let submit = ProductTargetAction::SubmitDraft {
        baseline_id: revised.baseline_id.clone(),
    };
    assert!(matches!(
        apply_product_command(conn, &command("wrong-parent", 5, None, submit.clone()), NOW),
        Err(ProductTargetError::BaselineConflict { .. })
    ));
    apply_product_command(
        conn,
        &command("resubmit", 5, Some(baseline_id), submit),
        NOW,
    )?;
    let wrong_digest = ProductTargetAction::AcceptBaseline {
        baseline_id: revised.baseline_id.clone(),
        digest: submitted.digest,
    };
    assert!(matches!(
        apply_product_command(
            conn,
            &command("wrong-digest", 6, Some(baseline_id), wrong_digest),
            NOW
        ),
        Err(ProductTargetError::InvalidTransition(_))
    ));
    let accept_revision = ProductTargetAction::AcceptBaseline {
        baseline_id: revised.baseline_id,
        digest: revised.digest,
    };
    let new = apply_product_command(
        conn,
        &command("accept-revision", 6, Some(baseline_id), accept_revision),
        NOW,
    )?;
    assert_eq!(new.coverage.len(), 1);
    assert_eq!(new.coverage[0].card_ids, Vec::<String>::new());
    assert_eq!(new.legacy_card_ids, ["card"]);
    assert_eq!(
        get_accepted_product_baseline(conn, "project", baseline_id)?,
        accepted.accepted
    );
    assert!(
        read_recorded_migrations(&path)
            .expect("migration ledger")
            .iter()
            .any(|migration| migration.migration_id == 115 && migration.name == "ProductTarget")
    );
    let new_baseline_id = &new
        .accepted
        .as_ref()
        .expect("accepted revision")
        .baseline_id;
    let link = command(
        "export-link",
        7,
        Some(new_baseline_id),
        ProductTargetAction::LinkCard {
            card_id: "card".to_owned(),
            capability_ids: vec!["schedule".to_owned()],
        },
    );
    assert_eq!(
        apply_product_command(conn, &link, NOW)?.coverage[0].card_ids,
        ["card"]
    );
    let mut working_draft = target();
    working_draft.title = "Draft portability".to_owned();
    let source = apply_product_command(
        conn,
        &command(
            "export-draft",
            8,
            Some(new_baseline_id),
            ProductTargetAction::SaveDraft {
                target: working_draft,
            },
        ),
        NOW,
    )?;
    let bundle = export_product_intent(conn, "project")?.expect("portable intent");
    let bundle_json = serde_json::to_value(&bundle)?;
    let destination = SqliteStore::open_in_memory()?;
    let restored = restore_product_intent(
        destination.connection(),
        "restored",
        &serde_json::from_value(bundle_json.clone())?,
    )?;
    assert_eq!(restored.project_id, "restored");
    assert_eq!(restored.accepted, source.accepted);
    assert_eq!(restored.draft, source.draft);
    assert_eq!(
        get_accepted_product_baseline(destination.connection(), "restored", baseline_id)?,
        accepted.accepted,
    );
    assert!(
        restored
            .coverage
            .iter()
            .all(|item| item.card_ids.is_empty())
    );
    assert_eq!(
        destination.connection().query_row(
            "SELECT COUNT(*) FROM product_command_receipts WHERE project_id = 'restored'",
            [],
            |row| row.get::<_, u64>(0),
        )?,
        0
    );
    let reexported = serde_json::to_value(
        export_product_intent(destination.connection(), "restored")?.expect("re-exported intent"),
    )?;
    assert_eq!(
        reexported["intent"]["acceptedHistory"],
        bundle_json["intent"]["acceptedHistory"]
    );
    assert_eq!(
        reexported["intent"]["draft"],
        bundle_json["intent"]["draft"]
    );
    assert!(restore_product_intent(destination.connection(), "restored", &bundle).is_err());

    let mut corrupted = bundle_json;
    corrupted["checksum"] = json!("sha256:corrupted");
    assert!(
        restore_product_intent(
            destination.connection(),
            "corrupt",
            &serde_json::from_value(corrupted)?,
        )
        .is_err()
    );
    assert_eq!(
        get_product(destination.connection(), "corrupt")?.revision,
        0
    );
    assert!(export_product_intent(destination.connection(), "corrupt")?.is_none());
    Ok(())
}

#[test]
fn milestones_preserve_exact_capability_membership_in_portable_baselines() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let draft = |milestones| -> serde_json::Result<ProductTargetAction> {
        let mut content = serde_json::to_value(target())?;
        content["milestones"] = milestones;
        Ok(ProductTargetAction::SaveDraft {
            target: serde_json::from_value(content)?,
        })
    };
    let invalid = draft(json!([{"id":"first","title":"First","capabilityIds":["missing"]}]))?;
    assert!(matches!(
        apply_product_command(conn, &command("bad-member", 0, None, invalid), NOW),
        Err(ProductTargetError::InvalidInput(_))
    ));

    let empty = draft(json!([{"id":"first","title":"First","capabilityIds":[]}]))?;
    let saved = apply_product_command(conn, &command("empty", 0, None, empty), NOW)?;
    let submit = |baseline_id| ProductTargetAction::SubmitDraft { baseline_id };
    assert!(matches!(
        apply_product_command(
            conn,
            &command(
                "submit-empty",
                1,
                None,
                submit(saved.draft.expect("draft").baseline_id)
            ),
            NOW,
        ),
        Err(ProductTargetError::InvalidInput(_))
    ));

    let overlapping = draft(json!([
        {"id":"second","title":"Second","capabilityIds":["schedule"]},
        {"id":"first","title":"First","capabilityIds":["schedule","export","schedule"]},
    ]))?;
    let saved = apply_product_command(conn, &command("overlap", 1, None, overlapping), NOW)?;
    let proposed = saved.draft.expect("milestone draft");
    apply_product_command(
        conn,
        &command(
            "submit-overlap",
            2,
            None,
            submit(proposed.baseline_id.clone()),
        ),
        NOW,
    )?;
    let accepted = apply_product_command(
        conn,
        &command(
            "accept-overlap",
            3,
            None,
            ProductTargetAction::AcceptBaseline {
                baseline_id: proposed.baseline_id.clone(),
                digest: proposed.digest,
            },
        ),
        NOW,
    )?
    .accepted
    .expect("accepted milestone");
    assert_eq!(
        serde_json::to_value(&accepted.target)?["milestones"],
        json!([
            {"id":"first","title":"First","capabilityIds":["export","schedule"]},
            {"id":"second","title":"Second","capabilityIds":["schedule"]},
        ])
    );
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM product_baseline_capability_references
             WHERE project_id = 'project' AND baseline_id = ?1 AND member_kind = 'milestone'",
            [&accepted.baseline_id],
            |row| row.get::<_, u64>(0),
        )?,
        3
    );
    let changed = draft(json!([{"id":"first","title":"First","capabilityIds":["export"]}]))?;
    let source = apply_product_command(
        conn,
        &command("change-membership", 4, Some(&accepted.baseline_id), changed),
        NOW,
    )?;
    assert_eq!(source.accepted.as_ref(), Some(&accepted));
    let bundle = export_product_intent(conn, "project")?.expect("bundle");
    let restored = restore_product_intent(conn, "restore", &bundle)?;
    assert_eq!(restored.accepted, source.accepted);
    assert_eq!(restored.draft, source.draft);
    Ok(())
}
