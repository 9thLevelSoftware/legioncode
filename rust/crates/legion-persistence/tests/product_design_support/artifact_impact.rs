use super::*;
use legion_contracts::workflow_board::design::{ProductDesignContent, ProductDesignSnapshot};
use std::fmt::Write as _;
fn graph() -> TestResult<ProductDesignContent> {
    let artifact = |id: &str, edges: &[&str]| json!({"id":id,"title":id,"kind":"document","content":format!("Exact {id} contract"),"requirementIds":[],"sourceRefs":["product:itinerary"],"dependsOnArtifactIds":edges});
    Ok(serde_json::from_value(
        json!({"title":"Shared ownership design","areas":(["product","ux","domain","architecture","interfaces","quality","operations"].map(|area|json!({"area":area,"disposition":"required","rationale":"Explicit shared contract","sourceRefs":["product:itinerary"],"artifactIds":["auth","left","right","consumer","unrelated"]}))),"artifacts":[artifact("auth",&[]),artifact("left",&["auth"]),artifact("right",&["auth"]),artifact("consumer",&["left","right"]),artifact("unrelated",&[])]}),
    )?)
}
fn action(
    conn: &Connection,
    baseline: &str,
    id: &str,
    action: ProductDesignAction,
) -> TestResult<ProductDesignSnapshot> {
    Ok(apply_design_command(
        conn,
        &ProductDesignCommandInput {
            project_id: ProjectId::new("project")?,
            command_id: id.into(),
            expected_revision: get_design(conn, "project")?.revision,
            expected_baseline_id: Some(baseline.into()),
            action,
        },
        "reviewer",
        "session",
        NOW,
    )?)
}
fn submit_review(conn: &Connection, baseline: &str, prefix: &str) -> TestResult {
    let draft = get_design(conn, "project")?.draft.ok_or("draft")?;
    action(
        conn,
        baseline,
        &format!("{prefix}-submit"),
        ProductDesignAction::SubmitDraft {
            design_id: draft.design_id.clone(),
        },
    )?;
    let impact = get_design(conn, "project")?
        .downstream_impact
        .ok_or("impact")?;
    action(
        conn,
        baseline,
        &format!("{prefix}-review"),
        ProductDesignAction::RecordReview {
            design_id: draft.design_id,
            digest: draft.digest,
            expected_downstream_impact_digest: impact.digest,
            review: serde_json::from_value(
                json!({"scope":"Shared artifact and conservative work scope","procedure":"Inspect each declared dependency and exact candidate content","findings":[],"limitations":"Declared graph only; no independence or runtime proof"}),
            )?,
        },
    )?;
    Ok(())
}
#[test]
fn artifact_delta_explains_reverse_diamond_without_changing_review_authority_or_work_invalidation()
-> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    let baseline = accept_target(conn)?;
    action(
        conn,
        &baseline,
        "initial",
        ProductDesignAction::SaveDraft { content: graph()? },
    )?;
    submit_review(conn, &baseline, "initial")?;
    let draft = get_design(conn, "project")?.draft.ok_or("draft")?;
    let accepted = action(
        conn,
        &baseline,
        "initial-accept",
        ProductDesignAction::AcceptDesign {
            design_id: draft.design_id,
            digest: draft.digest,
        },
    )?
    .accepted
    .ok_or("accepted")?;
    seed_plan(conn, "direct-work", true)?;
    seed_plan(conn, "no-proven-independence", true)?;
    let mut next = accepted.content.clone();
    next.artifacts[0].content = "Ownership contract changed explicitly".into();
    let snapshot = action(
        conn,
        &baseline,
        "replacement",
        ProductDesignAction::SaveDraft { content: next },
    )?;
    let draft = snapshot.draft.ok_or("replacement")?;
    let impact = snapshot.downstream_impact.ok_or("impact")?;
    let raw = serde_json::to_value(&impact)?;
    assert_eq!(
        raw["artifactImpact"]["changes"],
        json!([{"artifactId":"auth","change":"modified"}])
    );
    assert_eq!(
        raw["artifactImpact"]["affectedArtifactIds"],
        json!(["consumer", "left", "right"])
    );
    assert_eq!(raw["artifactImpact"]["complete"], true);
    assert_eq!(raw["artifactImpact"]["nonArtifactContentChanged"], false);
    let old_identity = (
        &draft.digest,
        &draft.baseline_id,
        &draft.baseline_digest,
        Some(&accepted.design_id),
    );

    let mut legacy = "sha256:".to_owned();
    for byte in legion_contracts::orchestration::sha256_digest(&serde_json::to_vec(&(
        "productDesignDownstreamImpact/v1",
        "project",
        &draft.design_id,
        old_identity,
        &impact.affected_work,
    ))?) {
        write!(&mut legacy, "{byte:02x}")?;
    }
    assert_eq!(
        impact.digest.as_deref(),
        Some(legacy.as_str()),
        "explanatory metadata cannot create a new authority subject"
    );
    submit_review(conn, &baseline, "replacement")?;
    action(
        conn,
        &baseline,
        "replacement-accept",
        ProductDesignAction::AcceptDesign {
            design_id: draft.design_id,
            digest: draft.digest,
        },
    )?;
    for card in ["direct-work", "no-proven-independence"] {
        assert_eq!(
            plan_and_check(conn, card)?,
            ("stale".into(), "stale".into())
        );
    }
    Ok(())
}
