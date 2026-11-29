use super::super::{ProductIntentBundle, bundle_checksum};
use super::{Kind, Result, commitment, hash};
use crate::product_target_repo::{
    ProductTargetCommand, apply_product_command, export_product_intent, restore_product_intent,
};
use crate::sqlite::SqliteStore;
use legion_contracts::workflow_board::product::ProductTargetAction;
use rusqlite::{Connection, params};
use serde_json::json;
#[path = "cli_adoption_assurance_history_tests.rs"]
pub(super) mod assurance;

pub(super) fn product(conn: &Connection) -> Result<()> {
    apply_product_command(
        conn,
        &ProductTargetCommand {
            project_id: "source".into(),
            command_id: "product".into(),
            actor_id: "historical-author".into(),
            session_id: "old-session-attribution".into(),
            expected_revision: 0,
            expected_baseline_id: None,
            action: ProductTargetAction::SaveDraft {
                target: serde_json::from_value(
                    json!({"title":"Product","purpose":"Retain intent","users":[],"outcomes":[],"constraints":[],"exclusions":[],"finishConditions":[],"capabilities":[{"id":"capability","title":"Capability","outcome":"Retain behavior"}],"journeys":[],"requirements":[]}),
                )?,
            },
        },
        "2026-11-29T00:00:00Z",
    )?;
    Ok(())
}
pub(super) fn source(conn: &Connection) -> Result<String> {
    crate::auth_mutations::issue_scoped_session(
        conn,
        crate::auth_mutations::IssueSessionInput::default().with_subject("live-source-authorizer"),
    )
    .expect("live source session");
    let provenance = "{\n  \"sourceSystem\":\"legion-cli\",\"sourceSpecId\":\"spec\",\"adoption\":{\"schemaVersion\":\"legioncode-cli-adoption/v1\",\"specObligations\":{\"source\":\"exact Spec source\"},\"planObligations\":{\"source\":\"exact task/strategy/method source\"},\"historicalAcceptance\":{\"methodId\":\"original-choice\",\"boundary\":\"historical\"}}\n}";
    conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,brief,stage,status,revision,spec_json,plan_json,created_at,updated_at) VALUES('source-card','source','Source','Retain','execute','active',5,'{}','{\"historicalPlan\":true}','now','now')",[])?;
    conn.execute("INSERT INTO workflow_board_cli_imports(card_id,project_id,source_cli_spec_id,source_cli_dir,source_digest,last_imported_revision,import_provenance_json,imported_at,last_synced_at) VALUES('source-card','source','spec','.legion-cli',?1,1,?2,'now','now')",params![hash(b"source"),provenance])?;
    for phase in ["spec", "plan"] {
        let id = format!("{phase}-mapping");
        let raw = format!(
            "{{\"schemaVersion\":\"legioncode-cli-mapping-draft/v1\",\"sourcePhase\":\"{phase}\",\"nativeSubjectDigest\":\"retained\",\"recordedBySession\":\"historical-session-id\"}}"
        );
        conn.execute(
            "INSERT INTO workflow_board_cli_mapping_receipts VALUES(?1,'source-card',?2,?3)",
            params![id, phase, raw],
        )?;
        conn.execute(
            "INSERT INTO workflow_board_cli_mapping_heads VALUES('source-card',?1,?2)",
            params![phase, id],
        )?;
    }
    conn.execute("INSERT INTO workflow_board_cli_spec_mapping_confirmations VALUES('spec-mapping','spec-receipt','spec-manifest')",[])?;
    conn.execute("INSERT INTO workflow_board_cli_plan_mapping_confirmations VALUES('plan-mapping','plan-receipt','plan-manifest')",[])?;
    conn.execute("INSERT INTO workflow_board_cli_decision_mappings VALUES('source-card','{\"graphSubject\":\"historical\"}')",[])?;
    conn.execute("INSERT INTO workflow_board_cli_method_completions VALUES('completion','source-card','{\"nativeCompletionConfirmed\":true,\"historicalDigest\":\"original-choice\"}')",[])?;
    conn.execute(
        "INSERT INTO workflow_board_cli_method_completion_heads VALUES('source-card','completion')",
        [],
    )?;
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,approved_by,approved_at,metadata_json) VALUES('approval','source-card','plan','valid',6,'native-plan','historical-author','now','{\"cliPlanMapping\":{\"receiptId\":\"plan-mapping\"}}')",[])?;
    conn.execute("INSERT INTO workflow_board_method_selection_receipts VALUES('selection','source-card','choose','request','{\"selectedMethodId\":\"fresh-human-choice\"}')",[])?;
    conn.execute("INSERT INTO workflow_board_acceptance_observations VALUES('observation','source-card','AC-1','procedure','{\"observed\":\"historical only\"}','now')",[])?;
    conn.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,approved_by,approved_at,created_at,updated_at) VALUES('delivery','source-card','shipped',7,'snapshot','historical-author','now','now','now')",[])?;
    conn.execute("INSERT INTO workflow_board_delivery_commit_proofs VALUES('delivery',1,'raw-git-tree-endpoints-v1','commit','snapshot','source')",[])?;
    Ok(provenance.into())
}
pub(super) fn no_live_authority(conn: &Connection) -> Result<()> {
    for table in [
        "workflow_board_cards",
        "workflow_board_cli_imports",
        "workflow_board_cli_mapping_receipts",
        "workflow_board_cli_mapping_heads",
        "workflow_board_cli_spec_mapping_confirmations",
        "workflow_board_cli_plan_mapping_confirmations",
        "workflow_board_cli_decision_mappings",
        "workflow_board_cli_comparison_mappings",
        "workflow_board_cli_comparison_selections",
        "workflow_board_decisions",
        "workflow_board_decision_graphs",
        "workflow_board_decision_graph_resolutions",
        "workflow_board_decision_graph_approvals",
        "workflow_board_cli_method_completions",
        "workflow_board_cli_method_completion_heads",
        "workflow_board_method_selection_receipts",
        "workflow_board_acceptance_observations",
        "workflow_board_approvals",
        "workflow_board_delivery_receipts",
        "workflow_board_delivery_commit_proofs",
        "workflow_board_component_assurance_bindings",
        "workflow_board_component_assurance_heads",
        "workflow_board_component_assurance_claims",
        "workflow_board_planned_check_claims",
        "workflow_board_verification_output_receipts",
        "workflow_board_cli_title_reconciliations",
        "workflow_board_cli_source_revision_proposals",
        "workflow_board_cli_source_reviews",
        "workflow_board_cli_source_epochs",
        "workflow_board_cli_source_returns",
        "orchestration_v2_effect_outbox",
        "auth_sessions",
    ] {
        let count: u64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })?;
        assert_eq!(count, 0, "restore must not activate {table}");
    }
    Ok(())
}

