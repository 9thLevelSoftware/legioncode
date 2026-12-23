use super::{TestResult, preparation, preview_input, setup_m2_board, write_preparation};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptCliDraftInput, WorkflowBoardCheckStatus, WorkflowBoardCliAdoptionDraft,
    WorkflowBoardCliAdoptionPhaseStatus as Status, WorkflowBoardCliAdoptionReview,
    WorkflowBoardStage, WorkflowBoardTaskTestingMethod, WorkflowBoardUpdatePlanInput,
};
use legion_orchestrator::outbox::OutboxWorkerOptions;
use legion_persistence::workflow_board_repo::{
    cli_adoption_plan_mapping as mapping, cli_adoption_spec_mapping as spec_mapping,
    decision_delegation::DecisionPrincipal,
};
use legion_server_runtime::RuntimeOutboxExecutor;
use serde_json::json;
use std::{fs, path::Path};

pub(super) fn source(root: &Path) -> TestResult {
    write_preparation(root, &source_document(root)?)
}
pub(super) fn source_document(
    root: &Path,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let mut source = preparation(root)?;
    source["specArtifacts"][0]["inputs"] = json!([]);
    source["specArtifacts"][0]["fields"] = json!({"goal":"Retain behavior","affectedPaths":"src","constraints":"Local only","assumptions":"Single process"});
    source["specArtifacts"][1]["fields"] = json!({"outcomes":"Retain output","invariants":"Existing output retained","acceptanceIds":"AC-01","qualityAttributes":"Bounded resource use"});
    source["planArtifacts"][0]["fields"] = json!({"decision":"Keep interface","interfaces":"Local call","failureCompatibility":"Retain failure behavior","verification":"Run exact Check"});
    source["strategy"] = json!({"kind":"outcomes","rationale":"Preserve exact behavior","granularity":"balanced","outcomes":[{"id":"outcome","statement":"Preserve input identity","acceptanceIds":["AC-01"],"taskIds":["task"]}]});
    source["testingMethods"] = json!([{"taskId":"task","method":"existing-checks","behavior":"Preserve input identity","testInterface":"git diff --exit-code","limitations":[]}]);
    source["acceptanceMappings"] = json!([{"criterionId":"AC-01","taskIds":["task"],"methods":[{"id":"check","kind":"task_check","taskId":"task","command":"git diff --exit-code","expectedObservation":"exit code 0"}],"methodSelection":"sole_method"}]);
    fs::write(
        root.join(".legion-cli/specs/spec-integrity/SPEC.md"),
        "---\nschemaVersion: legion-cli-spec/v1\nworkflowPolicyVersion: 2\nid: spec-integrity\ntitle: Input integrity\nproblem: Preserve exact preparation inputs\ndecisions: []\nacceptance:\n  - id: AC-01\n    statement: Preserve input identity\n---\nContext.\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/discuss"))?;
    fs::write(
        root.join(".legion-cli/discuss/DISCUSS.md"),
        "---\nschemaVersion: legion-cli-discuss/v1\ndecisions: []\n---\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/tasks"))?;
    fs::write(
        root.join(".legion-cli/tasks/task.md"),
        "---\nid: task\ntitle: Input task\nspecId: spec-integrity\nblockedBy: []\nblocks: []\ncontract:\n  filesAllowed: [src/input.rs]\n  filesForbidden: []\n  expectedArtifacts: []\n  verificationCommands: [\"git diff --exit-code\"]\n---\n",
    )?;
    Ok(source)
}

pub(super) fn plan(
    card: &str,
    revision: u64,
) -> Result<WorkflowBoardUpdatePlanInput, Box<dyn std::error::Error>> {
    Ok(serde_json::from_value(
        json!({"cardId":card,"expectedRevision":revision,
          "lenses":(["ux","functional","architecture","quality","infrastructure","delivery"].map(|lens|json!({"lens":lens,"applicable":false,"reason":"Exact local scope"}))),
          "alternatives":[{"id":"a","title":"Keep local","summary":"Keep local interface","tradeoffs":"Local only"},{"id":"b","title":"Expand","summary":"Expand interface","tradeoffs":"More scope"}],"selectedAlternativeId":"a","selectionRationale":"Keep exact local scope",
          "strategy":"outcomes","strategyRationale":"Preserve exact behavior","granularity":"balanced","strategyMetadata":{"outcomes":[{"id":"outcome","statement":"Preserve input identity","criterionIds":["AC-01"],"taskIds":["task"]}]},
          "tasks":[{"taskId":"task","title":"Input task","blockedBy":[],"blocks":[],"filesAllowed":["src/input.rs"],"filesForbidden":[],"expectedArtifacts":[],"verificationCommands":[["git","diff","--exit-code"]],"testingMethod":"existing-checks","testingIntent":{"behavior":"Preserve input identity","testInterface":"git diff --exit-code"}}],
          "checks":[{"id":"check","criterionId":"AC-01","ownerTaskId":"task","argv":["git","diff","--exit-code"],"description":"exit code 0"}],"acMappings":[{"criterionId":"AC-01","method":"automated","checkIds":["check"]}]
        }),
    )?)
}

