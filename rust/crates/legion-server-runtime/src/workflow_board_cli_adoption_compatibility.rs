#[path = "workflow_board_cli_method_input.rs"]
mod method_input;
use crate::workflow_board_cli_scan::ScannedCliProject;
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionBlocker as Blocker,
    WorkflowBoardCliAdoptionCompatibility as Assessment,
    WorkflowBoardCliAdoptionCompatibilityVerdict as Verdict,
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliAdoptionSchema,
    WorkflowBoardCliIntegrationCatalogDraft as IntegrationCatalog,
    WorkflowBoardCliMixedCatalogDraft as MixedCatalog,
    WorkflowBoardCliNativePreparationProposal as Proposal,
    WorkflowBoardCliRequiredNativeInput as RequiredInput, WorkflowBoardCliSourceInput,
    WorkflowBoardPlanDocument as Plan, WorkflowBoardPlanningStrategy as Strategy,
    WorkflowBoardPreparationArtifact, WorkflowBoardRequestError as Error,
    WorkflowBoardTaskTestingIntent, WorkflowBoardTaskTestingMethod,
};
use serde_json::{Value, json};

fn blocker(field: &str, code: &str, message: &str) -> Blocker {
    Blocker {
        field: field.chars().take(256).collect(),
        code: code.into(),
        message: message.chars().take(512).collect(),
    }
}

pub(crate) fn assess(scan: &ScannedCliProject) -> Result<Option<Assessment>, Error> {
    let Some(proposal) = scan
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == scan.spec_id)
        .and_then(|entry| entry.preparation_review.as_ref())
        .and_then(|review| review.native_preparation_proposal.as_ref())
    else {
        let mut result = Assessment {
            assurance_source: crate::workflow_board_cli_assurance_source::capture(scan)?,
            integration_catalog_draft: None,
            mixed_catalog_draft: None,
            method_catalog_draft: None,
            required_native_inputs: vec![],
            schema_version: "legioncode-cli-adoption-compatibility/v1".into(),
            source_digest: scan.source_digest.clone(),
            proposal_digest: None,
            spec_manifest_digest: None,
            plan_manifest_digest: None,
            verdict: Verdict::Unsupported,
            blockers: vec![blocker(
                "preparation",
                "source_proposal_unavailable",
                "A complete typed policy-2 preparation proposal is required for native draft adoption",
            )],
            compatibility_digest: String::new(),
        };
        result.compatibility_digest = legion_workflows::sha256_prefixed(
            &serde_json::to_vec(&result)
                .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?,
        );
        return Ok(Some(result));
    };
    let proposal_digest = legion_workflows::sha256_prefixed(
        &serde_json::to_vec(proposal)
            .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?,
    );
    let mut result = Assessment {
        assurance_source: None,
        integration_catalog_draft: None,
        mixed_catalog_draft: None,
        method_catalog_draft: None,
        required_native_inputs: vec![],
        schema_version: "legioncode-cli-adoption-compatibility/v1".into(),
        source_digest: scan.source_digest.clone(),
        proposal_digest: Some(proposal_digest.clone()),
        spec_manifest_digest: None,
        plan_manifest_digest: None,
        verdict: Verdict::Unsupported,
        blockers: vec![],
        compatibility_digest: String::new(),
    };
    match draft(scan, proposal, &proposal_digest) {
        Ok(draft) => {
            result.assurance_source.clone_from(&draft.assurance_source);
            result.spec_manifest_digest = draft.spec_obligations.as_ref().map(|m| m.digest.clone());
            result.plan_manifest_digest = draft.plan_obligations.as_ref().map(|m| m.digest.clone());
            classify(scan, proposal, &draft, &mut result);
        }
        Err(error) => result.blockers.push(blocker(
            "source",
            "source_manifest_unavailable",
            &error.message,
        )),
    }
    result.compatibility_digest = legion_workflows::sha256_prefixed(
        &serde_json::to_vec(&result)
            .map_err(|e| crate::workflow_board_types::internal(e.to_string()))?,
    );
    Ok(Some(result))
}

