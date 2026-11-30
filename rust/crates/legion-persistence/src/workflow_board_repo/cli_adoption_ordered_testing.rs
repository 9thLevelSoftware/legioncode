use super::{Plan, Result, blocked};
use legion_contracts::workflow_board::{
    WorkflowBoardTaskContract as Task, WorkflowBoardTaskTestingMethod as Method,
};
#[cfg(test)]
#[path = "cli_adoption_ordered_testing_tests.rs"]
mod tests;

pub(super) fn limitations(source: &[String]) -> Result<Option<&str>> {
    match source {
        [] => Ok(None),
        [text] if !text.trim().is_empty() && text.len() <= 8192 => Ok(Some(text)),
        _ => Err(blocked(
            "Testing limitations need an exact single native text representation; no flattening is inferred",
        )),
    }
}

pub(super) fn validate(plan: &Plan, task: &Task, pending: bool) -> Result<()> {
    let declaration = task
        .testing_intent
        .as_ref()
        .and_then(|intent| intent.order_evidence());
    if task.testing_method == Method::ExistingChecks {
        return if declaration.is_none() {
            Ok(())
        } else {
            Err(blocked(
                "Existing-checks source cannot acquire ordered testing intent",
            ))
        };
    }
    validate_source_capacity(plan, task)?;
    let Some(declaration) = declaration else {
        return if pending {
            Ok(())
        } else {
            Err(blocked(
                "Test-first and regression-first require explicit native ordered Check and path roles before Plan confirmation",
            ))
        };
    };
    legion_contracts::workflow_board::validate_task_testing_order(task).map_err(|_| {
        blocked("Ordered testing roles are invalid, secret, overlapping or unavailable")
    })?;
    let checks: Vec<_> = plan
        .checks
        .iter()
        .filter(|check| check.id == declaration.check_id)
        .collect();
    let [check] = checks.as_slice() else {
        return Err(blocked(
            "Ordered testing requires one exact native Check identity",
        ));
    };
    if check.owner_task_id.as_deref() != Some(task.task_id.as_str())
        || !task
            .verification_commands
            .as_ref()
            .is_some_and(|commands| commands.contains(&check.argv))
    {
        return Err(blocked(
            "Ordered testing Check must have the exact responsible task and source verification argv",
        ));
    }
    for path in declaration
        .test_paths
        .iter()
        .chain(&declaration.implementation_paths)
    {
        if !permitted(task, path) {
            return Err(blocked(
                "Ordered test and implementation roles must be exact permitted source task files outside workflow metadata",
            ));
        }
    }
    Ok(())
}

fn validate_source_capacity(plan: &Plan, task: &Task) -> Result<()> {
    if task
        .files_allowed
        .iter()
        .chain(task.files_forbidden.iter().flatten())
        .any(|path| path.contains(['*', '?', '[', ']']) || path.ends_with('/'))
    {
        return Err(blocked(
            "This exact ordered-testing mapping requires literal task file permissions",
        ));
    }
    if task
        .files_allowed
        .iter()
        .filter(|path| permitted(task, path))
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        < 2
        || !plan.checks.iter().any(|check| {
            check.owner_task_id.as_deref() == Some(task.task_id.as_str())
                && task
                    .verification_commands
                    .as_ref()
                    .is_some_and(|commands| commands.contains(&check.argv))
        })
    {
        return Err(blocked(
            "Ordered testing source lacks a possible exact owned Check or two distinct eligible literal files; no roles are invented",
        ));
    }
    Ok(())
}

fn permitted(task: &Task, path: &str) -> bool {
    !path.starts_with(".legion/")
        && !path.starts_with(".legion-cli/")
        && !legion_contracts::workflow_board::is_credential_file_path(path)
        && task.files_allowed.iter().any(|allowed| allowed == path)
        && !task
            .files_forbidden
            .as_ref()
            .is_some_and(|paths| paths.iter().any(|forbidden| forbidden == path))
}
