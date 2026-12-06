use super::*;
use crate::{
    auth_mutations::{IssueSessionInput, issue_scoped_session},
    product_release_repo::integration_ref_journal as journal,
    product_target_repo::{
        ProductTargetCommand, apply_product_command, export_product_intent, restore_product_intent,
    },
    sqlite::SqliteStore,
};
use legion_contracts::workflow_board::{
    ProductAdvanceIntegrationRefInput, ProductIntegrationRefPhase as Phase,
};
use serde_json::json;
const NOW: &str = "2026-11-29T00:00:00Z";
fn now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_millis(),
    )
    .expect("timestamp")
}
pub(super) fn source(conn: &Connection, root: &std::path::Path) -> Result<()> {
    let command = |revision, action| ProductTargetCommand {
        project_id: "source".into(),
        command_id: format!("baseline-{revision}"),
        actor_id: "human".into(),
        session_id: "attribution".into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let target = serde_json::from_value(
        json!({"title":"History","purpose":"Preserve exact integration result","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":["Historical integration outcome remains inspectable"],"capabilities":[{"id":"service","title":"Service","outcome":"Available"}],"journeys":[],"requirements":[]}),
    )?;
    let draft = apply_product_command(
        conn,
        &command(
            0,
            legion_contracts::workflow_board::product::ProductTargetAction::SaveDraft { target },
        ),
        NOW,
    )?
    .draft
    .expect("draft");
    apply_product_command(
        conn,
        &command(
            1,
            legion_contracts::workflow_board::product::ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    apply_product_command(
        conn,
        &command(
            2,
            legion_contracts::workflow_board::product::ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest.clone(),
            },
        ),
        NOW,
    )?;
    let actor = issue_scoped_session(conn, IssueSessionInput::default().with_subject("human"))
        .expect("operator");
    let sha = canonical_digest(&"identity")?;
    let input: ProductAdvanceIntegrationRefInput = serde_json::from_value(
        json!({"projectId":"source","commandId":"historical-ref","subject":{
        "authority":{"releaseRevision":4,"candidateId":"historical-candidate","candidateDigest":sha,"baselineId":draft.baseline_id,"baselineDigest":draft.digest,"evidenceDigest":sha},
        "repositoryDigest":sha,"checkoutDigest":sha,"sourceDigest":sha,"gitRunnerDigest":sha,"targetRef":format!("refs/legioncode/integration/{}",crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256(b"source").trim_start_matches("sha256:")),
        "expectedOldCommit":"a".repeat(40),"desiredCommit":"b".repeat(40)}}),
    )?;
    let journal::Admission::New(claim) = journal::begin_at(
        conn,
        &input,
        &actor.subject,
        &actor.session_id,
        root,
        now(),
        NOW,
    )?
    else {
        panic!("fresh claim")
    };
    let prior = journal::finish(
        conn,
        &claim,
        Phase::InDoubt,
        None,
        Some("PRIVATE-RAW-NOTE"),
        NOW,
    )?;
    journal::reconcile_observed(
        conn,
        &journal::ReconcileInput {
            project_id: "source",
            claim_id: &prior.claim_id,
            expected_receipt_digest: &prior.receipt_digest,
            observed_commit: &input.subject.desired_commit,
            actor: &actor.subject,
            session: &actor.session_id,
            now_ms: now(),
            now: NOW,
        },
    )?;
    Ok(())
}
#[test]
fn v9_cold_history_preserves_in_doubt_and_reconciled_identity_without_resurrecting_writes()
-> Result<()> {
    let directory = tempfile::tempdir().expect("private-canonical-root");
    let store = SqliteStore::open_in_memory().expect("source");
    source(store.connection(), directory.path())?;
    let bundle = export_product_intent(store.connection(), "source")?.expect("bundle");
    assert_eq!(bundle.schema_version, 9);
    let encoded = serde_json::to_value(&bundle)?;
    let history = &encoded["intent"]["releaseEvidence"]["integrationRefHistory"];
    assert_eq!(history["historicalOnly"], true);
    assert_eq!(history["restoredAuthority"], "none");
    assert_eq!(history["receipts"].as_array().expect("receipts").len(), 2);
    assert_eq!(
        history["reconciliations"].as_array().expect("facts").len(),
        1
    );
    let raw = serde_json::to_string(history)?;
    for forbidden in [
        "PRIVATE-RAW-NOTE",
        "rootPath",
        "root_path",
        "sessionId",
        "observedBySession",
        "ownerToken",
        "owner_token",
    ] {
        assert!(!raw.contains(forbidden), "{forbidden}");
    }
    let path = directory.path().join("cold.sqlite");
    {
        let target = SqliteStore::open(&path).expect("target");
        restore_product_intent(target.connection(), "destination", &bundle)?;
        no_live_writes(target.connection())?;
    }
    let cold = SqliteStore::open(&path).expect("cold");
    let reexport = export_product_intent(cold.connection(), "destination")?.expect("re-export");
    assert_eq!(reexport.schema_version, 9);
    assert_eq!(
        serde_json::to_value(&reexport)?["intent"]["releaseEvidence"]["integrationRefHistory"],
        *history
    );
    let projected = crate::product_release_repo::integration_ref_history::historical(
        cold.connection(),
        "destination",
    )?
    .expect("safe read projection");
    assert_eq!(serde_json::to_value(projected)?, *history);
    no_live_writes(cold.connection())?;
    rejects_old_versions_and_incomplete_lineage(&bundle)?;
    Ok(())
}
fn no_live_writes(conn: &Connection) -> Result<()> {
    for table in [
        "product_integration_ref_journal",
        "product_integration_ref_reconciliations",
        "product_release_candidates",
        "product_release_native_checks",
        "product_release_delivery_operations",
        "auth_sessions",
    ] {
        assert_eq!(
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                .get::<_, u64>(0))?,
            0,
            "{table}"
        );
    }
    Ok(())
}
fn rejects_old_versions_and_incomplete_lineage(bundle: &ProductIntentBundle) -> Result<()> {
    for version in [3, 6, 7, 8] {
        let mut invalid_bundle = bundle.clone();
        invalid_bundle.schema_version = version;
        invalid_bundle.checksum = canonical_digest(&(version, &invalid_bundle.intent))?;
        let target = SqliteStore::open_in_memory().expect("reject target");
        assert!(
            restore_product_intent(target.connection(), "destination", &invalid_bundle).is_err()
        );
        no_live_writes(target.connection())?;
    }
    let mut changed = bundle.clone();
    let mut release =
        serde_json::to_value(changed.intent.release_evidence.as_ref().expect("release"))?;
    let mut history: legion_contracts::workflow_board::ProductIntegrationRefHistory =
        serde_json::from_value(release["integrationRefHistory"].clone())?;
    history.reconciliations.clear();
    history.digest.clear();
    history.digest = canonical_digest(&history)?;
    release["integrationRefHistory"] = serde_json::to_value(history)?;
    changed.intent.release_evidence = Some(serde_json::from_value(release)?);
    changed.checksum = canonical_digest(&(9, &changed.intent))?;
    let target = SqliteStore::open_in_memory().expect("reject lineage");
    assert!(restore_product_intent(target.connection(), "destination", &changed).is_err());
    no_live_writes(target.connection())?;
    Ok(())
}
