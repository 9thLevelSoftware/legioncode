use super::{Draft, Manifest, Plan, Result, blocked, catalog, hash, mixed_source};
use legion_contracts::workflow_board::{
    AcceptanceMethodKind as Kind, AcceptanceMethodOption,
    WorkflowBoardCliMixedCriterionDraft as Criterion, WorkflowBoardCliMixedMethodDraft as Method,
    WorkflowBoardCliPlanSourceObligationKind as RowKind,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
pub(super) fn is_automated_catalog(plan: &Plan) -> bool {
    plan.acceptance_method_catalog
        .as_ref()
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry
                    .methods
                    .iter()
                    .any(|method| matches!(method.kind, Kind::TaskCheck | Kind::IntegrationCheck))
            })
        })
}
pub(super) fn bindings(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<Vec<Value>> {
    let source = mixed_source::build(draft, manifest)?;
    let integration_source = source.integration_source.clone();
    let entries = plan
        .acceptance_method_catalog
        .as_ref()
        .ok_or_else(|| blocked("Mixed native catalog unavailable"))?;
    if entries.len() != source.criteria.len() || !plan.ac_mappings.is_empty() {
        return Err(blocked(
            "Complete mixed source catalog without imported active evidence is required",
        ));
    }
    let mut bindings = vec![];
    let mut task_ids = BTreeSet::new();
    let mut integration_ids = BTreeSet::new();
    for (index, (criterion, entry)) in source.criteria.iter().zip(entries).enumerate() {
        if criterion.criterion_id != entry.criterion_id
            || criterion.methods.len() != entry.methods.len()
        {
            return Err(blocked(
                "Mixed native criterion and ordered alternatives differ",
            ));
        }
        let original = manifest
            .obligations
            .iter()
            .find(|row| row.key == criterion.source_key)
            .and_then(|row| row.payload.as_ref())
            .ok_or_else(|| blocked("Exact mixed source mapping unavailable"))?;
        for (order, (source, method)) in criterion.methods.iter().zip(&entry.methods).enumerate() {
            if method.id != source.id
                || method.kind != source.kind
                || method.task_ids != criterion.task_ids
            {
                return Err(blocked(
                    "Mixed method identity, kind, order or scope differs",
                ));
            }
            if method.kind == Kind::Assurance {
                super::super::cli_adoption_assurance_method::validate_mixed_option(
                    draft,
                    &criterion.criterion_id,
                    method,
                )?;
            } else {
                legion_contracts::workflow_board::m2_validators::validate_ac_mappings_partial(
                    std::slice::from_ref(method.operational_mapping().map_err(blocked)?),
                )
                .map_err(|_| blocked("Mixed native procedure definition is invalid"))?;
                if matches!(source.kind, Kind::TaskCheck | Kind::IntegrationCheck) {
                    validate_command_option(
                        plan,
                        criterion,
                        source,
                        method,
                        &original["methods"][order],
                    )?;
                    if source.kind == Kind::TaskCheck {
                        task_ids.insert(method.id.clone());
                    } else {
                        integration_ids.insert(method.id.clone());
                    }
                } else {
                    catalog::validate_option(original, &original["methods"][order], method, plan)?;
                }
            }
            let mut binding = json!({"criterionId":criterion.criterion_id,"criterionOrder":index,"mappingKey":criterion.source_key,"mappingDigest":criterion.source_digest,"methodId":method.id,"methodOrder":order,"sourceMethodDigest":source.source_digest,"nativeMethodDigest":hash(method)?,"sourceSelectionPolicy":criterion.method_selection,"verdict":"nativeCompletionConfirmed"});
            if method.kind == Kind::IntegrationCheck {
                binding["integrationSource"] = json!(integration_source);
            }
            bindings.push(binding);
        }
    }
    if plan
        .checks
        .iter()
        .map(|check| &check.id)
        .collect::<BTreeSet<_>>()
        .len()
        != plan.checks.len()
    {
        return Err(blocked("Mixed planned Check IDs must be unique"));
    }
    let mut task_plan = plan.clone();
    task_plan
        .checks
        .retain(|check| !integration_ids.contains(&check.id));
    for check in &mut task_plan.checks {
        if task_ids.contains(&check.id) {
            check.criterion_id = None;
            check.description = Some("exit code 0".into());
        }
    }
    catalog::validate_task_checks(&task_plan)?;
    Ok(bindings)
}
fn validate_command_option(
    plan: &Plan,
    criterion: &Criterion,
    source: &Method,
    method: &AcceptanceMethodOption,
    original: &Value,
) -> Result<()> {
    let operational = method.operational_mapping().map_err(blocked)?;
    let procedure = operational
        .acceptance_procedure
        .as_ref()
        .ok_or_else(|| blocked("Source command Check requires explicit native local procedure"))?;
    let mut mapping = operational.clone();
    mapping.acceptance_procedure = None;
    if mapping.procedure.as_deref() == Some(procedure.procedure.as_str()) {
        mapping.procedure = None;
    }
    if serde_json::to_value(mapping).map_err(|_| blocked("Mixed native mapping cannot encode"))?
        != json!({"criterionId":criterion.criterion_id,"method":"automated","checkIds":[source.id]})
        || procedure.id != source.id
        || procedure.expected_observation != source.expected_observation
        || procedure.phase
            != legion_contracts::workflow_board::WorkflowBoardAcceptancePhase::PreDelivery
        || procedure.boundary
            != legion_contracts::workflow_board::WorkflowBoardAcceptanceBoundary::Real
        || !procedure.fixtures.is_empty()
        || procedure.applicability_condition != criterion.not_applicable_when
        || procedure.observation_window.is_some()
    {
        return Err(blocked(
            "Source command predicate, applicability or explicit local boundary differs",
        ));
    }
    let check = plan
        .checks
        .iter()
        .find(|check| check.id == source.id)
        .ok_or_else(|| blocked("Exact mixed source command Check missing"))?;
    if check.criterion_id.as_deref() != Some(criterion.criterion_id.as_str())
        || check.owner_task_id != source.task_id
        || source.argv.as_ref() != Some(&check.argv)
        || check.description.as_deref() != original["expectedObservation"].as_str()
    {
        return Err(blocked(
            "Task acceptance Check must preserve exact named owner, command, criterion and source observation",
        ));
    }
    Ok(())
}
pub(super) fn validate_pending(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<()> {
    if !plan.ac_mappings.is_empty()
        || plan
            .acceptance_method_catalog
            .as_ref()
            .is_some_and(|entries| !entries.is_empty())
    {
        return Err(blocked(
            "Pending mixed source input cannot invent native procedure authority",
        ));
    }
    mixed_source::build(draft, manifest)?;
    catalog::validate_task_checks(plan)
}
pub(super) fn has_source_task_check(manifest: &Manifest) -> bool {
    manifest
        .obligations
        .iter()
        .filter(|row| {
            row.kind == RowKind::AcceptanceMethod && row.key.starts_with("acceptanceMappings/")
        })
        .filter_map(|row| row.payload.as_ref())
        .any(|row| {
            row["methods"]
                .as_array()
                .is_some_and(|methods| methods.iter().any(|method| method["kind"] == "task_check"))
        })
}

pub(super) fn only_source_integration(manifest: &Manifest) -> bool {
    let rows: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| {
            row.kind == RowKind::AcceptanceMethod && row.key.starts_with("acceptanceMappings/")
        })
        .collect();
    !rows.is_empty()
        && rows.iter().all(|row| {
            row.payload
                .as_ref()
                .and_then(|value| value["methods"].as_array())
                .is_some_and(|methods| {
                    !methods.is_empty()
                        && methods
                            .iter()
                            .all(|method| method["kind"] == "integration_check")
                })
        })
}
pub(super) fn has_source_automated(manifest: &Manifest) -> bool {
    manifest
        .obligations
        .iter()
        .filter(|row| {
            row.kind == RowKind::AcceptanceMethod && row.key.starts_with("acceptanceMappings/")
        })
        .filter_map(|row| row.payload.as_ref())
        .any(|row| {
            row["methods"].as_array().is_some_and(|methods| {
                methods.iter().any(|method| {
                    matches!(
                        method["kind"].as_str(),
                        Some("task_check" | "integration_check")
                    )
                })
            })
        })
}
