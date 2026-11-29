use super::{TestResult, plan_mapping, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptAssessedCliDraftInput, WorkflowBoardAdoptCliDraftInput,
    WorkflowBoardCliAdoptionCompatibilityVerdict as Verdict,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_plan_mapping as mapping, cli_adoption_spec_mapping as spec_mapping,
    decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};
const CHECK: &str = "import fs from 'node:fs'; process.exit(fs.readFileSync('src/input.rs','utf8') === 'fixed' ? 0 : 1);\n";

fn source(root: &Path, method: &str) -> TestResult {
    let mut source = plan_mapping::source_document(root)?;
    source["testingMethods"][0]["method"] = json!(method);
    if method == "regression-first" {
        source["testingMethods"][0]["limitations"] = json!(["Local endpoint evidence only"]);
        let strategy = source["strategy"]
            .as_object_mut()
            .ok_or("source strategy")?;
        strategy.remove("granularity");
        strategy.insert("kind".into(), json!("custom"));
    }
    source["testingMethods"][0]["testInterface"] = json!("node tests/input.mjs");
    source["acceptanceMappings"][0]["methods"][0]["command"] = json!("node tests/input.mjs");
    let task = root.join(".legion-cli/tasks/task.md");
    fs::write(
        &task,
        fs::read_to_string(&task)?
            .replace(
                "filesAllowed: [src/input.rs]",
                "filesAllowed: [src/input.rs, tests/input.mjs]",
            )
            .replace("git diff --exit-code", "node tests/input.mjs"),
    )?;
    fs::create_dir_all(root.join("src"))?;
    fs::create_dir_all(root.join("tests"))?;
    fs::write(root.join("src/input.rs"), "broken")?;
    write_preparation(root, &source)
}

pub(super) async fn prove_ordered_mapping(method: &str) -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    source(Path::new(&root), method)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let assessment = preview
        .adoption_compatibility
        .as_ref()
        .ok_or("assessment")?;
    assert_eq!(
        assessment.verdict,
        Verdict::NeedsNativeInput,
        "{:?}",
        assessment.blockers
    );
    assert!(
        serde_json::to_value(assessment)?["requiredNativeInputs"]
            .as_array()
            .ok_or("tags")?
            .contains(&json!("orderedTesting"))
    );
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("ordered-owner"),
        )?
    };
    let input = WorkflowBoardAdoptAssessedCliDraftInput {
        draft: WorkflowBoardAdoptCliDraftInput {
            source: serde_json::from_value(
                json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}),
            )?,
            preparation_proposal: preview.spec_manifest[0]
                .preparation_review
                .as_ref()
                .and_then(|r| r.native_preparation_proposal.clone())
                .ok_or("proposal")?,
        },
        expected_compatibility_digest: assessment.compatibility_digest.clone(),
    };
    let adopted =
        board.adopt_assessed_cli_draft_authenticated(&input, &human.subject, &human.session_id)?;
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
        receipt_id: "ordered-spec".into(),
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
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,actor.subject,actor.session).await?;
    let revision = Box::pin(confirm_plan(
        &board,
        &adopted.card_id,
        approved.revision,
        draft,
        actor,
        method,
    ))
    .await?;
    Box::pin(prove_execution(
        &board,
        &adopted.card_id,
        Path::new(&root),
        revision,
    ))
    .await
}

