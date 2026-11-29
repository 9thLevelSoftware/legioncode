use crate::orchestration::ProviderInteractionMode;
use crate::policy::RuntimeMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardAssuranceRoute {
    ProviderStage,
    NativeCheck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardAssuranceAssessment {
    ResolvedLaunch,
    CurrentRoute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardAssuranceStage {
    Execute,
    Review,
    Check,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardAssuranceLevel {
    HostPreventive,
    ProviderPreventive,
    PostRunDetection,
    Advisory,
    Unknown,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardAssuranceControlKind {
    FilesystemConfinement,
    HardenedSandbox,
    NetworkAccess,
    ToolMediation,
    ApprovalInterception,
    ReadOnlyReview,
    WriteScope,
    SourceStability,
    Cancellation,
    Reconnect,
    StructuredOutput,
    OutputLimits,
    UsageAccounting,
    CommandShape,
    RuntimeLimit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardAssuranceControl {
    pub control: WorkflowBoardAssuranceControlKind,
    pub assurance: WorkflowBoardAssuranceLevel,
    pub scope: String,
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardEffectiveAssurance {
    pub profile_version: u32,
    pub route: WorkflowBoardAssuranceRoute,
    pub assessment: WorkflowBoardAssuranceAssessment,
    pub stage: WorkflowBoardAssuranceStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime_mode: Option<RuntimeMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction_mode: Option<ProviderInteractionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_version: Option<String>,
    pub controls: Vec<WorkflowBoardAssuranceControl>,
    pub limitations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardPreventiveControl {
    NetworkDenied,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardRequiredPreventiveControl {
    pub control: WorkflowBoardPreventiveControl,
    pub stage: WorkflowBoardAssuranceStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_id: Option<String>,
}

pub fn validate_required_preventive_controls(
    controls: &[WorkflowBoardRequiredPreventiveControl],
    checks: Option<&[super::WorkflowBoardPlannedCheck]>,
) -> Result<(), String> {
    if controls.len() > 16 {
        return Err("At most 16 required preventive controls are supported".into());
    }
    for (index, required) in controls.iter().enumerate() {
        if controls[..index].contains(required) {
            return Err("Required preventive controls must be unique".into());
        }
        match (required.stage, required.check_id.as_deref()) {
            (WorkflowBoardAssuranceStage::Check, Some(id))
                if !id.is_empty()
                    && id.len() <= 128
                    && id.trim() == id
                    && !id.chars().any(char::is_control)
                    && checks.is_none_or(|checks| checks.iter().any(|check| check.id == id)) => {}
            (WorkflowBoardAssuranceStage::Execute | WorkflowBoardAssuranceStage::Review, None) => {}
            _ => return Err("A Check preventive control requires an exact existing checkId; other stages forbid checkId".into()),
        }
    }
    Ok(())
}

pub fn deserialize_required_preventive_controls<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<WorkflowBoardRequiredPreventiveControl>>, D::Error> {
    let controls = Vec::<WorkflowBoardRequiredPreventiveControl>::deserialize(deserializer)?;
    validate_required_preventive_controls(&controls, None).map_err(serde::de::Error::custom)?;
    Ok(Some(controls))
}

#[cfg(test)]
mod tests {
    #[test]
    fn required_network_control_survives_plan_authoring() -> Result<(), Box<dyn std::error::Error>>
    {
        let value = serde_json::json!({"cardId":"card","expectedRevision":1,"requiredPreventiveControls":[{"control":"networkDenied","stage":"check","checkId":"exact-check"}]});
        let input: super::super::WorkflowBoardUpdatePlanInput =
            serde_json::from_value(value.clone())?;
        assert_eq!(
            serde_json::to_value(input)?["requiredPreventiveControls"],
            value["requiredPreventiveControls"]
        );
        for controls in [
            serde_json::json!(null),
            serde_json::json!([{"control":"networkDenied","stage":"check"}]),
            serde_json::json!([{"control":"networkDenied","stage":"execute","checkId":"check"}]),
            serde_json::json!([{"control":"networkDenied","stage":"check","checkId":" check "}]),
            serde_json::json!([{"control":"networkDenied","stage":"check","checkId":"check","acknowledged":true}]),
            serde_json::json!([{"control":"unknown","stage":"check","checkId":"check"}]),
            serde_json::json!([{"control":"networkDenied","stage":"execute"},{"control":"networkDenied","stage":"execute"}]),
            serde_json::json!((0..17).map(|index| serde_json::json!({"control":"networkDenied","stage":"check","checkId":format!("check-{index}")})).collect::<Vec<_>>()),
        ] {
            assert!(serde_json::from_value::<super::super::WorkflowBoardUpdatePlanInput>(serde_json::json!({"cardId":"card","expectedRevision":1,"requiredPreventiveControls":controls})).is_err());
        }
        Ok(())
    }
}
