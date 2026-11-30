#![forbid(unsafe_code)]
#[path = "workflow_board_m2_support/plan_helpers.rs"]
mod plan_helpers;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use legion_contracts::ids::WorkflowCardId;
use legion_contracts::orchestration::PatchValue;
use legion_contracts::workflow_board::{
    SelectAcceptanceMethodInput, WorkflowBoardGetCardInput, WorkflowCardDetail,
};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use workflow_board_m2_support::{TestResult, setup_m2_board};

fn entry(kind: &str, method: &str) -> Value {
    json!({"criterionId":"AC-01","methods":[
        {"id":"first","kind":kind,"taskIds":["TSK-01"],"mapping":mapping(method)},
        {"id":"second","kind":kind,"taskIds":["TSK-01"],"mapping":mapping(method)}
    ]})
}
fn mapping(method: &str) -> Value {
    let mut value = json!({"criterionId":"AC-01","method":method,"acceptanceProcedure":{"id":"inspect","procedure":"Inspect the exact approved fixture","expectedObservation":{"kind":"observation","text":"Expected fixture is observed"},"phase":"preDelivery","boundary":"real","fixtures":[]}});
    if method == "automated" {
        value["checkIds"] = json!(["verify"]);
        value["acceptanceProcedure"]["expectedObservation"] =
            json!({"kind":"exitCode","exitCode":0});
    }
    value
}
fn detail(
    board: &ProjectWorkflowBoardService,
    id: &WorkflowCardId,
) -> Result<WorkflowCardDetail, Box<dyn std::error::Error>> {
    Ok(board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: id.clone(),
        project_id: None,
    })?)
}
fn request(
    card: &WorkflowCardDetail,
    id: &str,
    method: &str,
) -> Result<SelectAcceptanceMethodInput, Box<dyn std::error::Error>> {
    let identity = card
        .acceptance_method_catalog_identity
        .as_ref()
        .ok_or("catalog identity")?;
    let option = identity
        .methods
        .iter()
        .find(|option| option.method_id == method)
        .ok_or("method identity")?;
    Ok(SelectAcceptanceMethodInput {
        command_id: id.into(),
        card_id: card.summary.card_id.clone(),
        expected_revision: card.summary.revision,
        expected_plan_approval_id: card
            .plan_approval
            .as_ref()
            .ok_or("Plan approval")?
            .id
            .to_string(),
        catalog_digest: identity.catalog_digest.clone(),
        criterion_id: "AC-01".into(),
        method_id: method.into(),
        method_digest: option.method_digest.clone(),
    })
}
async fn prepare(
    board: &ProjectWorkflowBoardService,
    automatic: bool,
) -> Result<WorkflowCardDetail, Box<dyn std::error::Error>> {
    Box::pin(prepare_predicate(board, automatic, false)).await
}
async fn prepare_predicate(
    board: &ProjectWorkflowBoardService,
    automatic: bool,
    check_observation: bool,
) -> Result<WorkflowCardDetail, Box<dyn std::error::Error>> {
    let (id, revision) = Box::pin(plan_helpers::setup_spec_approved_card(
        board,
        PatchValue::Absent,
    ))
    .await?;
    let mut task = plan_helpers::make_task("TSK-01", "src/a.rs");
    task.verification_commands = Some(vec![vec![
        "node".into(),
        "-e".into(),
        "process.stdout.write('verified')".into(),
    ]]);
    let mut input = plan_helpers::make_plan_input(id.clone(), revision, vec![task]);
    input.ac_mappings = Some(vec![]);
    input.checks = Some(serde_json::from_value(
        json!([{"id":"verify","argv":["node","-e","process.stdout.write('verified')"]}]),
    )?);
    input.acceptance_method_catalog = Some(serde_json::from_value(json!([entry(
        if automatic { "taskCheck" } else { "manual" },
        if automatic { "automated" } else { "manual" }
    )]))?);
    if check_observation {
        for option in &mut input.acceptance_method_catalog.as_mut().ok_or("catalog")?[0].methods {
            option
                .mapping
                .as_mut()
                .ok_or("mapping")?
                .acceptance_procedure
                .as_mut()
                .ok_or("procedure")?
                .expected_observation = serde_json::from_value(
                json!({"kind":"checkObservation","text":"Expected fixture is observed after its approved check"}),
            )?;
        }
    }
    let draft = board.update_plan(&input).await?;
    board.approve_plan(&serde_json::from_value(json!({"cardId":id,"expectedRevision":draft.revision,"expectedPlanDigest":draft.plan_digest}))?,"client").await?;
    detail(board, &id)
}
fn session(
    orchestrator: &legion_orchestrator::Orchestrator,
) -> Result<String, Box<dyn std::error::Error>> {
    let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
    Ok(legion_persistence::auth_mutations::issue_scoped_session(
        &conn,
        legion_persistence::auth_mutations::IssueSessionInput {
            subject: Some("owner".into()),
            scopes: vec!["orchestration:operate".into()],
            ..Default::default()
        },
    )?
    .session_id)
}

