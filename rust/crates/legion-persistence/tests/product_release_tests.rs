#[path = "product_release_tests/integrated_release_requires_exact_cases.rs"]
mod integrated_release_requires_exact_cases;
#[path = "product_release_tests/manual_delivery_requires_current_cases.rs"]
mod manual_delivery_requires_current_cases;
#[path = "product_release_tests/requirement_trace_binds_exact_cases.rs"]
mod requirement_trace_binds_exact_cases;

use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_contracts::workflow_board::release::{
    ProductFinishConditionStatus, ProductReleaseAction, ProductReleaseCommandInput,
    ProductReleaseContent, ProductReleaseObservationBoundary, ProductReleaseObservationInput,
    ProductReleaseObservationKind, ProductReleaseObservationResult, ProductTargetCompletionStatus,
};
use legion_persistence::product_target_repo::{
    ProductTargetCommand, ProductTargetError, apply_product_command, export_product_intent,
    get_accepted_product_baseline,
};
use legion_persistence::{
    SqliteStore,
    product_release_repo::{apply_release_command, get_release},
};
use serde_json::json;
type R = Result<(), Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-28T23:00:00Z";

type RTrace = Result<serde_json::Value, Box<dyn std::error::Error>>;

fn assert_exported_release_evidence(
    evidence: &serde_json::Value,
    candidate: &legion_contracts::workflow_board::release::ProductReleaseCandidate,
    started: &legion_contracts::workflow_board::release::ProductReleaseDeliveryOperation,
) -> R {
    assert_eq!(
        evidence["omitted"],
        json!([
            "rawEvidenceArtifacts",
            "executionLogs",
            "operatorFreeText",
            "liveAuthority"
        ])
    );
    let historical = evidence["candidates"]
        .as_array()
        .ok_or("release manifests")?
        .iter()
        .find(|record| record["candidateId"] == candidate.candidate_id)
        .ok_or("original candidate in portable history")?;
    assert_eq!(historical["sourceProjectId"], "p");
    assert_eq!(historical["digest"], candidate.digest);
    assert_eq!(historical["baselineDigest"], candidate.baseline_digest);
    assert_eq!(historical["approvedBy"], candidate.approved_by);
    assert_eq!(historical["acceptedChanges"][0]["receiptId"], "accepted");
    assert_eq!(
        historical["observations"]
            .as_array()
            .ok_or("observations")?
            .len(),
        4
    );
    assert!(
        historical["operations"]
            .as_array()
            .ok_or("operations")?
            .iter()
            .any(|op| {
                op["operationId"] == started.operation_id
                    && op["digest"] == started.digest
                    && op["status"] == "started"
            })
    );
    let serialized = serde_json::to_string(evidence)?;
    assert!(!serialized.contains("Install the exact package"));
    assert!(!serialized.contains("staging-install-1"));
    assert!(!serialized.contains("authorizedSession"));
    Ok(())
}

fn assert_portable_release_history(
    source: &rusqlite::Connection,
    candidate: &legion_contracts::workflow_board::release::ProductReleaseCandidate,
    started: &legion_contracts::workflow_board::release::ProductReleaseDeliveryOperation,
) -> R {
    let bundle =
        serde_json::to_value(export_product_intent(source, "p")?.ok_or("portable bundle")?)?;
    assert_eq!(bundle["schemaVersion"], 3);
    let evidence = &bundle["intent"]["releaseEvidence"];
    assert_exported_release_evidence(evidence, candidate, started)?;

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("portable-release.sqlite");
    let store = SqliteStore::open(&path)?;
    let restore = ProductTargetCommand {
        project_id: "restored".to_owned(),
        command_id: "restore".to_owned(),
        actor_id: "operator".to_owned(),
        session_id: "session".to_owned(),
        expected_revision: 0,
        expected_baseline_id: None,
        action: ProductTargetAction::RestoreIntent {
            bundle: bundle.clone(),
        },
    };
    let restored = apply_product_command(store.connection(), &restore, NOW)?;
    assert_eq!(
        apply_product_command(store.connection(), &restore, NOW)?,
        restored
    );
    let mut conflict = restore;
    "another-session".clone_into(&mut conflict.session_id);
    assert!(matches!(
        apply_product_command(store.connection(), &conflict, NOW),
        Err(ProductTargetError::CommandConflict { .. })
    ));
    store.close()?;

    let reopened = SqliteStore::open(&path)?;
    let snapshot = get_release(reopened.connection(), "restored")?;
    assert_eq!(snapshot.revision, 0);
    assert!(snapshot.current_candidate.is_none());
    assert_eq!(snapshot.eligible_accepted_changes, []);
    assert_eq!(snapshot.delivery_operations, []);
    assert_eq!(
        snapshot
            .target_completion
            .ok_or("restored completion")?
            .status,
        ProductTargetCompletionStatus::Incomplete
    );
    assert!(
        snapshot
            .candidate_history
            .ok_or("restored history")?
            .candidates
            .iter()
            .any(|entry| {
                entry.candidate_id == candidate.candidate_id
                    && entry.digest == candidate.digest
                    && entry.historical_only
            })
    );
    let reexported = serde_json::to_value(
        export_product_intent(reopened.connection(), "restored")?.ok_or("reexport")?,
    )?;
    assert_eq!(reexported["intent"]["releaseEvidence"], *evidence);
    let retry_live = ProductReleaseCommandInput {
        project_id: legion_contracts::ids::ProjectId::new("restored")?,
        command_id: "activate-imported-operation".to_owned(),
        expected_revision: 0,
        expected_baseline_id: restored.accepted.map(|item| item.baseline_id),
        action: ProductReleaseAction::StartDelivery {
            operation_id: started.operation_id.clone(),
            operation_digest: started.digest.clone(),
        },
    };
    assert!(
        apply_release_command(
            reopened.connection(),
            &retry_live,
            "operator",
            "session",
            NOW
        )
        .is_err()
    );
    Ok(())
}
