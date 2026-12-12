//! Source-backed manual/external procedure proposals; they never create native acceptance state.

use std::collections::BTreeSet;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardCliAcceptanceProposalBoundary as Boundary,
    WorkflowBoardCliImportPreparationMapping as Mapping,
    WorkflowBoardCliImportPreparationMethodKind as Kind,
    WorkflowBoardCliImportPreparationReview as Review,
    WorkflowBoardCliManualExternalProcedureProposal as Proposal,
};

use crate::workflow_board_cli_scan::ScannedTask;

pub(crate) fn propose(
    review: &mut Review,
    mappings: &[Mapping],
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    preparation_source: Option<(&str, &str)>,
) {
    let Some((source_path, source_digest)) =
        preparation_source.filter(|(path, digest)| valid_text(path) && valid_text(digest))
    else {
        return;
    };
    let mut retained_bytes = 0;
    for mapping in mappings {
        for method in &mapping.methods {
            if review.native_manual_external_procedure_proposals.len() >= 128 {
                report_truncation(review);
                return;
            }
            let Some(proposal) = translate(
                review,
                mapping,
                method,
                criteria,
                tasks,
                source_path,
                source_digest,
            ) else {
                continue;
            };
            let size = serde_json::to_vec(&proposal).map_or(usize::MAX, |bytes| bytes.len());
            if size > 256 * 1024 - retained_bytes {
                report_truncation(review);
                return;
            }
            retained_bytes += size;
            review
                .native_manual_external_procedure_proposals
                .push(proposal);
        }
    }
}

fn report_truncation(review: &mut Review) {
    review.native_check_translation_diagnostics.push(
        "acceptanceMappings: [procedure_preview_limit] Additional manual/external procedure proposals omitted beyond 128 entries or 256 KiB".into(),
    );
}

fn translate(
    review: &Review,
    mapping: &Mapping,
    method: &legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethod,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    tasks: &[ScannedTask],
    source_path: &str,
    source_digest: &str,
) -> Option<Proposal> {
    if !matches!(method.kind, Kind::Manual | Kind::External)
        || method.command.is_some()
        || method.validator_id.is_some()
        || method.task_id.is_some()
        || !criteria
            .iter()
            .any(|criterion| criterion.id == mapping.criterion_id)
        || !valid_text(&mapping.criterion_id)
        || !valid_text(&method.id)
        || !valid_text(&method.expected_observation)
    {
        return None;
    }
    let procedure = method
        .procedure
        .as_deref()
        .filter(|value| valid_text(value))?;
    if mapping.task_ids.is_empty()
        || mapping.task_ids.len() > 128
        || mapping.task_ids.iter().collect::<BTreeSet<_>>().len() != mapping.task_ids.len()
        || mapping.task_ids.iter().any(|id| {
            !valid_text(id)
                || tasks.iter().filter(|task| task.id == *id).count() != 1
                || !tasks.iter().any(|task| {
                    task.id == *id
                        && task.source_spec_id.as_deref()
                            == Some(review.assessment.spec_id.as_str())
                })
        })
        || mapping
            .not_applicable_when
            .as_deref()
            .is_some_and(|value| !valid_text(value))
    {
        return None;
    }
    Some(Proposal {
        criterion_id: mapping.criterion_id.clone(),
        method_id: method.id.clone(),
        kind: method.kind,
        procedure: procedure.into(),
        expected_observation: method.expected_observation.clone(),
        source_path: source_path.into(),
        source_digest: source_digest.into(),
        task_ids: mapping.task_ids.clone(),
        not_applicable_when: mapping.not_applicable_when.clone(),
        authority_boundary: Boundary::ProposalOnly,
        requires_native_phase_confirmation: true,
        requires_native_route_confirmation: true,
        requires_native_approval: true,
    })
}

fn valid_text(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 8192
}

#[cfg(test)]
mod tests {
    use super::propose;

    #[test]
    fn refuses_manual_source_without_current_path_and_digest()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut review = serde_json::from_value(serde_json::json!({
            "schemaVersion":"v1", "assessment":{"schemaVersion":"v1","policyVersion":2,"specId":"spec-1","inputFingerprint":"digest","stageDecisions":[],"unresolvedDecisions":[]}, "specArtifacts":[], "planArtifacts":[]
        }))?;
        let mapping = serde_json::from_value(serde_json::json!({
            "criterionId":"AC-1", "taskIds":["T-1"], "methods":[{"id":"manual-1","kind":"manual","procedure":"Inspect the accepted result.","expectedObservation":"The observed result matches."}], "methodSelection":"sole_method"
        }))?;
        propose(&mut review, &[mapping], &[], &[], None);
        assert_eq!(review.native_manual_external_procedure_proposals, [] as [legion_contracts::workflow_board::WorkflowBoardCliManualExternalProcedureProposal; 0]);
        Ok(())
    }
}
