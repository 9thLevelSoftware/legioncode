use super::{ACTOR, PROJECT};
use legion_contracts::workflow_board::WorkflowCardDetail;
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub(super) const OUTCOME: &str = "The intended user is the isolated local operator; success is installing the exact committed Node package and observing byte-exact LOCAL_RELEASE_READY newline with exit zero and empty stderr. A service, network access and production deployment are excluded.";
const PROMPT: &str = "Identify the intended users and the outcome they need";

pub(super) fn require_grant(
    orchestrator: &legion_orchestrator::Orchestrator,
    session: &str,
) -> Result<()> {
    let conn = orchestrator.sink().db().lock().map_err(|_| "db lock")?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
    assert!(
        legion_persistence::auth_records::active_human_session_grants(
            &conn,
            ACTOR,
            session,
            legion_contracts::permissions::EnvironmentScope::OrchestrationOperate,
            i64::try_from(now.as_millis())?,
        )?
    );
    Ok(())
}

pub(super) async fn resolve(
    board: &ProjectWorkflowBoardService,
    session: &str,
    card: &WorkflowCardDetail,
) -> Result<Value> {
    let seeded = board.explore_step(&serde_json::from_value(json!({"cardId":card.summary.card_id,"expectedRevision":card.summary.revision,"action":"step"}))?).await?;
    assert_eq!(seeded.decisions.len(), 1);
    let decision = &seeded.decisions[0];
    assert_eq!(decision.prompt, PROMPT);
    assert!(decision.answer.is_none());
    let id = decision.id.clone();
    let followup = board.record_decision_followup(&serde_json::from_value(json!({
        "cardId":card.summary.card_id,"expectedRevision":seeded.revision,"decisionId":id,
        "followup":{"kind":"investigation","owner":ACTOR,"revisitWhen":"Before approving the local payload Spec",
        "affectedWork":["payload"],"investigation":{"question":PROMPT,
        "method":"Compare the accepted Product local delivery boundary and operator journey with the proposed inert Node entrypoint",
        "expectedObservation":"An explicit intended operator, exact success observation and exclusions",
        "decisionCriterion":"No unapproved service or production boundary is added",
        "outcome":{"observation":OUTCOME,"limitations":"Human-authored contextual assessment; executable evidence follows in this same release journey","evidenceRefs":["intent:payload"]}}}
    }))?,DecisionPrincipal { subject:ACTOR, session }).await?;
    let resolved = board.explore_step(&serde_json::from_value(json!({
        "cardId":card.summary.card_id,"expectedRevision":followup.revision,"continueRound":false,
        "answers":[{"decisionId":id,"action":"edit","answer":OUTCOME}]
    }))?).await?;
    assert_eq!(resolved.exploration.unresolved_ids, Vec::<String>::new());
    proof(&resolved.card, session)
}

fn proof(card: &WorkflowCardDetail, session: &str) -> Result<Value> {
    let exploration = card.exploration.as_ref().ok_or("exploration")?;
    let decision = exploration
        .decisions
        .iter()
        .find(|row| row.prompt == PROMPT)
        .ok_or("contextual decision")?;
    assert_eq!(decision.answer.as_deref(), Some(OUTCOME));
    let followup = decision
        .followup
        .as_ref()
        .ok_or("original authenticated investigation")?;
    assert_eq!(followup.recorded_by, ACTOR);
    assert_eq!(followup.recorded_by_session, session);
    Ok(
        json!({"cardId":card.summary.card_id,"decisionId":decision.id,"prompt":decision.prompt,
        "outcome":decision.answer,"actor":followup.recorded_by,
        "decisionDigest":legion_workflows::sha256_prefixed(&serde_json::to_vec(decision)?),
        "interviewDigest":exploration.interview_digest}),
    )
}

pub(super) fn terminal_proof(board: &ProjectWorkflowBoardService, session: &str) -> Result<Value> {
    let decisions = board.list_decisions(&serde_json::from_value(
        json!({"projectId":PROJECT,"status":"resolved"}),
    )?)?;
    let row = decisions
        .decisions
        .iter()
        .find(|row| row.decision.prompt == PROMPT)
        .ok_or("terminal decision")?;
    let card = board.get_card_detail(&serde_json::from_value(
        json!({"projectId":PROJECT,"cardId":row.card_id}),
    )?)?;
    let value = serde_json::to_value(&card)?;
    assert!(
        value["spec"]["constraints"]
            .as_array()
            .ok_or("Spec constraints")?
            .iter()
            .any(|item| item.as_str() == Some(OUTCOME))
    );
    assert_eq!(value["specApproval"]["status"], "valid");
    let design =
        serde_json::to_value(board.get_design(&legion_contracts::ids::ProjectId::new(PROJECT)?)?)?;
    let accepted = &design["accepted"];
    assert!(accepted.to_string().contains(OUTCOME));
    let exact = proof(&card, session)?;
    assert!(
        accepted
            .to_string()
            .contains(exact["decisionDigest"].as_str().ok_or("decision digest")?)
    );
    Ok(exact)
}
