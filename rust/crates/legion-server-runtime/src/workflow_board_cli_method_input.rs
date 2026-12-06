use super::{Draft, Plan, Proposal, ScannedCliProject};
use legion_contracts::workflow_board::{
    WorkflowBoardCliMethodCatalogDraft as Catalog, WorkflowBoardCliMethodHistoryState as State,
};
use serde_json::{Value, json};
pub(super) fn project(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    draft: &Draft,
) -> Result<(Catalog, Plan), String> {
    super::supported_spec(scan, proposal, draft)?;
    let (catalog, plan) = project_saved(draft, &proposal.plan_preparation_artifacts)?;
    validate_history(
        draft,
        &scan.source_cli_dir,
        &scan.source_input_manifest.files,
    )?;
    Ok((catalog, plan))
}

pub(super) fn validate_history(
    draft: &Draft,
    cli_dir: &str,
    inventory: &[legion_contracts::workflow_board::WorkflowBoardCliSourceInput],
) -> Result<(), String> {
    let history = draft
        .historical_method_choices
        .as_ref()
        .ok_or("Historical source capture unavailable")?;
    if history.source_path != format!("{}/workflow/acceptance.yaml", cli_dir.trim_end_matches('/'))
    {
        return Err("Historical source path is foreign".into());
    }
    let files: Vec<_> = inventory
        .iter()
        .filter(|f| f.path == history.source_path)
        .collect();
    match history.state {
        State::Captured => {
            if files.len() != 1 || Some(&files[0].digest) != history.source_file_digest.as_ref() {
                return Err("Historical source file identity is unavailable".into());
            }
        }
        State::Absent => {
            if !files.is_empty() {
                return Err("Historical absence contradicts exact source inventory".into());
            }
        }
        State::Unavailable => return Err("Historical source capture is incomplete".into()),
    }
    Ok(())
}
pub(super) fn task_checks(tasks: &[Value]) -> Result<Vec<Value>, String> {
    let mut checks = vec![];
    let mut commands = std::collections::BTreeSet::new();
    for task in tasks {
        for (index, argv) in task["verificationCommands"]
            .as_array()
            .ok_or("Source task commands unavailable")?
            .iter()
            .enumerate()
        {
            let key = serde_json::to_string(argv).map_err(|_| "Task command cannot be encoded")?;
            if !commands.insert(key) {
                continue;
            }
            let owners: Vec<_> = tasks
                .iter()
                .filter(|t| {
                    t["verificationCommands"]
                        .as_array()
                        .is_some_and(|cmds| cmds.contains(argv))
                })
                .collect();
            if owners.len() != 1 {
                return Err("Independent task Check ownership is ambiguous".into());
            }
            let id = task["taskId"].as_str().ok_or("Task identity unavailable")?;
            checks.push(json!({"id":format!("cli-task:{}:{id}:{index}",id.len()),"ownerTaskId":id,"argv":argv,"description":"exit code 0"}));
        }
    }
    Ok(checks)
}

pub(super) fn project_saved(
    draft: &Draft,
    artifacts: &[legion_contracts::workflow_board::WorkflowBoardPreparationArtifact],
) -> Result<(Catalog, Plan), String> {
    let tasks = super::project_tasks(draft)?;
    let checks = task_checks(&tasks)?;
    let plan = super::project_plan_body(draft, artifacts, &checks, &[])?;
    super::assess_source_plan(&plan, draft, true)?;
    let manifest = draft
        .plan_obligations
        .as_ref()
        .ok_or("Exact Plan manifest unavailable")?;
    let catalog=legion_persistence::workflow_board_repo::cli_adoption_method_completion::source_catalog_draft(draft,manifest,&plan).map_err(|e|e.to_string())?;

    if serde_json::to_vec(&(&catalog, &plan))
        .map_err(|_| "Method input draft cannot be encoded")?
        .len()
        > 256 * 1024
    {
        return Err("Method input draft exceeds256KiB".into());
    }
    Ok((catalog, plan))
}
