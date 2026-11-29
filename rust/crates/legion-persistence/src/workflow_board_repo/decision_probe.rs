use super::{
    WorkflowBoardRepoError as Error,
    decision_delegation::{DecisionPrincipal, require_human},
};
use legion_contracts::{
    permissions::EnvironmentScope,
    workflow_board::{
        WorkflowBoardDecisionInvestigationProbeState as State,
        WorkflowBoardGetDecisionInvestigationProbeStateInput as StateInput,
        WorkflowBoardRunDecisionInvestigationProbeInput as Input, WorkflowDecisionFollowupKind,
        WorkflowDecisionFollowupRecord, WorkflowDecisionInvestigationProbeReceipt as Receipt,
        WorkflowDecisionInvestigationProbeView as View, WorkflowDecisionProbeBasisState as Basis,
        WorkflowDecisionProbeInvestigation as Investigation,
        WorkflowDecisionProbeSourceFreshness as Freshness,
        WorkflowDecisionProbeStaleReason as Stale,
    },
};
use rusqlite::{Connection, OptionalExtension as _};
use serde::Serialize;
#[path = "decision_probe_write.rs"]
mod write;
pub use write::{CommitContext, commit};
type SubjectRow = (
    i64,
    Option<String>,
    String,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
);
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "decision_investigation_probe",
        source,
    }
}
fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|source| Error::Json {
        operation: "decision_probe_json",
        source,
    })
}
pub fn hash(value: &impl Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        json(value)?.as_bytes(),
    ))
}
pub struct Subject {
    pub revision: u64,
    pub spec_digest: Option<String>,
    pub root_binding: String,
    pub investigation: Option<Investigation>,
    pub investigation_digest: Option<String>,
    pub decision_status: String,
    pub stage: String,
    pub status: String,
    pub archived: Option<String>,
}
pub fn subject(conn: &Connection, project: &str, card: &str, decision: &str) -> Result<Subject> {
    if decision.trim().is_empty() || decision.len() > 128 {
        return Err(blocked("Bounded exact decision ID required"));
    }
    let row:Option<SubjectRow>=conn.query_row("SELECT c.revision,c.spec_digest,p.workspace_root,d.followup_json,d.status,c.stage,c.status,c.archived_at FROM workflow_board_cards c JOIN projection_projects p ON p.project_id=c.project_id JOIN workflow_board_decisions d ON d.card_id=c.card_id AND d.decision_id=?3 WHERE c.card_id=?1 AND c.project_id=?2 AND p.deleted_at IS NULL AND p.archived_at IS NULL",rusqlite::params![card,project,decision],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?))).optional().map_err(sql)?;
    let (revision, spec_digest, root, raw, decision_status, stage, status, archived) = row
        .ok_or_else(|| {
            blocked("Exact active investigation project/card/decision is unavailable")
        })?;
    let followup: Option<WorkflowDecisionFollowupRecord> = raw
        .map(|raw| {
            serde_json::from_str(&raw).map_err(|_| blocked("Stored investigation is malformed"))
        })
        .transpose()?;
    if let Some(followup) = &followup {
        legion_contracts::workflow_board::validate_decision_followup(&followup.content)
            .map_err(Error::InvalidInput)?;
    }
    let investigation = followup
        .filter(|f| f.content.kind == WorkflowDecisionFollowupKind::Investigation)
        .and_then(|f| f.content.investigation)
        .map(|i| Investigation {
            question: i.question,
            method: i.method,
            expected_observation: i.expected_observation,
            decision_criterion: i.decision_criterion,
        });
    let investigation_digest = investigation.as_ref().map(hash).transpose()?;
    Ok(Subject {
        revision: u64::try_from(revision).map_err(|_| blocked("Invalid investigation revision"))?,
        spec_digest,
        root_binding: hash(&root)?,
        investigation,
        investigation_digest,
        decision_status,
        stage,
        status,
        archived,
    })
}
pub fn require_authority(conn: &Connection, actor: DecisionPrincipal<'_>, now: &str) -> Result<()> {
    require_human(conn, actor, now)?;
    let millis = crate::ownership::parse_iso8601_utc_millis(now)
        .ok_or_else(|| blocked("Invalid probe timestamp"))?;
    for scope in [
        EnvironmentScope::OrchestrationOperate,
        EnvironmentScope::FilesystemRead,
    ] {
        if !crate::auth_records::active_human_session_grants(
            conn,
            actor.subject,
            actor.session,
            scope,
            millis,
        )
        .map_err(|_| blocked("Probe scope cannot be verified"))?
        {
            return Err(blocked(
                "Investigation probe requires current operate and filesystem read grants",
            ));
        }
    }
    Ok(())
}
pub fn preflight(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Subject> {
    require_authority(conn, actor, now)?;
    if input.command_id.trim() != input.command_id
        || input.command_id.is_empty()
        || input.command_id.len() > 128
        || input.decision_id.trim().is_empty()
        || input.decision_id.len() > 128
    {
        return Err(blocked(
            "Probe requires bounded exact command and decision IDs",
        ));
    }
    let current = subject(
        conn,
        input.project_id.as_str(),
        input.card_id.as_str(),
        &input.decision_id,
    )?;
    if current.revision != input.expected_revision {
        return Err(Error::RevisionConflict {
            card_id: input.card_id.to_string(),
            expected_revision: i64::try_from(input.expected_revision).unwrap_or(i64::MAX),
            actual_revision: i64::try_from(current.revision).unwrap_or(i64::MAX),
        });
    }
    if current.stage != "spec"
        || !matches!(current.status.as_str(), "active" | "blocked")
        || current.archived.is_some()
    {
        return Err(blocked(
            "A new investigation probe requires an active or blocked Spec card",
        ));
    }
    if current.investigation_digest.as_deref() != Some(input.expected_investigation_digest.as_str())
    {
        return Err(Error::RevisionConflict {
            card_id: input.card_id.to_string(),
            expected_revision: i64::try_from(input.expected_revision).unwrap_or(i64::MAX),
            actual_revision: i64::try_from(current.revision).unwrap_or(i64::MAX),
        });
    }
    if current.decision_status != "unresolved"
        || current.investigation.is_none()
        || current.investigation_digest.as_deref()
            != Some(input.expected_investigation_digest.as_str())
    {
        return Err(blocked(
            "Probe requires the exact pending investigation basis",
        ));
    }
    Ok(current)
}
fn read(raw: &str) -> Result<Receipt> {
    if raw.len() > 65536 {
        return Err(blocked("Probe receipt exceeds bounds"));
    }
    let receipt: Receipt =
        serde_json::from_str(raw).map_err(|_| blocked("Probe receipt is malformed"))?;
    let mut unsigned = receipt.clone();
    unsigned.receipt_digest.clear();
    if receipt.schema_version != 1
        || receipt.receipt_digest != hash(&unsigned)?
        || receipt.input.expected_investigation_digest != hash(&receipt.investigation)?
        || receipt.revision
            != receipt
                .input
                .expected_revision
                .checked_add(1)
                .ok_or_else(|| blocked("Probe revision overflow"))?
        || receipt.assessment.revision != receipt.input.expected_revision
        || receipt.assessment.card_id != receipt.input.card_id
        || receipt.assessment.project_id != receipt.input.project_id
        || receipt.assessment.sources.is_empty()
        || receipt.assessment.sources.len() > 6
    {
        return Err(blocked("Probe receipt commitment differs"));
    }
    Ok(receipt)
}
fn view(receipt: Receipt, root: &str, current: &Subject) -> View {
    let mut reasons = vec![];
    if current.revision != receipt.revision {
        reasons.push(Stale::CardRevisionChanged);
    }
    if current.investigation_digest.as_deref()
        != Some(receipt.input.expected_investigation_digest.as_str())
    {
        reasons.push(Stale::InvestigationChanged);
    }
    if current.spec_digest != receipt.assessment.spec_digest {
        reasons.push(Stale::SpecChanged);
    }
    if current.root_binding != root {
        reasons.push(Stale::ProjectRootChanged);
    }
    if current.decision_status != "unresolved" {
        reasons.push(Stale::DecisionResolved);
    }
    let basis_state = if current.investigation.is_none() {
        Basis::UnavailableSubject
    } else if reasons.is_empty() {
        Basis::SameSubject
    } else {
        Basis::StaleSubject
    };
    View {
        receipt,
        source_freshness: Freshness::NotReassessed,
        basis_state,
        stale_reasons: reasons,
    }
}
pub fn replay(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Option<View>> {
    require_authority(conn, actor, now)?;
    let stored:Option<(String,String,String,String,String)>=conn.query_row("SELECT card_id,decision_id,actor_session,request_digest,root_binding||char(10)||receipt_json FROM workflow_board_decision_probe_receipts WHERE project_id=?1 AND command_id=?2",rusqlite::params![input.project_id.as_str(),input.command_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(sql)?;
    let Some((card, decision, session, request, combined)) = stored else {
        return Ok(None);
    };
    let (root, raw) = combined
        .split_once('\n')
        .ok_or_else(|| blocked("Probe custody is malformed"))?;
    let receipt = read(raw)?;
    if card != input.card_id.as_str()
        || decision != input.decision_id
        || session != actor.session
        || receipt.measured_by != actor.subject
        || receipt.input != *input
        || request != hash(input)?
    {
        return Err(blocked(
            "Probe action ID is already owned by another exact request/actor/session",
        ));
    }
    let current = subject(conn, input.project_id.as_str(), &card, &decision)?;
    Ok(Some(view(receipt, root, &current)))
}
pub fn state(conn: &Connection, input: &StateInput) -> Result<State> {
    let current = subject(
        conn,
        input.project_id.as_str(),
        input.card_id.as_str(),
        &input.decision_id,
    )?;
    let mut query=conn.prepare("SELECT root_binding,receipt_json FROM workflow_board_decision_probe_receipts WHERE project_id=?1 AND card_id=?2 AND decision_id=?3 ORDER BY rowid DESC LIMIT 21").map_err(sql)?;
    let rows = query
        .query_map(
            rusqlite::params![
                input.project_id.as_str(),
                input.card_id.as_str(),
                input.decision_id
            ],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql)?;
    let truncated = rows.len() > 20;
    let receipts = rows
        .into_iter()
        .take(20)
        .map(|(root, raw)| {
            let receipt = read(&raw)?;
            if receipt.input.project_id != input.project_id
                || receipt.input.card_id != input.card_id
                || receipt.input.decision_id != input.decision_id
            {
                return Err(blocked("Probe history identity differs"));
            }
            Ok(view(receipt, &root, &current))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(State {
        project_id: input.project_id.clone(),
        card_id: input.card_id.clone(),
        decision_id: input.decision_id.clone(),
        revision: current.revision,
        current_investigation_digest: current.investigation_digest,
        receipts,
        truncated,
    })
}