#[tokio::test]
async fn approved_spec_then_exact_plan_confirmation_binds_native_approval_and_rejects_generic_copy()
-> TestResult {
    Box::pin(prove_plan_mapping(false)).await
}

#[tokio::test]
async fn reviewed_wiki_knowledge_reaches_fresh_spec_and_plan_approval() -> TestResult {
    Box::pin(prove_plan_mapping(true)).await
}

async fn prove_plan_mapping(reviewed_wiki: bool) -> TestResult {
    let (_temp, orch, board, root) = setup_m2_board()?;
    source(Path::new(&root))?;
    if reviewed_wiki {
        super::knowledge_mapping::prepare_reviewed_wiki(&board, Path::new(&root))?;
    } else {
        super::knowledge_mapping::prepare(&board, Path::new(&root))?;
    }
    let preview = board.preview_cli_import(&preview_input()?)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("plan-owner"),
        )?
    };
    let adopted=board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput {source:serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,preparation_proposal:preview.spec_manifest[0].preparation_review.as_ref().and_then(|review|review.native_preparation_proposal.clone()).ok_or("proposal")?},&human.subject,&human.session_id)?;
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
            .ok_or("Spec manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
    };
    let before = read_mapping(&board, &adopted.card_id)?;
    assert_eq!(before.source_digest, draft.source_digest);
    assert_eq!(before.spec.status, Status::Confirmable);
    assert_eq!(
        before.spec.manifest_digest.as_deref(),
        Some(spec.expected_manifest_digest.as_str())
    );
    assert!(before.plan.approved_spec_receipt_id.is_none());
    if reviewed_wiki {
        super::knowledge_mapping::assert_wiki_refusals(&board, Path::new(&root), &spec, actor)
            .await?;
    }
    board.confirm_cli_spec_mapping(&spec, actor).await?;
    let confirmed = read_mapping(&board, &adopted.card_id)?;
    assert_eq!(confirmed.spec.status, Status::Confirmed);
    assert_eq!(
        confirmed.spec.current_receipt_id.as_deref(),
        Some("spec-for-plan")
    );
    let approved=board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":spec.expected_spec_digest}))?,&human.subject,&human.session_id).await?;
    Box::pin(confirm_plan_lifecycle(
        &board,
        &orch,
        &adopted.card_id,
        approved.revision,
        draft,
        actor,
    ))
    .await
}

pub(super) fn read_mapping(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
) -> Result<WorkflowBoardCliAdoptionReview, Box<dyn std::error::Error>> {
    Ok(board
        .get_card_detail(&serde_json::from_value(json!({
            "cardId":card, "projectId":"proj-board-1"
        }))?)?
        .cli_adoption_review
        .ok_or("CLI adoption review")?)
}

pub(super) fn use_mapped_plan(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
) -> Result<WorkflowBoardUpdatePlanInput, Box<dyn std::error::Error>> {
    let review = read_mapping(board, card)?;
    assert_eq!(review.spec.status, Status::Approved);
    assert_eq!(review.plan.status, Status::Blocked);
    assert_eq!(
        review.plan.approved_spec_receipt_id.as_deref(),
        Some("spec-for-plan")
    );
    let suggestion = review.suggested_plan.ok_or("source Plan suggestion")?;
    let mut input = plan(card.as_str(), revision)?;
    assert_eq!(Some(&suggestion.tasks), input.tasks.as_ref());
    assert_eq!(Some(&suggestion.checks), input.checks.as_ref());
    input.strategy = suggestion.strategy;
    input.strategy_rationale = suggestion.strategy_rationale;
    input.strategy_metadata = suggestion.strategy_metadata;
    input.granularity = suggestion.granularity;
    input.tasks = Some(suggestion.tasks);
    input.checks = Some(suggestion.checks);
    input.ac_mappings = Some(suggestion.ac_mappings);
    input.preparation_artifacts = suggestion.preparation_artifacts;
    Ok(input)
}