fn classify(scan: &ScannedCliProject, proposal: &Proposal, draft: &Draft, result: &mut Assessment) {
    if let Ok(plan) = pending_assurance_plan(scan, proposal, draft) {
        result.required_native_inputs = required_plan_inputs(&plan);
        result
            .required_native_inputs
            .push(RequiredInput::ComponentAssurance);
        if draft.plan_obligations.as_ref().is_some_and(legion_persistence::workflow_board_repo::cli_adoption_method_completion::has_source_automated_method)
            && let Ok((catalog, _)) = project_mixed_input_plan(draft, &proposal.plan_preparation_artifacts) {
            result.required_native_inputs.push(RequiredInput::MixedMethods);
            result.mixed_catalog_draft = Some(catalog);
        }
    } else {
        match supported(scan, proposal, draft) {
            Ok(plan) => result.required_native_inputs = required_plan_inputs(&plan),
            Err(message) => match method_input::project(scan, proposal, draft) {
                Ok((catalog, plan)) => {
                    result.required_native_inputs = required_plan_inputs(&plan);
                    result
                        .required_native_inputs
                        .push(RequiredInput::AcceptanceMethods);
                    result.method_catalog_draft = Some(catalog);
                }
                Err(error) => match preview_integration_input(scan, proposal, draft) {
                    Ok((catalog, plan)) => {
                        result.required_native_inputs = required_plan_inputs(&plan);
                        result
                            .required_native_inputs
                            .push(RequiredInput::IntegrationMethods);
                        result.integration_catalog_draft = Some(catalog);
                    }
                    Err(integration) => match preview_mixed_input(scan, proposal, draft) {
                        Ok((catalog, plan)) => {
                            result.required_native_inputs = required_plan_inputs(&plan);
                            result
                                .required_native_inputs
                                .push(RequiredInput::MixedMethods);
                            result.mixed_catalog_draft = Some(catalog);
                        }
                        Err(mixed) => {
                            result.blockers.push(blocker(
                                "source",
                                "unsupported_native_mapping",
                                &format!("{message}; {error}; {integration}; {mixed}"),
                            ));
                            return;
                        }
                    },
                },
            },
        }
    }
    result.verdict = if result.required_native_inputs.is_empty() {
        Verdict::SupportedDraft
    } else {
        for input in &result.required_native_inputs {
            result.blockers.push(required_input_detail(*input));
        }
        Verdict::NeedsNativeInput
    };
}

fn required_input_detail(input: RequiredInput) -> Blocker {
    match input {
        RequiredInput::AcceptanceMethods => blocker(
            "acceptanceMethods",
            "native_method_inputs_required",
            "Source acceptance methods require authored local observation and fixture details.",
        ),
        RequiredInput::IntegrationMethods => blocker(
            "acceptanceMethods",
            "native_integration_methods_required",
            "Source integration Checks require authored local procedure and real pre-delivery boundary details.",
        ),
        RequiredInput::MixedMethods => blocker(
            "acceptanceMethods",
            "native_mixed_methods_required",
            "Confirm the local criteria for each approved task Check and human observation method.",
        ),
        RequiredInput::ComponentAssurance => blocker(
            "acceptanceMethods",
            "native_component_assurance_required",
            "Bind a trusted component asset to the exact source criterion before approving the Spec. A fresh native result is required for change acceptance.",
        ),
        RequiredInput::OrderedTesting => blocker(
            "tasks.testingIntent.orderEvidence",
            "native_ordered_testing_required",
            "Bind the exact Check and test and implementation paths for each ordered testing task before confirming the Plan.",
        ),
        RequiredInput::RiskProbeExit => blocker(
            "strategy.risk.probeExitCriterion",
            "native_probe_exit_required",
            "Author the probe task's exact native exit Check before confirming the Plan.",
        ),
        RequiredInput::RetirementChecks => blocker(
            "strategy.migration",
            "native_retirement_checks_required",
            "Choose compatibility and transition tasks and their exact Checks before confirming the Plan.",
        ),
    }
}

fn preview_integration_input(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    draft: &Draft,
) -> Result<(IntegrationCatalog, Plan), String> {
    supported_spec(scan, proposal, draft)?;
    project_integration_input_plan(
        draft,
        &proposal.plan_preparation_artifacts,
        &scan.source_cli_dir,
        &scan.source_input_manifest.files,
    )
}

pub(crate) fn project_integration_input_plan(
    draft: &Draft,
    artifacts: &[WorkflowBoardPreparationArtifact],
    cli_dir: &str,
    inventory: &[WorkflowBoardCliSourceInput],
) -> Result<(IntegrationCatalog, Plan), String> {
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or("Exact Plan obligations unavailable")?;
    let path = format!(
        "{}/workflow/plan-approval.yaml",
        cli_dir.trim_end_matches('/')
    );
    let catalog = legion_persistence::workflow_board_repo::cli_adoption_method_completion::integration_source_draft(
        draft, manifest, &path, inventory,
    ).map_err(|e| e.to_string())?;
    let checks = method_input::task_checks(&project_tasks(draft)?)?;
    let plan = project_plan_body(draft, artifacts, &checks, &[])?;
    assess_source_plan(&plan, draft, true)?;
    Ok((catalog, plan))
}

