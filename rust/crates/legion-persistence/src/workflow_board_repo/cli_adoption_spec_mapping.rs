use super::{
    WorkflowBoardRepoError as Error, WriteTx,
    cli_adoption_receipts::{self as drafts, Phase, Receipt, RecordInput},
    decision_delegation::DecisionPrincipal,
};
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft, WorkflowBoardCliSourceObligationKind,
    WorkflowBoardCliSpecObligations,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[path = "cli_adoption_spec_equivalence.rs"]
mod equivalence;
#[path = "cli_adoption_spec_plan_deferral.rs"]
mod plan_deferral;
type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone)]
pub struct ConfirmSpecMappingInput {
    pub receipt_id: String,
    pub card_id: String,
    pub expected_revision: i64,
    pub expected_spec_digest: String,
    pub expected_manifest_digest: String,
    pub predecessor_receipt_id: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_revision: Option<legion_contracts::workflow_board::WorkflowBoardCliSourceRevisionRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assurance_binding_digest: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    comparison_selections:
        Vec<legion_contracts::workflow_board::WorkflowBoardCliComparisonSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decision_mapping_subject:
        Option<super::cli_adoption_decision_mapping::CliDecisionMappingSubject>,
    schema_version: String,
    manifest_digest: String,
    plan_manifest_digest: Option<String>,
    spec_json_digest: String,
    rows: Vec<EquivalentRow>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EquivalentRow {
    kind: WorkflowBoardCliSourceObligationKind,
    key: String,
    source_digest: String,
    verdict: Verdict,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Verdict {
    Equivalent,
    DeferredToPlan,
    NativeReviewedTitleTransition,
}
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn sql(source: rusqlite::Error) -> Error {
    Error::Sqlite {
        operation: "confirmed_cli_spec_mapping",
        source,
    }
}
fn value(value: &impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|source| Error::Json {
        operation: "confirmed_cli_spec_mapping",
        source,
    })
}
fn hash(value: &impl Serialize) -> Result<String> {
    let json = serde_json::to_vec(value).map_err(|source| Error::Json {
        operation: "confirmed_cli_spec_mapping",
        source,
    })?;
    Ok(super::invalidation_digests::compute_prefixed_sha256(&json))
}
pub(super) fn adoption(
    conn: &Connection,
    card: &str,
) -> Result<Option<WorkflowBoardCliAdoptionDraft>> {
    let Some(import) = super::get_cli_import_by_card(conn, card)? else {
        return Ok(None);
    };
    let provenance: Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("CLI provenance is malformed"))?;
    if !provenance.is_object() {
        return Err(blocked("CLI provenance is malformed"));
    }
    let Some(raw) = provenance.get("adoption") else {
        return Ok(None);
    };
    let draft: WorkflowBoardCliAdoptionDraft =
        serde_json::from_value(raw.clone()).map_err(|_| blocked("CLI adoption is malformed"))?;
    if draft.source_digest != import.source_digest
        || draft.preparation_source.spec_id != import.source_cli_spec_id
    {
        return Err(blocked("CLI adoption source is stale"));
    }
    Ok(Some(draft))
}
pub(super) fn manifest(
    draft: &WorkflowBoardCliAdoptionDraft,
) -> Result<&WorkflowBoardCliSpecObligations> {
    let manifest = draft
        .spec_obligations
        .as_ref()
        .ok_or_else(|| blocked("Exact Spec source obligations are unavailable"))?;
    let mut unsigned = manifest.clone();
    unsigned.digest.clear();
    if manifest.digest != hash(&unsigned)?
        || manifest.source_digest != draft.source_digest
        || manifest.proposal_digest != draft.preparation_proposal_digest
        || manifest.spec_id != draft.preparation_source.spec_id
        || manifest.unavailable_count != 0
        || manifest.selected_spec.is_none()
        || manifest.obligations.is_empty()
        || manifest.obligations.len() > 256
        || serde_json::to_vec(manifest)
            .map_err(|_| blocked("Spec manifest cannot be encoded"))?
            .len()
            > 256 * 1024
    {
        return Err(blocked(
            "Spec obligations are incomplete, stale or malformed",
        ));
    }
    let mut keys = std::collections::BTreeSet::new();
    for row in &manifest.obligations {
        let payload = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("A Spec source obligation is unavailable"))?;
        if row.digest != hash(payload)?
            || serde_json::to_vec(payload)
                .map_err(|_| blocked("Spec obligation cannot be encoded"))?
                .len()
                > 16 * 1024
            || !keys.insert(&row.key)
            || !row.source_refs.iter().any(|r| {
                r.path == draft.preparation_source.path
                    && r.digest == draft.preparation_source.digest
            })
        {
            return Err(blocked("Spec obligation identity or payload is malformed"));
        }
    }
    Ok(manifest)
}

