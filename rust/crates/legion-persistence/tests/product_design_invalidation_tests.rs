use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::design::{ProductDesignAction, ProductDesignCommandInput};
use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_persistence::SqliteStore;
use legion_persistence::product_design_repo::{apply_design_command, get_design};
use legion_persistence::product_target_repo::{ProductTargetCommand, apply_product_command};
use rusqlite::{Connection, params};
use serde_json::json;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-28T21:00:00Z";

#[test]
fn portable_design_restores_accepted_draft_and_review_without_arming_work() -> TestResult {
    use legion_persistence::product_target_repo::{export_product_intent, restore_product_intent};
    let source = SqliteStore::open_in_memory()?;
    let baseline = accept_target(source.connection())?;
    accept_design(source.connection(), &baseline, "accepted")?;
    let baseline = accept_target(source.connection())?;
    let before = get_design(source.connection(), "project")?;
    let mut content = before.accepted.as_ref().ok_or("accepted")?.content.clone();
    content.title = "Proposed revision".into();
    let command = ProductDesignCommandInput {
        project_id: ProjectId::new("project")?,
        command_id: "draft-next".into(),
        expected_revision: before.revision,
        expected_baseline_id: Some(baseline),
        action: ProductDesignAction::SaveDraft { content },
    };
    apply_design_command(
        source.connection(),
        &command,
        "second-author",
        "second-session",
        NOW,
    )?;
    let draft = get_design(source.connection(), "project")?
        .draft
        .ok_or("draft")?;
    for (index,action) in [ProductDesignAction::SubmitDraft{design_id:draft.design_id.clone()},ProductDesignAction::RecordReview{expected_downstream_impact_digest:None,design_id:draft.design_id.clone(),digest:draft.digest.clone(),review:serde_json::from_value(json!({"scope":"Proposed revision","procedure":"Inspect all seven areas","findings":[{"id":"repair","summary":"Clarify recovery","blocking":true}],"limitations":"Design only"}))?},ProductDesignAction::RecordReview{expected_downstream_impact_digest:None,design_id:draft.design_id,digest:draft.digest,review:serde_json::from_value(json!({"scope":"Proposed revision","procedure":"Recheck recovery and all seven areas","findings":[],"limitations":"Design only"}))?}].into_iter().enumerate() {
        let input=ProductDesignCommandInput{project_id:ProjectId::new("project")?,command_id:format!("draft-review-{index}"),expected_revision:get_design(source.connection(),"project")?.revision,expected_baseline_id:command.expected_baseline_id.clone(),action};
        apply_design_command(source.connection(),&input,"independent-reviewer","review-session",NOW)?;
    }
    let expected = get_design(source.connection(), "project")?;
    let bundle = export_product_intent(source.connection(), "project")?.ok_or("export")?;
    assert_eq!(serde_json::to_value(&bundle)?["schemaVersion"], 2);
    assert!(
        serde_json::to_value(&bundle)?["intent"]["design"].is_object(),
        "opaque intent must retain Design through supported client projections"
    );
    assert!(serde_json::to_value(&bundle)?.get("design").is_none());
    let mut corrupted = serde_json::to_value(&bundle)?;
    corrupted["intent"]["design"]["revisions"][0]["baselineId"] = json!("unrelated-baseline");
    let rejected = SqliteStore::open_in_memory()?;
    assert!(
        restore_product_intent(
            rejected.connection(),
            "failed-destination",
            &serde_json::from_value(corrupted)?
        )
        .is_err()
    );
    assert!(export_product_intent(rejected.connection(), "failed-destination")?.is_none());
    rejected.connection().execute_batch("CREATE TRIGGER refuse_design_restore BEFORE INSERT ON product_design_reviews BEGIN SELECT RAISE(ABORT,'restore failure'); END;")?;
    assert!(restore_product_intent(rejected.connection(), "failed-destination", &bundle).is_err());
    assert!(export_product_intent(rejected.connection(), "failed-destination")?.is_none());
    assert_eq!(
        rejected.connection().query_row(
            "SELECT COUNT(*) FROM product_design_revisions",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    let destination = SqliteStore::open_in_memory()?;
    restore_product_intent(destination.connection(), "new-project", &bundle)?;
    let actual = get_design(destination.connection(), "new-project")?;
    assert_eq!(actual.accepted, expected.accepted);
    assert_eq!(actual.draft, expected.draft);
    assert_eq!(actual.revision, expected.revision);
    let reexported =
        export_product_intent(destination.connection(), "new-project")?.ok_or("reexport")?;
    assert_eq!(
        serde_json::to_value(reexported)?["intent"]["design"],
        serde_json::to_value(&bundle)?["intent"]["design"]
    );
    assert_eq!(
        destination.connection().query_row(
            "SELECT COUNT(*) FROM product_design_reviews WHERE project_id='new-project'",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        3
    );
    assert_eq!(
        destination.connection().query_row(
            "SELECT COUNT(*) FROM product_design_command_receipts",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    assert_eq!(
        destination.connection().query_row(
            "SELECT COUNT(*) FROM workflow_execution_objectives",
            [],
            |row| row.get::<_, u64>(0)
        )?,
        0
    );
    Ok(())
}

#[test]
fn replacing_an_accepted_design_invalidates_linked_plans_and_evidence_atomically() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let baseline = accept_target(conn)?;
    seed_plan(conn, "linked", true)?;
    seed_plan(conn, "unlinked", false)?;
    seed_plan(conn, "governed", false)?;
    conn.execute(
        "UPDATE workflow_board_cards SET system_design_required = 1 WHERE card_id = 'governed'",
        [],
    )?;
    let first = accept_design(conn, &baseline, "first")?;
    assert_eq!(
        plan_and_check(conn, "linked")?,
        ("valid".to_owned(), "passed".to_owned())
    );
    let accepted = get_design(conn, "project")?
        .accepted
        .ok_or("first accepted design")?;
    assert_eq!(
        plan_and_check(conn, "governed")?,
        ("valid".to_owned(), "passed".to_owned())
    );
    conn.execute_batch("CREATE TRIGGER refuse_design_invalidation BEFORE UPDATE ON workflow_board_planned_checks WHEN NEW.status = 'stale' BEGIN SELECT RAISE(ABORT,'invalidation failure'); END;")?;
    assert!(accept_design(conn, &baseline, "second").is_err());
    assert_eq!(
        get_design(conn, "project")?.accepted.as_ref(),
        Some(&accepted)
    );
    assert_eq!(
        plan_and_check(conn, "linked")?,
        ("valid".to_owned(), "passed".to_owned())
    );
    conn.execute_batch("DROP TRIGGER refuse_design_invalidation;")?;
    let candidate = get_design(conn, "project")?;
    let candidate_design = candidate.draft.ok_or("replacement design")?;
    let replace = ProductDesignCommandInput {
        project_id: ProjectId::new("project")?,
        command_id: "second-accept".to_owned(),
        expected_revision: candidate.revision,
        expected_baseline_id: Some(baseline.clone()),
        action: ProductDesignAction::AcceptDesign {
            design_id: candidate_design.design_id.clone(),
            digest: candidate_design.digest,
        },
    };
    apply_design_command(conn, &replace, "reviewer", "session", NOW)?;
    let second = candidate_design.design_id;
    assert_ne!(first, second);
    assert_eq!(
        plan_and_check(conn, "linked")?,
        ("stale".to_owned(), "stale".to_owned())
    );
    assert_eq!(
        plan_and_check(conn, "unlinked")?,
        ("valid".to_owned(), "passed".to_owned())
    );
    assert_eq!(
        plan_and_check(conn, "governed")?,
        ("stale".to_owned(), "stale".to_owned())
    );
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM product_design_revisions WHERE project_id = 'project' AND design_id = ?1 AND accepted_by IS NOT NULL",[accepted.design_id],|row| row.get::<_,u64>(0))?,1);
    let revision = get_design(conn, "project")?.revision;
    let replay = ProductDesignCommandInput {
        project_id: ProjectId::new("project")?,
        command_id: "second-accept".to_owned(),
        expected_revision: revision - 1,
        expected_baseline_id: Some(baseline),
        action: ProductDesignAction::AcceptDesign {
            design_id: second.clone(),
            digest: get_design(conn, "project")?
                .accepted
                .ok_or("accepted")?
                .digest,
        },
    };
    apply_design_command(conn, &replay, "reviewer", "session", NOW)?;
    assert_eq!(
        plan_and_check(conn, "unlinked")?,
        ("valid".to_owned(), "passed".to_owned())
    );
    assert_eq!(get_design(conn, "project")?.revision, revision);
    Ok(())
}

#[test]
fn product_replacement_invalidates_new_governed_unlinked_cards_only() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    accept_target(conn)?;
    seed_plan(conn, "legacy", false)?;
    seed_plan(conn, "governed", false)?;
    conn.execute(
        "UPDATE workflow_board_cards SET system_design_required = 1 WHERE card_id = 'governed'",
        [],
    )?;
    accept_target(conn)?;
    assert_eq!(
        plan_and_check(conn, "governed")?,
        ("stale".to_owned(), "stale".to_owned())
    );
    assert_eq!(
        plan_and_check(conn, "legacy")?,
        ("valid".to_owned(), "passed".to_owned())
    );
    Ok(())
}

fn accept_target(conn: &Connection) -> TestResult<String> {
    let current = legion_persistence::product_target_repo::get_product(conn, "project")?;
    let revision = current.revision;
    let previous = current.accepted.map(|accepted| accepted.baseline_id);
    let target = serde_json::from_value(
        json!({"title":"Trips","purpose":"Coordinate trips","users":["Coordinators"],"outcomes":["Saved itineraries"],"constraints":[],"exclusions":[],"finishConditions":["Plan reloads"],"capabilities":[{"id":"itinerary","title":"Itinerary","outcome":"Save plans"}],"journeys":[],"requirements":[]}),
    )?;
    let command = |id: &str, revision, action| ProductTargetCommand {
        project_id: "project".to_owned(),
        command_id: format!("{id}-{revision}"),
        expected_revision: revision,
        expected_baseline_id: previous.clone(),
        actor_id: "reviewer".to_owned(),
        session_id: "session".to_owned(),
        action,
    };
    let draft = apply_product_command(
        conn,
        &command("save", revision, ProductTargetAction::SaveDraft { target }),
        NOW,
    )?
    .draft
    .ok_or("target draft")?;
    apply_product_command(
        conn,
        &command(
            "submit",
            revision + 1,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        conn,
        &command(
            "accept",
            revision + 2,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            },
        ),
        NOW,
    )?;
    Ok(draft.baseline_id)
}

fn seed_plan(conn: &Connection, id: &str, linked: bool) -> TestResult {
    conn.execute("INSERT INTO workflow_board_cards (card_id,project_id,title,stage,status,revision,created_at,updated_at) VALUES (?1,'project','Trip plan','execute','active',1,?2,?2)",params![id,NOW])?;
    if linked {
        conn.execute("INSERT INTO product_card_capabilities (project_id,card_id,capability_id,capability_digest) SELECT project_id,?1,member_id,digest FROM product_baseline_members WHERE project_id='project' AND kind='capability'",[id])?;
    }
    conn.execute("INSERT INTO workflow_board_approvals (id,card_id,gate,status,revision,artifact_digest,approved_at) VALUES (?1,?2,'plan','valid',1,'sha256:plan',?3)",params![format!("approval-{id}"),id,NOW])?;
    conn.execute("INSERT INTO workflow_board_planned_checks (card_id,check_id,argv_json,status,updated_at) VALUES (?1,'check','[\"git\",\"status\"]','passed',?2)",params![id,NOW])?;
    Ok(())
}

fn plan_and_check(conn: &Connection, card: &str) -> TestResult<(String, String)> {
    Ok(conn.query_row("SELECT a.status,c.status FROM workflow_board_approvals a JOIN workflow_board_planned_checks c ON c.card_id = a.card_id WHERE a.card_id = ?1 AND a.gate='plan'",[card],|row| Ok((row.get(0)?,row.get(1)?)))?)
}

fn accept_design(conn: &Connection, baseline: &str, prefix: &str) -> TestResult<String> {
    let revision = get_design(conn, "project")?.revision;
    let command = |suffix: &str, revision, action| ProductDesignCommandInput {
        project_id: ProjectId::new("project").expect("project ID"),
        command_id: format!("{prefix}-{suffix}"),
        expected_revision: revision,
        expected_baseline_id: Some(baseline.to_owned()),
        action,
    };
    let content = serde_json::from_value(
        json!({"title":format!("{prefix} design"),"areas":(["product","ux","domain","architecture","interfaces","quality","operations"].map(|area| json!({"area":area,"disposition":"required","rationale":"Trip behavior needs this design","sourceRefs":["product:itinerary"],"artifactIds":["trip"]}))),"artifacts":[{"id":"trip","title":"Trip architecture","kind":"document","content":"Save trips atomically and recover the last committed itinerary after restart.","requirementIds":[],"sourceRefs":["product:itinerary"]}]}),
    )?;
    let draft = apply_design_command(
        conn,
        &command("save", revision, ProductDesignAction::SaveDraft { content }),
        "reviewer",
        "session",
        NOW,
    )?
    .draft
    .ok_or("design draft")?;
    apply_design_command(
        conn,
        &command(
            "submit",
            revision + 1,
            ProductDesignAction::SubmitDraft {
                design_id: draft.design_id.clone(),
            },
        ),
        "reviewer",
        "session",
        NOW,
    )?;
    let snapshot = get_design(conn, "project")?;
    if snapshot.accepted.is_none() {
        let impact = snapshot
            .downstream_impact
            .ok_or("first acceptance impact")?;
        assert!(impact.complete);
        assert!(!impact.replaces_accepted_design);
        assert_eq!(impact.affected_work.len(), 0);
    }
    let review = serde_json::from_value(
        json!({"scope":"Trip data and operations","procedure":"Read the design against its intended behavior","findings":[],"limitations":"Review covers design and excludes runtime implementation"}),
    )?;
    apply_design_command(
        conn,
        &command(
            "review",
            revision + 2,
            ProductDesignAction::RecordReview {
                expected_downstream_impact_digest: get_design(conn, "project")?
                    .downstream_impact
                    .and_then(|impact| impact.digest),
                design_id: draft.design_id.clone(),
                digest: draft.digest.clone(),
                review,
            },
        ),
        "reviewer",
        "session",
        NOW,
    )?;
    apply_design_command(
        conn,
        &command(
            "accept",
            revision + 3,
            ProductDesignAction::AcceptDesign {
                design_id: draft.design_id.clone(),
                digest: draft.digest,
            },
        ),
        "reviewer",
        "session",
        NOW,
    )?;
    Ok(draft.design_id)
}

#[test]
fn design_review_must_refresh_after_linked_plan_changes() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let baseline = accept_target(conn)?;
    let first = accept_design(conn, &baseline, "first-race")?;
    conn.execute_batch("CREATE TRIGGER hold_accept BEFORE UPDATE OF accepted_at ON product_design_revisions WHEN NEW.accepted_at IS NOT NULL BEGIN SELECT RAISE(ABORT,'hold reviewed draft'); END;")?;
    assert!(accept_design(conn, &baseline, "next-race").is_err());
    conn.execute_batch("DROP TRIGGER hold_accept;")?;
    let before = get_design(conn, "project")?;
    let draft = before.draft.ok_or("reviewed draft")?;
    seed_plan(conn, "late-linked", true)?;
    let mut command = ProductDesignCommandInput {
        project_id: ProjectId::new("project")?,
        command_id: "race-accept".into(),
        expected_revision: before.revision,
        expected_baseline_id: Some(baseline),
        action: ProductDesignAction::AcceptDesign {
            design_id: draft.design_id.clone(),
            digest: draft.digest.clone(),
        },
    };
    let failure = apply_design_command(conn, &command, "reviewer", "session", NOW);
    assert!(
        failure.is_err(),
        "new linked approved Plan must require refreshed impact review"
    );
    assert_eq!(
        get_design(conn, "project")?
            .accepted
            .ok_or("accepted")?
            .design_id,
        first
    );
    assert_eq!(
        plan_and_check(conn, "late-linked")?,
        ("valid".into(), "passed".into())
    );
    command.command_id = "race-refresh".into();
    command.action = ProductDesignAction::RecordReview {
        expected_downstream_impact_digest: get_design(conn, "project")?
            .downstream_impact
            .and_then(|impact| impact.digest),
        design_id: draft.design_id.clone(),
        digest: draft.digest.clone(),
        review: draft.review.ok_or("review")?.content,
    };
    let refreshed = apply_design_command(conn, &command, "reviewer", "session", NOW)?;
    command.command_id = "race-accept".into();
    command.expected_revision = refreshed.revision;
    command.action = ProductDesignAction::AcceptDesign {
        design_id: draft.design_id,
        digest: draft.digest,
    };
    apply_design_command(conn, &command, "reviewer", "session", NOW)?;
    assert_eq!(
        plan_and_check(conn, "late-linked")?,
        ("stale".into(), "stale".into())
    );
    Ok(())
}

#[path = "product_design_support/downstream_impact.rs"]
mod downstream_impact;

#[path = "product_design_support/artifact_impact.rs"]
mod artifact_impact;
