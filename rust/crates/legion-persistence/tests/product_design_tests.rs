use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::design::{
    ProductDesignAction, ProductDesignCommandInput, ProductDesignContent, ProductDesignReviewInput,
};
use legion_contracts::workflow_board::product::{ProductTargetAction, ProductTargetContent};
use legion_persistence::SqliteStore;
use legion_persistence::product_design_repo::{apply_design_command, get_design};
use legion_persistence::product_target_repo::{ProductTargetCommand, apply_product_command};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-28T21:00:00Z";

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Exercises exact review, acceptance history, replay, and baseline replacement in one durable lifecycle"
)]
fn design_acceptance_requires_exact_review_and_preserves_accepted_history() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let target: ProductTargetContent = serde_json::from_value(json!({
        "title":"Trips", "purpose":"Plan trips", "users":["Coordinators"], "outcomes":["Share itinerary"],
        "constraints":[], "exclusions":[], "finishConditions":["Itinerary reloads"],
        "capabilities":[{"id":"itinerary","title":"Itinerary","outcome":"Share plans"}],
        "journeys":[], "requirements":[{"id":"reload","capabilityId":"itinerary","statement":"Reload a saved plan","expectedObservation":"Plan survives restart"}]
    }))?;
    let product = |id: &str, revision, expected, action| ProductTargetCommand {
        project_id: "project".to_owned(),
        command_id: id.to_owned(),
        actor_id: "reviewer".to_owned(),
        session_id: "session".to_owned(),
        expected_revision: revision,
        expected_baseline_id: expected,
        action,
    };
    let saved = apply_product_command(
        conn,
        &product("target", 0, None, ProductTargetAction::SaveDraft { target }),
        NOW,
    )?;
    let draft = saved.draft.ok_or("draft")?;
    apply_product_command(
        conn,
        &product(
            "submit",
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
        &product(
            "accept",
            2,
            None,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            },
        ),
        NOW,
    )?;
    let command = |id: &str, revision, action| ProductDesignCommandInput {
        command_id: id.to_owned(),
        project_id: ProjectId::new("project").expect("project ID"),
        expected_revision: revision,
        expected_baseline_id: Some(draft.baseline_id.clone()),
        action,
    };
    let content: ProductDesignContent = serde_json::from_value(json!({
        "title":"Trip model", "areas":(["product","ux","domain","architecture","interfaces","quality","operations"].map(|area| json!({"area":area,"disposition":"required","rationale":"Required by the trip journey","sourceRefs":["intent:reload"],"artifactIds":["trip-design"]}))),
        "artifacts":[{"id":"trip-design","title":"Trip persistence","kind":"document","content":"A coordinator saves a trip atomically and reads the same committed plan after restart. The client shows write errors and retains the unsaved draft for retry.","requirementIds":["reload"],"sourceRefs":["intent:reload"]}]
    }))?;
    let saved = apply_design_command(
        conn,
        &command("design", 0, ProductDesignAction::SaveDraft { content }),
        "reviewer",
        "session",
        NOW,
    )?;
    let design = saved.draft.ok_or("design draft")?;
    assert_eq!(design.structural_issues.as_slice(), &[] as &[String]);
    apply_design_command(
        conn,
        &command(
            "submit-design",
            1,
            ProductDesignAction::SubmitDraft {
                design_id: design.design_id.clone(),
            },
        ),
        "reviewer",
        "session",
        NOW,
    )?;
    let acceptance = command(
        "accept-design",
        2,
        ProductDesignAction::AcceptDesign {
            design_id: design.design_id.clone(),
            digest: design.digest.clone(),
        },
    );
    assert!(
        apply_design_command(conn, &acceptance, "reviewer", "session", NOW).is_err(),
        "structural validity alone cannot satisfy design review"
    );
    assert!(get_design(conn, "project")?.accepted.is_none());
    let review: ProductDesignReviewInput = serde_json::from_value(json!({
        "scope":"Trip persistence and retry behavior", "procedure":"Read the trip journey and compare save/reload behavior to the data design",
        "findings":[], "limitations":"Design review only; implementation and runtime tests remain pending"
    }))?;
    let mut blocking_review = review.clone();
    blocking_review.findings.push(serde_json::from_value(
        json!({"id":"retry-gap","summary":"Retry recovery is underspecified","blocking":true}),
    )?);
    let blocked = apply_design_command(
        conn,
        &command(
            "blocking-review",
            2,
            ProductDesignAction::RecordReview {
                expected_downstream_impact_digest: None,
                design_id: design.design_id.clone(),
                digest: design.digest.clone(),
                review: blocking_review,
            },
        ),
        "independent-reviewer",
        "review-session",
        NOW,
    )?;
    let blocked_acceptance = command(
        "blocked-acceptance",
        blocked.revision,
        ProductDesignAction::AcceptDesign {
            design_id: design.design_id.clone(),
            digest: design.digest.clone(),
        },
    );
    assert!(apply_design_command(conn, &blocked_acceptance, "reviewer", "session", NOW).is_err());
    let reviewed = apply_design_command(
        conn,
        &command(
            "review-design",
            blocked.revision,
            ProductDesignAction::RecordReview {
                expected_downstream_impact_digest: None,
                design_id: design.design_id.clone(),
                digest: design.digest.clone(),
                review,
            },
        ),
        "independent-reviewer",
        "review-session",
        NOW,
    )?;
    assert_eq!(
        reviewed
            .draft
            .as_ref()
            .and_then(|draft| draft.review.as_ref())
            .map(|review| review.reviewed_by.as_str()),
        Some("independent-reviewer")
    );
    let accept = command(
        "accept-reviewed-design",
        reviewed.revision,
        ProductDesignAction::AcceptDesign {
            design_id: design.design_id,
            digest: design.digest,
        },
    );
    let accepted = apply_design_command(conn, &accept, "reviewer", "session", NOW)?;
    assert_eq!(
        apply_design_command(conn, &accept, "reviewer", "session", NOW)?,
        accepted
    );
    assert!(apply_design_command(conn, &accept, "other-reviewer", "session", NOW).is_err());
    let first = accepted.accepted.clone().ok_or("accepted design")?;
    let mut changed = first.content.clone();
    changed.title = "Revised trip design".to_owned();
    let changed = apply_design_command(
        conn,
        &command(
            "revise-design",
            accepted.revision,
            ProductDesignAction::SaveDraft { content: changed },
        ),
        "reviewer",
        "session",
        NOW,
    )?;
    assert_eq!(changed.accepted.as_ref(), Some(&first));
    assert_eq!(
        changed
            .draft
            .as_ref()
            .and_then(|draft| draft.review.as_ref()),
        None
    );
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM product_design_reviews", [], |row| row
            .get::<_, u64>(0))?,
        2
    );
    let current_product = legion_persistence::product_target_repo::get_product(conn, "project")?;
    let mut target = current_product.accepted.ok_or("product")?.target;
    target.purpose = "Plan trips with a revised purpose".to_owned();
    let next = apply_product_command(
        conn,
        &product(
            "next-target",
            3,
            Some(draft.baseline_id.clone()),
            ProductTargetAction::SaveDraft { target },
        ),
        NOW,
    )?
    .draft
    .ok_or("next draft")?;
    apply_product_command(
        conn,
        &product(
            "submit-next-target",
            4,
            Some(draft.baseline_id.clone()),
            ProductTargetAction::SubmitDraft {
                baseline_id: next.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        conn,
        &product(
            "accept-next-target",
            5,
            Some(draft.baseline_id.clone()),
            ProductTargetAction::AcceptBaseline {
                baseline_id: next.baseline_id.clone(),
                digest: next.digest,
            },
        ),
        NOW,
    )?;
    let stale = get_design(conn, "project")?;
    assert!(
        !stale
            .accepted
            .as_ref()
            .ok_or("accepted history")?
            .baseline_current
    );
    assert!(
        !stale
            .draft
            .as_ref()
            .ok_or("draft history")?
            .baseline_current
    );
    let mut stale_command = command(
        "stale-submit",
        changed.revision,
        ProductDesignAction::SubmitDraft {
            design_id: changed.draft.ok_or("new design")?.design_id,
        },
    );
    stale_command.expected_baseline_id = Some(next.baseline_id);
    assert!(apply_design_command(conn, &stale_command, "reviewer", "session", NOW).is_err());
    Ok(())
}

#[path = "product_design_support/applicability.rs"]
mod applicability;
