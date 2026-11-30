use super::{Draft, Manifest, Plan, Result, blocked, catalog, hash};
use legion_contracts::workflow_board::{
    AcceptanceMethodKind, WorkflowBoardCliSourceInput, WorkflowBoardExpectedObservation,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
pub(super) fn is_integration(plan: &Plan) -> bool {
    plan.acceptance_method_catalog
        .as_ref()
        .is_some_and(|entries| {
            !entries.is_empty()
                && entries.iter().all(|entry| {
                    entry
                        .methods
                        .iter()
                        .all(|method| method.kind == AcceptanceMethodKind::IntegrationCheck)
                })
        })
}
pub(super) fn bindings(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<Vec<Value>> {
    catalog::history(draft, manifest)?;
    let prefix = draft
        .preparation_source
        .path
        .split_once("/workflow/")
        .map(|(prefix, _)| prefix)
        .ok_or_else(|| blocked("Exact integration source directory unavailable"))?;
    let row = manifest
        .obligations
        .iter()
        .find(|row| row.key == "integrationSource/planApproval")
        .ok_or_else(|| blocked("Exact integration source capture unavailable"))?;
    let source = crate::workflow_board_repo::cli_adoption_integration_source::assess_source(
        manifest,
        &format!("{prefix}/workflow/plan-approval.yaml"),
        &row.source_refs,
    )?;
    validate_source_boundary(draft, manifest, &source)?;
    let entries = plan
        .acceptance_method_catalog
        .as_ref()
        .ok_or_else(|| blocked("Integration catalog unavailable"))?;
    if entries.len() != source.criteria.len() || !plan.ac_mappings.is_empty() {
        return Err(blocked(
            "Exact complete integration catalog without active imported evidence required",
        ));
    }
    let mut checks = BTreeSet::new();
    let mut bindings = vec![];
    for (index, (criterion, entry)) in source.criteria.iter().zip(entries).enumerate() {
        if entry.criterion_id != criterion.criterion_id
            || entry.methods.len() != criterion.methods.len()
        {
            return Err(blocked(
                "Integration criterion or ordered option coverage differs",
            ));
        }
        for (order, (original, method)) in criterion.methods.iter().zip(&entry.methods).enumerate()
        {
            if method.id != original.id
                || method.kind != AcceptanceMethodKind::IntegrationCheck
                || method.task_ids != criterion.task_ids
                || !checks.insert(method.id.clone())
            {
                return Err(blocked(
                    "Integrated option identity, order or responsible scope differs",
                ));
            }
            validate_option(plan, criterion, original, method)?;
            bindings.push(json!({"criterionId":entry.criterion_id,"criterionOrder":index,"mappingKey":criterion.source_key,"mappingDigest":criterion.source_digest,"methodId":method.id,"methodOrder":order,"sourceMethodDigest":original.source_digest,"nativeMethodDigest":hash(method)?,"sourceSelectionPolicy":criterion.method_selection,"integrationSource":source.source,"verdict":"nativeCompletionConfirmed"}));
        }
    }
    let mut task_plan = plan.clone();
    task_plan.checks.retain(|check| !checks.contains(&check.id));
    catalog::validate_task_checks(&task_plan)?;
    if plan
        .checks
        .iter()
        .map(|check| &check.id)
        .collect::<BTreeSet<_>>()
        .len()
        != plan.checks.len()
    {
        return Err(blocked("Integrated Check IDs must be unique"));
    }
    Ok(bindings)
}
pub(super) fn require_origin(
    conn: &rusqlite::Connection,
    card: &str,
    manifest: &Manifest,
) -> Result<()> {
    let import = crate::workflow_board_repo::get_cli_import_by_card(conn, card)?
        .ok_or_else(|| blocked("Integration source import unavailable"))?;
    let provenance: Value = serde_json::from_str(&import.import_provenance_json)
        .map_err(|_| blocked("Integration source inventory malformed"))?;
    let files: Vec<WorkflowBoardCliSourceInput> = serde_json::from_value(
        provenance
            .pointer("/sourceInputManifest/files")
            .cloned()
            .ok_or_else(|| blocked("Integration source inventory unavailable"))?,
    )
    .map_err(|_| blocked("Integration source inventory malformed"))?;
    crate::workflow_board_repo::cli_adoption_integration_source::plan_binding(
        manifest,
        &format!(
            "{}/workflow/plan-approval.yaml",
            import.source_cli_dir.trim_end_matches('/')
        ),
        &files,
    )?;
    Ok(())
}

fn validate_option(
    plan: &Plan,
    criterion: &crate::workflow_board_repo::cli_adoption_integration_source::IntegrationCriterion,
    original: &crate::workflow_board_repo::cli_adoption_integration_source::IntegrationMethod,
    method: &legion_contracts::workflow_board::AcceptanceMethodOption,
) -> Result<()> {
    let expected = if original.expected_observation == "exit code 0" {
        WorkflowBoardExpectedObservation::ExitCode { exit_code: 0 }
    } else {
        WorkflowBoardExpectedObservation::CheckObservation {
            text: original.expected_observation.clone(),
        }
    };
    let operational = method.operational_mapping().map_err(blocked)?;
    let procedure = operational
        .acceptance_procedure
        .as_ref()
        .ok_or_else(|| blocked("Integration requires explicit native procedure qualifications"))?;
    let mut mapping = operational.clone();
    mapping.acceptance_procedure = None;
    if serde_json::to_value(mapping).map_err(|_| blocked("Integration mapping unavailable"))?
        != json!({"criterionId":criterion.criterion_id,"method":"automated","checkIds":[original.id]})
        || procedure.id != original.id
        || procedure.expected_observation != expected
        || procedure.phase
            != legion_contracts::workflow_board::WorkflowBoardAcceptancePhase::PreDelivery
        || procedure.boundary
            != legion_contracts::workflow_board::WorkflowBoardAcceptanceBoundary::Real
        || !procedure.fixtures.is_empty()
        || procedure.applicability_condition != criterion.not_applicable_when
        || procedure.observation_window.is_some()
    {
        return Err(blocked(
            "Integrated procedure source observation, applicability or explicit local boundary differs",
        ));
    }
    let check = plan
        .checks
        .iter()
        .find(|check| check.id == original.id)
        .ok_or_else(|| blocked("Exact integration Check unavailable"))?;
    if check.argv != original.argv
        || check.owner_task_id.is_some()
        || check.criterion_id.as_deref() != Some(criterion.criterion_id.as_str())
        || check.description.as_deref() != Some(original.expected_observation.as_str())
    {
        return Err(blocked(
            "Integrated Check cannot substitute a task-local check or command",
        ));
    }
    Ok(())
}

pub(super) fn source_draft(
    draft: &Draft,
    manifest: &Manifest,
    expected_path: &str,
    captured: &[WorkflowBoardCliSourceInput],
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliIntegrationCatalogDraft> {
    use legion_contracts::workflow_board::{
        WorkflowBoardCliIntegrationCatalogDraft as Output,
        WorkflowBoardCliIntegrationCriterionDraft as Criterion,
        WorkflowBoardCliIntegrationMethodDraft as Method,
        WorkflowBoardCliIntegrationNativeField as Field,
    };
    let source = crate::workflow_board_repo::cli_adoption_integration_source::assess_source(
        manifest,
        expected_path,
        captured,
    )?;
    validate_source_boundary(draft, manifest, &source)?;
    let history = catalog::history(draft, manifest)?;
    let criteria = source
        .criteria
        .into_iter()
        .map(|criterion| {
            let methods = criterion
                .methods
                .into_iter()
                .map(|method| Method {
                    id: method.id,
                    kind: AcceptanceMethodKind::IntegrationCheck,
                    source_command: method.source_command,
                    argv: method.argv,
                    expected_observation: if method.expected_observation == "exit code 0" {
                        WorkflowBoardExpectedObservation::ExitCode { exit_code: 0 }
                    } else {
                        WorkflowBoardExpectedObservation::CheckObservation {
                            text: method.expected_observation,
                        }
                    },
                    source_digest: method.source_digest,
                })
                .collect();
            let method_selection = serde_json::from_value(json!(criterion.method_selection))
                .map_err(|_| blocked("Integration source selection policy malformed"))?;
            Ok(Criterion {
                criterion_id: criterion.criterion_id,
                task_ids: criterion.task_ids,
                not_applicable_when: criterion.not_applicable_when,
                method_selection,
                source_key: criterion.source_key,
                source_digest: criterion.source_digest,
                methods,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let output = Output {
        source_digest: draft.source_digest.clone(),
        manifest_digest: manifest.digest.clone(),
        historical_digest: history.digest.clone(),
        integration_source: source.source,
        required_local_fields: vec![
            Field::Procedure,
            Field::Phase,
            Field::Boundary,
            Field::Fixtures,
            Field::Route,
        ],
        criteria,
    };
    if serde_json::to_vec(&output)
        .map_err(|_| blocked("Integration draft cannot be encoded"))?
        .len()
        > 256 * 1024
    {
        return Err(blocked("Integration draft exceeds256KiB"));
    }
    Ok(output)
}

pub(super) fn validate_pending(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<()> {
    if !plan.ac_mappings.is_empty()
        || plan
            .acceptance_method_catalog
            .as_ref()
            .is_some_and(|entries| !entries.is_empty())
    {
        return Err(blocked(
            "Pending integration input cannot invent native procedure or acceptance authority",
        ));
    }
    let prefix = draft
        .preparation_source
        .path
        .split_once("/workflow/")
        .map(|(prefix, _)| prefix)
        .ok_or_else(|| blocked("Integration source path unavailable"))?;
    let row = manifest
        .obligations
        .iter()
        .find(|row| row.key == "integrationSource/planApproval")
        .ok_or_else(|| blocked("Integration source capture unavailable"))?;
    source_draft(
        draft,
        manifest,
        &format!("{prefix}/workflow/plan-approval.yaml"),
        &row.source_refs,
    )?;
    catalog::validate_task_checks(plan)
}

fn validate_source_boundary(
    draft: &Draft,
    manifest: &Manifest,
    source: &crate::workflow_board_repo::cli_adoption_integration_source::IntegrationSourceCatalog,
) -> Result<()> {
    use legion_contracts::workflow_board::{
        WorkflowBoardCliPlanSourceObligationKind as PlanKind,
        WorkflowBoardCliSourceObligationKind as SpecKind,
    };
    let spec = draft
        .spec_obligations
        .as_ref()
        .ok_or_else(|| blocked("Integration source Spec criteria unavailable"))?;
    let criteria: Vec<_> = spec
        .obligations
        .iter()
        .filter(|row| row.kind == SpecKind::Criterion)
        .filter_map(|row| row.payload.as_ref())
        .collect();
    if criteria.len() != source.criteria.len() {
        return Err(blocked(
            "Integration source must cover every exact Spec criterion",
        ));
    }
    let mut check_ids = BTreeSet::new();
    for criterion in &source.criteria {
        let matching: Vec<_> = criteria
            .iter()
            .filter(|raw| raw["id"] == criterion.criterion_id)
            .collect();
        let [raw] = matching.as_slice() else {
            return Err(blocked(
                "Integration source criterion is foreign or ambiguous",
            ));
        };
        if raw
            .get("notApplicableWhen")
            .filter(|v| !v.is_null())
            .cloned()
            != criterion.not_applicable_when.as_ref().map(|v| json!(v))
        {
            return Err(blocked(
                "Integration source applicability differs from its exact Spec criterion",
            ));
        }
        for method in &criterion.methods {
            if !check_ids.insert(&method.id) {
                return Err(blocked(
                    "Integration source method IDs require distinct native Check identities across criteria",
                ));
            }
            for task in manifest
                .obligations
                .iter()
                .filter(|row| row.kind == PlanKind::Task)
                .filter_map(|row| row.payload.as_ref())
            {
                if task
                    .pointer("/contract/verificationCommands")
                    .and_then(Value::as_array)
                    .is_some_and(|commands| {
                        commands
                            .iter()
                            .filter_map(Value::as_str)
                            .filter_map(legion_contracts::workflow_board::cli_literal_argv)
                            .any(|argv| argv == method.argv)
                    })
                {
                    return Err(blocked(
                        "Integration source commands must have a distinct integrated Check boundary, never a task-local command substitute",
                    ));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn contains_integration(plan: &Plan) -> bool {
    plan.acceptance_method_catalog
        .as_ref()
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry
                    .methods
                    .iter()
                    .any(|method| method.kind == AcceptanceMethodKind::IntegrationCheck)
            })
        })
}