#[tokio::test]
async fn approved_alternatives_select_atomically_without_reapproving_the_plan() -> TestResult {
    let (_tmp, orchestrator, board, _) = setup_m2_board()?;
    let token = session(&orchestrator)?;
    let before = Box::pin(prepare(&board, false)).await?;
    assert_eq!(before.ac_mappings.len(), 0);
    assert!(
        before
            .ship_readiness
            .as_ref()
            .is_some_and(|readiness| !readiness.ready)
    );
    let input = request(&before, "select-first", "first")?;
    let first = board
        .select_acceptance_method_authenticated(&input, "owner", &token)
        .await?;
    assert_eq!(first.card.plan_approval, before.plan_approval);
    assert_eq!(
        first
            .card
            .plan
            .as_ref()
            .and_then(|plan| plan.plan_digest.clone()),
        before
            .plan
            .as_ref()
            .and_then(|plan| plan.plan_digest.clone())
    );
    assert_eq!(first.card.ac_mappings.len(), 1);
    assert!(
        first
            .card
            .plan
            .as_ref()
            .is_some_and(|plan| plan.ac_mappings.is_empty())
    );
    let observation = serde_json::to_value(&first.card)?["acObservations"][0].clone();
    let accepted=board.record_manual_acceptance_authenticated(&serde_json::from_value(json!({"cardId":input.card_id,"expectedRevision":first.card.summary.revision,"criterionId":"AC-01","verdict":"pass","note":"Observed the exact approved fixture","expectedProcedureDigest":observation["procedureDigest"],"boundary":"real","expectedProductSnapshotDigest":serde_json::to_value(&first.card)?["shipReadiness"]["productSnapshotDigest"]}))?,"owner",&token).await?;
    let current = detail(&board, &input.card_id)?;
    let second = board
        .select_acceptance_method_authenticated(
            &request(&current, "select-second", "second")?,
            "owner",
            &token,
        )
        .await?;
    assert_eq!(second.card.plan_approval, before.plan_approval);
    assert_ne!(first.selection.selection_id, second.selection.selection_id);
    assert_ne!(
        first.selection.method_digest,
        second.selection.method_digest
    );
    assert_ne!(
        serde_json::to_value(&second.card)?["acObservations"][0]["procedureDigest"],
        observation["procedureDigest"]
    );
    assert_eq!(
        serde_json::to_value(&second.card)?["acObservations"][0]["status"],
        "pending"
    );
    assert!(accepted.revision > first.card.summary.revision);
    let replayed = board
        .select_acceptance_method_authenticated(&input, "owner", &token)
        .await?;
    assert_eq!(replayed.selection, first.selection);
    let mut changed = input.clone();
    changed.method_id = "second".into();
    assert!(
        board
            .select_acceptance_method_authenticated(&changed, "owner", &token)
            .await
            .is_err()
    );
    let rollback = request(&second.card, "rollback", "first")?;
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute_batch("CREATE TRIGGER reject_method_revision BEFORE UPDATE OF revision ON workflow_board_cards BEGIN SELECT RAISE(ABORT,'fixture rejection'); END;")?;
    }
    assert!(
        board
            .select_acceptance_method_authenticated(&rollback, "owner", &token)
            .await
            .is_err()
    );
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute_batch("DROP TRIGGER reject_method_revision;")?;
        assert!(!conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_method_selection_receipts WHERE command_id='rollback')",[],|row|row.get::<_,bool>(0))?);
    }
    assert_eq!(
        detail(&board, &input.card_id)?.acceptance_method_selections,
        second.card.acceptance_method_selections
    );
    Ok(())
}

#[tokio::test]
async fn switching_check_methods_requires_a_new_receipt_for_the_new_selection() -> TestResult {
    let (_tmp, orchestrator, board, _) = setup_m2_board()?;
    let token = session(&orchestrator)?;
    let before = Box::pin(prepare(&board, true)).await?;
    board
        .run_planned_check(before.summary.card_id.as_str(), "verify", None)
        .await?;
    let before = detail(&board, &before.summary.card_id)?;
    let selected = board
        .select_acceptance_method_authenticated(
            &request(&before, "automatic-first", "first")?,
            "owner",
            &token,
        )
        .await?;
    assert_eq!(
        serde_json::to_value(&selected.card)?["acObservations"][0]["status"],
        "pending"
    );
    let checked = board
        .run_planned_check(before.summary.card_id.as_str(), "verify", None)
        .await?;
    assert_eq!(
        serde_json::to_value(&checked)?["acObservations"][0]["status"],
        "pass"
    );
    let current = detail(&board, &before.summary.card_id)?;
    let next = board
        .select_acceptance_method_authenticated(
            &request(&current, "automatic-second", "second")?,
            "owner",
            &token,
        )
        .await?;
    let old_revision = current.summary.revision;
    assert_eq!(
        serde_json::to_value(&next.card)?["acObservations"][0]["status"],
        "pending"
    );
    assert!(
        board
            .run_planned_check(
                before.summary.card_id.as_str(),
                "verify",
                Some(old_revision)
            )
            .await
            .is_err()
    );
    let checked = board
        .run_planned_check(before.summary.card_id.as_str(), "verify", None)
        .await?;
    assert_eq!(
        serde_json::to_value(&checked)?["acObservations"][0]["status"],
        "pass"
    );
    let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
    let raw:String=conn.query_row("SELECT record_json FROM workflow_board_acceptance_observations WHERE card_id=?1 ORDER BY rowid DESC LIMIT 1",[before.summary.card_id.as_str()],|row|row.get(0))?;
    assert_eq!(
        serde_json::from_str::<Value>(&raw)?["selectedMethod"]["selectionId"],
        next.selection.selection_id
    );
    Ok(())
}

