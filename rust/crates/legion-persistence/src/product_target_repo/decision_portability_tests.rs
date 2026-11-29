use super::*;
use crate::product_target_repo::{ProductTargetCommand, apply_product_command, get_product};
use crate::sqlite::SqliteStore;
use crate::workflow_board_repo::{CreateCardInput, create_card};
use legion_contracts::workflow_board::product::ProductTargetAction;
use serde_json::json;

fn decision_source(conn: &Connection, project: &str, answer: &str) -> Result<()> {
    create_card(
        conn,
        &CreateCardInput {
            card_id: "same-card",
            revision_id: "same-card-created",
            project_id: project,
            title: "Decision source",
            brief: "Decision source",
            intake_goal: None,
            brief_path: None,
            brief_digest: None,
            input_paths_json: None,
            source_type: "idea",
            assistance_mode: "balanced",
            workspace_strategy_json: r#"{"type":"root"}"#,
            worktree_path: None,
            branch: None,
            model_selection_json: None,
            runtime_mode: None,
            interaction_mode: None,
            spec_json: "{}",
            spec_digest: None,
            wireframes_digest: None,
        },
        "2026-01-01T00:00:00Z",
    )?;
    for id in ["accepted", "open", "unavailable"] {
        conn.execute("INSERT INTO workflow_board_decisions(card_id,decision_id,round_index,prompt,last_action,status,answer,rationale,created_at,updated_at) VALUES('same-card',?1,1,'private prompt must not export','edit','resolved',?2,'private rationale must not export','2026-01-01','2026-01-02')",params![id,answer])?;
    }
    Ok(())
}

pub(super) fn accepted_source(conn: &Connection) -> Result<()> {
    decision_source(conn, "source", "private answer must not export")?;
    let target = serde_json::from_value(
        json!({"title":"App","purpose":"Plan","users":["Users"],"outcomes":["Saved plans"],"constraints":[],"exclusions":[],"finishConditions":["Reload plans"],"capabilities":[{"id":"plans","title":"Plans","outcome":"Saved plans"}],"journeys":[],"requirements":[{"id":"REQ-1","capabilityId":"plans","statement":"Plan reliably","expectedObservation":"Plans reload","decisionLinks":[{"cardId":"same-card","decisionId":"accepted"},{"cardId":"same-card","decisionId":"open"},{"cardId":"same-card","decisionId":"unavailable"}]}]}),
    )?;
    let apply = |id: &str, revision, action| {
        apply_product_command(
            conn,
            &ProductTargetCommand {
                project_id: "source".into(),
                command_id: id.into(),
                actor_id: "human".into(),
                session_id: "session-id-only".into(),
                expected_revision: revision,
                expected_baseline_id: None,
                action,
            },
            "2026-01-03T00:00:00Z",
        )
    };
    let draft = apply("save", 0, ProductTargetAction::SaveDraft { target })?
        .draft
        .ok_or_else(|| invalid("missing draft"))?;
    apply(
        "submit",
        1,
        ProductTargetAction::SubmitDraft {
            baseline_id: draft.baseline_id.clone(),
        },
    )?;
    apply(
        "accept",
        2,
        ProductTargetAction::AcceptBaseline {
            baseline_id: draft.baseline_id,
            digest: draft.digest,
        },
    )?;
    conn.execute("UPDATE workflow_board_decisions SET status='unresolved',answer=NULL,last_action='unsure',updated_at='2026-02-01' WHERE decision_id='open'",[])?;
    conn.execute("UPDATE workflow_board_decisions SET status='rejected',answer=NULL,updated_at='2026-02-01' WHERE decision_id='unavailable'",[])?;
    Ok(())
}

