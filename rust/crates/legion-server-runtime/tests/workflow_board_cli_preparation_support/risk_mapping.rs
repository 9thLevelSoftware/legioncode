use super::{TestResult, plan_mapping, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptAssessedCliDraftInput, WorkflowBoardAdoptCliDraftInput,
    WorkflowBoardCliAdoptionCompatibilityVerdict, WorkflowBoardCliRequiredNativeInput,
    WorkflowBoardUpdatePlanInput,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_plan_mapping as mapping, cli_adoption_spec_mapping as spec_mapping,
    decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};

pub(super) async fn prove_risk_mapping() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = plan_mapping::source_document(root)?;
    source["strategy"]["kind"] = json!("risk-first");
    source["strategy"]["outcomes"][0]["taskIds"] = json!(["task", "dependent"]);
    source["strategy"]["risk"] = json!({"uncertainty":"Will the probe preserve output?","probeTaskId":"task","dependentTaskIds":["dependent"]});
    let task = root.join(".legion-cli/tasks/task.md");
    fs::write(
        &task,
        fs::read_to_string(&task)?.replace("blocks: []", "blocks: [dependent]"),
    )?;
    fs::write(
        root.join(".legion-cli/tasks/dependent.md"),
        "---\nid: dependent\ntitle: Dependent task\nspecId: spec-integrity\nblockedBy: [task]\nblocks: []\ncontract:\n  filesAllowed: [src/dependent.rs]\n  filesForbidden: []\n  expectedArtifacts: []\n  verificationCommands: []\n---\n",
    )?;
    source["testingMethods"].as_array_mut().ok_or("methods")?.push(json!({"taskId":"dependent","method":"existing-checks","behavior":"Preserve input identity","testInterface":"git diff --exit-code","limitations":[]}));
    write_preparation(root, &source)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let compatibility_digest = assert_pending(&preview, &orch)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("risk-owner"),
        )?
    };
    let adopted=board.adopt_assessed_cli_draft_authenticated(&WorkflowBoardAdoptAssessedCliDraftInput{draft:WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|r|r.native_preparation_proposal.clone()).ok_or("proposal")?},expected_compatibility_digest:compatibility_digest},&human.subject,&human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|i| i.adoption.as_ref())
        .ok_or("draft")?;
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let spec = spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "risk-spec".into(),
        card_id: adopted.card_id.to_string(),
        expected_revision: i64::try_from(adopted.revision)?,
        expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("digest")?,
        expected_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    board.confirm_cli_spec_mapping(&spec, actor).await?;
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,&human.subject,&human.session_id).await?;
    let mut input = plan_mapping::plan(adopted.card_id.as_str(), approved.revision)?;
    let review = board
        .get_card_detail(&serde_json::from_value(
            json!({"cardId":adopted.card_id,"projectId":"proj-board-1"}),
        )?)?
        .cli_adoption_review
        .ok_or("review")?;
    let suggestion = review
        .suggested_plan
        .ok_or("risk source suggestion unavailable")?;
    assert!(
        suggestion
            .strategy_metadata
            .as_ref()
            .and_then(|m| m.probe_exit_criterion())
            .is_none()
    );
    input.strategy = suggestion.strategy;
    input.strategy_rationale = suggestion.strategy_rationale;
    input.strategy_metadata = suggestion.strategy_metadata;
    input.tasks = Some(suggestion.tasks);
    input.checks = Some(suggestion.checks);
    input.ac_mappings = Some(suggestion.ac_mappings);
    input.preparation_artifacts = suggestion.preparation_artifacts;
    Box::pin(confirm(
        &board,
        &orch,
        &adopted.card_id,
        input,
        draft,
        actor,
    ))
    .await
}

fn assert_pending(
    preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult,
    orch: &legion_orchestrator::Orchestrator,
) -> Result<String, Box<dyn std::error::Error>> {
    let assessment = preview
        .adoption_compatibility
        .as_ref()
        .ok_or("assessment")?;
    assert_eq!(
        assessment.verdict,
        WorkflowBoardCliAdoptionCompatibilityVerdict::NeedsNativeInput
    );
    assert_eq!(
        assessment.required_native_inputs,
        vec![WorkflowBoardCliRequiredNativeInput::RiskProbeExit]
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |row| {
        row.get(0)
    })?;
    assert_eq!(
        count, 0,
        "Preview cannot author a native Plan or take ownership"
    );
    Ok(assessment.compatibility_digest.clone())
}

