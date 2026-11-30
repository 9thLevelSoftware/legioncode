use super::{CardPlanningDetail, Draft, Kind, Manifest, Plan, Result, Value, blocked, json, keys};
use std::collections::BTreeSet;
pub(super) fn validate(
    planning: Option<&CardPlanningDetail>,
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
) -> Result<()> {
    if plan
        .acceptance_method_catalog
        .as_ref()
        .is_some_and(|catalog| !catalog.is_empty())
    {
        return validate_completed_catalog(planning, plan, draft, manifest, covered);
    }
    let mappings: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| {
            row.kind == Kind::AcceptanceMethod && row.key.starts_with("acceptanceMappings/")
        })
        .collect();
    if mappings.is_empty()
        || mappings.len() != plan.ac_mappings.len()
        || planning.is_some_and(|planning| mappings.len() != planning.ac_evidence.len())
        || mappings.len() != plan.checks.len()
        || planning.is_some_and(|planning| mappings.len() != planning.planned_checks.len())
    {
        return Err(blocked(
            "Exact sole-method Check and criterion coverage is required",
        ));
    }
    let mut criteria = BTreeSet::new();
    let mut checks = BTreeSet::new();
    for obligation in mappings {
        let source = obligation
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Source acceptance mapping unavailable"))?;
        let (id, method) = source_method(source)?;
        require_unconditional(draft, id)?;
        if !criteria.insert(id) {
            return Err(blocked("Duplicate source criterion mapping"));
        }
        let task = method["taskId"]
            .as_str()
            .ok_or_else(|| blocked("Task-check owner unavailable"))?;
        if source["taskIds"] != json!([task]) {
            return Err(blocked("Source method task scope differs"));
        }
        let argv = method["command"]
            .as_str()
            .and_then(legion_contracts::workflow_board::cli_literal_argv)
            .ok_or_else(|| blocked("Source acceptance command is not losslessly representable"))?;
        let task = plan
            .tasks
            .iter()
            .find(|native| native.task_id == task)
            .ok_or_else(|| blocked("Source method task is foreign"))?;
        if !task
            .verification_commands
            .as_ref()
            .is_some_and(|commands| commands.contains(&argv))
        {
            return Err(blocked(
                "Source method is not the responsible task's exact command",
            ));
        }
        let check_id = method["id"]
            .as_str()
            .ok_or_else(|| blocked("Source method identity unavailable"))?;
        let check = plan
            .checks
            .iter()
            .find(|check| check.id == check_id)
            .ok_or_else(|| blocked("Native exact method Check is missing"))?;
        let mapping = plan
            .ac_mappings
            .iter()
            .find(|mapping| mapping.criterion_id == id)
            .ok_or_else(|| blocked("Native criterion mapping is missing"))?;
        if !checks.insert(check_id)
            || check.argv != argv
            || check.criterion_id.as_deref() != Some(id)
            || check.owner_task_id.as_deref() != Some(task.task_id.as_str())
            || check.description.as_deref() != Some("exit code 0")
            || serde_json::to_value(mapping).map_err(|_| blocked("Native mapping unavailable"))?
                != json!({"criterionId":id,"method":"automated","checkIds":[check_id]})
        {
            return Err(blocked(
                "Native Check observation, identity or acceptance procedure differs",
            ));
        }
        if let Some(planning) = planning {
            relational(planning, check, id, &argv)?;
        }
        covered.insert(obligation.key.clone());
    }
    for obligation in manifest
        .obligations
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod && row.key.starts_with("testingMethods/"))
    {
        covered.insert(obligation.key.clone());
    }
    Ok(())
}

fn relational(
    planning: &CardPlanningDetail,
    check: &legion_contracts::workflow_board::WorkflowBoardPlannedCheck,
    id: &str,
    argv: &[String],
) -> Result<()> {
    let check_id = check.id.as_str();
    let relational = planning
        .planned_checks
        .iter()
        .find(|row| row.check_id == check_id)
        .ok_or_else(|| blocked("Relational Check missing"))?;
    let evidence = planning
        .ac_evidence
        .iter()
        .find(|row| row.criterion_id == id)
        .ok_or_else(|| blocked("Relational mapping missing"))?;
    if serde_json::from_str::<Value>(&relational.argv_json).ok() != Some(json!(argv))
        || relational.owner_task_id != check.owner_task_id
        || relational.label != check.description
        || evidence.method != "automated"
        || serde_json::from_str::<Value>(&evidence.check_ids_json).ok() != Some(json!([check_id]))
        || evidence.command_argv_json.is_some()
        || evidence.procedure.is_some()
        || evidence.acceptance_procedure_json.is_some()
        || evidence.evidence_ref.is_some()
        || evidence.external_source.is_some()
    {
        return Err(blocked(
            "Relational Check or acceptance method differs from authored Plan",
        ));
    }
    Ok(())
}