#[test]
fn decision_provenance_is_source_scoped_passive_and_survives_restore() -> Result<()> {
    let source = SqliteStore::open_in_memory().expect("source");
    accepted_source(source.connection())?;
    let bundle = export_product_intent(source.connection(), "source")?
        .ok_or_else(|| invalid("missing bundle"))?;
    let value = serde_json::to_value(&bundle)?;
    let changes = source.connection().total_changes();
    assert_eq!(
        serde_json::to_value(export_product_intent(source.connection(), "source")?)?,
        json!(value)
    );
    assert_eq!(source.connection().total_changes(), changes);
    assert_eq!(value["schemaVersion"], 4);
    let provenance = &value["intent"]["decisionProvenance"];
    assert_eq!(provenance["records"][0]["status"], "accepted");
    assert_eq!(provenance["records"][1]["status"], "open");
    assert_eq!(provenance["records"][1]["decisionUpdatedAt"], "2026-02-01");
    assert_eq!(provenance["records"][2]["status"], "unavailable");
    assert!(!value.to_string().contains("private answer"));
    assert!(!value.to_string().contains("private prompt"));
    assert!(!value.to_string().contains("private rationale"));
    let temporary = tempfile::tempdir().expect("destination directory");
    let path = temporary.path().join("restored.sqlite");
    let destination = SqliteStore::open(&path).expect("destination");
    decision_source(
        destination.connection(),
        "destination",
        "different local answer",
    )?;
    let restored = restore_product_intent(destination.connection(), "destination", &bundle)?;
    let snapshot = serde_json::to_value(&restored)?;
    assert_eq!(&snapshot["decisionProvenance"], provenance);
    assert_eq!(snapshot["decisionProvenance"]["historicalOnly"], true);
    let answer:String=destination.connection().query_row("SELECT answer FROM workflow_board_decisions WHERE card_id='same-card' AND decision_id='accepted'",[],|row|row.get(0))?;
    assert_eq!(answer, "different local answer");
    assert!(
        restored
            .coverage
            .iter()
            .all(|coverage| coverage.card_ids.is_empty())
    );
    let release =
        crate::product_release_repo::get_release(destination.connection(), "destination")?;
    let trace = release
        .target_completion
        .and_then(|completion| completion.requirement_traceability)
        .ok_or_else(|| invalid("restored requirement trace"))?;
    assert!(trace.rows[0].decision_links.iter().all(|link|link.status==legion_contracts::workflow_board::release::ProductRequirementDecisionStatus::Unavailable));
    drop(destination);
    let destination = SqliteStore::open(&path).expect("reopened destination");
    let reexported = serde_json::to_value(
        export_product_intent(destination.connection(), "destination")?
            .ok_or_else(|| invalid("missing re-export"))?,
    )?;
    assert_eq!(&reexported["intent"]["decisionProvenance"], provenance);
    assert_eq!(
        serde_json::to_value(get_product(destination.connection(), "destination")?)?["decisionProvenance"],
        *provenance
    );
    Ok(())
}

#[test]
fn decision_provenance_rejects_rechecksummed_foreign_scope_and_preserves_legacy_restore()
-> Result<()> {
    let source = SqliteStore::open_in_memory().expect("source");
    accepted_source(source.connection())?;
    let original = export_product_intent(source.connection(), "source")?
        .ok_or_else(|| invalid("missing bundle"))?;
    for change in [
        "requirement",
        "project",
        "duplicate",
        "selection",
        "omissions",
        "version",
    ] {
        let mut bundle = original.clone();
        let provenance = bundle
            .intent
            .decision_provenance
            .as_mut()
            .expect("provenance");
        match change {
            "requirement" => provenance.records[0].requirement_id = "unbound".into(),
            "project" => provenance.records[0].source_project_id = "other".into(),
            "duplicate" => {
                provenance.records.push(provenance.records[0].clone());
                provenance.record_count += 1;
            }
            "selection" => {
                provenance.records[0].answer_digest = Some(format!("sha256:{}", "0".repeat(64)));
            }
            "omissions" => provenance.omitted_link_count = 1,
            _ => bundle.schema_version = 1,
        }
        bundle.checksum = canonical_digest(&(bundle.schema_version, &bundle.intent))?;
        let destination = SqliteStore::open_in_memory().expect("destination");
        assert!(
            restore_product_intent(destination.connection(), "destination", &bundle).is_err(),
            "{change}"
        );
        assert_eq!(
            get_product(destination.connection(), "destination")?.revision,
            0
        );
    }
    let mut legacy = original;
    legacy.intent.decision_provenance = None;
    legacy.schema_version = 1;
    legacy.checksum = bundle_checksum(legacy.schema_version, &legacy.intent)?;
    let destination = SqliteStore::open_in_memory().expect("destination");
    decision_source(
        destination.connection(),
        "destination",
        "different local answer",
    )?;
    let restored = restore_product_intent(destination.connection(), "destination", &legacy)?;
    assert!(restored.decision_provenance.is_none());
    let exported = export_product_intent(destination.connection(), "destination")?
        .ok_or_else(|| invalid("re-export"))?;
    let provenance = exported
        .intent
        .decision_provenance
        .ok_or_else(|| invalid("omission disclosure"))?;
    assert_eq!(provenance.record_count, 0);
    assert_eq!(provenance.omitted_link_count, 3);
    assert!(provenance.truncated);
    assert_eq!(provenance.records, Vec::new());
    Ok(())
}

