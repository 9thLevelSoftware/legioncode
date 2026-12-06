use super::{TestResult, plan_mapping, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::{WorkflowBoardAdoptCliDraftInput, WorkflowBoardStage};
use legion_persistence::workflow_board_repo::{
    cli_adoption_plan_mapping, cli_adoption_spec_mapping, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};

fn source(root: &Path, cyclic: bool) -> TestResult {
    let mut source = plan_mapping::source_document(root)?;
    source["testingMethods"].as_array_mut().ok_or("testing methods")?.push(json!({"taskId":"child","method":"existing-checks","behavior":"Preserve child bytes","testInterface":"git diff --exit-code -- src/child.rs","limitations":[]}));
    source["strategy"]["outcomes"][0]["taskIds"] = json!(["task", "child"]);
    source["strategy"]["outcomes"][0]["acceptanceIds"] = json!(["AC-01", "AC-02"]);
    source["specArtifacts"][1]["fields"]["acceptanceIds"] = json!("AC-01, AC-02");
    source["acceptanceMappings"].as_array_mut().ok_or("mappings")?.push(json!({"criterionId":"AC-02","taskIds":["child"],"methods":[{"id":"child-check","kind":"task_check","taskId":"child","command":"git diff --exit-code -- src/child.rs","expectedObservation":"exit code 0"}],"methodSelection":"sole_method"}));
    let spec = root.join(".legion-cli/specs/spec-integrity/SPEC.md");
    fs::write(
        &spec,
        fs::read_to_string(&spec)?.replace(
            "---\nContext.",
            "  - id: AC-02\n    statement: Preserve child bytes\n---\nContext.",
        ),
    )?;
    let task = root.join(".legion-cli/tasks/task.md");
    let parent = if cyclic { "child" } else { "null" };
    fs::write(
        &task,
        fs::read_to_string(&task)?.replace(
            "blockedBy: []",
            &format!("parentId: {parent}\nblockedBy: []"),
        ),
    )?;
    fs::write(
        root.join(".legion-cli/tasks/child.md"),
        "---\nid: child\ntitle: Child task\nspecId: spec-integrity\nparentId: task\nblockedBy: []\nblocks: []\ncontract:\n  filesAllowed: [src/child.rs]\n  filesForbidden: []\n  expectedArtifacts: []\n  verificationCommands: [\"git diff --exit-code -- src/child.rs\"]\n---\nMaterialized source contract; no inherited defaults are reconstructed.\n",
    )?;
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/child.rs"), "// Child fixture\n")?;
    write_preparation(root, &source)
}

pub(super) async fn prove_parent_mapping() -> TestResult {
    let (temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    source(root, false)?;
    let original = ["task", "child"]
        .map(|id| fs::read(root.join(format!(".legion-cli/tasks/{id}.md"))))
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("hierarchy-owner"),
        )?
    };
    let adopted=board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput{source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|review|review.native_preparation_proposal.clone()).ok_or("proposal")?},&human.subject,&human.session_id)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("adoption")?;
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    let spec = cli_adoption_spec_mapping::ConfirmSpecMappingInput {
        receipt_id: "hierarchy-spec".into(),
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
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,&human.subject,&human.session_id).await?;
    let detail = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":adopted.card_id}),
    )?)?;
    let suggestion = detail
        .cli_adoption_review
        .ok_or("review")?
        .suggested_plan
        .ok_or("Exact parent relation must remain operatively mappable")?;
    assert_source_plan(&suggestion, draft)?;
    let mut input = plan_mapping::plan(adopted.card_id.as_str(), approved.revision)?;
    input.strategy = suggestion.strategy;
    input.strategy_rationale = suggestion.strategy_rationale;
    input.strategy_metadata = suggestion.strategy_metadata;
    input.granularity = suggestion.granularity;
    input.tasks = Some(suggestion.tasks);
    input.checks = Some(suggestion.checks);
    input.ac_mappings = Some(suggestion.ac_mappings);
    input.preparation_artifacts = suggestion.preparation_artifacts;
    let updated = Box::pin(board.update_plan(&input)).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let parent: Option<String> = conn.query_row(
            "SELECT parent_id FROM workflow_board_tasks WHERE card_id=?1 AND task_id='child'",
            [adopted.card_id.as_str()],
            |row| row.get(0),
        )?;
        assert_eq!(parent.as_deref(), Some("task"));
    }
    assert_relational_parent(&orch, &adopted.card_id)?;
    approve_plan(&board, &adopted, &updated, draft, actor).await?;
    for (index, id) in ["task", "child"].iter().enumerate() {
        assert_eq!(
            fs::read(root.join(format!(".legion-cli/tasks/{id}.md")))?,
            original[index]
        );
    }
    if let Some(manifest) = std::env::var_os("LEGION_REALIGNMENT_TASK_HIERARCHY_CLIENT_SEED") {
        let detail = board.get_card_detail(&serde_json::from_value(
            json!({"projectId":"proj-board-1","cardId":adopted.card_id}),
        )?)?;
        retain_seed(temp, root, &detail, Path::new(&manifest))?;
    }
    Ok(())
}

pub(super) fn prove_cycle_refusal() -> TestResult {
    let (_temp, _orch, board, root) = setup_m2_board()?;
    source(Path::new(&root), true)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let refusal = preview
        .refusal_reason
        .as_deref()
        .ok_or("Parent cycle must refuse native takeover")?;
    assert!(
        refusal.contains("parentId") && refusal.contains("cycle"),
        "{refusal}"
    );
    Ok(())
}