async fn confirm(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
    mut input: WorkflowBoardUpdatePlanInput,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let missing = Box::pin(board.update_plan(&input)).await?;
    let mut confirmation = mapping::ConfirmPlanMappingInput {
        receipt_id: "risk-plan".into(),
        card_id: card.to_string(),
        expected_revision: i64::try_from(missing.revision)?,
        expected_plan_digest: missing.plan_digest.ok_or("digest")?,
        expected_manifest_digest: draft
            .plan_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "risk-spec".into(),
    };
    assert!(
        board
            .confirm_cli_plan_mapping(&confirmation, actor)
            .await
            .is_err()
    );
    input.expected_revision = missing.revision;
    let metadata = input.strategy_metadata.as_mut().ok_or("metadata")?;
    metadata.probe_exit_criterion = legion_contracts::orchestration::PatchValue::Set(
        serde_json::from_value(json!({"checkId":"check","expectedExitCode":0}))?,
    );
    let mut wrong = input.clone();
    wrong
        .strategy_metadata
        .as_mut()
        .ok_or("metadata")?
        .probe_exit_criterion = legion_contracts::orchestration::PatchValue::Set(
        serde_json::from_value(json!({"checkId":"unrelated","expectedExitCode":0}))?,
    );
    assert!(Box::pin(board.update_plan(&wrong)).await.is_err());
    let updated = Box::pin(board.update_plan(&input)).await?;
    confirmation.expected_revision = i64::try_from(updated.revision)?;
    confirmation.expected_plan_digest = updated.plan_digest.ok_or("digest")?;
    let receipt = board.confirm_cli_plan_mapping(&confirmation, actor).await?;
    assert_eq!(
        receipt.input.mapping_evidence["nativeProbeExitAugmentation"],
        json!({"checkId":"check","expectedExitCode":0})
    );
    assert!(
        receipt.input.mapping_evidence["rows"]
            .as_array()
            .ok_or("rows")?
            .iter()
            .any(|r| r["key"] == "strategy/risk/probeExitCriterion"
                && r["verdict"] == "explicitNativeAugmentation")
    );
    board.confirm_cli_plan_mapping(&confirmation, actor).await?;
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    Box::pin(prove_probe_gate(board, orch, card, approved.revision)).await?;
    Ok(())
}

async fn prove_probe_gate(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> TestResult {
    let denied=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":revision,"stage":"execute","taskId":"dependent","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await.err().ok_or("Dependent started before probe")?;
    assert!(
        denied.message.contains("blocked") || denied.message.contains("probe"),
        "{}",
        denied.message
    );
    board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":revision,"stage":"execute","taskId":"task","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    let worker = orch.manual_outbox_worker(
        legion_server_runtime::RuntimeOutboxExecutor::new(orch.clone()),
        legion_orchestrator::outbox::OutboxWorkerOptions {
            worker_id: "risk-adoption-probe".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let detail = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    let input = serde_json::from_value(
        json!({"cardId":card,"expectedRevision":detail.summary.revision,"stage":"execute","taskId":"dependent","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}),
    )?;
    let blocked = board
        .start_stage(&input)
        .await
        .err()
        .ok_or("Dependent ran without probe Check")?;
    assert!(
        blocked.message.contains("in_progress") && blocked.message.contains("one mutating task"),
        "{}",
        blocked.message
    );
    let checked = board
        .run_planned_check(card.as_str(), "check", Some(detail.summary.revision))
        .await?;
    assert!(
        checked
            .check_receipts
            .iter()
            .any(|receipt| receipt.check_id == "check"
                && receipt.status
                    == legion_contracts::workflow_board::WorkflowBoardCheckStatus::Passed)
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    crate::unchanged_support::confirm_unchanged_task(orch, board, card.as_str(), "task").await?;
    let completed = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    assert!(
        completed
            .task_executions
            .iter()
            .any(|task| task.task_id == "task"
                && task.status
                    == legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed)
    );
    let run=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":completed.summary.revision,"stage":"execute","taskId":"dependent","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    assert_eq!(run.task_id.as_deref(), Some("dependent"));
    worker.drain().await?;
    Ok(())
}