pub fn component_assurance_provenance(
    conn: &Connection,
    card: &str,
) -> Result<(
    WorkflowBoardCliAdoptionDraft,
    legion_contracts::workflow_board::WorkflowBoardCliSourceInputManifest,
    String,
)> {
    let draft = adoption(conn, card)?.ok_or_else(|| blocked("No CLI assurance adoption draft"))?;
    let digest = manifest(&draft)?.digest.clone();
    let import = super::get_cli_import_by_card(conn, card)?
        .ok_or_else(|| blocked("CLI assurance import is missing"))?;
    let provenance: Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("CLI provenance is malformed"))?;
    let capture = serde_json::from_value(
        provenance
            .get("sourceInputManifest")
            .cloned()
            .ok_or_else(|| blocked("CLI source capture is missing"))?,
    )
    .map_err(|_| blocked("CLI source capture is malformed"))?;
    Ok((draft, capture, digest))
}
fn evidence(
    conn: &Connection,
    card: &str,
    draft: &WorkflowBoardCliAdoptionDraft,
) -> Result<Evidence> {
    let assurance_binding_digest =
        super::cli_adoption_assurance::require_supported(conn, card, draft)?;
    let manifest = manifest(draft)?;
    let card = super::cards::load_card_row(conn, card)?;
    equivalence::validate(conn, &card, draft, manifest)?;
    let plan_manifest_digest = manifest
        .obligations
        .iter()
        .filter(|row| plan_deferral::recognized(row))
        .map(|row| plan_deferral::validate(draft, row))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .next();
    let source_revision = super::cli_source_revision::current_ref(conn, &card.card_id)?;
    Ok(Evidence {
        source_revision: source_revision.clone(),
        assurance_binding_digest,
        comparison_selections: super::cli_adoption_comparison_mapping::require_current(
            conn,
            &card.card_id,
        )?,
        decision_mapping_subject: super::cli_adoption_decision_mapping::require_current(
            conn,
            &card.card_id,
            manifest,
        )?,
        schema_version: "legioncode-cli-spec-equivalence/v1".into(),
        manifest_digest: manifest.digest.clone(),
        plan_manifest_digest,
        spec_json_digest: super::invalidation_digests::compute_prefixed_sha256(
            card.spec_json.as_bytes(),
        ),
        rows: manifest
            .obligations
            .iter()
            .map(|r| EquivalentRow {
                kind: r.kind,
                key: r.key.clone(),
                source_digest: r.digest.clone(),
                verdict: if r.key == "selectedSpec/title" && source_revision.is_some() {
                    Verdict::NativeReviewedTitleTransition
                } else if plan_deferral::recognized(r) {
                    Verdict::DeferredToPlan
                } else {
                    Verdict::Equivalent
                },
            })
            .collect(),
    })
}

pub fn assess_proposal(
    title: &str,
    brief: &str,
    spec: &Value,
    draft: &WorkflowBoardCliAdoptionDraft,
) -> Result<()> {
    let manifest = manifest(draft)?;
    super::cli_adoption_decision_mapping::assess_source(draft)?;
    equivalence::validate_proposal(title, brief, spec, draft, manifest)
}

pub fn validate_current_subject(conn: &Connection, card: &str) -> Result<()> {
    let draft = adoption(conn, card)?.ok_or_else(|| blocked("No CLI Spec adoption draft"))?;
    evidence(conn, card, &draft).map(|_| ())
}

