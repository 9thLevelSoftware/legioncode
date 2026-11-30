use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkflowBoardCliAcceptanceProposalBoundary {
    ProposalOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAcceptancePlanMethodProposal {
    pub id: String,
    pub kind: super::AcceptanceMethodKind,
    pub task_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub source_command: String,
    pub planned_check: super::WorkflowBoardPlannedCheck,
    pub expected_observation: super::WorkflowBoardExpectedObservation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBoardCliAcceptancePlanProposal {
    pub criterion_id: String,
    pub methods: Vec<WorkflowBoardCliAcceptancePlanMethodProposal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_applicable_when: Option<String>,
    pub authority_boundary: WorkflowBoardCliAcceptanceProposalBoundary,
    pub requires_native_procedure_confirmation: bool,
    pub requires_route_confirmation: bool,
}
