use serde::{Deserialize, Serialize};

pub(super) fn deserialize_applicability_observation<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let value = String::deserialize(deserializer)?;
    let value = value.trim();
    if value.is_empty() || value.len() > 8192 {
        return Err(serde::de::Error::custom(
            "Applicability observation requires 1–8192 bytes",
        ));
    }
    Ok(Some(value.to_owned()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardAcceptancePhase {
    PreDelivery,
    PostDelivery,
    Ongoing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardAcceptanceBoundary {
    Real,
    Simulated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum WorkflowBoardExpectedObservation {
    ExitCode { exit_code: i32 },
    Observation { text: String },
    StdoutEquals { text: String },
    CheckObservation { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardAcceptanceProcedure {
    pub id: String,
    pub procedure: String,
    pub expected_observation: WorkflowBoardExpectedObservation,
    pub phase: WorkflowBoardAcceptancePhase,
    pub boundary: WorkflowBoardAcceptanceBoundary,
    pub fixtures: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applicability_condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation_window: Option<String>,
}

pub fn validate_acceptance_procedure(
    value: &WorkflowBoardAcceptanceProcedure,
) -> Result<(), String> {
    if serde_json::to_vec(value)
        .map_err(|error| error.to_string())?
        .len()
        > 128 * 1024
    {
        return Err("Acceptance procedure metadata exceeds 128 KiB".to_owned());
    }
    for text in [&value.id, &value.procedure]
        .into_iter()
        .chain(value.fixtures.iter())
        .chain(value.applicability_condition.iter())
        .chain(value.observation_window.iter())
    {
        if text.trim().is_empty() || text.len() > 8192 {
            return Err("Acceptance procedure fields require 1–8192 bytes".to_owned());
        }
    }
    if value.fixtures.len() > 20 {
        return Err("Acceptance procedures permit at most 20 fixtures".to_owned());
    }
    let distinct: std::collections::BTreeSet<_> = value
        .fixtures
        .iter()
        .map(|fixture| fixture.trim())
        .collect();
    if distinct.len() != value.fixtures.len() {
        return Err("Acceptance procedure fixtures must be unique".to_owned());
    }
    match &value.expected_observation {
        WorkflowBoardExpectedObservation::ExitCode { exit_code: 0 } => {}
        WorkflowBoardExpectedObservation::ExitCode { .. } => {
            return Err("Only explicit exit code zero is currently supported".to_owned());
        }
        WorkflowBoardExpectedObservation::Observation { text } => {
            if text.trim().is_empty() || text.len() > 8192 {
                return Err("Expected observation requires 1–8192 bytes".to_owned());
            }
        }
        WorkflowBoardExpectedObservation::CheckObservation { text } => {
            if text.trim().is_empty()
                || text.len() > 8192
                || value.phase != WorkflowBoardAcceptancePhase::PreDelivery
                || value.boundary != WorkflowBoardAcceptanceBoundary::Real
                || !value.fixtures.is_empty()
            {
                return Err("Check observation requires bounded intent and real pre-delivery linked checks without fixtures".into());
            }
        }
        WorkflowBoardExpectedObservation::StdoutEquals { text } => {
            if text.is_empty() || text.len() > 8192 {
                return Err("Exact stdout requires 1–8192 UTF-8 bytes".to_owned());
            }
            if value.phase != WorkflowBoardAcceptancePhase::PreDelivery
                || value.boundary != WorkflowBoardAcceptanceBoundary::Real
                || !value.fixtures.is_empty()
            {
                return Err(
                    "Exact stdout requires a real pre-delivery check without fixtures".into(),
                );
            }
        }
    }
    if value.phase == WorkflowBoardAcceptancePhase::Ongoing && value.observation_window.is_none() {
        return Err("Ongoing observation requires a bounded observation window".to_owned());
    }
    Ok(())
}
