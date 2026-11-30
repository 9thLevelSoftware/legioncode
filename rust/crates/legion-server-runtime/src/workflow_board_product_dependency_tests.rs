use super::{TestResult, setup_board};
use crate::workflow_board_locks::acquire_project_dispatch;
use legion_contracts::workflow_board::product::{ProductTargetAction, ProductTargetCommandInput};
use legion_contracts::workflow_board::{
    WorkflowBoardCreateCardInput, WorkflowBoardExploreStepInput,
};
use serde_json::json;

fn source_cards(
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: &crate::ProjectWorkflowBoardService,
) -> TestResult<Vec<legion_contracts::workflow_board::WorkflowCardDetail>> {
    let mut cards = vec![];
    for name in ["source", "dependent", "unrelated"] {
        cards.push(board.create_card(&serde_json::from_value::<WorkflowBoardCreateCardInput>(json!({"projectId":"project","title":name,"brief":name,"modelSelection":{"instanceId":"devReplay","model":"dev-replay"}}))?)?);
    }
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        for card in [&cards[0], &cards[2]] {
            conn.execute("INSERT INTO workflow_board_decisions(card_id,decision_id,round_index,prompt,last_action,status,answer,created_at,updated_at) VALUES(?1,'owner',1,'Who owns records?','edit','resolved','Team A','2026-11-29','2026-11-29')",[card.summary.card_id.as_str()])?;
        }
    }
    Ok(cards)
}

fn publish_requirement(
    board: &crate::ProjectWorkflowBoardService,
    cards: &[legion_contracts::workflow_board::WorkflowCardDetail],
) -> TestResult<()> {
    let project = legion_contracts::ids::ProjectId::new("project")?;
    let target = serde_json::from_value(
        json!({"title":"Teams","purpose":"Own records","users":["Teams"],"outcomes":["Ownership"],"constraints":[],"exclusions":[],"finishConditions":["Isolated teams"],"capabilities":[{"id":"owners","title":"Owners","outcome":"Ownership"}],"journeys":[],"requirements":[{"id":"REQ-auth","capabilityId":"owners","statement":"Authorize owner","expectedObservation":"Team access","decisionLinks":[{"cardId":cards[0].summary.card_id,"decisionId":"owner"}]}]}),
    )?;
    let command = |id: &str, revision, action| ProductTargetCommandInput {
        project_id: project.clone(),
        command_id: id.into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let draft = board
        .apply_product_target_command(
            "client:reviewer",
            "session",
            command("draft", 0, ProductTargetAction::SaveDraft { target }),
        )?
        .draft
        .ok_or("draft")?;
    board.apply_product_target_command(
        "client:reviewer",
        "session",
        command(
            "submit",
            1,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
    )?;
    board.apply_product_target_command(
        "client:reviewer",
        "session",
        command(
            "accept",
            2,
            ProductTargetAction::AcceptBaseline {
                baseline_id: draft.baseline_id.clone(),
                digest: draft.digest,
            },
        ),
    )?;
    let mut link = command(
        "link",
        3,
        ProductTargetAction::LinkCard {
            card_id: cards[1].summary.card_id.to_string(),
            capability_ids: vec!["owners".into()],
        },
    );
    link.expected_baseline_id = Some(draft.baseline_id);
    board.apply_product_target_command("client:reviewer", "session", link)?;
    Ok(())
}

#[tokio::test]
async fn requirement_source_changes_wait_for_other_card_dispatch_but_advice_and_unrelated_edits_do_not()
-> TestResult<()> {
    let (_temp, orch, board) = setup_board()?;
    let cards = source_cards(&orch, &board)?;
    publish_requirement(&board, &cards)?;
    let fence = acquire_project_dispatch(&orch, "project").await;
    let input = |card: usize, revision, action: &str, answer: Option<&str>| {
        serde_json::from_value::<WorkflowBoardExploreStepInput>(
            json!({"cardId":cards[card].summary.card_id,"expectedRevision":revision,"continueRound":true,"answers":[{"decisionId":"owner","action":action,"answer":answer}]}),
        )
    };
    let advice = board
        .explore_step(&input(0, cards[0].summary.revision, "recommend", None)?)
        .await?;
    board
        .explore_step(&input(
            2,
            cards[2].summary.revision,
            "edit",
            Some("Team B"),
        )?)
        .await?;
    let change = input(0, advice.revision, "edit", Some("Team B"))?;
    let unreviewed = board
        .explore_step(&change)
        .await
        .expect_err("accepted Product choices need impact review");
    assert_eq!(
        unreviewed.code,
        legion_contracts::workflow_board::WorkflowBoardRequestErrorCode::DecisionRevisionRequired
    );
    let actor = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("client:source-owner"),
        )?
    };
    let principal =
        legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal {
            subject: &actor.subject,
            session: &actor.session_id,
        };
    let subject = board.preview_decision_revision(
        &legion_contracts::workflow_board::WorkflowBoardPreviewDecisionRevisionInput {
            project_id: "project".into(),
            card_id: cards[0].summary.card_id.to_string(),
            decision_id: "owner".into(),
            proposed_answer: "Team B".into(),
            reason: "Review the affected ownership implementation".into(),
        },
    )?;
    let proposal = board.propose_decision_revision(
        &legion_contracts::workflow_board::WorkflowBoardProposeDecisionRevisionInput {
            command_id: "proposal-owner".into(),
            subject,
        },
        principal,
    )?;
    let acceptance = legion_contracts::workflow_board::WorkflowBoardSettleDecisionRevisionInput {
        project_id: "project".into(),
        card_id: cards[0].summary.card_id.to_string(),
        proposal_id: proposal.proposal_id,
        expected_proposal_digest: proposal.subject.proposal_digest,
        command_id: "accept-owner".into(),
    };
    let error = board
        .accept_decision_revision(&acceptance, principal)
        .await
        .err()
        .ok_or("Requirement source changed during other card's dispatch")?;
    assert!(error.message.contains("dispatch"), "{}", error.message);
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let answer: String = conn.query_row(
            "SELECT answer FROM workflow_board_decisions WHERE card_id=?1 AND decision_id='owner'",
            [cards[0].summary.card_id.as_str()],
            |row| row.get(0),
        )?;
        assert_eq!(answer, "Team A");
    }
    drop(fence);
    board
        .accept_decision_revision(&acceptance, principal)
        .await?;
    Ok(())
}

