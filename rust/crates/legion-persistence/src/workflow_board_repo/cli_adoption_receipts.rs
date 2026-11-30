use super::{WorkflowBoardRepoError as Error, WriteTx, decision_delegation::DecisionPrincipal};
use legion_contracts::{
    permissions::EnvironmentScope, workflow_board::WorkflowBoardCliAdoptionDraft,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Spec,
    Plan,
}
impl Phase {
    fn key(self) -> &'static str {
        match self {
            Self::Spec => "spec",
            Self::Plan => "plan",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordInput {
    pub receipt_id: String,
    pub card_id: String,
    pub expected_revision: i64,
    pub phase: Phase,
    pub source_digest: String,
    pub proposal_digest: String,
    pub subject_digest: String,
    pub predecessor_receipt_id: Option<String>,
    pub spec_receipt_id: Option<String>,
    pub mapping_evidence: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Receipt {
    pub schema_version: String,
    pub input: RecordInput,
    pub spec_receipt_digest: Option<String>,
    pub recorded_by: String,
    pub recorded_by_session: String,
    pub recorded_at: String,
    pub digest: String,
}

fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "cli_mapping_draft_receipt",
        source,
    }
}
fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|source| Error::Json {
        operation: "cli_mapping_draft_receipt",
        source,
    })
}
fn hash(value: &str) -> String {
    super::invalidation_digests::compute_prefixed_sha256(value.as_bytes())
}
fn is_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn receipt_digest(receipt: &Receipt) -> Result<String> {
    let mut unsigned = receipt.clone();
    unsigned.digest.clear();
    Ok(hash(&encode(&unsigned)?))
}
fn validate_shape(input: &RecordInput) -> Result<()> {
    if [&input.receipt_id, &input.card_id]
        .iter()
        .any(|id| id.trim() != id.as_str() || id.is_empty() || id.len() > 256)
        || input.expected_revision < 1
        || ![
            &input.source_digest,
            &input.proposal_digest,
            &input.subject_digest,
        ]
        .iter()
        .all(|d| is_digest(d))
        || input
            .mapping_evidence
            .as_object()
            .is_none_or(serde_json::Map::is_empty)
        || encode(&input.mapping_evidence)?.len() > 128 * 1024
        || input
            .predecessor_receipt_id
            .as_deref()
            .is_some_and(|id| id.trim() != id || id.is_empty() || id.len() > 256)
        || input
            .spec_receipt_id
            .as_deref()
            .is_some_and(|id| id.trim() != id || id.is_empty() || id.len() > 256)
    {
        return Err(blocked(
            "CLI mapping draft subject or evidence is malformed",
        ));
    }
    Ok(())
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<Receipt>> {
    let row:Option<(String,String,String)>=conn.query_row("SELECT card_id,phase,record_json FROM workflow_board_cli_mapping_receipts WHERE receipt_id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(sql)?;
    let Some((card, phase, json)) = row else {
        return Ok(None);
    };
    let receipt: Receipt = serde_json::from_str(&json)
        .map_err(|_| blocked("Persisted CLI mapping draft is malformed"))?;
    validate_shape(&receipt.input)?;
    if receipt.schema_version != "legioncode-cli-mapping-draft/v1"
        || receipt.input.receipt_id != id
        || receipt.input.card_id != card
        || receipt.input.phase.key() != phase
        || receipt.recorded_by.trim().is_empty()
        || receipt.recorded_by_session.trim().is_empty()
        || crate::ownership::parse_iso8601_utc_millis(&receipt.recorded_at).is_none()
        || receipt.digest != receipt_digest(&receipt)?
        || (receipt.input.phase == Phase::Spec
            && (receipt.input.spec_receipt_id.is_some() || receipt.spec_receipt_digest.is_some()))
        || (receipt.input.phase == Phase::Plan
            && (receipt.input.spec_receipt_id.is_none()
                || !receipt
                    .spec_receipt_digest
                    .as_deref()
                    .is_some_and(is_digest)))
    {
        return Err(blocked("Persisted CLI mapping draft binding is malformed"));
    }
    Ok(Some(receipt))
}
pub fn head(conn: &Connection, card: &str, phase: Phase) -> Result<Option<Receipt>> {
    let id: Option<String> = conn
        .query_row(
            "SELECT receipt_id FROM workflow_board_cli_mapping_heads WHERE card_id=?1 AND phase=?2",
            params![card, phase.key()],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql)?;
    let Some(id) = id else { return Ok(None) };
    let receipt =
        get(conn, &id)?.ok_or_else(|| blocked("CLI mapping head references a missing receipt"))?;
    if receipt.input.card_id != card || receipt.input.phase != phase {
        return Err(blocked(
            "CLI mapping head references a foreign phase or card",
        ));
    }
    Ok(Some(receipt))
}
fn source_current(conn: &Connection, input: &RecordInput) -> Result<()> {
    let import = super::get_cli_import_by_card(conn, &input.card_id)?
        .ok_or_else(|| blocked("CLI mapping requires an adopted source"))?;
    let provenance: Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("CLI adoption provenance is malformed"))?;
    let adoption: WorkflowBoardCliAdoptionDraft = serde_json::from_value(
        provenance
            .get("adoption")
            .cloned()
            .ok_or_else(|| blocked("CLI source has no draft adoption"))?,
    )
    .map_err(|_| blocked("CLI adoption provenance is malformed"))?;
    if import.source_digest != input.source_digest
        || adoption.source_digest != input.source_digest
        || adoption.preparation_proposal_digest != input.proposal_digest
        || adoption.preparation_source.spec_id != import.source_cli_spec_id
        || adoption.preparation_source.schema_version != "legion-cli-workflow-preparation/v1"
        || adoption.preparation_source.assessment_schema_version
            != "legion-cli-workflow-assessment/v1"
        || adoption.preparation_source.path.trim().is_empty()
        || adoption
            .preparation_source
            .input_fingerprint
            .trim()
            .is_empty()
        || adoption.preparation_source.policy_version != 2
        || !is_digest(&adoption.preparation_source.digest)
        || adoption.adopted_by.trim().is_empty()
        || crate::ownership::parse_iso8601_utc_millis(&adoption.adopted_at).is_none()
        || adoption.artifact_identity_rule.trim().is_empty()
        || adoption.blockers.len() > 65
        || adoption.blockers.iter().any(|b| {
            b.field.trim().is_empty() || b.code.trim().is_empty() || b.message.trim().is_empty()
        })
        || adoption.blockers.is_empty()
        || !is_digest(&adoption.authority_digest)
    {
        return Err(blocked("CLI mapping draft source or proposal is stale"));
    }
    Ok(())
}
fn spec_binding(conn: &Connection, input: &RecordInput) -> Result<Option<String>> {
    if input.phase == Phase::Spec {
        if input.spec_receipt_id.is_some() {
            return Err(blocked("Spec mapping cannot bind a Plan subject"));
        }
        return Ok(None);
    }
    let spec = head(conn, &input.card_id, Phase::Spec)?
        .ok_or_else(|| blocked("Plan mapping requires a Spec mapping draft"))?;
    source_current(conn, &spec.input)?;
    let approval_revision = spec
        .input
        .expected_revision
        .checked_add(1)
        .ok_or_else(|| blocked("Spec approval revision overflow"))?;
    let approved:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid' AND revision=?2 AND spec_digest=?3 AND artifact_digest=?3)",params![input.card_id,approval_revision,spec.input.subject_digest],|r|r.get(0)).map_err(sql)?;
    let card = super::cards::load_card_row(conn, &input.card_id)?;
    if input.spec_receipt_id.as_deref() != Some(spec.input.receipt_id.as_str())
        || !approved
        || card.spec_digest.as_deref() != Some(spec.input.subject_digest.as_str())
    {
        return Err(blocked(
            "Plan mapping requires the exact current approved Spec mapping subject",
        ));
    }
    Ok(Some(spec.digest))
}

// Draft integrity only; semantic conformance and approval remain separate gates.
pub fn require_current(conn: &Connection, card: &str, phase: Phase) -> Result<Receipt> {
    let receipt =
        head(conn, card, phase)?.ok_or_else(|| blocked("CLI mapping draft receipt is missing"))?;
    check_subject(conn, &receipt.input)?;
    if spec_binding(conn, &receipt.input)? != receipt.spec_receipt_digest {
        return Err(blocked("CLI mapping cross-phase binding is stale"));
    }
    if let Some(id) = &receipt.input.predecessor_receipt_id {
        let prior = get(conn, id)?.ok_or_else(|| blocked("CLI mapping predecessor is missing"))?;
        if prior.input.card_id != card
            || prior.input.phase != phase
            || prior.input.receipt_id == receipt.input.receipt_id
        {
            return Err(blocked("CLI mapping predecessor is foreign or cyclic"));
        }
    }
    Ok(receipt)
}
fn check_subject(conn: &Connection, input: &RecordInput) -> Result<()> {
    source_current(conn, input)?;
    let card = super::cards::load_card_row(conn, &input.card_id)?;
    let project:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM projection_projects WHERE project_id=?1 AND deleted_at IS NULL)",[&card.project_id],|r|r.get(0)).map_err(sql)?;
    let subject = match input.phase {
        Phase::Spec => card.spec_digest.as_deref(),
        Phase::Plan => card.plan_digest.as_deref(),
    };
    if !project
        || card.archived_at.is_some()
        || !matches!(card.status.as_str(), "active" | "blocked")
        || card.stage != input.phase.key()
        || card.revision != input.expected_revision
        || subject != Some(input.subject_digest.as_str())
    {
        return Err(blocked(
            "CLI mapping draft card revision, phase or native subject is stale",
        ));
    }
    Ok(())
}