async fn confirm_plan_lifecycle(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
    spec_revision: u64,
    draft: &WorkflowBoardCliAdoptionDraft,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let updated =
        Box::pin(board.update_plan(&use_mapped_plan(board, card, spec_revision)?)).await?;
    let updated = Box::pin(resave_adopted_checks(board, card, updated)).await?;
    let ready = read_mapping(board, card)?;
    assert_eq!(ready.plan.status, Status::Confirmable);
    assert_eq!(ready.plan.subject_digest, updated.plan_digest);
    assert!(ready.suggested_plan.is_none());
    assert!(
        board
            .approve_plan_authenticated(
                &serde_json::from_value(
                    json!({"cardId":card,"expectedRevision":updated.revision})
                )?,
                actor.subject,
                actor.session
            )
            .await
            .is_err()
    );
    let input = mapping::ConfirmPlanMappingInput {
        receipt_id: "exact-plan".into(),
        card_id: card.to_string(),
        expected_revision: i64::try_from(updated.revision)?,
        expected_plan_digest: updated.plan_digest.clone().ok_or("Plan digest")?,
        expected_manifest_digest: draft
            .plan_obligations
            .as_ref()
            .ok_or("Plan manifest")?
            .digest
            .clone(),
        predecessor_receipt_id: None,
        spec_receipt_id: "spec-for-plan".into(),
    };
    let mut stale_digest = input.clone();
    stale_digest.expected_plan_digest = legion_workflows::sha256_prefixed(b"different");
    assert!(
        board
            .confirm_cli_plan_mapping(&stale_digest, actor)
            .await
            .is_err()
    );
    let receipt = board.confirm_cli_plan_mapping(&input, actor).await?;
    let confirmed = read_mapping(board, card)?;
    assert_eq!(confirmed.plan.status, Status::Confirmed);
    assert_eq!(
        confirmed.plan.current_receipt_id.as_deref(),
        Some("exact-plan")
    );
    let mut next = input.clone();
    next.receipt_id = "reconfirmed-plan".into();
    next.predecessor_receipt_id = Some("generic-copy".into());
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let mut copy = receipt.input.clone();
        copy.receipt_id = "generic-copy".into();
        copy.predecessor_receipt_id = Some(input.receipt_id.clone());
        legion_persistence::workflow_board_repo::cli_adoption_receipts::record(
            &conn,
            &copy,
            actor,
            &draft.adopted_at,
        )?;
        assert!(mapping::require_current(&conn, card.as_str()).is_err());
    }
    assert!(
        board
            .approve_plan_authenticated(
                &serde_json::from_value(
                    json!({"cardId":card,"expectedRevision":updated.revision})
                )?,
                actor.subject,
                actor.session
            )
            .await
            .is_err()
    );
    board.confirm_cli_plan_mapping(&next, actor).await?;
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":updated.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Execute);
    assert_approved_plan_mapping(orch, card, draft, &next)?;
    Box::pin(reopen_reviewed_plan_and_run(
        board,
        orch,
        card,
        approved.revision,
        next,
        actor,
    ))
    .await
}