#[tokio::test]
async fn requirement_source_graph_replacement_is_fenced_while_equal_replay_and_advice_preserve_basis()
-> TestResult<()> {
    use legion_persistence::workflow_board_repo::{
        decision_delegation::DecisionPrincipal, product_governance,
    };
    let (_temp, orch, board) = setup_board()?;
    let cards = source_cards(&orch, &board)?;
    let actor = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("client:source-owner"),
        )?
    };
    let principal = DecisionPrincipal {
        subject: &actor.subject,
        session: &actor.session_id,
    };
    let nodes = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute("INSERT INTO workflow_board_decisions(card_id,decision_id,round_index,prompt,last_action,status,answer,created_at,updated_at) VALUES(?1,'prerequisite',1,'Schema?','edit','resolved','Schema V1','2026-11-29','2026-11-29')",[cards[0].summary.card_id.as_str()])?;
        let mut statement=conn.prepare("SELECT decision_id FROM workflow_board_decisions WHERE card_id=?1 ORDER BY decision_id")?;
        let ids = statement
            .query_map([cards[0].summary.card_id.as_str()], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        ids.into_iter().map(|id|json!({"decisionId":id,"kind":"preference","blocking":id=="owner","prerequisiteIds":[]})).collect::<Vec<_>>()
    };
    let mut graph: legion_contracts::workflow_board::WorkflowBoardSetDecisionGraphInput =
        serde_json::from_value(
            json!({"cardId":cards[0].summary.card_id,"expectedRevision":cards[0].summary.revision,"graph":{"schemaVersion":"legioncode-decisions/v1","nodes":nodes}}),
        )?;
    let set = board.set_decision_graph(&graph, principal).await?;
    let resolved=board.explore_step(&serde_json::from_value(json!({"cardId":graph.card_id,"expectedRevision":set.card_revision,"continueRound":true,"answers":[{"decisionId":"owner","action":"edit","answer":"Team A"}]}))?).await?;
    publish_requirement(&board, &cards)?;
    let fence = acquire_project_dispatch(&orch, "project").await;
    graph.expected_revision = resolved.revision;
    let duplicate = board.set_decision_graph(&graph, principal).await?;
    let advice=board.explore_step(&serde_json::from_value(json!({"cardId":graph.card_id,"expectedRevision":duplicate.card_revision,"continueRound":true,"answers":[{"decisionId":"owner","action":"recommend"}]}))?).await?;
    graph.expected_revision = advice.revision;
    graph
        .graph
        .nodes
        .iter_mut()
        .find(|node| node.decision_id == "owner")
        .ok_or("owner node")?
        .prerequisite_ids = vec!["prerequisite".into()];
    let error = board
        .set_decision_graph(&graph, principal)
        .await
        .err()
        .ok_or("Requirement source graph changed during dependent-card dispatch")?;
    assert!(error.message.contains("dispatch"), "{}", error.message);
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        product_governance::current_product_governance_binding(
            &conn,
            cards[1].summary.card_id.as_str(),
        )?;
    }
    drop(fence);
    board.set_decision_graph(&graph, principal).await?;
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    assert!(
        product_governance::current_product_governance_binding(
            &conn,
            cards[1].summary.card_id.as_str()
        )
        .is_err()
    );
    Ok(())
}