pub fn confirm(
    conn: &Connection,
    input: &ConfirmSpecMappingInput,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<Receipt> {
    let tx = WriteTx::begin(conn)?;
    let draft = adoption(conn, &input.card_id)?
        .ok_or_else(|| blocked("Spec mapping confirmation requires an adopted draft"))?;
    let evidence = evidence(conn, &input.card_id, &draft)?;
    if evidence.manifest_digest != input.expected_manifest_digest {
        return Err(blocked("Spec source manifest changed before confirmation"));
    }
    let command = RecordInput {
        receipt_id: input.receipt_id.clone(),
        card_id: input.card_id.clone(),
        expected_revision: input.expected_revision,
        phase: Phase::Spec,
        source_digest: draft.source_digest,
        proposal_digest: draft.preparation_proposal_digest,
        subject_digest: input.expected_spec_digest.clone(),
        predecessor_receipt_id: input.predecessor_receipt_id.clone(),
        spec_receipt_id: None,
        mapping_evidence: value(&evidence)?,
    };
    if let Some(receipt) = drafts::replay_confirmed(conn, &command, actor, now)? {
        return Ok(receipt);
    }
    let receipt = drafts::record(conn, &command, actor, now)?;
    conn.execute("INSERT INTO workflow_board_cli_spec_mapping_confirmations(receipt_id,receipt_digest,manifest_digest) VALUES(?1,?2,?3)",params![receipt.input.receipt_id,receipt.digest,evidence.manifest_digest]).map_err(sql)?;
    conn.execute(
        "UPDATE workflow_board_cards SET updated_at=?2 WHERE card_id=?1",
        params![input.card_id, receipt.recorded_at],
    )
    .map_err(sql)?;
    tx.commit()?;
    Ok(receipt)
}
pub fn require_current(conn: &Connection, card: &str) -> Result<Option<Receipt>> {
    let Some(draft) = adoption(conn, card)? else {
        return Ok(None);
    };
    let receipt = drafts::require_current(conn, card, Phase::Spec)?;
    let evidence = evidence(conn, card, &draft)?;
    require_confirmed(conn, &receipt, &evidence)?;
    Ok(Some(receipt))
}
fn require_confirmed(conn: &Connection, receipt: &Receipt, evidence: &Evidence) -> Result<()> {
    let confirmed:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_cli_spec_mapping_confirmations WHERE receipt_id=?1 AND receipt_digest=?2 AND manifest_digest=?3)",params![receipt.input.receipt_id,receipt.digest,evidence.manifest_digest],|r|r.get(0)).map_err(sql)?;
    if !confirmed || receipt.input.mapping_evidence != value(&evidence)? {
        return Err(blocked(
            "A current confirmed equivalent Spec mapping is required",
        ));
    }
    Ok(())
}

pub fn require_approved(conn: &Connection, card_id: &str) -> Result<Option<Receipt>> {
    let Some(draft) = adoption(conn, card_id)? else {
        return Ok(None);
    };
    let card = super::cards::load_card_row(conn, card_id)?;
    let approval:Option<(i64,String)>=conn.query_row("SELECT revision,metadata_json FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid' AND spec_digest=?2 AND artifact_digest=?2 ORDER BY revision DESC LIMIT 1",params![card_id,card.spec_digest],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(sql)?;
    let (revision, metadata) = approval.ok_or_else(|| {
        blocked("A current Spec approval bound to an exact CLI mapping is required")
    })?;
    let metadata: Value = serde_json::from_str(&metadata)
        .map_err(|_| blocked("Spec approval mapping metadata is malformed"))?;
    let binding = metadata
        .get("cliSpecMapping")
        .ok_or_else(|| blocked("Spec approval has no confirmed CLI mapping subject"))?;
    let id = binding["receiptId"]
        .as_str()
        .ok_or_else(|| blocked("Spec approval mapping identity is malformed"))?;
    let receipt = drafts::get(conn, id)?
        .ok_or_else(|| blocked("Spec approval mapping receipt is unavailable"))?;
    let evidence = evidence(conn, card_id, &draft)?;
    if card.archived_at.is_some()
        || receipt.input.card_id != card_id
        || receipt.input.phase != Phase::Spec
        || receipt.input.expected_revision.checked_add(1) != Some(revision)
        || Some(receipt.input.subject_digest.as_str()) != card.spec_digest.as_deref()
        || receipt.input.source_digest != draft.source_digest
        || receipt.input.proposal_digest != draft.preparation_proposal_digest
        || binding["receiptDigest"] != receipt.digest
        || binding["manifestDigest"] != evidence.manifest_digest
        || binding["pendingPlanManifestDigest"] != value(&evidence.plan_manifest_digest)?
    {
        return Err(blocked("Spec approval mapping subject is stale or foreign"));
    }
    require_confirmed(conn, &receipt, &evidence)?;
    Ok(Some(receipt))
}

pub(crate) fn bind_approval(conn: &Connection, card: &str, approval: &str) -> Result<()> {
    if let Some(receipt) = require_current(conn, card)? {
        let affected=conn.execute("UPDATE workflow_board_approvals SET metadata_json=json_set(metadata_json,'$.cliSpecMapping',json(?2)) WHERE id=?1 AND card_id=?3 AND gate='spec'",params![approval,serde_json::to_string(&serde_json::json!({"receiptId":receipt.input.receipt_id,"receiptDigest":receipt.digest,"manifestDigest":receipt.input.mapping_evidence["manifestDigest"],"pendingPlanManifestDigest":receipt.input.mapping_evidence["planManifestDigest"]})).map_err(|_|blocked("Spec mapping approval binding cannot be encoded"))?,card]).map_err(sql)?;
        if affected != 1 {
            return Err(blocked("Spec mapping approval binding is unavailable"));
        }
    }
    Ok(())
}