async fn confirm_plan(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    actor: DecisionPrincipal<'_>,
    method: &str,
) -> Result<u64, Box<dyn std::error::Error>> {
    let review = board
        .get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?
        .cli_adoption_review
        .ok_or("review")?;
    let suggestion = review.suggested_plan.ok_or("suggestion")?;
    assert_eq!(
        serde_json::to_value(suggestion.tasks[0].testing_method)?,
        json!(method)
    );
    assert_eq!(
        suggestion.tasks[0].testing_limitations.as_deref(),
        if method == "regression-first" {
            Some("Local endpoint evidence only")
        } else {
            None
        }
    );
    assert!(
        suggestion.tasks[0]
            .testing_intent
            .as_ref()
            .ok_or("intent")?
            .order_evidence()
            .is_none()
    );
    let mut plan = plan_mapping::plan(card.as_str(), revision)?;
    if method == "regression-first" {
        assert_eq!(suggestion.granularity, None);
        assert_eq!(
            suggestion.strategy,
            Some(legion_contracts::workflow_board::WorkflowBoardPlanningStrategy::Custom),
        );
        assert!(
            Box::pin(board.update_plan(&plan)).await.is_err(),
            "a native default cannot stand in for an absent source granularity"
        );
    }
    plan.strategy = suggestion.strategy;
    plan.strategy_rationale = suggestion.strategy_rationale;
    plan.strategy_metadata = suggestion.strategy_metadata;
    plan.granularity = suggestion.granularity;
    plan.tasks = Some(suggestion.tasks);
    plan.checks = Some(suggestion.checks);
    plan.ac_mappings = Some(suggestion.ac_mappings);
    plan.preparation_artifacts = suggestion.preparation_artifacts;
    let missing = Box::pin(board.update_plan(&plan)).await?;
    assert_eq!(missing.granularity, plan.granularity);
    let mut confirmation = mapping::ConfirmPlanMappingInput {
        receipt_id: "ordered-plan".into(),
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
        spec_receipt_id: "ordered-spec".into(),
    };
    assert!(
        board
            .confirm_cli_plan_mapping(&confirmation, actor)
            .await
            .is_err()
    );
    plan.expected_revision = missing.revision;
    plan.tasks.as_mut().ok_or("tasks")?[0]
        .testing_intent
        .as_mut()
        .ok_or("intent")?
        .order_evidence = legion_contracts::orchestration::PatchValue::Set(serde_json::from_value(
        json!({"checkId":"check","testPaths":["tests/input.mjs"],"implementationPaths":["src/input.rs"]}),
    )?);
    let updated = Box::pin(board.update_plan(&plan)).await?;
    confirmation.expected_revision = i64::try_from(updated.revision)?;
    confirmation.expected_plan_digest = updated.plan_digest.ok_or("digest")?;
    let receipt = board.confirm_cli_plan_mapping(&confirmation, actor).await?;
    assert_eq!(
        receipt.input.mapping_evidence["nativeOrderedTestingAugmentation"]["facts"][0]["testingMethod"],
        method
    );
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    Ok(approved.revision)
}

async fn prove_execution(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    root: &Path,
    revision: u64,
) -> TestResult {
    let stage=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":revision,"stage":"execute","taskId":"task","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await?;
    fs::write(root.join("tests/input.mjs"), CHECK)?;
    let red = board
        .run_planned_check(card.as_str(), "check", None)
        .await?;
    assert!(
        red.check_receipts
            .iter()
            .any(|r| r.check_id == "check" && r.exit_code == Some(1))
    );
    fs::write(root.join("src/input.rs"), "fixed")?;
    let green = board
        .run_planned_check(card.as_str(), "check", None)
        .await?;
    assert!(
        green
            .check_receipts
            .iter()
            .any(|r| r.check_id == "check" && r.exit_code == Some(0))
    );
    board
        .complete_task_from_stage(
            card.as_str(),
            stage.stage_run_id.as_str(),
            "task",
            "completed",
            None,
        )
        .await?;
    let completed = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    assert!(
        completed
            .task_executions
            .iter()
            .any(|task| task.task_id == "task"
                && task.status
                    == legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed)
    );
    let artifact = board.get_artifact(&serde_json::from_value(
        json!({"cardId":card,"key":format!("baselines/{}.testing-order.json",stage.stage_run_id)}),
    )?)?;
    let proof: serde_json::Value = serde_json::from_str(&artifact.content)?;
    assert_eq!(proof["scope"], "orderedNativeCheckEvidence");
    assert!(proof["red"]["sequence"].as_i64() < proof["green"]["sequence"].as_i64());
    Ok(())
}