#[test]
fn decision_provenance_bounds_capture_and_preview_without_preventing_intent_export() -> Result<()> {
    let source = SqliteStore::open_in_memory().expect("source");
    accepted_source(source.connection())?;
    let conn = source.connection();
    let current = state(conn, "source")?;
    let mut target = super::super::manifest::load_target(
        conn,
        "source",
        current.accepted.as_deref().expect("accepted"),
    )?;
    let template = target.requirements[0].clone();
    target.requirements = (0..900)
        .map(|index| {
            let mut requirement = template.clone();
            requirement.id = format!("REQ-{index:04}");
            requirement
        })
        .collect();
    let command = ProductTargetCommand {
        project_id: "source".into(),
        command_id: "large-draft".into(),
        actor_id: "human".into(),
        session_id: "session".into(),
        expected_revision: current.revision,
        expected_baseline_id: current.accepted,
        action: ProductTargetAction::SaveDraft { target },
    };
    apply_product_command(conn, &command, "2026-02-01")?;
    let bundle = export_product_intent(conn, "source")?.ok_or_else(|| invalid("large export"))?;
    let provenance = bundle
        .intent
        .decision_provenance
        .as_ref()
        .ok_or_else(|| invalid("provenance"))?;
    assert!(provenance.truncated && provenance.omitted_link_count > 0);
    assert!(provenance.records.len() <= 2048);
    assert_eq!(
        provenance.record_count + provenance.omitted_link_count,
        2703
    );
    assert!(serde_json::to_vec(provenance)?.len() <= 512 * 1024);
    let destination = SqliteStore::open_in_memory().expect("destination");
    let restored = restore_product_intent(destination.connection(), "destination", &bundle)?;
    let preview = restored.decision_provenance.expect("preview");
    assert!(preview.records_truncated && preview.records.len() <= 32);
    assert_eq!(preview.record_count, provenance.record_count);
    let exported = export_product_intent(destination.connection(), "destination")?
        .ok_or_else(|| invalid("large re-export"))?;
    assert_eq!(
        exported.intent.decision_provenance,
        bundle.intent.decision_provenance
    );
    Ok(())
}

#[test]
fn acceptance_history_is_passive_and_survives_cold_restore() -> Result<()> {
    let source = SqliteStore::open_in_memory().expect("source");
    let conn = source.connection();
    accepted_source(conn)?;
    let baseline = get_product(conn, "source")?
        .accepted
        .ok_or_else(|| invalid("accepted"))?;
    let d = format!("sha256:{}", "a".repeat(64));
    let metadata =
        json!({"productGovernance":{"baselineId":baseline.baseline_id,"linkSetDigest":d}});
    conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,spec_digest,plan_digest,approved_by,approved_at,metadata_json) VALUES('plan-proof','same-card','plan','superseded',2,?1,?1,?1,'human','now',?2)",params![d,metadata.to_string()])?;
    let observation = json!({"criterionId":"AC-1","procedureDigest":d,"planApprovalId":"plan-proof","specDigest":d,"planDigest":d,"actualObservation":"PRIVATE OBSERVATION"});
    conn.execute("INSERT INTO workflow_board_acceptance_observations VALUES('observation-proof','same-card','AC-1',?1,?2,'now')",params![d,observation.to_string()])?;
    let selection = json!({"selectionId":"selection-proof","criterionId":"AC-1","methodId":"manual","catalogDigest":d,"methodDigest":d,"planApprovalId":"plan-proof","cardRevision":3,"selectedBy":"human","selectedSession":"PRIVATE SESSION","selectedAt":"now"});
    conn.execute("INSERT INTO workflow_board_method_selection_receipts VALUES('selection-proof','same-card','command-proof',?1,?2)",params![d,selection.to_string()])?;
    let bundle = export_product_intent(conn, "source")?.ok_or_else(|| invalid("bundle"))?;
    let value = serde_json::to_value(&bundle)?;
    assert_eq!(value["schemaVersion"], 5);
    let history = &value["intent"]["acceptanceHistory"];
    assert_eq!(history["historicalOnly"], true);
    assert_eq!(history["records"].as_array().map(Vec::len), Some(2));
    assert!(!value.to_string().contains("PRIVATE OBSERVATION"));
    assert!(!value.to_string().contains("PRIVATE SESSION"));
    let directory = tempfile::tempdir().expect("destination");
    let path = directory.path().join("cold.sqlite");
    let destination = SqliteStore::open(&path).expect("open");
    restore_product_intent(destination.connection(), "destination", &bundle)?;
    let restored = serde_json::to_value(get_product(destination.connection(), "destination")?)?;
    assert_eq!(restored["acceptanceHistory"]["recordCount"], 2);
    assert_eq!(restored["acceptanceHistory"]["recordsTruncated"], false);
    assert_eq!(restored["acceptanceHistory"]["records"], history["records"]);
    let active:i64=destination.connection().query_row("SELECT (SELECT count(*) FROM workflow_board_cards)+(SELECT count(*) FROM workflow_board_approvals)+(SELECT count(*) FROM workflow_board_method_selections)+(SELECT count(*) FROM workflow_board_acceptance_observations)",[],|row|row.get(0))?;
    assert_eq!(active, 0);
    drop(destination);
    let destination = SqliteStore::open(&path).expect("cold open");
    let reexport = serde_json::to_value(
        export_product_intent(destination.connection(), "destination")?
            .ok_or_else(|| invalid("reexport"))?,
    )?;
    assert_eq!(&reexport["intent"]["acceptanceHistory"], history);
    reject_forged_acceptance_history(destination.connection(), &bundle)?;
    verify_bounded_acceptance_history(conn, destination.connection(), &d, &selection)
}

