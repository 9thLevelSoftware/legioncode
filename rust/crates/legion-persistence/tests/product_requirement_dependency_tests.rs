use legion_contracts::workflow_board::product::ProductTargetAction;
use legion_persistence::{
    SqliteStore,
    product_target_repo::{ProductTargetCommand, apply_product_command, get_product},
    workflow_board_repo::{
        self as board, product_governance as governance,
        types_m2::{ExploreAnswerInput, ExploreStepInput},
    },
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde_json::json;
type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
const NOW: &str = "2026-11-29T12:00:00Z";

fn card(conn: &Connection, id: &str, project: &str) -> TestResult {
    conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,plan_digest,tasks_digest,created_at,updated_at) VALUES(?1,?2,?1,'spec','active','plan','tasks',?3,?3)",params![id,project,NOW])?;
    Ok(())
}
fn target() -> serde_json::Value {
    json!({"title":"Teams","purpose":"Authorize correct owners","users":["Teams"],"outcomes":["Tenant isolation"],"constraints":[],"exclusions":[],"finishConditions":["Ownership preserved"],"capabilities":[{"id":"ownership","title":"Ownership","outcome":"Tenant isolation"}],"journeys":[],"requirements":[{"id":"REQ-auth","capabilityId":"ownership","statement":"Authorize the accepted team owner","expectedObservation":"Only the accepted team can access records","decisionLinks":[{"cardId":"source","decisionId":"owner"}]}]})
}
fn submitted(conn: &Connection, suffix: &str) -> TestResult<ProductTargetCommand> {
    let before = get_product(conn, "project")?;
    let command = |name: &str, revision, action| ProductTargetCommand {
        project_id: "project".into(),
        command_id: format!("{suffix}-{name}"),
        actor_id: "human".into(),
        session_id: "product-review-session".into(),
        expected_revision: revision,
        expected_baseline_id: before.accepted.as_ref().map(|v| v.baseline_id.clone()),
        action,
    };
    let draft = apply_product_command(
        conn,
        &command(
            "draft",
            before.revision,
            ProductTargetAction::SaveDraft {
                target: serde_json::from_value(target())?,
            },
        ),
        NOW,
    )?
    .draft
    .ok_or("draft")?;
    apply_product_command(
        conn,
        &command(
            "submit",
            before.revision + 1,
            ProductTargetAction::SubmitDraft {
                baseline_id: draft.baseline_id.clone(),
            },
        ),
        NOW,
    )?;
    Ok(command(
        "accept",
        before.revision + 2,
        ProductTargetAction::AcceptBaseline {
            baseline_id: draft.baseline_id,
            digest: draft.digest,
        },
    ))
}
fn publish(conn: &Connection, suffix: &str) -> TestResult<String> {
    let command = submitted(conn, suffix)?;
    let ProductTargetAction::AcceptBaseline { baseline_id, .. } = &command.action else {
        return Err("acceptance command".into());
    };
    apply_product_command(conn, &command, NOW)?;
    Ok(baseline_id.clone())
}