fn preview_mixed_input(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    draft: &Draft,
) -> Result<(MixedCatalog, Plan), String> {
    supported_spec(scan, proposal, draft)?;
    method_input::validate_history(
        draft,
        &scan.source_cli_dir,
        &scan.source_input_manifest.files,
    )?;
    project_mixed_input_plan(draft, &proposal.plan_preparation_artifacts)
}

pub(crate) fn project_mixed_input_plan(
    draft: &Draft,
    artifacts: &[WorkflowBoardPreparationArtifact],
) -> Result<(MixedCatalog, Plan), String> {
    use legion_persistence::workflow_board_repo::cli_adoption_method_completion as completion;
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or("Exact Plan obligations unavailable")?;
    let catalog = completion::mixed_source_draft(draft, manifest).map_err(|e| e.to_string())?;
    let checks = method_input::task_checks(&project_tasks(draft)?)?;
    let plan = project_plan_body(draft, artifacts, &checks, &[])?;
    assess_source_plan(&plan, draft, true)?;
    completion::validate_mixed_input_plan(draft, manifest, &plan).map_err(|e| e.to_string())?;
    if serde_json::to_vec(&(&catalog, &plan))
        .map_err(|_| "Mixed method input draft cannot be encoded")?
        .len()
        > 256 * 1024
    {
        return Err("Mixed method input draft exceeds 256 KiB".into());
    }
    Ok((catalog, plan))
}

fn required_plan_inputs(plan: &Plan) -> Vec<RequiredInput> {
    let metadata = plan.strategy_metadata.as_ref();
    let mut inputs = match plan.strategy {
        Some(Strategy::RiskFirst)
            if metadata.is_none_or(|m| m.probe_exit_criterion().is_none()) =>
        {
            vec![RequiredInput::RiskProbeExit]
        }
        Some(Strategy::ExpandContract)
            if metadata.is_none_or(|m| {
                m.retirement_gate()
                    .is_none_or(|gate| gate.task_checks.is_empty())
            }) =>
        {
            vec![RequiredInput::RetirementChecks]
        }
        _ => vec![],
    };
    if plan.tasks.iter().any(|task| {
        matches!(
            task.testing_method,
            WorkflowBoardTaskTestingMethod::TestFirst
                | WorkflowBoardTaskTestingMethod::RegressionFirst
        ) && task
            .testing_intent
            .as_ref()
            .is_none_or(|intent| WorkflowBoardTaskTestingIntent::order_evidence(intent).is_none())
    }) {
        inputs.push(RequiredInput::OrderedTesting);
    }
    inputs
}

pub(crate) fn assess_source_plan(
    plan: &Plan,
    draft: &Draft,
    pending_methods: bool,
) -> Result<(), String> {
    use legion_persistence::workflow_board_repo::cli_adoption_plan_mapping as mapping;
    if pending_methods || !required_plan_inputs(plan).is_empty() {
        mapping::assess_pending_source_proposal(plan, draft, pending_methods)
    } else {
        mapping::assess_proposal(plan, draft)
    }
    .map_err(|e| e.to_string())
}

fn draft(scan: &ScannedCliProject, proposal: &Proposal, digest: &str) -> Result<Draft, Error> {
    Ok(Draft {
        historical_method_choices: Some(crate::workflow_board_cli_method_history::capture(scan)?),
        assurance_source: crate::workflow_board_cli_assurance_source::capture(scan)?,
        schema_version: WorkflowBoardCliAdoptionSchema::V1,
        source_digest: scan.source_digest.clone(),
        preparation_proposal_digest: digest.into(),
        preparation_source: proposal.source.clone(),
        artifact_identity_rule: proposal.artifact_identity_rule.clone(),
        adopted_by: String::new(),
        adopted_at: String::new(),
        authority_digest: String::new(),
        blockers: vec![],
        spec_obligations: Some(crate::workflow_board_cli_spec_obligations::build(
            scan, proposal, digest,
        )?),
        plan_obligations: Some(crate::workflow_board_cli_plan_obligations::build(
            scan, proposal, digest,
        )?),
    })
}

fn supported_spec(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    draft: &Draft,
) -> Result<(), String> {
    assess_spec_with_assurance(scan, proposal, draft, false)
}

