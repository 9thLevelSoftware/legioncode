use super::{
    WorkflowBoardRepoError as Error, WriteTx,
    decision_delegation::{DecisionPrincipal, require_human},
};
use legion_contracts::{
    permissions::EnvironmentScope,
    workflow_board::{
        WorkflowBoardDecisionRevisionHistory as History,
        WorkflowBoardDecisionRevisionHistoryInput as HistoryInput,
        WorkflowBoardPreviewDecisionRevisionInput as PreviewInput,
        WorkflowBoardProposeDecisionRevisionInput as ProposeInput,
        WorkflowBoardSettleDecisionRevisionInput as SettleInput,
        WorkflowDecisionRevisionAffectedWork as Work, WorkflowDecisionRevisionReceipt as Receipt,
        WorkflowDecisionRevisionStatus as Status, WorkflowDecisionRevisionSubject as Subject,
    },
};
use rusqlite::{Connection, OptionalExtension as _, params};
use serde::{Serialize, de::DeserializeOwned};

#[path = "decision_revision_write.rs"]
mod write;
pub use write::{accept_exploration, acceptance_input, propose, replay_acceptance, withdraw};

type Result<T> = std::result::Result<T, Error>;
type ApprovalBasis = (String, String, Option<String>, Option<String>, i64);
pub const REQUIRED: &str = "This accepted Product decision has downstream work. Propose and review its impact before replacing the accepted answer.";
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "decision_revision",
        source,
    }
}
fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|source| Error::Json {
        operation: "decision_revision",
        source,
    })
}
fn decode<T: DeserializeOwned>(raw: &str) -> Result<T> {
    if raw.len() > 256 * 1024 {
        return Err(blocked("Decision revision exceeds its bound"));
    }
    serde_json::from_str(raw).map_err(|_| blocked("Decision revision history is malformed"))
}
fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        encode(value)?.as_bytes(),
    ))
}
fn text(value: &str, max: usize) -> Result<()> {
    if value.trim().is_empty() || value.trim() != value || value.len() > max || value.contains('\0')
    {
        return Err(Error::InvalidInput(
            "Decision revision requires bounded exact text".into(),
        ));
    }
    Ok(())
}
fn authority(conn: &Connection, actor: DecisionPrincipal<'_>, now: &str) -> Result<()> {
    require_human(conn, actor, now)?;
    let millis = crate::ownership::parse_iso8601_utc_millis(now)
        .ok_or_else(|| blocked("Invalid decision revision timestamp"))?;
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        EnvironmentScope::OrchestrationOperate,
        millis,
    )
    .map_err(|_| blocked("Decision revision grant unavailable"))?
    {
        return Err(blocked(
            "Decision revision requires a current human operate grant",
        ));
    }
    Ok(())
}

fn consumers(conn: &Connection, project: &str) -> Result<(Vec<Work>, String)> {
    let mut stmt=conn.prepare_cached("SELECT c.card_id,c.revision,c.plan_digest,c.spec_digest,c.tasks_digest,c.stage,c.status,c.system_design_required FROM workflow_board_cards c WHERE c.project_id=?1 AND c.archived_at IS NULL AND (c.system_design_required=1 OR EXISTS(SELECT 1 FROM product_card_capabilities l WHERE l.project_id=c.project_id AND l.card_id=c.card_id)) ORDER BY c.card_id LIMIT 129").map_err(sql)?;
    let rows = stmt
        .query_map([project], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, u64>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, bool>(7)?,
            ))
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    if rows.len() > 128 {
        return Err(blocked(
            "Decision impact exceeds the bounded consumer scope",
        ));
    }
    let mut work = vec![];
    let mut basis = vec![];
    for row in rows {
        let approvals:Vec<ApprovalBasis>=conn.prepare_cached("SELECT id,status,plan_digest,tasks_digest,revision FROM workflow_board_approvals WHERE card_id=?1 AND gate IN('spec','plan','delivery') AND status='valid' ORDER BY id LIMIT 65").map_err(sql)?.query_map([&row.0],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).map_err(sql)?.collect::<rusqlite::Result<_>>().map_err(sql)?;
        let runs:Vec<(String,String)>=conn.prepare_cached("SELECT id,status FROM workflow_board_stage_runs WHERE card_id=?1 AND status IN('pending','running') ORDER BY id LIMIT 65").map_err(sql)?.query_map([&row.0],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql)?.collect::<rusqlite::Result<_>>().map_err(sql)?;
        if approvals.len() > 64 || runs.len() > 64 {
            return Err(blocked("Decision impact authority exceeds its bound"));
        }
        work.push(Work {
            card_id: row.0.clone(),
            revision: row.1,
            plan_digest: row.2.clone(),
            approval_ids: approvals
                .iter()
                .filter(|a| a.1 == "valid")
                .map(|a| a.0.clone())
                .collect(),
        });
        let links:Vec<(String,String)>=conn.prepare_cached("SELECT capability_id,capability_digest FROM product_card_capabilities WHERE project_id=?1 AND card_id=?2 ORDER BY capability_id LIMIT 129").map_err(sql)?.query_map(params![project,row.0],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql)?.collect::<rusqlite::Result<_>>().map_err(sql)?;
        if links.len() > 128 {
            return Err(blocked(
                "Decision impact capability links exceed their bound",
            ));
        }
        basis.push((row, approvals, runs, links));
    }
    let design = crate::product_design_repo::get_current_accepted_design_identity(conn, project)
        .map_err(|_| blocked("Current Design impact identity is unavailable"))?;
    let release:Option<(String,String)>=conn.query_row("SELECT c.candidate_id,c.digest FROM product_release_state s JOIN product_release_candidates c ON c.project_id=s.project_id AND c.candidate_id=s.current_candidate_id WHERE s.project_id=?1",[project],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    Ok((work, hash(&(basis, design, release))?))
}