fn source_method(source: &Value) -> Result<(&str, &Value)> {
    keys(
        source,
        &["criterionId", "taskIds", "methods", "methodSelection"],
    )?;
    if source
        .get("methodSelection")
        .is_some_and(|value| value != "sole_method")
    {
        return Err(blocked(
            "Alternative method selection requires a separate exact mapping",
        ));
    }
    let id = source["criterionId"]
        .as_str()
        .ok_or_else(|| blocked("Source criterion unavailable"))?;
    let methods = source["methods"]
        .as_array()
        .filter(|methods| methods.len() == 1)
        .ok_or_else(|| blocked("Only a sole exact task Check method is supported"))?;
    let method = &methods[0];
    keys(
        method,
        &["id", "kind", "taskId", "command", "expectedObservation"],
    )?;
    if method["kind"] != "task_check" || method["expectedObservation"] != "exit code 0" {
        return Err(blocked(
            "Source procedure, assurance, applicability or observation is not exactly supported",
        ));
    }
    Ok((id, method))
}

fn require_unconditional(draft: &Draft, id: &str) -> Result<()> {
    if draft.spec_obligations.as_ref().is_none_or(|spec| {
        spec.obligations.iter().any(|row| {
            row.payload.as_ref().is_some_and(|value| {
                value.get("id").and_then(Value::as_str) == Some(id)
                    && value.get("notApplicableWhen").is_some()
            })
        })
    }) {
        return Err(blocked(
            "Conditional applicability requires a separately completed native procedure",
        ));
    }
    Ok(())
}

fn validate_completed_catalog(
    planning: Option<&CardPlanningDetail>,
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
) -> Result<()> {
    if plan
        .acceptance_method_catalog
        .as_ref()
        .is_some_and(|entries| {
            entries.iter().any(|entry| {
                entry.methods.iter().any(|method| {
                    method.kind == legion_contracts::workflow_board::AcceptanceMethodKind::Assurance
                })
            })
        })
    {
        crate::workflow_board_repo::cli_adoption_assurance_method::validate_source_catalog(
            draft, manifest, plan,
        )?;
    } else {
        crate::workflow_board_repo::cli_adoption_method_completion::validate_source_catalog(
            draft, manifest, plan,
        )?;
    }
    if let Some(planning) = planning {
        crate::workflow_board_repo::method_catalog::validate(planning)?;
        if planning.planned_checks.len() != plan.checks.len() {
            return Err(blocked("Relational task Check coverage differs"));
        }
        for check in &plan.checks {
            let current = planning
                .planned_checks
                .iter()
                .find(|r| r.check_id == check.id)
                .ok_or_else(|| blocked("Exact task Check is missing"))?;
            if current.owner_task_id != check.owner_task_id
                || current.label != check.description
                || serde_json::from_str::<Value>(&current.argv_json).ok() != Some(json!(check.argv))
            {
                return Err(blocked(
                    "Task Check source, scope or native definition differs",
                ));
            }
        }
    }
    if manifest.obligations.iter().any(|row|row.key=="integrationSource/planApproval")&&plan.acceptance_method_catalog.as_ref().is_some_and(|entries|entries.iter().any(|entry|entry.methods.iter().any(|method|method.kind==legion_contracts::workflow_board::AcceptanceMethodKind::IntegrationCheck))){covered.insert("integrationSource/planApproval".into());}
    for row in manifest.obligations.iter().filter(|row| {
        row.kind == Kind::AcceptanceMethod
            && (row.key.starts_with("acceptanceMappings/")
                || row.key.starts_with("testingMethods/"))
    }) {
        covered.insert(row.key.clone());
    }
    Ok(())
}