fn assess_spec_with_assurance(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    draft: &Draft,
    pending_assurance: bool,
) -> Result<(), String> {
    if let Some(history) = &scan.assistance_history
        && !history.compatibility_blockers.is_empty()
    {
        return Err(history.compatibility_blockers.join("; "));
    }
    if !crate::workflow_board_cli_preparation_decisions::compatible_source(scan, proposal, draft)? {
        return Err("Captured preparation inputs must be complete and current before this bounded draft adoption route".into());
    }
    if proposal.source.policy_version != 2
        || scan
            .unsupported_policies
            .iter()
            .any(|policy| {
                crate::workflow_board_cli_assurance_source::relevant_policy(scan, policy)
                    && !(pending_assurance && policy.category == "assurance" && policy.key == "workflow.assurance"
                        && draft.assurance_source.as_ref().is_some_and(|source| {
                            source.records.iter().any(|row| row.source_path == policy.source_path
                                && row.source_pointer.is_empty()
                                && row.source_spec_id.as_deref() == Some(source.spec_id.as_str())
                                && matches!(row.kind,
                                    legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceKind::Plan
                                        | legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceKind::Approval))
                        }))
            })
        || !scan.task_scope_refusals.is_empty()
        || scan
            .tasks
            .iter()
            .any(|task| task.contract_refusal.is_some())
    {
        return Err(
            "Unsupported assurance, task scope or source policy prevents public draft adoption"
                .into(),
        );
    }
    if !scan.active_locks.is_empty() || !scan.stale_locks.is_empty() {
        return Err("CLI source locks must be resolved before draft adoption".into());
    }
    let spec = json!({"preparationObligations":proposal.spec_preparation_obligations,"acceptanceCriteria":scan.acceptance_criteria,"constraints":scan.constraints});
    legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::assess_proposal(
        &scan.title,
        &scan.brief,
        &spec,
        draft,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn pending_assurance_plan(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    draft: &Draft,
) -> Result<Plan, String> {
    crate::workflow_board_component_assurance::factory::draft_selections(draft)?;
    assess_spec_with_assurance(scan, proposal, draft, true)?;
    let plan = project_assurance_plan(draft, &proposal.plan_preparation_artifacts, &[])?;
    assess_source_plan(&plan, draft, true)?;
    Ok(plan)
}

fn supported(scan: &ScannedCliProject, proposal: &Proposal, draft: &Draft) -> Result<Plan, String> {
    supported_spec(scan, proposal, draft)?;
    let plan = project_plan(draft, &proposal.plan_preparation_artifacts)?;
    assess_source_plan(&plan, draft, false)?;
    Ok(plan)
}

fn payload<'a>(draft: &'a Draft, key: &str) -> Result<&'a Value, String> {
    draft
        .plan_obligations
        .as_ref()
        .and_then(|m| m.obligations.iter().find(|row| row.key == key))
        .and_then(|row| row.payload.as_ref())
        .ok_or_else(|| format!("Exact source field {key} is unavailable"))
}

pub(crate) fn project_plan(
    draft: &Draft,
    preparation_artifacts: &[WorkflowBoardPreparationArtifact],
) -> Result<Plan, String> {
    let (checks, mappings) = project_methods(draft)?;
    project_plan_body(draft, preparation_artifacts, &checks, &mappings)
}

pub(crate) fn project_assurance_plan(
    draft: &Draft,
    artifacts: &[WorkflowBoardPreparationArtifact],
    bindings: &[legion_persistence::workflow_board_repo::cli_component_assurance::Binding],
) -> Result<Plan, String> {
    let checks = method_input::task_checks(&project_tasks(draft)?)?;
    let mut plan = project_plan_body(draft, artifacts, &checks, &[])?;
    if !bindings.is_empty() && !draft.plan_obligations.as_ref().is_some_and(legion_persistence::workflow_board_repo::cli_adoption_method_completion::has_source_automated_method) {
        plan.acceptance_method_catalog = Some(
            legion_persistence::workflow_board_repo::cli_adoption_assurance_method::catalog_for_bindings(draft, bindings)
                .map_err(|error| error.to_string())?,
        );
    }
    Ok(plan)
}
fn project_plan_body(
    draft: &Draft,
    preparation_artifacts: &[WorkflowBoardPreparationArtifact],
    checks: &[Value],
    mappings: &[Value],
) -> Result<Plan, String> {
    let strategy =
        legion_persistence::workflow_board_repo::cli_adoption_strategy::map_source_strategy(
            &payload(draft, "strategy")?["value"],
        )
        .map_err(|error| error.to_string())?;
    let plan = json!({"lenses":[],"alternatives":[],"alternativesRevisionCount":0,"selectedAlternativeId":null,"selectionRationale":null,"planDigest":null,"tasksDigest":null,"updatedAt":draft.adopted_at,"strategy":strategy.strategy,"strategyRationale":strategy.strategy_rationale,"strategyMetadata":strategy.strategy_metadata,"granularity":strategy.granularity,"tasks":project_tasks(draft)?,"checks":checks,"acMappings":mappings,"preparationArtifacts":preparation_artifacts});
    serde_json::from_value(plan)
        .map_err(|_| "Source fields cannot form a typed native Plan without invented values".into())
}

