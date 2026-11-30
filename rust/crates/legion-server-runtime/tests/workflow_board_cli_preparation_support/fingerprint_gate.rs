use super::{
    TestResult, digest, plan_mapping, preview_input, serialize_exact_preparation, setup_m2_board,
    write_preparation,
};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptCliDraftInput, WorkflowBoardCliImportProvenance,
    WorkflowBoardCliSourceObligationKind as Kind,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_spec_mapping as spec_mapping, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};

const SOURCE: &str = ".legion-cli/workflow/spec-integrity/preparation.yaml";

fn review_error(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
) -> Result<Option<String>, Box<dyn std::error::Error>> {
    let preview = board.preview_cli_import(&preview_input()?)?;
    Ok(preview
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == "spec-integrity")
        .ok_or("manifest")?
        .preparation_review_error
        .clone())
}

pub(super) async fn prove_new_adoption_gate() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = plan_mapping::source_document(root)?;
    fs::write(root.join("Intent_Notes.md"), "notes")?;
    source["specArtifacts"][0]["inputs"] = json!([
        {"path":"intent.md","digest":digest(b"intent")},
        {"path":"Intent_Notes.md","digest":digest(b"notes")}
    ]);
    write_preparation(root, &source)?;
    assert_eq!(
        review_error(&board)?,
        None,
        "uppercase and underscore inputs are supported"
    );

    let written = fs::read_to_string(root.join(SOURCE))?;
    let fingerprint = written
        .lines()
        .find_map(|line| line.strip_prefix("assessment: "))
        .map(serde_json::from_str::<serde_json::Value>)
        .ok_or("assessment line")??["inputFingerprint"]
        .as_str()
        .ok_or("fingerprint")?
        .to_owned();
    let mut tampered = source.clone();
    let last = if fingerprint.ends_with('0') { "1" } else { "0" };
    tampered["assessment"]["inputFingerprint"] = json!(format!("{}{last}", &fingerprint[..63]));
    fs::write(root.join(SOURCE), serialize_exact_preparation(&tampered)?)?;
    let refused = review_error(&board)?.ok_or("mismatch must be diagnosed")?;
    assert!(refused.contains("[input_identity]"), "{refused}");
    Box::pin(assert_adoption_refused(&orch, &board)).await?;

    fs::write(root.join("caf\u{e9}.md"), "accented")?;
    source["specArtifacts"][0]["inputs"] = json!([
        {"path":"intent.md","digest":digest(b"intent")},
        {"path":"caf\u{e9}.md","digest":digest(b"accented")}
    ]);
    source["assessment"]["inputFingerprint"] = json!("0".repeat(64));
    fs::write(root.join(SOURCE), serialize_exact_preparation(&source)?)?;
    let unsupported = review_error(&board)?.ok_or("collation must be diagnosed")?;
    assert!(
        unsupported.contains("[unsupported_input_collation]"),
        "{unsupported}"
    );
    Ok(())
}

pub(super) async fn prove_reauthorization_gate() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    plan_mapping::source(Path::new(&root))?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = super::knowledge_mapping::issue_human(&orch)?;
    let adopted = board.adopt_cli_draft_authenticated(
        &WorkflowBoardAdoptCliDraftInput {
            source: serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,
            preparation_proposal: preview.spec_manifest[0]
                .preparation_review
                .as_ref()
                .and_then(|review| review.native_preparation_proposal.clone())
                .ok_or("proposal")?,
        },
        &human.subject,
        &human.session_id,
    )?;
    let card = adopted.card_id.to_string();
    let manifest_digest = rewrite_stored_fingerprint(&orch, &card)?;
    let input = spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "legacy-fingerprint".into(),
        card_id: card.clone(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
        expected_manifest_digest: manifest_digest,
        predecessor_receipt_id: None,
    };
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let refused = board
        .confirm_cli_spec_mapping(&input, actor)
        .await
        .expect_err("a stored fingerprint that does not match its inputs fails closed");
    assert!(
        refused.message.contains("fingerprint does not match"),
        "{}",
        refused.message
    );
    Ok(())
}

async fn assert_adoption_refused(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
) -> TestResult {
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = super::knowledge_mapping::issue_human(orch)?;
    let source: legion_contracts::workflow_board::WorkflowBoardApplyCliImportInput =
        serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}),
        )?;
    let direct = WorkflowBoardAdoptCliDraftInput {
        source: source.clone(),
        preparation_proposal: preview.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|review| review.native_preparation_proposal.clone())
            .ok_or("proposal")?,
    };
    let assessment = preview
        .adoption_compatibility
        .as_ref()
        .ok_or("assessment")?;
    assert_eq!(
        assessment.verdict,
        legion_contracts::workflow_board::WorkflowBoardCliAdoptionCompatibilityVerdict::Unsupported
    );
    let assessed = legion_contracts::workflow_board::WorkflowBoardAdoptAssessedCliDraftInput {
        draft: direct.clone(),
        expected_compatibility_digest: assessment.compatibility_digest.clone(),
    };
    assert!(
        board
            .adopt_assessed_cli_draft_authenticated(&assessed, &human.subject, &human.session_id)
            .is_err()
    );
    assert!(board.apply_cli_import(&source).is_err());
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let cards: i64 =
            conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |row| {
                row.get(0)
            })?;
        assert_eq!(cards, 0);
    }
    // Direct adoption records a blocked draft by design; authority is granted only at confirmation.
    let adopted =
        board.adopt_cli_draft_authenticated(&direct, &human.subject, &human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("draft")?;
    let review = super::plan_mapping::read_mapping(board, &adopted.card_id)?;
    assert_eq!(
        review.spec.status,
        legion_contracts::workflow_board::WorkflowBoardCliAdoptionPhaseStatus::Blocked
    );
    assert!(
        review
            .spec
            .blocker
            .as_deref()
            .is_some_and(|blocker| blocker.contains("fingerprint does not match")),
        "{:?}",
        review.spec.blocker
    );
    let input = spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "tampered".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    assert!(board.confirm_cli_spec_mapping(&input, actor).await.is_err());
    Ok(())
}

