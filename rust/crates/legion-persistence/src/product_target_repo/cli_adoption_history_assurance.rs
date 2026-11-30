use super::{Kind, Result, invalid};
use legion_contracts::workflow_board::{
    WorkflowBoardComponentAssuranceRunSubject as RunSubject,
    WorkflowBoardComponentAssuranceSourceSubject as SourceSubject,
    WorkflowBoardComponentAssuranceVerdict as Verdict,
};
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoricalSet {
    set_digest: String,
    command_id: String,
    subjects: Vec<SourceSubject>,
    card_revision: u64,
    members: Vec<HistoricalMember>,
    recorded_by: String,
    recorded_at: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoricalMember {
    ordinal: usize,
    binding_digest: String,
    criterion_id: String,
    validator_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HistoricalSubject {
    binding_digest: String,
    command_id: String,
    subject: SourceSubject,
    card_revision: u64,
    recorded_by: String,
    recorded_at: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    #[serde(default)]
    knowledge_inputs: Vec<legion_contracts::workflow_board::WholeFileKnowledgeObservation>,
    claim_id: String,
    command_id: String,
    binding_digest: String,
    subject: RunSubject,
    phase: String,
    result: Verdict,
    evidence_digest: Option<String>,
    recorded_by: String,
    claimed_at: String,
    settled_at: String,
}
pub(super) fn validate(kind: Kind, raw: &str) -> Result<()> {
    match kind {
        Kind::ComponentAssuranceSet => validate_set(raw)?,
        Kind::ComponentAssuranceBinding => {
            let row: HistoricalSubject = serde_json::from_str(raw)?;
            if !super::digest(&row.binding_digest)
                || !super::text(&row.command_id)
                || !super::text(&row.recorded_by)
                || !super::text(&row.recorded_at)
                || row.card_revision == 0
                || row.subject.criterion_id.is_empty()
            {
                return Err(invalid("Invalid passive assurance binding"));
            }
        }
        Kind::ComponentAssuranceReceipt => {
            let row: Receipt = serde_json::from_str(raw)?;
            legion_contracts::workflow_board::validate_whole_file_knowledge_observations(
                &row.knowledge_inputs,
            )
            .map_err(|_| invalid("Invalid passive whole-file knowledge provenance"))?;
            if !super::text(&row.claim_id)
                || !super::text(&row.command_id)
                || !super::digest(&row.binding_digest)
                || row.phase != "settled"
                || !super::text(&row.recorded_by)
                || !super::text(&row.claimed_at)
                || !super::text(&row.settled_at)
                || row.subject.binding_digest != row.binding_digest
                || (row.result != Verdict::Unavailable
                    && row
                        .evidence_digest
                        .as_deref()
                        .is_none_or(|v| !super::digest(v)))
            {
                return Err(invalid("Invalid passive assurance settlement"));
            }
        }
        _ => {}
    }
    Ok(())
}
fn validate_set(raw: &str) -> Result<()> {
    let row: HistoricalSet = serde_json::from_str(raw)?;
    if !super::digest(&row.set_digest)
        || !super::text(&row.command_id)
        || !super::text(&row.recorded_by)
        || !super::text(&row.recorded_at)
        || row.card_revision == 0
        || !(2..=16).contains(&row.members.len())
        || row.members.len() != row.subjects.len()
    {
        return Err(invalid("Invalid passive ordered Assurance set"));
    }
    let mut criteria = std::collections::BTreeSet::new();
    let mut validators = std::collections::BTreeSet::new();
    let mut bindings = std::collections::BTreeSet::new();
    for (ordinal, (member, subject)) in row.members.iter().zip(&row.subjects).enumerate() {
        if member.ordinal != ordinal
            || member.criterion_id != subject.criterion_id
            || member.validator_id != subject.validator_id
            || !super::digest(&member.binding_digest)
            || !criteria.insert(&member.criterion_id)
            || !validators.insert(&member.validator_id)
            || !bindings.insert(&member.binding_digest)
            || !super::text(&subject.criterion_id)
            || !super::text(&subject.validator_id)
            || subject.source_digest != row.subjects[0].source_digest
            || subject.assurance_manifest_digest != row.subjects[0].assurance_manifest_digest
            || subject.source_plan_sha256 != row.subjects[0].source_plan_sha256
        {
            return Err(invalid("Passive Assurance set order or identity differs"));
        }
    }
    Ok(())
}
