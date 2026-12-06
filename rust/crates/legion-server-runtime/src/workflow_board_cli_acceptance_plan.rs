use crate::workflow_board_cli_scan::ScannedTask;
use legion_contracts::workflow_board::{
    AcceptanceMethodKind, WorkflowBoardAcceptanceCriterion,
    WorkflowBoardCliAcceptancePlanMethodProposal, WorkflowBoardCliAcceptancePlanProposal,
    WorkflowBoardCliAcceptanceProposalBoundary,
    WorkflowBoardCliImportPreparationMapping as Mapping,
    WorkflowBoardCliImportPreparationReview as Review, WorkflowBoardExpectedObservation,
};
use serde_json::Value;

pub(super) fn propose(
    review: &mut Review,
    mappings: &[Mapping],
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    plan: Option<&Value>,
) {
    let mut attempted = 0;
    let mut bytes = 0;
    for mapping in mappings {
        if review.native_acceptance_plan_proposals.len() >= 100
            || attempted + mapping.methods.len() > 128
        {
            review.native_acceptance_plan_proposals_truncated = true;
            break;
        }
        attempted += mapping.methods.len();
        match criterion_proposal(review, mapping, criteria, tasks, plan) {
            Ok(proposal) => {
                let size = serde_json::to_vec(&proposal).map_or(usize::MAX, |value| value.len());
                if size > 256 * 1024 - bytes {
                    review.native_acceptance_plan_proposals_truncated = true;
                    break;
                }
                bytes += size;
                review.native_acceptance_plan_proposals.push(proposal);
            }
            Err(error) => review.native_check_translation_diagnostics.push(format!(
                "acceptanceMappings[{}]: [acceptance_plan_incomplete] {error}",
                mapping.criterion_id
            )),
        }
    }
    if review.native_acceptance_plan_proposals_truncated {
        review.native_check_translation_diagnostics.push("[acceptance_plan_limit] Complete criterion proposals omitted at 100 criteria, 128 method attempts or 256 KiB".into());
    }
}

fn criterion_proposal(
    review: &Review,
    mapping: &Mapping,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    plan: Option<&Value>,
) -> Result<WorkflowBoardCliAcceptancePlanProposal, String> {
    let matching: Vec<_> = criteria
        .iter()
        .filter(|criterion| criterion.id == mapping.criterion_id)
        .collect();
    let [criterion] = matching.as_slice() else {
        return Err("An exact unique source criterion is required".into());
    };
    if criterion.not_applicable_when != mapping.not_applicable_when {
        return Err(
            "Source mapping applicability does not exactly match its source criterion".into(),
        );
    }
    if !exact_id(&mapping.criterion_id)
        || mapping.methods.is_empty()
        || mapping.methods.len() > 8
        || mapping.task_ids.is_empty()
        || mapping.task_ids.len() > 100
    {
        return Err("Native criterion proposals require exact bounded identities, responsible tasks and one to eight alternatives".into());
    }
    if mapping.task_ids.iter().any(|id| {
        !exact_id(id)
            || !tasks.iter().any(|task| {
                task.id == *id
                    && task.contract_refusal.is_none()
                    && task.source_spec_id.as_deref() == Some(review.assessment.spec_id.as_str())
            })
    }) {
        return Err("Responsible tasks need exact same-spec native-representable contracts".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut methods = Vec::new();
    for method in &mapping.methods {
        if !exact_id(&method.id) || !ids.insert(&method.id) {
            return Err("Method IDs must be distinct exact identities of at most 256 bytes".into());
        }
        let translated = super::translate_method(review, mapping, method, criteria, tasks, plan)
            .map_err(|error| format!("Method {}: {error}", method.id))?;
        methods.push(WorkflowBoardCliAcceptancePlanMethodProposal {
            id: translated.method_id,
            kind: match translated.kind {
                legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethodKind::TaskCheck => AcceptanceMethodKind::TaskCheck,
                legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethodKind::IntegrationCheck => AcceptanceMethodKind::IntegrationCheck,
                _ => return Err("Unsupported source method has no native equivalent".into()),
            },
            task_ids: translated.task_ids, task_id: translated.task_id,
            source_command: translated.source_command, planned_check: translated.planned_check,
            expected_observation: WorkflowBoardExpectedObservation::CheckObservation { text: translated.expected_observation },
        });
    }
    Ok(WorkflowBoardCliAcceptancePlanProposal {
        criterion_id: mapping.criterion_id.clone(),
        methods,
        not_applicable_when: mapping.not_applicable_when.clone(),
        authority_boundary: WorkflowBoardCliAcceptanceProposalBoundary::ProposalOnly,
        requires_native_procedure_confirmation: true,
        requires_route_confirmation: true,
    })
}

fn exact_id(value: &str) -> bool {
    !value.is_empty() && value == value.trim() && value.len() <= 256
}
