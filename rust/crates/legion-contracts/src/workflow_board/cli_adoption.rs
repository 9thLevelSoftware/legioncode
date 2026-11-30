use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAdoptionCompatibility {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assurance_source: Option<super::WorkflowBoardCliAssuranceSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration_catalog_draft: Option<super::WorkflowBoardCliIntegrationCatalogDraft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixed_catalog_draft: Option<super::WorkflowBoardCliMixedCatalogDraft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method_catalog_draft: Option<super::WorkflowBoardCliMethodCatalogDraft>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_native_inputs: Vec<WorkflowBoardCliRequiredNativeInput>,
    pub schema_version: String,
    pub source_digest: String,
    pub proposal_digest: Option<String>,
    pub spec_manifest_digest: Option<String>,
    pub plan_manifest_digest: Option<String>,
    pub verdict: WorkflowBoardCliAdoptionCompatibilityVerdict,
    pub blockers: Vec<WorkflowBoardCliAdoptionBlocker>,
    pub compatibility_digest: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliRequiredNativeInput {
    AcceptanceMethods,
    IntegrationMethods,
    MixedMethods,
    ComponentAssurance,
    OrderedTesting,
    RiskProbeExit,
    RetirementChecks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliAdoptionCompatibilityVerdict {
    SupportedDraft,
    NeedsNativeInput,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardAdoptAssessedCliDraftInput {
    pub draft: WorkflowBoardAdoptCliDraftInput,
    pub expected_compatibility_digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardConfirmCliSpecMappingInput {
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub receipt_id: String,
    pub expected_revision: u64,
    pub expected_spec_digest: String,
    pub expected_manifest_digest: String,
    pub predecessor_receipt_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardConfirmCliPlanMappingInput {
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub receipt_id: String,
    pub expected_revision: u64,
    pub expected_plan_digest: String,
    pub expected_manifest_digest: String,
    pub predecessor_receipt_id: Option<String>,
    pub spec_receipt_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowBoardCliMappingPhase {
    Spec,
    Plan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliMappingConfirmationResult {
    pub receipt_id: String,
    pub receipt_digest: String,
    pub project_id: crate::ids::ProjectId,
    pub card_id: crate::ids::WorkflowCardId,
    pub phase: WorkflowBoardCliMappingPhase,
    pub card_revision: u64,
    pub subject_digest: String,
    pub manifest_digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor_receipt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec_receipt_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec_receipt_digest: Option<String>,
    pub recorded_by: String,
    pub recorded_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardAdoptCliDraftInput {
    pub source: super::WorkflowBoardApplyCliImportInput,
    pub preparation_proposal: super::WorkflowBoardCliNativePreparationProposal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAdoptionDraft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assurance_source: Option<super::WorkflowBoardCliAssuranceSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub historical_method_choices: Option<super::WorkflowBoardCliHistoricalMethodChoices>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_obligations: Option<super::WorkflowBoardCliPlanObligations>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec_obligations: Option<super::WorkflowBoardCliSpecObligations>,
    pub schema_version: WorkflowBoardCliAdoptionSchema,
    pub source_digest: String,
    pub preparation_proposal_digest: String,
    pub preparation_source: super::WorkflowBoardCliPreparationProposalSource,
    pub artifact_identity_rule: String,
    pub adopted_by: String,
    pub adopted_at: String,
    pub authority_digest: String,
    pub blockers: Vec<WorkflowBoardCliAdoptionBlocker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorkflowBoardCliAdoptionSchema {
    #[serde(rename = "legioncode-cli-adoption/v1")]
    V1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardCliAdoptionBlocker {
    pub field: String,
    pub code: String,
    pub message: String,
}
