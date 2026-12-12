use legion_contracts::workflow_board::product::ProductTargetAction;
use serde_json::json;

use super::*;
use crate::product_target_repo::{ProductTargetCommand, apply_product_command};
use crate::sqlite::SqliteStore;

#[test]
fn valid_checksum_cannot_rebind_or_forge_design_history() -> Result<()> {
    let source = SqliteStore::open_in_memory().expect("source");
    let conn = source.connection();
    let target = serde_json::from_value(
        json!({"title":"App","purpose":"Plan","users":["Users"],"outcomes":["Saved plans"],"constraints":[],"exclusions":[],"finishConditions":["Reload plans"],"capabilities":[{"id":"plans","title":"Plans","outcome":"Saved plans"}],"journeys":[],"requirements":[]}),
    )?;
    let command = |id: &str, revision, action| ProductTargetCommand {
        project_id: "source".into(),
        command_id: id.into(),
        expected_revision: revision,
        expected_baseline_id: None,
        actor_id: "author".into(),
        session_id: "session".into(),
        action,
    };
    let draft = apply_product_command(
        conn,
        &command("save", 0, ProductTargetAction::SaveDraft { target }),
        "now",
    )?
    .draft
    .expect("draft");
    apply_product_command(
        conn,
        &command(
            "submit",
            1,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        "now",
    )?;
    apply_product_command(
        conn,
        &command(
            "accept",
            2,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            },
        ),
        "now",
    )?;
    let content = json!({"title":"Design","areas":[],"artifacts":[]});
    let input = serde_json::from_value(
        json!({"projectId":"source","commandId":"design","expectedRevision":0,"expectedBaselineId":draft.baseline_id,"action":{"type":"saveDraft","content":content}}),
    )?;
    crate::product_design_repo::apply_design_command(conn, &input, "designer", "session", "now")?;
    let original = export_product_intent(conn, "source")?.expect("bundle");
    for (version, keep_design) in [(1, true), (2, false), (3, true)] {
        let mut incompatible = original.clone();
        incompatible.schema_version = version;
        if !keep_design {
            incompatible.intent.design = None;
        }
        incompatible.checksum = canonical_digest(&(version, &incompatible.intent))?;
        assert!(restore_product_intent(conn, "incompatible", &incompatible).is_err());
        assert!(export_product_intent(conn, "incompatible")?.is_none());
    }
    for (field, value) in [
        ("baselineId", json!("another-baseline")),
        ("baselineDigest", json!("sha256:rebound")),
        ("digest", json!("sha256:changed")),
        ("acceptedAt", json!("now")),
        (
            "review",
            json!({"scope":"Forged","procedure":"Read","findings":[],"limitations":"None","reviewedBy":"forged","reviewedAt":"now"}),
        ),
    ] {
        let mut json = serde_json::to_value(&original)?;
        json["intent"]["design"]["revisions"][0][field] = value;
        let mut bundle: ProductIntentBundle = serde_json::from_value(json)?;
        bundle.checksum = bundle_checksum(bundle.schema_version, &bundle.intent)?;
        let destination = SqliteStore::open_in_memory().expect("destination");
        assert!(
            restore_product_intent(destination.connection(), "destination", &bundle).is_err(),
            "malformed {field}"
        );
        assert!(export_product_intent(destination.connection(), "destination")?.is_none());
        assert_eq!(
            destination.connection().query_row(
                "SELECT COUNT(*) FROM product_intent_baselines",
                [],
                |row| row.get::<_, u64>(0)
            )?,
            0
        );
        assert_eq!(
            destination.connection().query_row(
                "SELECT COUNT(*) FROM product_design_revisions",
                [],
                |row| row.get::<_, u64>(0)
            )?,
            0
        );
    }
    Ok(())
}

#[test]
fn valid_outer_checksum_cannot_hide_incomplete_manifest() -> Result<()> {
    let source = SqliteStore::open_in_memory().expect("database");
    let target = serde_json::from_value(json!({
        "title": "Product", "purpose": "Purpose", "users": [], "outcomes": [],
        "constraints": [], "exclusions": [], "finishConditions": [],
        "capabilities": [{"id": "member", "title": "Capability", "outcome": "Outcome"}],
        "journeys": [], "requirements": [],
    }))?;
    let command = ProductTargetCommand {
        project_id: "source".to_owned(),
        command_id: "draft".to_owned(),
        actor_id: "actor".to_owned(),
        session_id: "session".to_owned(),
        expected_revision: 0,
        expected_baseline_id: None,
        action: ProductTargetAction::SaveDraft { target },
    };
    apply_product_command(source.connection(), &command, "2026-11-28T00:00:00Z")?;
    let mut bundle = export_product_intent(source.connection(), "source")?.expect("product intent");
    let mut invalid_submission = bundle.clone();
    invalid_submission
        .intent
        .draft
        .as_mut()
        .expect("draft")
        .submission = Some(HistoricalDecision {
        actor_id: command.actor_id.clone(),
        session_id: command.session_id.clone(),
        command_id: "submit".to_owned(),
        recorded_at: "2026-11-28T00:00:00Z".to_owned(),
        source_project_id: command.project_id.clone(),
        accepted_digest: None,
    });
    invalid_submission.checksum = canonical_digest(&(
        invalid_submission.schema_version,
        &invalid_submission.intent,
    ))?;
    assert!(matches!(
        restore_product_intent(source.connection(), "destination", &invalid_submission),
        Err(ProductTargetError::InvalidInput(message)) if message.contains("finish conditions")
    ));
    bundle.intent.draft.as_mut().expect("draft").members.clear();
    bundle.checksum = canonical_digest(&(bundle.schema_version, &bundle.intent))?;
    assert!(matches!(
        restore_product_intent(source.connection(), "destination", &bundle),
        Err(ProductTargetError::InvalidInput(message)) if message.contains("exact member bytes")
    ));
    assert!(export_product_intent(source.connection(), "destination")?.is_none());
    Ok(())
}
