use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowBoardTaskTestingOrderEvidence {
    pub check_id: String,
    pub test_paths: Vec<String>,
    pub implementation_paths: Vec<String>,
}

pub fn validate_task_testing_order(task: &super::WorkflowBoardTaskContract) -> Result<(), String> {
    let Some(declaration) = task
        .testing_intent
        .as_ref()
        .and_then(super::WorkflowBoardTaskTestingIntent::order_evidence)
    else {
        return Ok(());
    };
    if task.testing_method == super::WorkflowBoardTaskTestingMethod::ExistingChecks {
        return Err(
            "Ordered native check evidence requires test-first or regression-first intent".into(),
        );
    }
    if declaration.check_id.is_empty()
        || declaration.check_id.trim() != declaration.check_id
        || declaration.check_id.len() > 256
    {
        return Err(
            "Ordered check evidence requires an exact check ID of at most 256 bytes".into(),
        );
    }
    if declaration.test_paths.is_empty()
        || declaration.implementation_paths.is_empty()
        || declaration.test_paths.len() + declaration.implementation_paths.len() > 20
    {
        return Err("Ordered check evidence requires nonempty test and implementation paths, at most 20 combined".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    for path in declaration
        .test_paths
        .iter()
        .chain(&declaration.implementation_paths)
    {
        if !seen.insert(path)
            || path.trim() != path
            || !super::is_valid_non_git_artifact_key(path)
            || path.contains(['*', '?', '[', ']'])
            || super::is_credential_file_path(path)
        {
            return Err(
                "Ordered check paths must be unique disjoint concrete nonsecret workspace paths"
                    .into(),
            );
        }
    }
    Ok(())
}