fn reject_forged_acceptance_history(
    destination: &rusqlite::Connection,
    bundle: &ProductIntentBundle,
) -> Result<()> {
    for mutation in [
        "plan",
        "baseline",
        "source",
        "omissions",
        "duplicate",
        "version",
    ] {
        let mut value = serde_json::to_value(bundle)?;
        let history = &mut value["intent"]["acceptanceHistory"];
        match mutation {
            "plan" => history["records"][0]["planApprovalId"] = json!("unknown-plan"),
            "baseline" => history["records"][0]["baselineId"] = json!("unknown-baseline"),
            "source" => history["records"][0]["sourceProjectId"] = json!("foreign-project"),
            "omissions" => history["omitted"] = json!([]),
            "duplicate" => {
                let duplicate = history["records"][0].clone();
                history["records"]
                    .as_array_mut()
                    .expect("records")
                    .push(duplicate);
            }
            _ => value["schemaVersion"] = json!(4),
        }
        let mut invalid_bundle: ProductIntentBundle = serde_json::from_value(value)?;
        invalid_bundle.checksum =
            canonical_digest(&(invalid_bundle.schema_version, &invalid_bundle.intent))?;
        assert!(
            restore_product_intent(destination, mutation, &invalid_bundle).is_err(),
            "{mutation}"
        );
        let archives: i64 = destination.query_row(
            "SELECT count(*) FROM product_acceptance_history_archives WHERE project_id=?1",
            [mutation],
            |r| r.get(0),
        )?;
        assert_eq!(archives, 0);
    }
    Ok(())
}

fn verify_bounded_acceptance_history(
    conn: &rusqlite::Connection,
    destination: &rusqlite::Connection,
    d: &str,
    selection: &serde_json::Value,
) -> Result<()> {
    for index in 0..520 {
        let mut row = selection.clone();
        let id = format!("bounded-{index:04}");
        row["selectionId"] = json!(id);
        conn.execute(
            "INSERT INTO workflow_board_method_selection_receipts VALUES(?1,'same-card',?1,?2,?3)",
            params![id, d, row.to_string()],
        )?;
    }
    let bounded = serde_json::to_value(
        export_product_intent(conn, "source")?.ok_or_else(|| invalid("bounded"))?,
    )?;
    let archive = &bounded["intent"]["acceptanceHistory"];
    assert!(
        archive["omittedRecordCount"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
    assert!(
        archive["records"]
            .as_array()
            .is_some_and(|records| records.len() < 512)
    );
    assert!(serde_json::to_vec(archive)?.len() <= 512 * 1024);
    let bounded_bundle: ProductIntentBundle = serde_json::from_value(bounded.clone())?;
    restore_product_intent(destination, "bounded-preview", &bounded_bundle)?;
    let preview =
        serde_json::to_value(get_product(destination, "bounded-preview")?)?["acceptanceHistory"]
            .clone();
    assert_eq!(
        preview["recordCount"],
        archive["records"]
            .as_array()
            .ok_or_else(|| invalid("records"))?
            .len()
    );
    assert_eq!(preview["recordsTruncated"], true);
    assert_eq!(preview["omittedRecordCount"], archive["omittedRecordCount"]);
    assert!(
        preview["records"]
            .as_array()
            .is_some_and(|records| records.len() <= 32)
    );
    assert!(serde_json::to_vec(&preview)?.len() <= 32 * 1024);
    let full = serde_json::to_value(
        export_product_intent(destination, "bounded-preview")?
            .ok_or_else(|| invalid("full archive"))?,
    )?;
    assert_eq!(&full["intent"]["acceptanceHistory"], archive);

    Ok(())
}