/// Emulates an import admitted before the fingerprint gate: arbitrary but internally consistent.
fn rewrite_stored_fingerprint(
    orch: &legion_orchestrator::Orchestrator,
    card: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let raw: String = conn.query_row(
        "SELECT import_provenance_json FROM workflow_board_cli_imports WHERE card_id=?1",
        [card],
        |row| row.get(0),
    )?;
    let mut provenance: WorkflowBoardCliImportProvenance = serde_json::from_str(&raw)?;
    let draft = provenance.adoption.as_mut().ok_or("draft")?;
    let arbitrary = digest(b"original-fingerprint");
    draft
        .preparation_source
        .input_fingerprint
        .clone_from(&arbitrary);
    let manifest = draft.spec_obligations.as_mut().ok_or("manifest")?;
    let row = manifest
        .obligations
        .iter_mut()
        .find(|row| row.kind == Kind::Assessment)
        .ok_or("assessment row")?;
    let payload = row.payload.as_mut().ok_or("assessment payload")?;
    payload["inputFingerprint"] = json!(arbitrary);
    row.digest = legion_workflows::sha256_prefixed(&serde_json::to_vec(payload)?);
    manifest.digest.clear();
    manifest.digest = legion_workflows::sha256_prefixed(&serde_json::to_vec(&*manifest)?);
    let digest = manifest.digest.clone();
    conn.execute(
        "UPDATE workflow_board_cli_imports SET import_provenance_json=?2 WHERE card_id=?1",
        rusqlite::params![card, serde_json::to_string(&provenance)?],
    )?;
    Ok(digest)
}

pub(super) async fn prove_plan_reauthorization_gate() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    plan_mapping::source(Path::new(&root))?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = super::knowledge_mapping::issue_human(&orch)?;
    let adopted = board.adopt_cli_draft_authenticated(
        &WorkflowBoardAdoptCliDraftInput {
            source: serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,
            preparation_proposal: preview.spec_manifest[0]
                .preparation_review
                .as_ref()
                .and_then(|review| review.native_preparation_proposal.clone())
                .ok_or("proposal")?,
        },
        &human.subject,
        &human.session_id,
    )?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("draft")?;
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let spec = spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "spec-for-plan".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    board.confirm_cli_spec_mapping(&spec, actor).await?;
    let approved = board
        .approve_spec_authenticated(
            &serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,
            &human.subject,
            &human.session_id,
        )
        .await?;
    let updated = Box::pin(board.update_plan(&plan_mapping::use_mapped_plan(
        &board,
        &adopted.card_id,
        approved.revision,
    )?))
    .await?;
    rewrite_stored_fingerprint(&orch, adopted.card_id.as_str())?;
    let plan = legion_persistence::workflow_board_repo::cli_adoption_plan_mapping::ConfirmPlanMappingInput {
        receipt_id: "plan-after-legacy".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(updated.revision)?,
        expected_plan_digest: updated.plan_digest.clone().ok_or("Plan digest")?,
        expected_manifest_digest: draft.plan_obligations.as_ref().ok_or("Plan manifest")?.digest.clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "spec-for-plan".into(),
    };
    let refused = board
        .confirm_cli_plan_mapping(&plan, actor)
        .await
        .expect_err("Plan confirmation re-validates the approved Spec source");
    assert!(
        refused.message.contains("fingerprint does not match"),
        "{}",
        refused.message
    );
    Ok(())
}

pub(super) fn prove_unknown_input_keys_refused() -> TestResult {
    let (_temp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = plan_mapping::source_document(root)?;
    source["specArtifacts"][1]["inputs"][0]["note"] =
        json!("not part of the reference input schema");
    write_preparation(root, &source)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let entry = preview
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == "spec-integrity")
        .ok_or("manifest")?;
    assert!(
        entry
            .preparation_review
            .as_ref()
            .and_then(|review| review.native_preparation_proposal.as_ref())
            .is_none()
    );
    assert!(!preview.can_apply);
    Ok(())
}

pub(super) async fn prove_supported_inputs_reach_spec_approval() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = plan_mapping::source_document(root)?;
    fs::write(root.join("Intent_Notes.md"), "notes")?;
    source["specArtifacts"][0]["inputs"] = json!([
        {"path":"intent.md","digest":digest(b"intent")},
        {"path":"Intent_Notes.md","digest":digest(b"notes")}
    ]);
    source["knowledge"] = source["specArtifacts"][0]["inputs"].clone();
    write_preparation(root, &source)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = super::knowledge_mapping::issue_human(&orch)?;
    let adopted = board.adopt_cli_draft_authenticated(
        &WorkflowBoardAdoptCliDraftInput {
            source: serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,
            preparation_proposal: preview.spec_manifest[0]
                .preparation_review
                .as_ref()
                .and_then(|review| review.native_preparation_proposal.clone())
                .ok_or("proposal")?,
        },
        &human.subject,
        &human.session_id,
    )?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("draft")?;
    let input = spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "ascii-inputs".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("Spec digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    board.confirm_cli_spec_mapping(&input, actor).await?;
    board
        .approve_spec_authenticated(
            &serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":input.expected_spec_digest}))?,
            &human.subject,
            &human.session_id,
        )
        .await?;
    Ok(())
}