fn project_tasks(draft: &Draft) -> Result<Vec<Value>, String> {
    use legion_contracts::workflow_board::WorkflowBoardCliPlanSourceObligationKind as Kind;
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or("Plan source unavailable")?;
    let mut tasks = vec![];
    for row in manifest.obligations.iter().filter(|r| r.kind == Kind::Task) {
        let source = row.payload.as_ref().ok_or("Task source unavailable")?;
        let id = source["id"].as_str().ok_or("Task identity unavailable")?;
        let methods: Vec<_> = manifest
            .obligations
            .iter()
            .filter(|r| r.kind == Kind::AcceptanceMethod && r.key.starts_with("testingMethods/"))
            .filter_map(|r| r.payload.as_ref())
            .filter(|m| m["taskId"] == id)
            .collect();
        if methods.len() != 1 {
            return Err("Every source task requires one exact native testing method".into());
        }
        let method = methods[0];
        let commands = source["contract"]["verificationCommands"]
            .as_array()
            .ok_or("Explicit source verification commands unavailable")?
            .iter()
            .map(|v| {
                v.as_str()
                    .and_then(legion_contracts::workflow_board::cli_literal_argv)
                    .ok_or("Source command cannot be represented as direct argv")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut task = json!({"taskId":id,"title":source["title"],"filesAllowed":source["contract"]["filesAllowed"],"filesForbidden":source["contract"]["filesForbidden"],"expectedArtifacts":source["contract"]["expectedArtifacts"],"verificationCommands":commands,"testingMethod":method["method"],"testingIntent":{"behavior":method["behavior"],"testInterface":method["testInterface"]}});
        let limitations = method["limitations"]
            .as_array()
            .ok_or("Testing limitations unavailable")?;
        match limitations.as_slice() {
            [] => {}
            [limitation] => task["testingLimitations"] = limitation.clone(),
            _ => {
                return Err(
                    "Testing limitations need an exact single native text representation".into(),
                );
            }
        }
        for key in ["parentId", "blockedBy", "blocks"] {
            if let Some(value) = source.get(key) {
                task[key] = value.clone();
            }
        }
        tasks.push(task);
    }
    Ok(tasks)
}

fn project_methods(draft: &Draft) -> Result<(Vec<Value>, Vec<Value>), String> {
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or("Plan source unavailable")?;
    let mut checks = vec![];
    let mut mappings = vec![];
    for row in manifest
        .obligations
        .iter()
        .filter(|r| r.key.starts_with("acceptanceMappings/"))
    {
        let source = row
            .payload
            .as_ref()
            .ok_or("Source acceptance mapping unavailable")?;
        let methods = source["methods"]
            .as_array()
            .filter(|m| m.len() == 1)
            .ok_or("Only one exact source Check method is supported")?;
        let method = &methods[0];
        let argv = method["command"]
            .as_str()
            .and_then(legion_contracts::workflow_board::cli_literal_argv)
            .ok_or("Source Check command cannot be represented as direct argv")?;
        checks.push(json!({"id":method["id"],"ownerTaskId":method["taskId"],"argv":argv,"criterionId":source["criterionId"],"description":method["expectedObservation"]}));
        mappings.push(json!({"criterionId":source["criterionId"],"method":"automated","checkIds":[method["id"]]}));
    }
    Ok((checks, mappings))
}

pub(crate) fn project_method_input_plan(
    draft: &Draft,
    artifacts: &[WorkflowBoardPreparationArtifact],
) -> Result<
    (
        legion_contracts::workflow_board::WorkflowBoardCliMethodCatalogDraft,
        Plan,
    ),
    String,
> {
    method_input::project_saved(draft, artifacts)
}
