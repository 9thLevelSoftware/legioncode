use super::{
    AcceptanceMethodKind, AssuranceResultPredicate, Draft, Entry, Kind, Plan, Result,
    WorkflowBoardAcceptanceBoundary, WorkflowBoardAcceptancePhase, blocked, source_method,
};

pub fn validate_source_catalog(
    draft: &Draft,
    manifest: &legion_contracts::workflow_board::WorkflowBoardCliPlanObligations,
    plan: &Plan,
) -> Result<()> {
    if !super::super::cli_adoption_method_completion::has_source_automated_method(manifest) {
        super::super::cli_adoption_method_completion::catalog::validate_task_checks(plan)?;
    }
    let entries = plan
        .acceptance_method_catalog
        .as_ref()
        .filter(|entries| (1..=16).contains(&entries.len()))
        .ok_or_else(|| blocked("Complete Assurance criterion catalog required"))?;
    if super::super::cli_adoption_method_completion::has_source_automated_method(manifest)
        && entries.len() != 1
    {
        return Err(blocked("Mixed Assurance is limited to one exact criterion"));
    }
    let source = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| blocked("Assurance source unavailable"))?;
    let originals: Vec<_> = source
        .records
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod)
        .collect();
    let rows: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.key.starts_with("acceptanceMappings/"))
        .collect();
    if rows.len() != entries.len()
        || originals.len() != entries.len()
        || rows
            .iter()
            .zip(&originals)
            .any(|(a, b)| a.payload != b.payload)
        || !plan.ac_mappings.is_empty()
    {
        return Err(blocked(
            "Assurance source cannot substitute or omit original mappings",
        ));
    }
    let validators = source
        .records
        .iter()
        .find(|row| row.kind == Kind::Plan)
        .and_then(|row| row.payload.as_ref())
        .and_then(|plan| plan["validators"].as_array())
        .ok_or_else(|| blocked("Original validators unavailable"))?;
    if validators.len() != entries.len()
        || validators.iter().zip(entries).any(|(validator, entry)| {
            validator["acceptanceIds"] != serde_json::json!([entry.criterion_id])
        })
    {
        return Err(blocked("Complete source validator order must be preserved"));
    }
    for entry in entries {
        let original = originals
            .iter()
            .find(|row| {
                row.payload
                    .as_ref()
                    .is_some_and(|raw| raw["criterionId"] == entry.criterion_id)
            })
            .ok_or_else(|| blocked("Original Assurance method unavailable"))?;
        if original
            .payload
            .as_ref()
            .and_then(|raw| raw["methods"].as_array())
            .is_none_or(|methods| methods.len() != entry.methods.len())
        {
            return Err(blocked(
                "Every original method alternative must be preserved exactly",
            ));
        }
        validate_catalog_member(draft, source, original, entry)?;
    }
    if super::super::cli_adoption_method_completion::has_source_automated_method(manifest) {
        super::super::cli_adoption_method_completion::validate_source_catalog(
            draft, manifest, plan,
        )?;
    }
    Ok(())
}

pub(in super::super) fn validate_catalog_member(
    draft: &Draft,
    source: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSource,
    original: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceRecord,
    entry: &Entry,
) -> Result<()> {
    let methods: Vec<_> = entry
        .methods
        .iter()
        .filter(|method| method.kind == AcceptanceMethodKind::Assurance)
        .collect();
    let method = methods
        .first()
        .filter(|_| methods.len() == 1)
        .ok_or_else(|| blocked("One exact Assurance source method required"))?;
    let assurance = method
        .assurance
        .as_ref()
        .ok_or_else(|| blocked("Typed Assurance predicate unavailable"))?;
    let AssuranceResultPredicate::AssuranceResult {
        validator_id,
        asset_entry_id,
        asset_entry_digest,
        binding_digest,
    } = &assurance.predicate;
    let subject = legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject {
        source_digest: draft.source_digest.clone(),
        assurance_manifest_digest: source.digest.clone(),
        spec_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or_else(|| blocked("Spec manifest unavailable"))?
            .digest
            .clone(),
        source_plan_path: String::new(),
        source_plan_sha256: String::new(),
        source_method_key: original.key.clone(),
        source_method_sha256: String::new(),
        criterion_id: entry.criterion_id.clone(),
        method_id: method.id.clone(),
        validator_id: validator_id.clone(),
        asset_entry_id: asset_entry_id.clone(),
        asset_entry_digest: asset_entry_digest.clone(),
    };
    let (tasks, raw) = source_method(
        original
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Assurance payload unavailable"))?,
        &subject,
    )?;
    if method.kind != AcceptanceMethodKind::Assurance
        || method.mapping.is_some()
        || method.task_ids != tasks
        || raw["expectedObservation"] != assurance.expected_observation
        || assurance.phase != WorkflowBoardAcceptancePhase::PreDelivery
        || assurance.boundary != WorkflowBoardAcceptanceBoundary::Real
        || binding_digest.is_empty()
    {
        return Err(blocked("Native Assurance source method differs"));
    }
    Ok(())
}