pub fn requires_review(
    conn: &Connection,
    project: &str,
    card: &str,
    decision: &str,
) -> Result<bool> {
    let referenced:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM product_target_state s JOIN product_requirement_decision_bindings b ON b.project_id=s.project_id AND b.baseline_id=s.accepted_baseline_id JOIN workflow_board_decisions d ON d.card_id=?2 AND d.decision_id=?3, json_each(b.bindings_json) j WHERE s.project_id=?1 AND d.status IN('accepted','resolved') AND length(trim(d.answer))>0 AND json_extract(j.value,'$.cardId')=?2 AND json_extract(j.value,'$.decisionId')=?3 AND json_extract(j.value,'$.status') IN('accepted','resolved') AND json_extract(j.value,'$.nativeCommitment')=1)",params![project,card,decision],|r|r.get(0)).map_err(sql)?;
    if !referenced {
        return Ok(false);
    }
    conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cards c WHERE c.project_id=?1 AND c.archived_at IS NULL AND (c.system_design_required=1 OR EXISTS(SELECT 1 FROM product_card_capabilities l WHERE l.project_id=c.project_id AND l.card_id=c.card_id)))",[project],|r|r.get(0)).map_err(sql)
}

pub fn preview(conn: &Connection, input: &PreviewInput) -> Result<Subject> {
    for id in [&input.project_id, &input.card_id, &input.decision_id] {
        text(id, 128)?;
    }
    text(&input.proposed_answer, 65536)?;
    text(&input.reason, 4096)?;
    let revision:u64=conn.query_row("SELECT revision FROM workflow_board_cards WHERE project_id=?1 AND card_id=?2 AND archived_at IS NULL AND stage IN('spec','plan','execute','ship') AND status NOT IN('completed','shipped')",params![input.project_id,input.card_id],|r|r.get(0)).optional().map_err(sql)?.ok_or_else(|| blocked("Exact active decision card is unavailable"))?;
    let (baseline, digest, answer, binding) = super::product_decision_dependencies::revision_basis(
        conn,
        &input.project_id,
        &input.card_id,
        &input.decision_id,
    )?
    .ok_or_else(|| {
        blocked("No current locally accepted Product decision basis requires revision")
    })?;
    if answer == input.proposed_answer {
        return Err(blocked("The proposed answer is already accepted"));
    }
    let (affected_work, impact_digest) = consumers(conn, &input.project_id)?;
    if affected_work.is_empty() {
        return Err(blocked(
            "No current Product-governed work requires impact review",
        ));
    }
    let mut subject = Subject {
        schema_version: 1,
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        decision_id: input.decision_id.clone(),
        expected_revision: revision,
        accepted_baseline_id: baseline,
        accepted_baseline_digest: digest,
        previous_answer: answer,
        proposed_answer: input.proposed_answer.clone(),
        reason: input.reason.clone(),
        source_binding_digest: binding,
        affected_work,
        impact_digest,
        proposal_digest: String::new(),
    };
    subject.proposal_digest = hash(&subject)?;
    if encode(&subject)?.len() > 240 * 1024 {
        return Err(blocked("Decision impact proposal exceeds its bound"));
    }
    Ok(subject)
}

fn require_subject(conn: &Connection, subject: &Subject) -> Result<()> {
    let current = preview(
        conn,
        &PreviewInput {
            project_id: subject.project_id.clone(),
            card_id: subject.card_id.clone(),
            decision_id: subject.decision_id.clone(),
            proposed_answer: subject.proposed_answer.clone(),
            reason: subject.reason.clone(),
        },
    )?;
    if &current != subject {
        return Err(blocked(
            "Decision revision subject changed. Inspect the current choice and affected work again.",
        ));
    }
    Ok(())
}

pub fn history(conn: &Connection, input: &HistoryInput) -> Result<History> {
    for id in [&input.project_id, &input.card_id, &input.decision_id] {
        text(id, 128)?;
    }
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM workflow_board_cards WHERE project_id=?1 AND card_id=?2)",
            params![input.project_id, input.card_id],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if !exists {
        return Err(blocked(
            "Decision history project/card scope does not match",
        ));
    }
    let rows:Vec<String>=conn.prepare_cached("SELECT coalesce(s.receipt_json,p.receipt_json) FROM workflow_board_decision_revision_proposals p LEFT JOIN workflow_board_decision_revision_settlements s ON s.project_id=p.project_id AND s.proposal_id=p.proposal_id WHERE p.project_id=?1 AND p.card_id=?2 AND p.decision_id=?3 ORDER BY p.rowid DESC LIMIT 21").map_err(sql)?.query_map(params![input.project_id,input.card_id,input.decision_id],|r|r.get(0)).map_err(sql)?.collect::<rusqlite::Result<_>>().map_err(sql)?;
    Ok(History {
        truncated: rows.len() > 20,
        receipts: rows
            .iter()
            .take(20)
            .map(|r| decode(r))
            .collect::<Result<_>>()?,
        requires_impact_review: requires_review(
            conn,
            &input.project_id,
            &input.card_id,
            &input.decision_id,
        )?,
    })
}

pub(super) struct Permit {
    card: String,
    decision: String,
    answer: String,
}
impl Permit {
    pub(super) fn matches(&self, card: &str, decision: &str, answer: Option<&str>) -> bool {
        self.card == card && self.decision == decision && answer == Some(self.answer.as_str())
    }
}
