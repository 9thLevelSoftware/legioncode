use serde::{Deserialize, Serialize};

use crate::ids::WorkflowCardId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowDecisionFollowupKind {
    Uncertain,
    Investigation,
    Deferred,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionInvestigationOutcome {
    pub observation: String,
    pub limitations: String,
    pub evidence_refs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionInvestigation {
    pub question: String,
    pub method: String,
    pub expected_observation: String,
    pub decision_criterion: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<WorkflowDecisionInvestigationOutcome>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowDecisionFollowupContent {
    pub kind: WorkflowDecisionFollowupKind,
    pub owner: String,
    pub revisit_when: String,
    pub affected_work: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub investigation: Option<WorkflowDecisionInvestigation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDecisionFollowupRecord {
    pub content: WorkflowDecisionFollowupContent,
    pub recorded_by: String,
    pub recorded_by_session: String,
    pub recorded_at: String,
    pub card_revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardRecordDecisionFollowupInput {
    pub card_id: WorkflowCardId,
    pub decision_id: String,
    pub expected_revision: u64,
    #[serde(deserialize_with = "deserialize_followup")]
    pub followup: Option<WorkflowDecisionFollowupContent>,
}

pub fn validate_decision_followup(value: &WorkflowDecisionFollowupContent) -> Result<(), String> {
    let text = |value: &str| !value.trim().is_empty() && value.len() <= 8192;
    let refs = |values: &[String]| {
        values.len() <= 20
            && values.iter().all(|value| text(value))
            && values
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                == values.len()
    };
    if !text(&value.owner) || !text(&value.revisit_when) || !refs(&value.affected_work) {
        return Err("Follow-up requires an owner, revisit condition and at most 20 unique work references; fields permit 1–8192 bytes".to_owned());
    }
    if value.kind == WorkflowDecisionFollowupKind::Investigation && value.investigation.is_none() {
        return Err("Investigation requires a bounded question, method, expected observation and decision criterion".to_owned());
    }
    if let Some(probe) = &value.investigation {
        if [
            &probe.question,
            &probe.method,
            &probe.expected_observation,
            &probe.decision_criterion,
        ]
        .iter()
        .any(|value| !text(value))
        {
            return Err("Investigation fields require 1–8192 bytes".to_owned());
        }
        if probe.outcome.as_ref().is_some_and(|outcome| {
            !text(&outcome.observation)
                || !text(&outcome.limitations)
                || !refs(&outcome.evidence_refs)
        }) {
            return Err("Investigation outcome requires an observation, limitations and at most 20 unique evidence references".to_owned());
        }
    }
    if serde_json::to_vec(value)
        .map_err(|error| error.to_string())?
        .len()
        > 128 * 1024
    {
        return Err("Follow-up exceeds 128 KiB".to_owned());
    }
    Ok(())
}

fn deserialize_followup<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<WorkflowDecisionFollowupContent>, D::Error> {
    Option::<WorkflowDecisionFollowupContent>::deserialize(deserializer)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn followup_requires_explicit_payload_and_bounded_probe() {
        assert!(
            serde_json::from_value::<WorkflowBoardRecordDecisionFollowupInput>(
                serde_json::json!({"cardId":"card","decisionId":"question","expectedRevision":1})
            )
            .is_err()
        );
        let mut value = WorkflowDecisionFollowupContent {
            kind: WorkflowDecisionFollowupKind::Deferred,
            owner: "Maintainer".into(),
            revisit_when: "After probe".into(),
            affected_work: vec![],
            investigation: None,
        };
        assert!(validate_decision_followup(&value).is_ok());
        value.kind = WorkflowDecisionFollowupKind::Investigation;
        assert!(validate_decision_followup(&value).is_err());
        value.kind = WorkflowDecisionFollowupKind::Uncertain;
        value.owner = " ".into();
        assert!(validate_decision_followup(&value).is_err());
        value.owner = "x".repeat(8193);
        assert!(validate_decision_followup(&value).is_err());
    }
}
