use super::{TestResult, plan_mapping, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptAssessedCliDraftInput, WorkflowBoardAdoptCliDraftInput,
    WorkflowBoardApplyCliImportResult, WorkflowBoardCliAdoptionCompatibilityVerdict as Verdict,
    WorkflowBoardCliSpecLineage,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_spec_mapping::ConfirmSpecMappingInput, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn write_chain(
    root: &Path,
    child: &serde_json::Value,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    for (id, title) in [
        ("spec-earliest", "First intent"),
        ("spec-prior", "Previous intent"),
    ] {
        let dir = root.join(".legion-cli/specs").join(id);
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("SPEC.md"),
            format!(
                "---\nschemaVersion: legion-cli-spec/v1\nid: {id}\ntitle: {title}\nproblem: Existing source scope\n---\nOlder scope.\n"
            ),
        )?;
    }
    let foreign_task = root.join(".legion-cli/tasks/foreign.md");
    fs::write(
        foreign_task,
        "---\nid: prior-task\ntitle: Prior work\nspecId: spec-prior\ncontract:\n  filesAllowed: [src/foreign.rs]\n---\nOther source work.\n",
    )?;
    let mut prior = child.clone();
    prior["assessment"]["specId"] = json!("spec-prior");
    prior["assessment"]["inputFingerprint"] = json!("a".repeat(64));
    prior["assessment"]["predecessorSpecId"] = json!("spec-earliest");
    let preparation = root.join(".legion-cli/workflow/spec-prior/preparation.yaml");
    fs::create_dir_all(preparation.parent().ok_or("parent")?)?;
    // A predecessor's recorded fingerprint is historical and is preserved verbatim.
    fs::write(&preparation, super::serialize_exact_preparation(&prior)?)?;
    Ok(preparation)
}

pub(super) async fn prove_lineage() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut child = plan_mapping::source_document(root)?;
    child["assessment"]["predecessorSpecId"] = json!("spec-prior");
    write_preparation(root, &child)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let assessment = preview.adoption_compatibility.ok_or("assessment")?;
    assert_eq!(assessment.verdict, Verdict::Unsupported);
    assert!(
        assessment
            .blockers
            .iter()
            .any(|row| row.message.contains("spec-prior"))
    );

    let prior_preparation = write_chain(root, &child)?;
    child["assessment"]["predecessorSpecId"] = json!("spec-integrity");
    write_preparation(root, &child)?;
    let cycle = board
        .preview_cli_import(&preview_input()?)?
        .adoption_compatibility
        .ok_or("cycle")?;
    assert_eq!(cycle.verdict, Verdict::Unsupported);
    assert!(
        cycle
            .blockers
            .iter()
            .any(|row| row.message.contains("cyclic"))
    );

    child["assessment"]["predecessorSpecId"] = json!("spec-prior");
    write_preparation(root, &child)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    assert_eq!(preview.spec_manifest.len(), 3);
    assert_eq!(
        preview
            .tasks
            .iter()
            .map(|task| task.task_id.as_str())
            .collect::<Vec<_>>(),
        ["task"]
    );
    let assessment = preview.adoption_compatibility.ok_or("assessed source")?;
    assert_eq!(
        assessment.verdict,
        Verdict::SupportedDraft,
        "{:?}",
        assessment.blockers
    );
    let proposal = preview
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == "spec-integrity")
        .and_then(|entry| entry.preparation_review.as_ref())
        .and_then(|review| review.native_preparation_proposal.clone())
        .ok_or("proposal")?;
    let actor = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("scope-owner"),
        )?
    };
    let adopted = board.adopt_assessed_cli_draft_authenticated(&WorkflowBoardAdoptAssessedCliDraftInput {
        draft: WorkflowBoardAdoptCliDraftInput {
            source: serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,
            preparation_proposal: proposal,
        },
        expected_compatibility_digest: assessment.compatibility_digest,
    }, &actor.subject, &actor.session_id)?;
    let human = DecisionPrincipal {
        subject: &actor.subject,
        session: &actor.session_id,
    };
    Box::pin(confirm_lineage(&board, &adopted, &prior_preparation, human)).await
}

async fn confirm_lineage(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    adopted: &WorkflowBoardApplyCliImportResult,
    prior_preparation: &Path,
    human: DecisionPrincipal<'_>,
) -> TestResult {
    let manifest = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .and_then(|draft| draft.spec_obligations.as_ref())
        .ok_or("manifest")?;
    let row = manifest
        .obligations
        .iter()
        .find(|row| row.key == "assessment/lineage")
        .ok_or("lineage")?;
    let chain: WorkflowBoardCliSpecLineage =
        serde_json::from_value(row.payload.clone().ok_or("lineage payload")?)?;
    assert_eq!(
        chain
            .specs
            .iter()
            .map(|node| node.spec_id.as_str())
            .collect::<Vec<_>>(),
        ["spec-integrity", "spec-prior", "spec-earliest"]
    );
    assert_eq!(
        chain.specs[1].original_input_fingerprint,
        Some("a".repeat(64))
    );
    assert!(chain.specs[2].preparation.is_none());

    let input = ConfirmSpecMappingInput {
        receipt_id: "spec-lineage".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("spec digest")?,
        expected_manifest_digest: manifest.digest.clone(),
        predecessor_receipt_id: None,
    };
    let original = fs::read(prior_preparation)?;
    let mut changed = original.clone();
    changed.extend_from_slice(b"\n");
    fs::write(prior_preparation, changed)?;
    assert!(board.confirm_cli_spec_mapping(&input, human).await.is_err());
    fs::write(prior_preparation, original)?;
    board.confirm_cli_spec_mapping(&input, human).await?;
    let approval = serde_json::from_value(
        json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":input.expected_spec_digest}),
    )?;
    let result = board
        .approve_spec_authenticated(&approval, human.subject, human.session)
        .await?;
    assert!(result.revision > adopted.revision);
    Ok(())
}
