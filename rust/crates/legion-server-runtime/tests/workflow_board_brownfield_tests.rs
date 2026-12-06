#[path = "workflow_board_m2_support/mod.rs"]
mod support;
use serde_json::json;
use support::{TestResult, setup_m2_board};

#[tokio::test]
async fn only_explicit_review_refresh_rebinds_unchanged_observations() -> TestResult {
    let (_temp, _orch, board, root) = setup_m2_board()?;
    let path = std::path::Path::new(&root).join("behavior.md");
    std::fs::write(&path, "Original inspected source")?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Refresh provenance","brief":"Review existing sessions","modelSelection":support::replay_model()}))?)?;
    let id = created.summary.card_id;
    let mut context = authored_context();
    let first=board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":created.summary.revision,"brownfieldContext":context}))?).await?;
    let original =
        serde_json::to_value(&first.card)?["spec"]["brownfieldContext"]["sources"].clone();
    std::fs::write(&path, "Changed source after initial inspection")?;
    context["preservation"][0]["statement"] =
        json!("Existing signed-in users retain access to their saved sessions.");
    let edited = board
        .update_spec(&serde_json::from_value(
            json!({"cardId":id,"expectedRevision":first.revision,"brownfieldContext":context}),
        )?)
        .await?;
    assert_eq!(
        serde_json::to_value(&edited.card)?["spec"]["brownfieldContext"]["sources"],
        original,
        "editing preservation cannot rebind an unchanged observation"
    );
    let refreshed = board
        .update_spec(&serde_json::from_value(
            json!({"cardId":id,"expectedRevision":edited.revision,"brownfieldContext":context}),
        )?)
        .await?;
    assert_ne!(
        serde_json::to_value(&refreshed.card)?["spec"]["brownfieldContext"]["sources"],
        original,
        "resubmitting identical complete context is explicit source re-review"
    );
    Ok(())
}

#[tokio::test]
async fn authored_brownfield_context_preserves_evidence_and_requires_current_sources() -> TestResult
{
    let (temp, _orch, board, root) = setup_m2_board()?;
    std::fs::write(
        std::path::Path::new(&root).join("behavior.md"),
        "Sessions are saved in SQLite.",
    )?;
    let created=board.create_card(&serde_json::from_value(json!({"projectId":"proj-board-1","title":"Preserve sessions","brief":"Add revocation while preserving existing sessions","sourceType":"idea","modelSelection":support::replay_model()}))?)?;
    let id = created.summary.card_id;
    let context = authored_context();
    let update=board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":created.summary.revision,"brownfieldContext":context,"acceptanceCriteria":[{"id":"AC-01","text":"Existing sessions survive the intended migration."}]}))?).await?;
    let view = serde_json::to_value(&update.card)?;
    let paths = legion_persistence::paths::ServerDerivedPaths::derive(temp.path(), false, true);
    let reopened = legion_persistence::SqliteStore::open(&paths.db_path)?;
    let stored: String = reopened.connection().query_row(
        "SELECT spec_json FROM workflow_board_cards WHERE card_id=?1",
        [id.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&stored)?["brownfieldContext"],
        view["spec"]["brownfieldContext"]
    );
    drop(reopened);
    assert_eq!(
        view["spec"]["brownfieldContext"]["observations"],
        context["observations"]
    );
    assert_eq!(
        view["spec"]["brownfieldContext"]["sources"][0]["path"],
        "behavior.md"
    );
    let approved=board.approve_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":update.revision,"expectedDigest":update.spec_digest}))?,"human").await?;
    let unrelated=board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":approved.revision,"brief":"Add scoped revocation."}))?).await?;
    assert_eq!(
        serde_json::to_value(&unrelated.card)?["spec"]["brownfieldContext"],
        view["spec"]["brownfieldContext"]
    );
    assert_eq!(
        serde_json::to_value(&unrelated.card)?["specApproval"]["status"],
        "stale"
    );
    let reviewed=board.approve_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":unrelated.revision,"expectedDigest":unrelated.spec_digest}))?,"human").await?;
    std::fs::write(
        std::path::Path::new(&root).join("behavior.md"),
        "Session persistence changed.",
    )?;
    let blocked=board.approve_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":reviewed.revision,"expectedDigest":unrelated.spec_digest}))?,"human").await.expect_err("changed source must be reviewed again");
    assert!(blocked.message.contains("behavior.md"));
    for invalid in [
        {
            let mut value = context.clone();
            value["observations"][0]["sourcePaths"] = json!(["../outside.md"]);
            value
        },
        {
            let mut value = context.clone();
            value["preservation"][0]["observationIds"] = json!(["unknown"]);
            value
        },
        {
            let mut value = context.clone();
            value["intendedChanges"][0]["id"] = json!("existing");
            value
        },
    ] {
        assert!(board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":reviewed.revision,"brownfieldContext":invalid}))?).await.is_err());
    }
    let persisted = board.get_card_detail(&serde_json::from_value(
        json!({"cardId":id,"projectId":"proj-board-1"}),
    )?)?;
    assert_eq!(persisted.summary.revision, reviewed.revision);
    assert_eq!(
        serde_json::to_value(&persisted)?["specApproval"]["status"],
        "stale"
    );
    assert_eq!(
        serde_json::to_value(&persisted)?["spec"]["brownfieldContext"],
        view["spec"]["brownfieldContext"]
    );
    let cleared=board.update_spec(&serde_json::from_value(json!({"cardId":id,"expectedRevision":reviewed.revision,"brownfieldContext":{"observations":[],"preservation":[],"intendedChanges":[],"uncertainties":[]}}))?).await?;
    assert!(
        serde_json::to_value(cleared.card)?["spec"]
            .get("brownfieldContext")
            .is_none()
    );
    Ok(())
}

fn authored_context() -> serde_json::Value {
    json!({"observations":[{"id":"existing","statement":"The inspected documentation describes persisted sessions.","sourcePaths":["behavior.md"],"limitations":"Documentation inspection only; runtime behavior has not been tested."}],"preservation":[{"id":"keep","statement":"Existing users remain signed in after migration.","observationIds":["existing"]}],"intendedChanges":[{"id":"revoke","statement":"Administrators can revoke access."}],"uncertainties":[{"id":"expiry","question":"Do expired sessions survive restart?","investigation":"Run a focused characterization test.","owner":"Maintainer","revisitWhen":"Before changing session storage."}]})
}