async fn resave_adopted_checks(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    saved: legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
    Box<dyn std::error::Error>,
> {
    let check_patch = serde_json::from_value(json!({
        "cardId":card,"expectedRevision":saved.revision,
        "checks":saved.card.plan.as_ref().ok_or("saved Plan")?.checks,
    }))?;
    let updated = Box::pin(board.update_plan(&check_patch)).await?;
    assert_eq!(read_mapping(board, card)?.plan.status, Status::Confirmable);
    let mut tasks = plan(card.as_str(), updated.revision)?
        .tasks
        .ok_or("source tasks")?;
    tasks[0].status = Some(legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed);
    let full_task_echo = serde_json::from_value(json!({
        "cardId":card,"expectedRevision":updated.revision,"tasks":tasks,
    }))?;
    let current = Box::pin(board.update_plan(&full_task_echo)).await?;
    assert_ne!(current.card.tasks[0].status, tasks[0].status);
    Ok(current)
}

async fn reopen_reviewed_plan_and_run(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    next: mapping::ConfirmPlanMappingInput,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let restored = Box::pin(reject_changed_and_reverted_plan(
        board, orch, card, revision, &next, actor,
    ))
    .await?;
    let resumed = mapping::ConfirmPlanMappingInput {
        receipt_id: "reviewed-after-restore".into(),
        predecessor_receipt_id: Some(next.receipt_id.clone()),
        expected_revision: i64::try_from(restored.revision)?,
        expected_plan_digest: restored.plan_digest.ok_or("restored Plan digest")?,
        ..next
    };
    board.confirm_cli_plan_mapping(&resumed, actor).await?;
    let approved = board
        .approve_plan_authenticated(
            &serde_json::from_value(json!({"cardId":card,"expectedRevision":restored.revision}))?,
            actor.subject,
            actor.session,
        )
        .await?;
    Box::pin(run_adopted_task_and_check(
        board,
        orch,
        card,
        approved.revision,
        &resumed.expected_plan_digest,
        actor,
    ))
    .await
}

async fn reject_changed_and_reverted_plan(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    prior: &mapping::ConfirmPlanMappingInput,
    actor: DecisionPrincipal<'_>,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardUpdatePlanResult,
    Box<dyn std::error::Error>,
> {
    let mut changed = plan(card.as_str(), revision)?;
    changed.tasks.as_mut().ok_or("authored tasks")?[0].testing_method =
        WorkflowBoardTaskTestingMethod::TestFirst;
    let changed = Box::pin(board.update_plan(&changed)).await?;
    let mut bad = prior.clone();
    bad.receipt_id = "wrong-native-method".into();
    bad.predecessor_receipt_id = Some(prior.receipt_id.clone());
    bad.expected_revision = i64::try_from(changed.revision)?;
    bad.expected_plan_digest = changed.plan_digest.clone().ok_or("changed Plan")?;
    assert!(
        board.confirm_cli_plan_mapping(&bad, actor).await.is_err(),
        "Source existing-checks cannot be declared equivalent to native TestFirst"
    );
    let restored = Box::pin(board.update_plan(&plan(card.as_str(), changed.revision)?)).await?;
    assert!(
        board.confirm_cli_plan_mapping(prior, actor).await.is_err(),
        "Native Plan edit/revert cannot revive the old confirmation"
    );
    assert!(
        board
            .approve_plan_authenticated(
                &serde_json::from_value(
                    json!({"cardId":card,"expectedRevision":restored.revision})
                )?,
                actor.subject,
                actor.session
            )
            .await
            .is_err()
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert!(mapping::require_approved(&conn, card.as_str()).is_err());
    assert!(legion_persistence::workflow_board_repo::product_governance::validate_current_plan_product_governance(&conn,card.as_str()).is_err());
    Ok(restored)
}

async fn run_adopted_task_and_check(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    plan_digest: &str,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let run = board
        .start_stage(&serde_json::from_value(json!({
            "cardId":card, "expectedRevision":revision, "stage":"execute", "taskId":"task",
            "modelSelection":super::support::replay_model(),
            "runtimeMode":"full-access", "interactionMode":"default", "workspaceStrategy":{"type":"root"}
        }))?)
        .await?;
    assert_eq!(run.task_id.as_deref(), Some("task"));
    let checked = board
        .run_planned_check(card.as_str(), "check", Some(run.revision))
        .await?;
    let receipt = checked
        .check_receipts
        .iter()
        .find(|r| r.check_id == "check")
        .ok_or("The approved CLI task command produced no current native Check receipt")?;
    assert_eq!(receipt.criterion_id.as_deref(), Some("AC-01"));
    assert_eq!(receipt.owner_task_id.as_deref(), Some("task"));
    assert_eq!(receipt.plan_digest.as_deref(), Some(plan_digest));
    assert_eq!(receipt.argv, ["git", "diff", "--exit-code"]);
    assert_eq!(receipt.status, WorkflowBoardCheckStatus::Passed);
    assert_eq!(receipt.exit_code, Some(0));
    assert!(receipt.product_snapshot_digest.is_some());
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(orch.clone()),
        OutboxWorkerOptions {
            worker_id: "adopted-policy-two-task".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    worker.drain().await?;
    board.process_settled_turns().await;
    crate::unchanged_support::confirm_unchanged_task(orch, board, card.as_str(), "task").await?;
    let detail = board.get_card_detail(&serde_json::from_value(json!({"cardId":card}))?)?;
    assert!(
        detail
            .stage_runs
            .iter()
            .any(|stage| stage.id == run.stage_run_id)
    );
    assert_eq!(
        detail.task_executions[0].status,
        legion_contracts::workflow_board::WorkflowBoardTaskStatus::Completed
    );
    Box::pin(review_and_accept_mapped_change(
        board,
        card,
        detail.summary.revision,
        &run.thread_id,
        actor,
    ))
    .await?;
    super::adoption_archive::assert_live_adoption_roundtrip(orch, card)
}

async fn review_and_accept_mapped_change(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    revision: u64,
    execute_thread: &legion_contracts::ids::ThreadId,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    let review = board.start_stage(&serde_json::from_value(json!({
        "cardId":card,"expectedRevision":revision,"stage":"review",
        "modelSelection":super::support::replay_model(),
        "runtimeMode":"full-access","interactionMode":"default","workspaceStrategy":{"type":"root"}
    }))?).await?;
    assert_ne!(&review.thread_id, execute_thread);
    let (reviewed, verdict) = board
        .record_review_from_stage(
            card.as_str(),
            review.stage_run_id.as_str(),
            "pass",
            Some("Independent fixture review confirmed AC-01 against the current Check."),
            &[],
        )
        .await?;
    assert_eq!(verdict, "pass");
    assert!(
        reviewed
            .ship_readiness
            .as_ref()
            .is_some_and(|state| state.ready)
    );
    let approved = board
        .approve_delivery_authenticated(
            &serde_json::from_value(
                json!({"cardId":card,"expectedRevision":reviewed.summary.revision}),
            )?,
            actor.subject,
            actor.session,
        )
        .await?;
    assert_eq!(approved.delivery_approval.approved_by, actor.subject);
    assert_eq!(
        approved.delivery_status,
        legion_contracts::workflow_board::WorkflowBoardDeliveryStatus::Shipped
    );
    Ok(())
}

fn assert_dry_proposal_uses_exact_source(
    conn: &rusqlite::Connection,
    card: &legion_contracts::ids::WorkflowCardId,
    draft: &WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    let stored = legion_persistence::workflow_board_repo::get_card_detail(conn, card.as_str())?;
    let original: legion_contracts::workflow_board::WorkflowBoardPlanDocument =
        serde_json::from_str(stored.card.plan_json.as_deref().ok_or("authored Plan")?)?;
    let mut native = original.clone();
    mapping::assess_proposal(&native, draft)?;
    native.strategy = None;
    assert!(mapping::assess_proposal(&native, draft).is_err());
    native = original;
    native.granularity = None;
    assert!(mapping::assess_proposal(&native, draft).is_err());
    Ok(())
}

fn assert_native_design_binding(
    conn: &rusqlite::Connection,
    card: &legion_contracts::ids::WorkflowCardId,
) -> TestResult {
    let original: Option<String> = conn.query_row(
        "SELECT selection_rationale FROM workflow_board_plan_designs WHERE card_id=?1",
        [card.as_str()],
        |row| row.get(0),
    )?;
    conn.execute("UPDATE workflow_board_plan_designs SET selection_rationale='changed outside authored subject' WHERE card_id=?1",[card.as_str()])?;
    assert!(
        mapping::require_approved(conn, card.as_str()).is_err(),
        "Confirmation binds the relational design used by native approval as well as Plan JSON"
    );
    conn.execute(
        "UPDATE workflow_board_plan_designs SET selection_rationale=?2 WHERE card_id=?1",
        rusqlite::params![card.as_str(), original],
    )?;
    Ok(())
}

pub(super) fn assert_approved_plan_mapping(
    orch: &legion_orchestrator::Orchestrator,
    card: &legion_contracts::ids::WorkflowCardId,
    draft: &WorkflowBoardCliAdoptionDraft,
    input: &mapping::ConfirmPlanMappingInput,
) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let current =
        mapping::require_approved(&conn, card.as_str())?.ok_or("approved Plan mapping")?;
    assert_eq!(current.input.receipt_id, input.receipt_id);
    legion_persistence::workflow_board_repo::product_governance::validate_current_plan_product_governance(&conn,card.as_str())?;
    assert_native_design_binding(&conn, card)?;
    assert_dry_proposal_uses_exact_source(&conn, card, draft)?;
    Ok(())
}
