use super::{ACTOR, PROJECT, TestResult, contextual_decision, setup_m2_board};
use legion_contracts::{ids::ProjectId, workflow_board::WorkflowCardDetail};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{fs, io::Write as _, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn create(board: &ProjectWorkflowBoardService, title: &str) -> Result<WorkflowCardDetail> {
    Ok(board.create_card(&serde_json::from_value(json!({"projectId":PROJECT,"title":title,
        "brief":"Journey: A team accesses its own records.\nRecovery: deny access without altering ownership.\nExclusions: Cross-team access and production delivery.\nConstraints: Preserve the accepted owning team until explicit review.\nAcceptance: AC-owner only the accepted team can access records.",
        "sourceType":"idea","intakeGoal":"greenfield","assistanceMode":"direct","wireframesEnabled":false,"workspaceStrategy":{"type":"root"},"modelSelection":{"instanceId":"devReplay","model":"dev-replay"},"runtimeMode":"full-access"}))?)?)
}

async fn resolve_source(
    board: &ProjectWorkflowBoardService,
) -> Result<(WorkflowCardDetail, String, String)> {
    let source = create(board, "Choose the team that owns records")?;
    let seeded=board.explore_step(&serde_json::from_value(json!({"cardId":source.summary.card_id,"expectedRevision":source.summary.revision,"action":"step"}))?).await?;
    assert_eq!(seeded.decisions.len(), 1);
    let decision = &seeded.decisions[0];
    let id = decision.id.clone();
    let prompt = decision.prompt.clone();
    let resolved=board.explore_step(&serde_json::from_value(json!({"cardId":source.summary.card_id,"expectedRevision":seeded.revision,"continueRound":false,"answers":[{"decisionId":id,"action":"edit","answer":"Team A"}]}))?).await?;
    let stored = resolved
        .card
        .exploration
        .as_ref()
        .ok_or("source exploration")?
        .decisions
        .iter()
        .find(|decision| decision.id == id)
        .ok_or("resolved source")?;
    assert_eq!(stored.answer.as_deref(), Some("Team A"));
    Ok((resolved.card, id, prompt))
}

fn product_command(
    board: &ProjectWorkflowBoardService,
    session: &str,
    id: &str,
    action: &Value,
) -> Result<legion_contracts::workflow_board::product::ProductTargetSnapshot> {
    let before = board.get_product_target(&ProjectId::new(PROJECT)?)?;
    Ok(board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":id,"expectedRevision":before.revision,"expectedBaselineId":before.accepted.map(|baseline|baseline.baseline_id),"action":action}))?)?)
}

fn publish(
    board: &ProjectWorkflowBoardService,
    session: &str,
    source: &WorkflowCardDetail,
    decision: &str,
) -> Result<legion_contracts::workflow_board::product::ProductTargetRevision> {
    let target = json!({"title":"Team ownership product","purpose":"Preserve the explicitly accepted owning team","users":["Teams"],"outcomes":["Records remain isolated to the accepted team"],"constraints":["Changing the source team requires impact review and a fresh Product decision basis"],"exclusions":["Cross-team access and production delivery"],"finishConditions":["Actual access enforcement matches the accepted owning team"],"capabilities":[{"id":"ownership","title":"Team ownership","outcome":"Only the accepted team accesses its records"}],"journeys":[],"requirements":[{"id":"REQ-auth","capabilityId":"ownership","statement":"Permit access only to the team named by the accepted source decision","expectedObservation":"Team A accesses its own records and other teams are denied","decisionLinks":[{"cardId":source.summary.card_id,"decisionId":decision}]}]});
    let draft = product_command(
        board,
        session,
        "t04-product-save",
        &json!({"type":"saveDraft","target":target}),
    )?
    .draft
    .ok_or("Product draft")?;
    product_command(
        board,
        session,
        "t04-product-submit",
        &json!({"type":"submitDraft","baselineId":draft.baseline_id}),
    )?;
    product_command(
        board,
        session,
        "t04-product-accept",
        &json!({"type":"acceptBaseline","baselineId":draft.baseline_id,"digest":draft.digest}),
    )?
    .accepted
    .ok_or_else(|| "accepted Product".into())
}

async fn prove_revision(
    board: &ProjectWorkflowBoardService,
    session: &str,
    source: &WorkflowCardDetail,
    preview: &legion_contracts::workflow_board::WorkflowDecisionRevisionSubject,
) -> Result<()> {
    use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
    let actor = DecisionPrincipal {
        subject: ACTOR,
        session,
    };
    let withdrawn = board.propose_decision_revision(
        &serde_json::from_value(
            json!({"commandId":"t04-archive-withdraw-propose","subject":preview}),
        )?,
        actor,
    )?;
    let withdrawal=board.withdraw_decision_revision(&serde_json::from_value(json!({"projectId":PROJECT,"cardId":source.summary.card_id,"proposalId":withdrawn.proposal_id,"expectedProposalDigest":withdrawn.subject.proposal_digest,"commandId":"t04-archive-withdraw"}))?,actor)?;
    assert_eq!(
        withdrawal.status,
        legion_contracts::workflow_board::WorkflowDecisionRevisionStatus::Withdrawn
    );
    let pending = board.propose_decision_revision(
        &serde_json::from_value(json!({"commandId":"t04-service-propose","subject":preview}))?,
        actor,
    )?;
    let current = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":PROJECT,"cardId":source.summary.card_id}),
    )?)?;
    let answer = |card: &WorkflowCardDetail| {
        card.exploration
            .as_ref()
            .and_then(|state| {
                state
                    .decisions
                    .iter()
                    .find(|decision| decision.id == preview.decision_id)
            })
            .and_then(|decision| decision.answer.clone())
    };
    assert_eq!(answer(&current).as_deref(), Some("Team A"));
    assert_eq!(current.summary.revision, source.summary.revision);
    let input = serde_json::from_value(
        json!({"projectId":PROJECT,"cardId":source.summary.card_id,"proposalId":pending.proposal_id,"expectedProposalDigest":pending.subject.proposal_digest,"commandId":"t04-service-accept"}),
    )?;
    let accepted = board.accept_decision_revision(&input, actor).await?;
    let changed = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":PROJECT,"cardId":source.summary.card_id}),
    )?)?;
    assert_eq!(answer(&changed).as_deref(), Some("Team B"));
    assert_eq!(changed.summary.revision, source.summary.revision + 1);
    assert_eq!(accepted.accepted_revision, Some(changed.summary.revision));
    assert_eq!(
        board.accept_decision_revision(&input, actor).await?,
        accepted
    );
    let history=board.decision_revision_history(&serde_json::from_value(json!({"projectId":PROJECT,"cardId":source.summary.card_id,"decisionId":preview.decision_id}))?)?;
    assert_eq!(history.receipts.len(), 2);
    assert_eq!(history.receipts[0].subject.previous_answer, "Team A");
    assert_eq!(history.receipts[0].subject.proposed_answer, "Team B");
    assert_eq!(history.receipts[0], accepted);
    Ok(())
}