fn seed(conn: &Connection) -> TestResult {
    card(conn, "source", "project")?;
    card(conn, "authorization", "project")?;
    card(conn, "migration", "project")?;
    card(conn, "foreign", "other-project")?;
    conn.execute("INSERT INTO workflow_board_decisions(card_id,decision_id,prompt,last_action,status,answer,created_at,updated_at) VALUES('source','owner','Who owns records?','edit','resolved','Team A',?1,?1)",[NOW])?;
    let baseline = publish(conn, "original")?;
    for (index, id) in ["authorization", "migration"].iter().enumerate() {
        let current = get_product(conn, "project")?;
        apply_product_command(
            conn,
            &ProductTargetCommand {
                project_id: "project".into(),
                command_id: format!("link-{index}"),
                actor_id: "human".into(),
                session_id: "session".into(),
                expected_revision: current.revision,
                expected_baseline_id: Some(baseline.clone()),
                action: ProductTargetAction::LinkCard {
                    card_id: (*id).into(),
                    capability_ids: vec!["ownership".into()],
                },
            },
            NOW,
        )?;
    }
    for id in ["authorization", "migration", "foreign"] {
        let metadata = governance::approval_metadata_with_product_governance(conn, id, json!({}))?;
        conn.execute("INSERT INTO workflow_board_approvals(id,card_id,gate,status,revision,artifact_digest,plan_digest,tasks_digest,metadata_json,approved_at) VALUES(?1,?2,'plan','valid',1,'plan','plan','tasks',?3,?4)",params![format!("approval-{id}"),id,metadata.to_string(),NOW])?;
        conn.execute("INSERT INTO workflow_board_planned_checks(card_id,check_id,argv_json,status,updated_at) VALUES(?1,'check','[\"git\",\"diff\"]','passed',?2)",params![id,NOW])?;
    }
    Ok(())
}
fn answer(conn: &Connection, action: &str, value: Option<&str>, revision: i64) -> TestResult {
    if action == "edit"
        && board::decision_revision::requires_review(conn, "project", "source", "owner")?
    {
        return reviewed_answer(conn, value.ok_or("answer")?, revision);
    }
    unreviewed_answer(conn, action, value, revision)
}
fn unreviewed_answer(
    conn: &Connection,
    action: &str,
    value: Option<&str>,
    revision: i64,
) -> TestResult {
    board::explore_step(
        conn,
        &ExploreStepInput {
            card_id: "source",
            revision_id: &format!("answer-{revision}"),
            expected_revision: revision,
            action: None,
            continue_round: Some(true),
            answers: &[ExploreAnswerInput {
                decision_id: "owner",
                action,
                answer: value,
                prompt: None,
                recommendation: Some("Advice is not commitment"),
                rationale: None,
            }],
        },
        NOW,
    )?;
    Ok(())
}
fn status(conn: &Connection, id: &str) -> TestResult<(String, String)> {
    Ok(conn.query_row("SELECT a.status,p.status FROM workflow_board_approvals a JOIN workflow_board_planned_checks p ON p.card_id=a.card_id WHERE a.card_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?)))?)
}

fn session(conn: &Connection) -> TestResult<String> {
    if let Some(session)=conn.query_row("SELECT session_id FROM auth_sessions WHERE subject='human' AND revoked_at IS NULL LIMIT 1",[],|r|r.get(0)).optional()? { return Ok(session); }
    Ok(legion_persistence::auth_mutations::issue_scoped_session(
        conn,
        legion_persistence::auth_mutations::IssueSessionInput {
            subject: Some("human".into()),
            scopes: vec!["orchestration:operate".into()],
            ..Default::default()
        },
    )?
    .session_id)
}
fn proposal(
    conn: &Connection,
    value: &str,
    revision: i64,
) -> TestResult<legion_contracts::workflow_board::WorkflowDecisionRevisionReceipt> {
    use legion_contracts::workflow_board::{
        WorkflowBoardPreviewDecisionRevisionInput, WorkflowBoardProposeDecisionRevisionInput,
    };
    let session = session(conn)?;
    let subject = board::decision_revision::preview(
        conn,
        &WorkflowBoardPreviewDecisionRevisionInput {
            project_id: "project".into(),
            card_id: "source".into(),
            decision_id: "owner".into(),
            proposed_answer: value.into(),
            reason: "Review the changed ownership rule and rebuild affected consumers".into(),
        },
    )?;
    Ok(board::decision_revision::propose(
        conn,
        &WorkflowBoardProposeDecisionRevisionInput {
            command_id: format!("proposal-{revision}"),
            subject,
        },
        board::decision_delegation::DecisionPrincipal {
            subject: "human",
            session: &session,
        },
        NOW,
    )?)
}
fn reviewed_answer(conn: &Connection, value: &str, revision: i64) -> TestResult {
    let receipt = proposal(conn, value, revision)?;
    let session = session(conn)?;
    let input = legion_contracts::workflow_board::WorkflowBoardSettleDecisionRevisionInput {
        project_id: "project".into(),
        card_id: "source".into(),
        proposal_id: receipt.proposal_id,
        expected_proposal_digest: receipt.subject.proposal_digest,
        command_id: format!("accept-{revision}"),
    };
    let principal = board::decision_delegation::DecisionPrincipal {
        subject: "human",
        session: &session,
    };
    board::decision_revision::acceptance_input(conn, &input, principal, NOW)?;
    board::decision_revision::accept_exploration(
        conn,
        &input,
        principal,
        &ExploreStepInput {
            card_id: "source",
            revision_id: &format!("answer-{revision}"),
            expected_revision: revision,
            action: None,
            continue_round: Some(true),
            answers: &[ExploreAnswerInput {
                decision_id: "owner",
                action: "edit",
                answer: Some(value),
                prompt: None,
                recommendation: None,
                rationale: Some("Review the changed ownership rule and rebuild affected consumers"),
            }],
        },
        NOW,
        NOW,
    )?;
    Ok(())
}

fn settlement(
    receipt: &legion_contracts::workflow_board::WorkflowDecisionRevisionReceipt,
    command: &str,
) -> legion_contracts::workflow_board::WorkflowBoardSettleDecisionRevisionInput {
    legion_contracts::workflow_board::WorkflowBoardSettleDecisionRevisionInput {
        project_id: receipt.subject.project_id.clone(),
        card_id: receipt.subject.card_id.clone(),
        proposal_id: receipt.proposal_id.clone(),
        expected_proposal_digest: receipt.subject.proposal_digest.clone(),
        command_id: command.into(),
    }
}

#[test]
fn pending_revision_preserves_choice_and_allows_exact_stale_withdrawal() -> TestResult {
    use legion_contracts::workflow_board::{
        WorkflowBoardDecisionRevisionHistoryInput, WorkflowDecisionRevisionStatus,
    };
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    let receipt = proposal(conn, "Team B", 1)?;
    assert_eq!(proposal(conn, "Team B", 1)?, receipt);
    assert_eq!(
        status(conn, "authorization")?,
        ("valid".into(), "passed".into())
    );
    assert_eq!(
        conn.query_row(
            "SELECT revision FROM workflow_board_cards WHERE card_id='source'",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        1
    );
    assert_eq!(conn.query_row("SELECT answer FROM workflow_board_decisions WHERE card_id='source' AND decision_id='owner'",[],|r|r.get::<_,String>(0))?,"Team A");
    assert!(proposal(conn, "Team C", 2).is_err());
    let session = session(conn)?;
    let actor = board::decision_delegation::DecisionPrincipal {
        subject: "human",
        session: &session,
    };
    let mut input = settlement(&receipt, "withdraw-original");
    input.project_id = "other-project".into();
    assert!(board::decision_revision::withdraw(conn, &input, actor, NOW).is_err());
    input.project_id = "project".into();
    unreviewed_answer(conn, "recommend", None, 1)?;
    assert!(board::decision_revision::acceptance_input(conn, &input, actor, NOW).is_err());
    let withdrawn = board::decision_revision::withdraw(conn, &input, actor, NOW)?;
    assert_eq!(withdrawn.status, WorkflowDecisionRevisionStatus::Withdrawn);
    assert_eq!(
        board::decision_revision::withdraw(conn, &input, actor, NOW)?,
        withdrawn
    );
    assert!(board::decision_revision::replay_acceptance(conn, &input, actor, NOW).is_err());
    let history = board::decision_revision::history(
        conn,
        &WorkflowBoardDecisionRevisionHistoryInput {
            project_id: "project".into(),
            card_id: "source".into(),
            decision_id: "owner".into(),
        },
    )?;
    assert_eq!(history.receipts, vec![withdrawn]);
    assert!(history.requires_impact_review);
    proposal(conn, "Team C", 2)?;
    conn.execute(
        "UPDATE auth_sessions SET revoked_at=?1 WHERE session_id=?2",
        params![NOW, session],
    )?;
    assert!(board::decision_revision::withdraw(conn, &input, actor, NOW).is_err());
    Ok(())
}

#[test]
fn reviewed_revision_binds_consumer_links_and_rechecks_human_at_commit() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    conn.execute(
        "UPDATE workflow_board_cards SET system_design_required=1 WHERE card_id='authorization'",
        [],
    )?;
    conn.execute("INSERT INTO workflow_board_exploration_rounds(id,card_id,round_index,status,decision_ids_json,pending_continue_prompt,created_at,updated_at) VALUES('prior-round','source',4,'awaiting_continue','[\"owner\",\"other\"]',1,?1,?1)",[NOW])?;
    conn.execute(
        "UPDATE workflow_board_decisions SET round_index=4 WHERE card_id='source'",
        [],
    )?;
    conn.execute("INSERT INTO workflow_board_decisions(card_id,decision_id,round_index,prompt,last_action,status,answer,created_at,updated_at) VALUES('source','other',4,'Other rule','edit','resolved','Keep other rule',?1,?1)",[NOW])?;
    let receipt = proposal(conn, "Team B", 1)?;
    let session = session(conn)?;
    let actor = board::decision_delegation::DecisionPrincipal {
        subject: "human",
        session: &session,
    };
    let input = settlement(&receipt, "accept-1");
    let agent = board::decision_delegation::DecisionPrincipal {
        subject: "thread:agent",
        session: &session,
    };
    assert!(board::decision_revision::acceptance_input(conn, &input, agent, NOW).is_err());
    conn.execute(
        "DELETE FROM product_card_capabilities WHERE card_id='authorization'",
        [],
    )?;
    assert!(board::decision_revision::acceptance_input(conn, &input, actor, NOW).is_err());
    conn.execute("INSERT INTO product_card_capabilities(project_id,card_id,capability_id,capability_digest) SELECT 'project','authorization','ownership',digest FROM product_baseline_members WHERE project_id='project' AND baseline_id=?1 AND kind='capability' AND member_id='ownership'",[&receipt.subject.accepted_baseline_id])?;
    conn.execute_batch("CREATE TRIGGER revoke_during_settlement BEFORE INSERT ON workflow_board_decision_revision_settlements BEGIN UPDATE auth_sessions SET revoked_at='2026-11-29T12:00:00Z' WHERE subject='human'; END;")?;
    assert!(reviewed_answer(conn, "Team B", 1).is_err());
    assert_eq!(conn.query_row("SELECT answer FROM workflow_board_decisions WHERE card_id='source' AND decision_id='owner'",[],|r|r.get::<_,String>(0))?,"Team A");
    assert_eq!(
        status(conn, "authorization")?,
        ("valid".into(), "passed".into())
    );
    conn.execute_batch("DROP TRIGGER revoke_during_settlement")?;
    reviewed_answer(conn, "Team B", 1)?;
    let round:(i64,String,String,i64)=conn.query_row("SELECT round_index,status,decision_ids_json,pending_continue_prompt FROM workflow_board_exploration_rounds WHERE card_id='source'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)))?;
    assert_eq!(
        round,
        (
            4,
            "awaiting_continue".into(),
            "[\"owner\",\"other\"]".into(),
            1
        )
    );
    assert_eq!(conn.query_row("SELECT answer FROM workflow_board_decisions WHERE card_id='source' AND decision_id='other'",[],|r|r.get::<_,String>(0))?,"Keep other rule");
    let accepted = board::decision_revision::replay_acceptance(conn, &input, actor, NOW)?
        .ok_or("accepted receipt")?;
    assert_eq!(accepted.subject.previous_answer, "Team A");
    assert_eq!(accepted.accepted_revision, Some(2));
    assert!(board::decision_revision::acceptance_input(conn, &input, actor, NOW).is_err());
    assert!(
        conn.execute("DELETE FROM workflow_board_decision_revision_proposals", [])
            .is_err()
    );
    assert!(
        conn.execute(
            "UPDATE workflow_board_decision_revision_settlements SET receipt_json='{}'",
            []
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn ordinary_unresolved_and_no_consumer_edits_remain_available() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    conn.execute("UPDATE workflow_board_decisions SET status='unresolved',answer=NULL WHERE card_id='source'",[])?;
    unreviewed_answer(conn, "edit", Some("Team B"), 1)?;
    conn.execute("DELETE FROM product_card_capabilities", [])?;
    assert!(!board::decision_revision::requires_review(
        conn, "project", "source", "owner"
    )?);
    unreviewed_answer(conn, "edit", Some("Team C"), 2)?;
    Ok(())
}

#[test]
fn product_bound_choice_requires_explicit_impact_revision_before_replacement() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    assert!(unreviewed_answer(conn, "edit", Some("Team B"), 1).is_err());
    let accepted: String = conn.query_row("SELECT answer FROM workflow_board_decisions WHERE card_id='source' AND decision_id='owner'", [], |row| row.get(0))?;
    assert_eq!(accepted, "Team A");
    assert_eq!(
        status(conn, "authorization")?,
        ("valid".into(), "passed".into())
    );
    Ok(())
}

#[test]
fn requirement_decision_change_stales_consumers_and_requires_new_product_deliberation() -> TestResult
{
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    answer(conn, "recommend", None, 1)?;
    assert_eq!(
        status(conn, "authorization")?,
        ("valid".into(), "passed".into())
    );
    governance::validate_current_plan_product_governance(conn, "authorization")?;
    answer(conn, "edit", Some("Team B"), 2)?;
    for id in ["authorization", "migration"] {
        assert_eq!(status(conn, id)?, ("stale".into(), "stale".into()));
        assert!(
            governance::current_product_governance_binding(conn, id).is_err(),
            "A fresh Plan cannot silently approve changed Product intent"
        );
    }
    assert_eq!(status(conn, "foreign")?, ("valid".into(), "passed".into()));
    publish(conn, "review-Team-B")?;
    answer(conn, "edit", Some("Team A"), 3)?;
    assert!(
        governance::current_product_governance_binding(conn, "authorization").is_err(),
        "Reverted answer cannot revive the original accepted requirement basis"
    );
    publish(conn, "new-deliberation")?;
    governance::current_product_governance_binding(conn, "authorization")?;
    assert_eq!(
        status(conn, "authorization")?,
        ("stale".into(), "stale".into()),
        "Product review does not silently reapprove historical work"
    );
    Ok(())
}

#[test]
fn source_change_is_atomic_and_stale_submitted_intent_cannot_be_accepted() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    let pending = submitted(conn, "pending")?;
    conn.execute_batch("CREATE TRIGGER refuse_dependency_invalidation BEFORE UPDATE ON workflow_board_planned_checks WHEN NEW.status='stale' BEGIN SELECT RAISE(ABORT,'fault'); END;")?;
    assert!(answer(conn, "edit", Some("Team B"), 1).is_err());
    let original:String=conn.query_row("SELECT answer FROM workflow_board_decisions WHERE card_id='source' AND decision_id='owner'",[],|row|row.get(0))?;
    assert_eq!(original, "Team A");
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_decision_commitment_epochs",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        0
    );
    assert_eq!(
        status(conn, "authorization")?,
        ("valid".into(), "passed".into())
    );
    conn.execute_batch("DROP TRIGGER refuse_dependency_invalidation")?;
    answer(conn, "edit", Some("Team B"), 1)?;
    assert!(
        matches!(apply_product_command(conn, &pending, NOW), Err(legion_persistence::product_target_repo::ProductTargetError::InvalidTransition(message)) if message.contains("Requirement source decisions")),
        "Approval cannot bless a source changed after Product submission"
    );
    let original_baseline = get_product(conn, "project")?
        .accepted
        .ok_or("accepted")?
        .baseline_id;
    let preserved:String=conn.query_row("SELECT bindings_json FROM product_requirement_decision_bindings WHERE project_id='project' AND baseline_id=?1",[original_baseline],|row|row.get(0))?;
    assert!(preserved.contains("Team A"));
    assert!(!preserved.contains("Team B"));
    assert!(
        conn.execute(
            "UPDATE product_requirement_decision_bindings SET bindings_json='[]'",
            []
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn legacy_linked_baseline_requires_local_product_review_without_upgrading_history() -> TestResult {
    let store = SqliteStore::open_in_memory()?;
    let conn = store.connection();
    seed(conn)?;
    let before = get_product(conn, "project")?;
    let draft = apply_product_command(
        conn,
        &ProductTargetCommand {
            project_id: "project".into(),
            command_id: "legacy-fixture".into(),
            actor_id: "historical-author".into(),
            session_id: "historical-session".into(),
            expected_revision: before.revision,
            expected_baseline_id: before.accepted.map(|b| b.baseline_id),
            action: ProductTargetAction::SaveDraft {
                target: serde_json::from_value(target())?,
            },
        },
        NOW,
    )?
    .draft
    .ok_or("draft")?;
    conn.execute("INSERT INTO product_baseline_acceptances(project_id,baseline_id,digest,actor_id,session_id,command_id,accepted_at) VALUES('project',?1,?2,'historical-author','historical-session','legacy-accept',?3)",params![draft.baseline_id,draft.digest,NOW])?;
    conn.execute("UPDATE product_target_state SET accepted_baseline_id=?1,draft_baseline_id=NULL WHERE project_id='project'",[draft.baseline_id])?;
    assert!(governance::current_product_governance_binding(conn, "authorization").is_err());
    assert_eq!(
        status(conn, "authorization")?,
        ("valid".into(), "passed".into()),
        "Reading unavailable legacy authority cannot falsify historical result"
    );
    publish(conn, "local-review")?;
    governance::current_product_governance_binding(conn, "authorization")?;
    assert_eq!(
        status(conn, "authorization")?,
        ("stale".into(), "stale".into())
    );
    Ok(())
}
