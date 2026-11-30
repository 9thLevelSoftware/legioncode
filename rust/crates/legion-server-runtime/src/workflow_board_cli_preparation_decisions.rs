use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliNativePreparationProposal as Proposal,
    WorkflowBoardPreparationGate as Gate, WorkflowBoardPreparationObligations as Model,
    WorkflowBoardRequestError as Error,
};
use legion_persistence::workflow_board_repo::{
    cli_adoption_decision_mapping as decisions, types::CardRow,
};
use std::{borrow::Cow, collections::BTreeMap};

pub(crate) fn compatible_source(
    scan: &crate::workflow_board_cli_scan::ScannedCliProject,
    proposal: &Proposal,
    draft: &Draft,
) -> Result<bool, String> {
    let capture = &scan.source_input_manifest;
    if capture.capture_version != 1
        || capture.omitted_file_count != 0
        || capture.file_count != capture.files.len()
        || capture.source_digest != scan.source_digest
    {
        return Ok(false);
    }
    let (Some(spec), Some(plan)) = (&proposal.spec_readiness, &proposal.plan_readiness) else {
        return Ok(false);
    };
    if spec.ready && plan.ready {
        return Ok(true);
    }
    let Some(model) = &proposal.spec_preparation_obligations else {
        return Ok(false);
    };
    if model.unresolved_decision_ids.is_empty() {
        return Ok(false);
    }
    if [spec, plan].iter().any(|readiness| {
        readiness.diagnostics.is_empty()
            || readiness
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code != "unresolved_decision")
    }) {
        return Ok(false);
    }
    decisions::validate_pending_source_ids(draft, &model.unresolved_decision_ids)
        .map_err(|e| e.to_string())?;
    crate::workflow_board_preparation::validate_model(model).map_err(|e| e.message)?;
    let mut effective = model.clone();
    effective.unresolved_decision_ids.clear();
    let mut observed: BTreeMap<_, _> = scan
        .source_input_manifest
        .files
        .iter()
        .map(|file| (file.path.clone(), Some(file.digest.clone())))
        .collect();
    // The same fresh scan above proved every non-decision obligation, including captured wiki provenance.
    for source in &model.knowledge_sources {
        if crate::workflow_board_preparation::knowledge::is_wiki(&source.path) {
            crate::workflow_board_preparation::knowledge::retain_prevalidated(
                &mut observed,
                &source.path,
                &source.digest,
            );
        }
    }
    let criteria: Vec<_> = scan
        .acceptance_criteria
        .iter()
        .map(|c| c.id.clone())
        .collect();
    Ok([Gate::Spec, Gate::Plan].iter().all(|gate| {
        crate::workflow_board_preparation::evaluate(
            &effective,
            &proposal.plan_preparation_artifacts,
            *gate,
            &criteria,
            &observed,
            &crate::workflow_board_preparation::cli_spec_documents(
                &draft.preparation_source.spec_id,
            ),
        )
        .ready
    }))
}

pub(crate) fn effective_spec<'a>(
    conn: &rusqlite::Connection,
    card: &'a CardRow,
) -> Result<Cow<'a, str>, Error> {
    let mut spec: serde_json::Value = serde_json::from_str(&card.spec_json).map_err(|_| {
        crate::workflow_board_preparation::invalid("Native preparation specification is malformed")
    })?;
    let Some(raw) = spec.get("preparationObligations") else {
        return Ok(Cow::Borrowed(&card.spec_json));
    };
    let model: Model = serde_json::from_value(raw.clone()).map_err(|_| {
        crate::workflow_board_preparation::invalid("Native preparation obligations are malformed")
    })?;
    crate::workflow_board_preparation::validate_model(&model)?;
    if model.unresolved_decision_ids.is_empty()
        || !decisions::require_resolved_source_ids(
            conn,
            &card.card_id,
            &model.unresolved_decision_ids,
        )
        .map_err(crate::workflow_board_types::map_repo_err)?
    {
        return Ok(Cow::Borrowed(&card.spec_json));
    }
    // Native answer bindings satisfy this evaluation; the original source and Spec arrays stay unchanged.
    spec["preparationObligations"]["unresolvedDecisionIds"] = serde_json::json!([]);
    serde_json::to_string(&spec)
        .map(Cow::Owned)
        .map_err(|e| crate::workflow_board_types::internal(e.to_string()))
}