fn require_mapping_authority(
    conn: &Connection,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<()> {
    let millis = crate::ownership::parse_iso8601_utc_millis(now)
        .ok_or_else(|| blocked("CLI mapping timestamp is invalid"))?;
    if !crate::auth_records::active_human_session_grants(
        conn,
        actor.subject,
        actor.session,
        EnvironmentScope::OrchestrationOperate,
        millis,
    )
    .map_err(|_| blocked("CLI mapping authority cannot be verified"))?
    {
        return Err(blocked(
            "CLI mapping requires a current authenticated human operate grant",
        ));
    }
    Ok(())
}

pub(super) fn replay_confirmed(
    conn: &Connection,
    input: &RecordInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Option<Receipt>> {
    validate_shape(input)?;
    require_mapping_authority(conn, actor, now)?;
    let Some(receipt) = get(conn, &input.receipt_id)? else {
        return Ok(None);
    };
    check_subject(conn, input)?;
    let current = head(conn, &input.card_id, input.phase)?;
    if receipt.input != *input
        || receipt.recorded_by != actor.subject
        || receipt.recorded_by_session != actor.session
        || current.as_ref().map(|r| r.digest.as_str()) != Some(receipt.digest.as_str())
        || spec_binding(conn, input)? != receipt.spec_receipt_digest
    {
        return Err(blocked(
            "CLI mapping receipt ID conflicts with its exact current confirmed command",
        ));
    }
    let query = match input.phase {
        Phase::Spec => {
            "SELECT EXISTS(SELECT 1 FROM workflow_board_cli_spec_mapping_confirmations WHERE receipt_id=?1 AND receipt_digest=?2 AND manifest_digest=?3)"
        }
        Phase::Plan => {
            "SELECT EXISTS(SELECT 1 FROM workflow_board_cli_plan_mapping_confirmations WHERE receipt_id=?1 AND receipt_digest=?2 AND manifest_digest=?3)"
        }
    };
    let confirmed: bool = conn
        .query_row(
            query,
            params![
                receipt.input.receipt_id,
                receipt.digest,
                input.mapping_evidence["manifestDigest"].as_str()
            ],
            |r| r.get(0),
        )
        .map_err(sql)?;
    if !confirmed {
        return Err(blocked(
            "Generic draft receipt is not a confirmed mapping command",
        ));
    }
    Ok(Some(receipt))
}

pub fn record(
    conn: &Connection,
    input: &RecordInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    validate_shape(input)?;
    require_mapping_authority(conn, actor, now)?;
    check_subject(conn, input)?;
    let prior = head(conn, &input.card_id, input.phase)?;
    if prior.as_ref().map(|r| r.input.receipt_id.as_str())
        != input.predecessor_receipt_id.as_deref()
    {
        return Err(blocked(
            "CLI mapping predecessor does not match the current phase head",
        ));
    }
    let mut receipt = Receipt {
        schema_version: "legioncode-cli-mapping-draft/v1".into(),
        input: input.clone(),
        spec_receipt_digest: spec_binding(conn, input)?,
        recorded_by: actor.subject.into(),
        recorded_by_session: actor.session.into(),
        recorded_at: now.into(),
        digest: String::new(),
    };
    receipt.digest = receipt_digest(&receipt)?;
    conn.execute("INSERT INTO workflow_board_cli_mapping_receipts(receipt_id,card_id,phase,record_json) VALUES(?1,?2,?3,?4)",params![input.receipt_id,input.card_id,input.phase.key(),encode(&receipt)?]).map_err(sql)?;
    conn.execute("INSERT INTO workflow_board_cli_mapping_heads(card_id,phase,receipt_id) VALUES(?1,?2,?3) ON CONFLICT(card_id,phase) DO UPDATE SET receipt_id=excluded.receipt_id",params![input.card_id,input.phase.key(),input.receipt_id]).map_err(sql)?;
    tx.commit()?;
    Ok(receipt)
}
