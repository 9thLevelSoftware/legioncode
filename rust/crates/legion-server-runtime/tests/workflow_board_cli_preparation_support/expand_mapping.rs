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

fn source(root: &Path) -> TestResult {
    let mut source = plan_mapping::source_document(root)?;
    source["specArtifacts"][1]["fields"]["acceptanceIds"] = json!("AC-01 AC-02");
    fs::write(
        root.join("consumer.md"),
        "Consumer protocol remains compatible",
    )?;
    let digest = legion_workflows::sha256_prefixed(&fs::read(root.join("consumer.md"))?)
        .trim_start_matches("sha256:")
        .to_owned();
    source["strategy"] = json!({"kind":"expand-contract","rationale":"Retain exact consumers before retirement","granularity":"balanced","outcomes":[{"id":"consumer-outcome","statement":"Retain exact consumers","acceptanceIds":["AC-01","AC-02"],"taskIds":["task","transition","retire"]}],"migration":{"compatibility":"Keep old protocol","transition":"Move existing consumers","retirementTaskIds":["retire"],"prerequisites":[{"path":"consumer.md","digest":digest}]}});
    let task = root.join(".legion-cli/tasks/task.md");
    fs::write(
        &task,
        fs::read_to_string(&task)?.replace("blocks: []", "blocks: [retire]"),
    )?;
    for (id, title, deps, blocks, commands) in [
        (
            "transition",
            "Transition task",
            "[]",
            "[retire]",
            "[\"git diff --quiet\"]",
        ),
        (
            "retire",
            "Retirement task",
            "[task, transition]",
            "[]",
            "[]",
        ),
    ] {
        fs::write(
            root.join(format!(".legion-cli/tasks/{id}.md")),
            format!(
                "---\nid: {id}\ntitle: {title}\nspecId: spec-integrity\nblockedBy: {deps}\nblocks: {blocks}\ncontract:\n  filesAllowed: [src/{id}.rs]\n  filesForbidden: []\n  expectedArtifacts: []\n  verificationCommands: {commands}\n---\n"
            ),
        )?;
        source["testingMethods"].as_array_mut().ok_or("methods")?.push(json!({"taskId":id,"method":"existing-checks","behavior":"Preserve input identity","testInterface":"git diff --exit-code","limitations":[]}));
    }
    let spec = root.join(".legion-cli/specs/spec-integrity/SPEC.md");
    fs::write(
        &spec,
        fs::read_to_string(&spec)?.replace(
            "---\nContext.",
            "  - id: AC-02\n    statement: Consumers migrate exactly\n---\nContext.",
        ),
    )?;
    source["acceptanceMappings"].as_array_mut().ok_or("mappings")?.push(json!({"criterionId":"AC-02","taskIds":["transition"],"methods":[{"id":"transition-check","kind":"task_check","taskId":"transition","command":"git diff --quiet","expectedObservation":"exit code 0"}],"methodSelection":"sole_method"}));
    write_preparation(root, &source)
}

pub(super) async fn prove_expand_mapping() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    source(Path::new(&root))?;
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
            .ok_or("native inputs")?
            .contains(&json!("retirementChecks"))
    );
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("migration-owner"),
        )?
    };
    let request = WorkflowBoardAdoptAssessedCliDraftInput {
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
    let adopted = board.adopt_assessed_cli_draft_authenticated(
        &request,
        &human.subject,
        &human.session_id,
    )?;
    assert!(adopted.card.spec_approval.is_none());
    assert!(adopted.card.plan_approval.is_none());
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
        receipt_id: "expand-spec".into(),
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
    Box::pin(confirm_plan(
        &board,
        &adopted.card_id,
        approved.revision,
        draft,
        actor,
    ))
    .await
}

async fn confirm_plan(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let review = board
        .get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?
        .cli_adoption_review
        .ok_or("review")?;
    let suggestion = review.suggested_plan.ok_or("source suggestion")?;
    let metadata = suggestion.strategy_metadata.as_ref().ok_or("metadata")?;
    assert!(metadata.compatibility_task_ids.is_none());
    assert!(metadata.transition_task_ids.is_none());
    assert!(metadata.retirement_prereq.is_none());
    assert_eq!(metadata.retirement_gate().ok_or("gate")?.task_checks, []);
    let mut input = plan_mapping::plan(card.as_str(), revision)?;
    input.strategy = suggestion.strategy;
    input.strategy_rationale = suggestion.strategy_rationale;
    input.strategy_metadata = suggestion.strategy_metadata;
    input.tasks = Some(suggestion.tasks);
    input.checks = Some(suggestion.checks);
    input.ac_mappings = Some(suggestion.ac_mappings);
    input.preparation_artifacts = suggestion.preparation_artifacts;
    assert!(
        Box::pin(board.update_plan(&input)).await.is_err(),
        "Incomplete source proposal cannot pass native gate"
    );
    let metadata = input.strategy_metadata.as_mut().ok_or("metadata")?;
    metadata.compatibility_task_ids = Some(vec!["task".into()]);
    metadata.transition_task_ids = Some(vec!["transition".into()]);
    metadata.retirement_prereq = Some("Both exact task Checks pass before retirement".into());
    let mut gate = metadata.retirement_gate().ok_or("gate")?.clone();
    gate.task_checks = serde_json::from_value(
        json!([{"taskId":"task","checkId":"check","expectedExitCode":0},{"taskId":"transition","checkId":"transition-check","expectedExitCode":0}]),
    )?;
    metadata.retirement_gate = legion_contracts::orchestration::PatchValue::Set(gate);
    let updated = Box::pin(board.update_plan(&input)).await?;
    assert!(
        board
            .approve_plan_authenticated(
                &serde_json::from_value(
                    json!({"cardId":card,"expectedRevision":updated.revision})
                )?,
                actor.subject,
                actor.session,
            )
            .await
            .is_err(),
        "Authored augmentation cannot replace fresh Plan mapping confirmation"
    );
    let confirm = mapping::ConfirmPlanMappingInput {
        receipt_id: "expand-plan".into(),
        card_id: card.to_string(),
        expected_revision: i64::try_from(updated.revision)?,
        expected_plan_digest: updated.plan_digest.ok_or("digest")?,
        expected_manifest_digest: draft
            .plan_obligations
            .as_ref()
            .ok_or("manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "expand-spec".into(),
    };
    let receipt = board.confirm_cli_plan_mapping(&confirm, actor).await?;
    assert_eq!(
        receipt.input.mapping_evidence["nativeRetirementAugmentation"]["verdict"],
        "explicitNativeAugmentation"
    );
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    let denied=board.start_stage(&serde_json::from_value(json!({"cardId":card,"expectedRevision":approved.revision,"stage":"execute","taskId":"retire","modelSelection":super::support::replay_model(),"runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}}))?).await.err().ok_or("Retirement bypassed unmet prerequisites")?;
    assert!(
        denied.message.contains("blocked") || denied.message.contains("retirement"),
        "{}",
        denied.message
    );
    Ok(())
}