fn refresh_product_after_revision(
    board: &ProjectWorkflowBoardService,
    session: &str,
) -> Result<()> {
    let mut target = board
        .get_product_target(&ProjectId::new(PROJECT)?)?
        .accepted
        .ok_or("accepted Product")?
        .target;
    target.requirements[0].expected_observation =
        "Team B accesses its own records and other teams are denied".into();
    let draft = product_command(
        board,
        session,
        "t04-revised-product-save",
        &json!({"type":"saveDraft","target":target}),
    )?
    .draft
    .ok_or("revised Product draft")?;
    product_command(
        board,
        session,
        "t04-revised-product-submit",
        &json!({"type":"submitDraft","baselineId":draft.baseline_id}),
    )?;
    product_command(
        board,
        session,
        "t04-revised-product-accept",
        &json!({"type":"acceptBaseline","baselineId":draft.baseline_id,"digest":draft.digest}),
    )?;
    Ok(())
}

#[tokio::test]
async fn decision_revision_client_fixture_freezes_team_a_before_any_proposal() -> TestResult {
    let (temp, orchestrator, board, workspace) = setup_m2_board()?;
    let session = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    contextual_decision::require_grant(&orchestrator, &session)?;
    let (source, decision, prompt) = Box::pin(resolve_source(&board)).await?;
    let baseline = publish(&board, &session, &source, &decision)?;
    let work = create(&board, "Implement the accepted Team A ownership policy")?;
    product_command(
        &board,
        &session,
        "t04-link-consumer",
        &json!({"type":"linkCard","cardId":work.summary.card_id,"capabilityIds":["ownership"]}),
    )?;
    let preview=board.preview_decision_revision(&serde_json::from_value(json!({"projectId":PROJECT,"cardId":source.summary.card_id,"decisionId":decision,"proposedAnswer":"Team B","reason":"Review whether ownership should move from Team A to Team B"}))?)?;
    assert_eq!(preview.expected_revision, source.summary.revision);
    assert_eq!(preview.previous_answer, "Team A");
    assert_eq!(preview.proposed_answer, "Team B");
    assert_eq!(preview.accepted_baseline_id, baseline.baseline_id);
    assert!(
        preview
            .affected_work
            .iter()
            .any(|row| row.card_id == work.summary.card_id.as_str())
    );
    let history = board.decision_revision_history(&serde_json::from_value(
        json!({"projectId":PROJECT,"cardId":source.summary.card_id,"decisionId":decision}),
    )?)?;
    assert_eq!(history.receipts.len(), 0);
    assert!(history.requires_impact_review);
    if std::env::var_os("LEGIONCODE_TEST_DECISION_REVISION_FIXTURE_MANIFEST").is_none() {
        Box::pin(prove_revision(&board, &session, &source, &preview)).await?;
        refresh_product_after_revision(&board, &session)?;
        super::decision_revision_archive::prove(&orchestrator)?;
    }

    {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
        assert!(legion_persistence::auth_mutations::revoke_session(
            &conn, &session
        )?);
    }
    let record = json!({"home":temp.path(),"workspace":workspace,"projectId":PROJECT,
        "source":{"cardId":source.summary.card_id,"title":source.summary.title,"stage":source.summary.stage,"revision":source.summary.revision,"decisionId":decision,"prompt":prompt,"answer":"Team A"},
        "work":{"cardId":work.summary.card_id,"title":work.summary.title,"stage":work.summary.stage,"revision":work.summary.revision,"approvedPlan":false},
        "acceptedBaselineId":baseline.baseline_id,"acceptedBaselineDigest":baseline.digest,
        "sourceBindingDigest":preview.source_binding_digest,"expectedPreview":preview,
        "expected":{"proposalCount":0,"beforeAnswer":"Team A","proposedAnswer":"Team B","pendingKeepsAnswer":"Team A","acceptanceRequiresFreshProductReview":true,"stageRuns":0},
        "fixtureGrantedScopes":["orchestration:operate"],"fixtureGrantRevoked":true});
    if write_manifest(&record)? {
        let _ = temp.keep();
    }
    Ok(())
}

fn write_manifest(record: &Value) -> Result<bool> {
    let Some(manifest) = std::env::var_os("LEGIONCODE_TEST_DECISION_REVISION_FIXTURE_MANIFEST")
    else {
        return Ok(false);
    };
    let path = Path::new(&manifest);
    if !path.is_absolute() || path.exists() {
        return Err("Expected a new absolute decision revision fixture manifest".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    serde_json::to_writer_pretty(&mut file, record)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    eprintln!(
        "DECISION_REVISION_CLIENT_FIXTURE retained original contextual Team A, accepted exact Product source binding and idle governed consumer; no proposal recorded; setup grant revoked"
    );
    Ok(true)
}
