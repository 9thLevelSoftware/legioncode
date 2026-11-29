use super::{Draft, Manifest, Result, blocked, catalog, hash};
use crate::workflow_board_repo::cli_adoption_integration_source::IntegrationPlanSource;
use legion_contracts::workflow_board::{
    AcceptanceMethodKind as Kind, WorkflowBoardCliMixedCatalogDraft as Output,
    WorkflowBoardCliMixedCriterionDraft as Criterion, WorkflowBoardCliMixedMethodDraft as Method,
    WorkflowBoardCliMixedNativeField as Field, WorkflowBoardCliPlanSourceObligationKind as RowKind,
    WorkflowBoardExpectedObservation as Expected,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
fn keys(value: &Value, allowed: &[&str]) -> Result<()> {
    if !value
        .as_object()
        .is_some_and(|map| map.keys().all(|key| allowed.contains(&key.as_str())))
    {
        return Err(blocked(
            "Unsupported mixed source method fields remain unmapped",
        ));
    }
    Ok(())
}
fn text(value: &Value, key: &str, limit: usize) -> Result<String> {
    value[key]
        .as_str()
        .filter(|value| !value.is_empty() && value.trim() == *value && value.len() <= limit)
        .map(str::to_owned)
        .ok_or_else(|| blocked("Exact bounded mixed source text unavailable"))
}
pub(super) fn build(draft: &Draft, manifest: &Manifest) -> Result<Output> {
    let history = catalog::history(draft, manifest)?;
    let integrated = integrated_plan(draft, manifest)?;
    let mut criteria = vec![];
    let mut ids = BTreeSet::new();
    let mut method_count = 0;
    let mut task_checks = BTreeSet::new();
    let mut task_commands = BTreeSet::new();
    for row in manifest.obligations.iter().filter(|row| {
        row.kind == RowKind::AcceptanceMethod && row.key.starts_with("acceptanceMappings/")
    }) {
        let raw = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Mixed source mapping unavailable"))?;
        keys(
            raw,
            &[
                "criterionId",
                "taskIds",
                "methods",
                "methodSelection",
                "notApplicableWhen",
            ],
        )?;
        let id = text(raw, "criterionId", 256)?;
        if !ids.insert(id.clone()) {
            return Err(blocked("Mixed source criteria must be distinct"));
        }
        let tasks: Vec<String> = serde_json::from_value(raw["taskIds"].clone())
            .map_err(|_| blocked("Mixed responsible task scope unavailable"))?;
        validate_tasks(manifest, &tasks)?;
        let values = raw["methods"]
            .as_array()
            .filter(|values| !values.is_empty() && values.len() <= 8)
            .ok_or_else(|| blocked("Complete ordered mixed source alternatives required"))?;
        let selection = serde_json::from_value(json!(super::source_selection(raw, values.len())?))
            .map_err(|_| blocked("Explicit source selection policy required"))?;
        if selection
            == legion_contracts::workflow_board::WorkflowBoardCliImportMethodSelection::SoleMethod
            && values.len() != 1
        {
            return Err(blocked(
                "Mixed source sole method policy contradicts alternatives",
            ));
        }
        let methods = source_methods(
            values,
            manifest,
            &tasks,
            &mut task_checks,
            &mut task_commands,
            integrated.as_ref(),
        )?;
        method_count += methods.len();
        let condition = raw
            .get("notApplicableWhen")
            .filter(|v| !v.is_null())
            .map(|v| {
                v.as_str()
                    .filter(|v| !v.is_empty() && v.len() <= 8192)
                    .map(str::to_owned)
                    .ok_or_else(|| blocked("Mixed source applicability unavailable"))
            })
            .transpose()?;
        criteria.push(Criterion {
            criterion_id: id,
            task_ids: tasks,
            not_applicable_when: condition,
            method_selection: selection,
            source_key: row.key.clone(),
            source_digest: row.digest.clone(),
            methods,
        });
    }
    if criteria.is_empty() || criteria.len() > 100 || method_count > 128 || task_checks.is_empty() {
        return Err(blocked(
            "Complete bounded source catalog with an exact task or integration Check is required",
        ));
    }
    validate_criteria(draft, &criteria)?;
    let output = Output {
        source_digest: draft.source_digest.clone(),
        manifest_digest: manifest.digest.clone(),
        historical_digest: history.digest.clone(),
        integration_source: integrated.as_ref().map(|binding| binding.source.clone()),
        criteria,
    };
    if serde_json::to_vec(&output)
        .map_err(|_| blocked("Mixed source draft cannot encode"))?
        .len()
        > 256 * 1024
    {
        return Err(blocked("Mixed source draft exceeds256KiB"));
    }
    Ok(output)
}
fn source_methods(
    values: &[Value],
    manifest: &Manifest,
    tasks: &[String],
    task_checks: &mut BTreeSet<String>,
    task_commands: &mut BTreeSet<Option<Vec<String>>>,
    integrated: Option<&IntegrationPlanSource>,
) -> Result<Vec<Method>> {
    let mut methods = vec![];
    let mut method_ids = BTreeSet::new();
    for raw in values {
        let method = source_method(raw, manifest, tasks, integrated)?;
        if !method_ids.insert(method.id.clone()) {
            return Err(blocked(
                "Mixed source method IDs must be distinct within a criterion",
            ));
        }
        if matches!(method.kind, Kind::TaskCheck | Kind::IntegrationCheck)
            && !task_checks.insert(method.id.clone())
        {
            return Err(blocked(
                "Mixed automated methods require distinct native Check identities",
            ));
        }
        if method.kind == Kind::TaskCheck && !task_commands.insert(method.argv.clone()) {
            return Err(blocked(
                "Source task methods require unambiguous task commands",
            ));
        }
        methods.push(method);
    }
    Ok(methods)
}

fn validate_tasks(manifest: &Manifest, tasks: &[String]) -> Result<()> {
    if tasks.is_empty()
        || tasks.len() > 100
        || tasks.iter().collect::<BTreeSet<_>>().len() != tasks.len()
    {
        return Err(blocked("Mixed responsible scope must be exact and unique"));
    }
    for task in tasks {
        if manifest
            .obligations
            .iter()
            .filter(|row| row.kind == RowKind::Task)
            .filter_map(|row| row.payload.as_ref())
            .filter(|raw| raw["id"] == *task && raw["specId"] == manifest.spec_id)
            .count()
            != 1
        {
            return Err(blocked("Mixed responsible task is foreign or ambiguous"));
        }
    }
    Ok(())
}

fn source_method(
    raw: &Value,
    manifest: &Manifest,
    tasks: &[String],
    integrated: Option<&IntegrationPlanSource>,
) -> Result<Method> {
    let kind = match raw["kind"].as_str() {
        Some("task_check") => Kind::TaskCheck,
        Some("integration_check") => Kind::IntegrationCheck,
        Some("manual") => Kind::Manual,
        Some("external") => Kind::External,
        Some("assurance") => Kind::Assurance,
        _ => {
            return Err(blocked(
                "Mixed source requires exact supported method kinds; assurance needs real native validator authority",
            ));
        }
    };
    let id = text(raw, "id", 256)?;
    let observation = text(raw, "expectedObservation", 8192)?;
    let mut method = Method {
        id,
        kind,
        task_id: None,
        source_command: None,
        argv: None,
        procedure: None,
        expected_observation: Expected::Observation {
            text: observation.clone(),
        },
        source_digest: hash(raw)?,
        required_local_fields: vec![Field::Phase, Field::Boundary, Field::Fixtures, Field::Route],
    };
    if matches!(kind, Kind::TaskCheck | Kind::IntegrationCheck) {
        let command = text(raw, "command", 8192)?;
        let argv = legion_contracts::workflow_board::cli_literal_argv(&command)
            .ok_or_else(|| blocked("Mixed source command is not losslessly representable"))?;
        if kind == Kind::TaskCheck {
            keys(
                raw,
                &["id", "kind", "taskId", "command", "expectedObservation"],
            )?;
            method.task_id = Some(task_command(raw, manifest, tasks, &command)?);
        } else {
            keys(raw, &["id", "kind", "command", "expectedObservation"])?;
            integration_command(manifest, integrated, &command, &argv)?;
        }
        method.argv = Some(argv);
        method.source_command = Some(command);
        method.expected_observation = if observation == "exit code 0" {
            Expected::ExitCode { exit_code: 0 }
        } else {
            Expected::CheckObservation { text: observation }
        };
        method.required_local_fields.insert(0, Field::Procedure);
    } else if kind == Kind::Assurance {
        keys(raw, &["id", "kind", "validatorId", "expectedObservation"])?;
        text(raw, "validatorId", 256)?;
        method.required_local_fields.clear();
    } else {
        keys(raw, &["id", "kind", "procedure", "expectedObservation"])?;
        method.procedure = Some(text(raw, "procedure", 8192)?);
    }
    Ok(method)
}
fn task_command(
    raw: &Value,
    manifest: &Manifest,
    tasks: &[String],
    command: &str,
) -> Result<String> {
    let task = text(raw, "taskId", 256)?;
    if !tasks.contains(&task) {
        return Err(blocked(
            "Task Check must name an exact responsible source task",
        ));
    }
    let owner = manifest
        .obligations
        .iter()
        .filter(|row| row.kind == RowKind::Task)
        .filter_map(|row| row.payload.as_ref())
        .find(|row| row["id"] == task && row["specId"] == manifest.spec_id)
        .ok_or_else(|| blocked("Task Check source owner unavailable"))?;
    if owner
        .pointer("/contract/verificationCommands")
        .and_then(Value::as_array)
        .is_none_or(|commands| {
            commands
                .iter()
                .filter(|value| value.as_str() == Some(command))
                .count()
                != 1
        })
    {
        return Err(blocked(
            "Task Check must match one exact command on its original responsible task",
        ));
    }
    Ok(task)
}
fn integration_command(
    manifest: &Manifest,
    integrated: Option<&IntegrationPlanSource>,
    command: &str,
    argv: &[String],
) -> Result<()> {
    let binding = integrated
        .ok_or_else(|| blocked("Mixed integration method requires exact original source Plan"))?;
    if binding
        .commands
        .iter()
        .filter(|value| value.as_str() == command)
        .count()
        != 1
    {
        return Err(blocked(
            "Mixed integration command must occur exactly once in its selected source Plan",
        ));
    }
    if manifest
        .obligations
        .iter()
        .filter(|row| row.kind == RowKind::Task)
        .filter_map(|row| row.payload.as_ref())
        .any(|task| {
            task.pointer("/contract/verificationCommands")
                .and_then(Value::as_array)
                .is_some_and(|commands| {
                    commands
                        .iter()
                        .filter_map(Value::as_str)
                        .filter_map(legion_contracts::workflow_board::cli_literal_argv)
                        .any(|task_argv| task_argv == argv)
                })
        })
    {
        return Err(blocked(
            "Mixed integration command must preserve a distinct integrated boundary, never a task command substitute",
        ));
    }
    Ok(())
}

fn validate_criteria(draft: &Draft, criteria: &[Criterion]) -> Result<()> {
    let spec = draft
        .spec_obligations
        .as_ref()
        .ok_or_else(|| blocked("Mixed source Spec criteria unavailable"))?;
    let originals: Vec<_> = spec
        .obligations
        .iter()
        .filter(|row| {
            row.kind
                == legion_contracts::workflow_board::WorkflowBoardCliSourceObligationKind::Criterion
        })
        .filter_map(|row| row.payload.as_ref())
        .collect();
    if originals.len() != criteria.len() {
        return Err(blocked(
            "Mixed source must cover every exact Spec criterion",
        ));
    }
    for criterion in criteria {
        let matches: Vec<_> = originals
            .iter()
            .filter(|raw| raw["id"] == criterion.criterion_id)
            .collect();
        let [original] = matches.as_slice() else {
            return Err(blocked("Mixed criterion is foreign or ambiguous"));
        };
        if original
            .get("notApplicableWhen")
            .filter(|value| !value.is_null())
            .cloned()
            != criterion
                .not_applicable_when
                .as_ref()
                .map(|value| json!(value))
        {
            return Err(blocked("Mixed source applicability differs from its Spec"));
        }
    }
    Ok(())
}

fn integrated_plan(
    draft: &Draft,
    manifest: &Manifest,
) -> Result<
    Option<crate::workflow_board_repo::cli_adoption_integration_source::IntegrationPlanSource>,
> {
    let integrated = manifest
        .obligations
        .iter()
        .filter(|row| {
            row.kind == RowKind::AcceptanceMethod && row.key.starts_with("acceptanceMappings/")
        })
        .filter_map(|row| row.payload.as_ref())
        .any(|row| {
            row["methods"].as_array().is_some_and(|methods| {
                methods
                    .iter()
                    .any(|method| method["kind"] == "integration_check")
            })
        });
    if !integrated {
        return Ok(None);
    }
    let prefix = draft
        .preparation_source
        .path
        .split_once("/workflow/")
        .map(|(prefix, _)| prefix)
        .ok_or_else(|| blocked("Mixed integration source path unavailable"))?;
    let row = manifest
        .obligations
        .iter()
        .find(|row| row.key == "integrationSource/planApproval")
        .ok_or_else(|| blocked("Mixed integration source Plan capture unavailable"))?;
    crate::workflow_board_repo::cli_adoption_integration_source::plan_binding(
        manifest,
        &format!("{prefix}/workflow/plan-approval.yaml"),
        &row.source_refs,
    )
    .map(Some)
}