#[tokio::test]
async fn catalog_rejects_unknown_checks_and_conflicting_method_kinds() -> TestResult {
    let (_tmp, orchestrator, board, _) = setup_m2_board()?;
    let (id, revision) = Box::pin(plan_helpers::setup_spec_approved_card(
        &board,
        PatchValue::Absent,
    ))
    .await?;
    let mut input = plan_helpers::make_plan_input(
        id.clone(),
        revision,
        vec![plan_helpers::make_task("TSK-01", "src/a.rs")],
    );
    input.ac_mappings = Some(vec![]);
    for invalid in [
        entry("manual", "automated"),
        entry("taskCheck", "automated"),
    ] {
        input.acceptance_method_catalog = Some(serde_json::from_value(json!([invalid]))?);
        assert!(board.update_plan(&input).await.is_err());
        assert_eq!(detail(&board, &id)?.summary.revision, revision);
    }
    let approved = Box::pin(prepare(&board, false)).await?;
    let sid = session(&orchestrator)?;
    let mut stale = request(&approved, "stale-catalog", "first")?;
    stale.catalog_digest = "sha256:incorrect".into();
    assert!(
        board
            .select_acceptance_method_authenticated(&stale, "owner", &sid)
            .await
            .is_err()
    );
    assert_eq!(
        detail(&board, &approved.summary.card_id)?.summary.revision,
        approved.summary.revision
    );
    Ok(())
}

#[tokio::test]
async fn check_observation_requires_authenticated_current_selection_and_live_source() -> TestResult
{
    let (_tmp, orchestrator, board, root) = setup_m2_board()?;
    let token = session(&orchestrator)?;
    let before = Box::pin(prepare_predicate(&board, true, true)).await?;
    let first = board
        .select_acceptance_method_authenticated(
            &request(&before, "select-mixed-first", "first")?,
            "owner",
            &token,
        )
        .await?;
    let checked = board
        .run_planned_check(before.summary.card_id.as_str(), "verify", None)
        .await?;
    let claim = |card: &WorkflowCardDetail| -> Result<
        legion_contracts::workflow_board::WorkflowBoardRecordManualAcceptanceInput,
        Box<dyn std::error::Error>,
    > {
        let value = serde_json::to_value(card)?;
        Ok(serde_json::from_value(
            json!({"cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"criterionId":"AC-01","verdict":"pass","note":"Observed the approved fixture after the linked command","expectedProcedureDigest":value["acObservations"][0]["procedureDigest"],"boundary":"real","expectedProductSnapshotDigest":value["shipReadiness"]["productSnapshotDigest"]}),
        )?)
    };
    assert_eq!(
        serde_json::to_value(&checked)?["acObservations"][0]["status"],
        "pending"
    );
    assert!(
        board
            .record_manual_acceptance(&claim(&checked)?, "client")
            .await
            .is_err()
    );
    let passed = board
        .record_manual_acceptance_authenticated(&claim(&checked)?, "owner", &token)
        .await?;
    assert_eq!(
        serde_json::to_value(&passed)?["card"]["acObservations"][0]["status"],
        "pass"
    );
    let current = detail(&board, &before.summary.card_id)?;
    let second = board
        .select_acceptance_method_authenticated(
            &request(&current, "select-mixed-second", "second")?,
            "owner",
            &token,
        )
        .await?;
    assert_ne!(first.selection.selection_id, second.selection.selection_id);
    assert!(
        board
            .record_manual_acceptance_authenticated(&claim(&second.card)?, "owner", &token)
            .await
            .is_err()
    );
    let checked = board
        .run_planned_check(before.summary.card_id.as_str(), "verify", None)
        .await?;
    std::fs::write(
        std::path::Path::new(&root).join("changed-source.rs"),
        "source changed",
    )?;
    assert!(
        board
            .record_manual_acceptance_authenticated(&claim(&checked)?, "owner", &token)
            .await
            .is_err()
    );
    Ok(())
}