async fn approve_plan(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    adopted: &legion_contracts::workflow_board::WorkflowBoardApplyCliImportResult,
    updated: &legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    board
        .confirm_cli_plan_mapping(
            &cli_adoption_plan_mapping::ConfirmPlanMappingInput {
                receipt_id: "hierarchy-plan".into(),
                card_id: adopted.card_id.to_string(),
                expected_revision: i64::try_from(updated.revision)?,
                expected_plan_digest: updated.plan_digest.clone().ok_or("Plan digest")?,
                expected_manifest_digest: draft
                    .plan_obligations
                    .as_ref()
                    .ok_or("manifest")?
                    .digest
                    .clone(),
                predecessor_receipt_id: None,
                spec_receipt_id: "hierarchy-spec".into(),
            },
            actor,
        )
        .await?;
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(
                json!({"cardId":adopted.card_id,"expectedRevision":updated.revision}),
            )?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Execute);
    Ok(())
}

pub(super) fn prove_foreign_refusal() -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    source(root, false)?;
    let child = root.join(".legion-cli/tasks/child.md");
    fs::write(
        &child,
        fs::read_to_string(&child)?.replace("parentId: task", "parentId: foreign"),
    )?;
    fs::write(
        root.join(".legion-cli/tasks/foreign.md"),
        "---\nid: foreign\ntitle: Foreign task\nspecId: another-spec\ncontract: {filesAllowed: [src/foreign.rs]}\n---\n",
    )?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let reason = preview
        .refusal_reason
        .ok_or("Foreign parent must refuse takeover")?;
    assert!(
        reason.contains("child.md: parentId") && reason.contains("selected spec"),
        "{reason}"
    );
    let rejected=board.apply_cli_import(&serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?).expect_err("Foreign parent");
    assert!(rejected.message.contains("parentId"));
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let owners: u64 = conn.query_row(
        "SELECT count(*) FROM workflow_board_cli_imports",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(owners, 0);
    Ok(())
}

fn assert_source_plan(
    suggestion: &legion_contracts::workflow_board::WorkflowBoardPlanDocument,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    let mut altered = suggestion.clone();
    altered
        .tasks
        .iter_mut()
        .find(|task| task.task_id == "child")
        .ok_or("child")?
        .parent_id = None;
    assert!(
        cli_adoption_plan_mapping::assess_proposal(&altered, draft)
            .expect_err("Removed source parent")
            .to_string()
            .contains("parentId")
    );
    let child = suggestion
        .tasks
        .iter()
        .find(|task| task.task_id == "child")
        .ok_or("child")?;
    let retained = serde_json::to_value(child)?;
    assert_eq!(retained["parentId"], "task");
    assert_eq!(retained["blockedBy"], json!([]));
    assert_eq!(
        retained["verificationCommands"],
        json!([["git", "diff", "--exit-code", "--", "src/child.rs"]])
    );
    Ok(())
}

fn retain_seed(
    temp: tempfile::TempDir,
    root: &Path,
    detail: &legion_contracts::workflow_board::WorkflowCardDetail,
    manifest: &Path,
) -> TestResult {
    use std::io::Write as _;
    if !manifest.is_absolute() || manifest.exists() {
        return Err("Expected a fresh absolute hierarchy client manifest".into());
    }
    assert_eq!(detail.summary.stage, WorkflowBoardStage::Execute);
    let plan = detail.plan.as_ref().ok_or("approved Plan")?;
    let tasks:Vec<_>=plan.tasks.iter().map(|task|json!({"taskId":task.task_id,"parentId":task.parent_id,"blockedBy":task.blocked_by,"filesAllowed":task.files_allowed,"verificationCommands":task.verification_commands})).collect();
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(manifest)?;
    serde_json::to_writer_pretty(
        &mut file,
        &json!({"home":temp.path(),"workspace":root,"projectId":detail.summary.project_id,"cardId":detail.summary.card_id,"cardRevision":detail.summary.revision,"currentStage":"execute","expectedSpecDigest":detail.spec.spec_digest,"expectedPlanDigest":plan.plan_digest,"tasks":tasks}),
    )?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    let _ = temp.keep();
    Ok(())
}

fn assert_relational_parent(
    orch: &legion_orchestrator::Orchestrator,
    card: &legion_contracts::ids::WorkflowCardId,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let before: String = conn.query_row(
        "SELECT plan_json FROM workflow_board_cards WHERE card_id=?1",
        [card.as_str()],
        |row| row.get(0),
    )?;
    conn.execute(
        "UPDATE workflow_board_tasks SET parent_id=NULL WHERE card_id=?1 AND task_id='child'",
        [card.as_str()],
    )?;
    let assessment = cli_adoption_plan_mapping::validate_current_subject(&conn, card.as_str());
    conn.execute(
        "UPDATE workflow_board_tasks SET parent_id='task' WHERE card_id=?1 AND task_id='child'",
        [card.as_str()],
    )?;
    let after: String = conn.query_row(
        "SELECT plan_json FROM workflow_board_cards WHERE card_id=?1",
        [card.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(before, after);
    assert!(
        assessment
            .expect_err("Relational parent tampering must not retain mapping authority")
            .to_string()
            .contains("Relational task")
    );
    cli_adoption_plan_mapping::validate_current_subject(&conn, card.as_str())?;
    Ok(())
}