#[test]
fn comparison_history_requires_its_exact_version_without_live_restore() -> Result<()> {
    let source_db = SqliteStore::open_in_memory().expect("comparison source");
    let conn = source_db.connection();
    product(conn)?;
    source(conn)?;
    conn.execute("INSERT INTO workflow_board_cli_comparison_mappings VALUES('source-card','manifest','graph','comparisons','mapping',3,'human','historical-session','now')",[])?;
    conn.execute("INSERT INTO workflow_board_cli_comparison_selections VALUES('source-card','C1','mapping','A','reason','answer',4,'human','historical-session','now')",[])?;
    let original = export_product_intent(conn, "source")?.expect("comparison bundle");
    assert_eq!(original.schema_version, 7);
    for mutation in 0..2 {
        let mut bundle = original.clone();
        bundle.schema_version = 6;
        if mutation == 1 {
            let history = bundle
                .intent
                .cli_adoption_history
                .as_mut()
                .expect("history");
            history.schema_version = "legioncode-cli-adoption-history/v1".into();
            history.digest = commitment(history)?;
        }
        bundle.checksum = super::canonical_digest(&(bundle.schema_version, &bundle.intent))?;
        let destination = SqliteStore::open_in_memory().expect("unsupported destination");
        assert!(restore_product_intent(destination.connection(), "destination", &bundle).is_err());
        no_live_authority(destination.connection())?;
        let count: i64 = destination.connection().query_row(
            "SELECT COUNT(*) FROM product_target_state",
            [],
            |r| r.get(0),
        )?;
        assert_eq!(count, 0);
    }
    Ok(())
}
#[test]
fn cold_v6_round_trip_preserves_exact_adoption_history_without_live_authority() -> Result<()> {
    let original = SqliteStore::open_in_memory().expect("source");
    let conn = original.connection();
    product(conn)?;
    let raw = source(conn)?;
    let bundle = export_product_intent(conn, "source")?.expect("bundle");
    assert_eq!(bundle.schema_version, 6);
    let history = bundle
        .intent
        .cli_adoption_history
        .as_ref()
        .expect("CLI history");
    assert_eq!(
        history
            .records
            .iter()
            .find(|row| row.kind == Kind::SourceProvenance)
            .and_then(|row| row.payload_json.as_deref()),
        Some(raw.as_str())
    );
    for kind in [
        Kind::MappingReceipt,
        Kind::SpecConfirmation,
        Kind::PlanConfirmation,
        Kind::DecisionSubject,
        Kind::MethodCompletion,
        Kind::ApprovalBinding,
        Kind::DeliveryReceipt,
        Kind::ExactCommitProof,
        Kind::SourceMappingHead,
        Kind::SourceMethodCompletionHead,
        Kind::NativeMethodSelection,
        Kind::NativeProcedureObservation,
    ] {
        assert!(
            history.records.iter().any(|row| row.kind == kind),
            "capture {kind:?}"
        );
    }
    let directory = tempfile::tempdir().expect("archive directory");
    let path = directory.path().join("destination.sqlite");
    {
        let destination = SqliteStore::open(&path).expect("destination");
        let restored = restore_product_intent(destination.connection(), "destination", &bundle)?;
        let summary = restored
            .cli_adoption_history_summary
            .expect("bounded summary");
        assert!(summary.historical_only);
        assert_eq!(summary.restored_authority, "none");
        assert_eq!(summary.digest, history.digest);
        no_live_authority(destination.connection())?;
    }
    let cold = SqliteStore::open(&path).expect("cold destination");
    let exported = export_product_intent(cold.connection(), "destination")?.expect("cold bundle");
    assert_eq!(
        serde_json::to_value(&exported.intent.cli_adoption_history)?,
        serde_json::to_value(&bundle.intent.cli_adoption_history)?
    );
    no_live_authority(cold.connection())?;
    let third = SqliteStore::open_in_memory().expect("third");
    restore_product_intent(third.connection(), "third", &exported)?;
    no_live_authority(third.connection())?;
    assert_eq!(
        serde_json::to_value(
            export_product_intent(third.connection(), "third")?
                .expect("third bundle")
                .intent
                .cli_adoption_history
        )?,
        serde_json::to_value(&bundle.intent.cli_adoption_history)?
    );
    Ok(())
}
#[test]
fn valid_checksums_cannot_promote_or_modify_quarantined_history() -> Result<()> {
    let source_db = SqliteStore::open_in_memory().expect("source");
    product(source_db.connection())?;
    source(source_db.connection())?;
    let original = export_product_intent(source_db.connection(), "source")?.expect("bundle");
    for mutation in 0..3 {
        let mut bundle: ProductIntentBundle = original.clone();
        let history = bundle
            .intent
            .cli_adoption_history
            .as_mut()
            .expect("history");
        match mutation {
            0 => history.historical_only = false,
            1 => history.restored_authority = "live".into(),
            _ => history.records[0].payload_json = Some("{\"forged\":true}".into()),
        }
        history.digest = commitment(history)?;
        bundle.checksum = bundle_checksum(6, &bundle.intent)?;
        let destination = SqliteStore::open_in_memory().expect("destination");
        assert!(restore_product_intent(destination.connection(), "destination", &bundle).is_err());
        no_live_authority(destination.connection())?;
        let states: u64 = destination.connection().query_row(
            "SELECT COUNT(*) FROM product_target_state",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(states, 0);
    }
    Ok(())
}
#[test]
fn oversized_cli_history_is_explicitly_unavailable_and_legacy_v1_stays_compatible() -> Result<()> {
    let source_db = SqliteStore::open_in_memory().expect("source");
    let conn = source_db.connection();
    product(conn)?;
    let legacy = export_product_intent(conn, "source")?.expect("legacy");
    assert_eq!(legacy.schema_version, 1);
    assert!(
        serde_json::to_value(&legacy)?["intent"]
            .get("cliAdoptionHistory")
            .is_none()
    );
    let destination = SqliteStore::open_in_memory().expect("legacy destination");
    restore_product_intent(destination.connection(), "legacy", &legacy)?;
    source(conn)?;
    let big = json!({"adoption":{"oversized":"x".repeat(super::MAX_ROW_BYTES+1)}}).to_string();
    conn.execute("UPDATE workflow_board_cli_imports SET import_provenance_json=?1 WHERE card_id='source-card'",[big])?;
    let bundle = export_product_intent(conn, "source")?.expect("bounded bundle");
    let history = bundle
        .intent
        .cli_adoption_history
        .as_ref()
        .expect("history");
    assert!(history.unavailable_record_count > 0);
    assert!(serde_json::to_vec(history)?.len() <= super::MAX_BYTES);
    let row = history
        .records
        .iter()
        .find(|row| row.kind == Kind::SourceProvenance)
        .expect("unavailable row");
    assert!(row.payload_json.is_none());
    assert!(row.payload_digest.is_none());
    let restored = SqliteStore::open_in_memory().expect("restored");
    restore_product_intent(restored.connection(), "bounded", &bundle)?;
    no_live_authority(restored.connection())?;
    Ok(())
}

#[test]
fn row_and_archive_byte_budgets_preserve_omission_boundaries_and_current_heads() -> Result<()> {
    for newest_class in 0..4 {
        prove_byte_budgets(newest_class)?;
    }
    Ok(())
}
fn prove_byte_budgets(newest_class: u8) -> Result<()> {
    let store = SqliteStore::open_in_memory().expect("source");
    let conn = store.connection();
    product(conn)?;
    source(conn)?;
    if newest_class >= 1 {
        super::title_tests::seed(conn)?;
    }
    if newest_class >= 2 {
        super::source_review_tests::seed(conn)?;
    }

    if newest_class == 3 {
        super::source_return_tests::seed(conn)?;
    }
    let payload = json!({"historicalBody":"x".repeat(300*1024)}).to_string();
    for index in 0..600 {
        conn.execute(
            "INSERT INTO workflow_board_cli_mapping_receipts VALUES(?1,'source-card','spec',?2)",
            params![
                format!("old-{index:04}"),
                if index < 10 { payload.as_str() } else { "{}" }
            ],
        )?;
    }
    let bundle = export_product_intent(conn, "source")?.expect("bounded bundle");
    let history = bundle
        .intent
        .cli_adoption_history
        .as_ref()
        .expect("archive");
    assert_eq!(
        bundle.schema_version,
        match newest_class {
            0 => 6,
            1 => 11,
            2 => 12,
            _ => 13,
        }
    );
    if newest_class >= 1 {
        assert!(
            history.records.iter().any(
                |row| row.kind == Kind::SourceTitleReconciliation && row.payload_json.is_some()
            )
        );
    }
    assert!(!serde_json::to_string(history)?.contains("private-title-session"));
    if newest_class >= 2 {
        assert!(
            history
                .records
                .iter()
                .any(|row| row.kind == Kind::SourceRevisionReview && row.payload_json.is_some())
        );
    }
    if newest_class == 3 {
        assert!(
            history
                .records
                .iter()
                .any(|row| row.kind == Kind::SourceRevisionReturn && row.payload_json.is_some())
        );
    }
    assert!(history.records.len() <= super::MAX_RECORDS);
    assert!(serde_json::to_vec(history)?.len() <= super::MAX_BYTES);
    assert!(history.omitted_record_count > 0);
    assert!(history.omitted_digest.is_some());
    assert!(history.unavailable_record_count > 0);
    for id in ["spec-mapping", "plan-mapping"] {
        assert!(
            history
                .records
                .iter()
                .any(|row| row.kind == Kind::MappingReceipt
                    && row.record_id == id
                    && row.payload_json.is_some()),
            "retain current {id} before old receipts"
        );
    }
    let cold = SqliteStore::open_in_memory().expect("destination");
    restore_product_intent(cold.connection(), "destination", &bundle)?;
    no_live_authority(cold.connection())?;
    assert_eq!(
        serde_json::to_value(
            export_product_intent(cold.connection(), "destination")?
                .expect("reexport")
                .intent
                .cli_adoption_history
        )?,
        serde_json::to_value(&bundle.intent.cli_adoption_history)?
    );
    Ok(())
}

pub(in crate::product_target_repo::portability) fn unavailable_version_fixture(
    version: u8,
) -> Result<super::Manifest> {
    let kind = match version {
        1 => Kind::SourceProvenance,
        2 => Kind::ComparisonSubject,
        3 => Kind::ComponentAssuranceBinding,
        4 => Kind::ComponentAssuranceSet,
        5 => Kind::VerificationOutputReceipt,
        6 => Kind::SourceTitleReconciliation,
        7 => Kind::SourceRevisionReview,
        8 => Kind::SourceRevisionReturn,
        9 => Kind::OriginalSourceRestoration,
        _ => return Err(super::invalid("test archive version")),
    };
    let mut row = super::HistoricalRow {
        source_project_id: "source".into(),
        card_id: "original-card".into(),
        kind,
        record_id: "original-unavailable-record".into(),
        payload_byte_length: super::MAX_ROW_BYTES as u64 + 1,
        payload_digest: None,
        payload_json: None,
        unavailable_reason: Some(super::Unavailable::RecordPayloadTooLarge),
        identity_digest: String::new(),
    };
    row.identity_digest = super::identity(&row)?;
    let mut history = super::Manifest {
        schema_version: format!("legioncode-cli-adoption-history/v{version}"),
        historical_only: true,
        observation_boundary: "exportSnapshot".into(),
        restored_authority: "none".into(),
        omitted: super::OMITTED.map(str::to_owned).to_vec(),
        unavailable_record_count: 1,
        omitted_record_count: 0,
        omitted_digest: None,
        records: vec![row],
        digest: String::new(),
    };
    history.digest = commitment(&history)?;
    super::validate(&history)?;
    Ok(history)
}
