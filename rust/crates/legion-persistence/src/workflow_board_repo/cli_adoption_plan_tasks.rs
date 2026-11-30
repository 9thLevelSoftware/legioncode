use super::{
    CardPlanningDetail, Draft, Kind, Manifest, Plan, Result, Value, blocked, decode, field, json,
    keys, row,
};
use legion_contracts::workflow_board::{
    WorkflowBoardCliTestingMethod, WorkflowBoardTaskTestingMethod,
};
use std::collections::BTreeSet;

pub(super) fn validate(
    planning: Option<&CardPlanningDetail>,
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
    pending_source: bool,
) -> Result<()> {
    let source: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.kind == Kind::Task)
        .collect();
    if source.is_empty()
        || source.len() != plan.tasks.len()
        || planning.is_some_and(|planning| source.len() != planning.tasks.len())
    {
        return Err(blocked("Exact task coverage differs"));
    }
    let methods: Vec<WorkflowBoardCliTestingMethod> = manifest
        .obligations
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod && row.key.starts_with("testingMethods/"))
        .map(|row| {
            decode(
                row.payload
                    .as_ref()
                    .ok_or_else(|| blocked("Testing method source unavailable"))?,
            )
        })
        .collect::<Result<_>>()?;
    if methods.len() != source.len() {
        return Err(blocked(
            "Every source task requires an explicit testing method",
        ));
    }
    let mut ids = BTreeSet::new();
    for obligation in source {
        let raw = source_task(obligation)?;
        let id = raw["id"]
            .as_str()
            .ok_or_else(|| blocked("Source task ID unavailable"))?;
        let task = plan
            .tasks
            .iter()
            .find(|task| task.task_id == id)
            .ok_or_else(|| blocked("Native task is missing"))?;
        if !ids.insert(id)
            || raw["specId"] != draft.preparation_source.spec_id
            || raw["title"] != task.title
            || task.id.as_ref().is_some_and(|value| value != id)
            || task.status.is_some()
            || task.required_outputs.is_some()
            || task.depends_on.is_some()
        {
            return Err(blocked(
                "Task owner, identity, hierarchy or unsupported state differs",
            ));
        }
        if raw
            .get("schemaVersion")
            .is_some_and(|value| value != "legion-cli-task/v1")
        {
            return Err(blocked("Unsupported source task schema"));
        }
        let key = &obligation.key;
        covered.insert(key.clone());
        hierarchy(task, raw, draft, key, manifest, covered)?;
        contract(task, raw, key, manifest, covered)?;
        if task.verification_commands.as_ref().is_some_and(|commands| {
            commands.iter().any(|argv| {
                plan.checks
                    .iter()
                    .filter(|check| check.argv == *argv)
                    .count()
                    != 1
            })
        }) {
            return Err(blocked(
                "Every source task command requires one exact unambiguous native planned Check",
            ));
        }
        testing(
            plan,
            task,
            &methods,
            key,
            manifest,
            covered,
            pending_source && planning.is_none(),
        )?;
        if let Some(planning) = planning {
            relational(planning, task)?;
        }
    }
    Ok(())
}

fn contract(
    task: &legion_contracts::workflow_board::WorkflowBoardTaskContract,
    raw: &Value,
    key: &str,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
) -> Result<()> {
    let source = &raw["contract"];
    keys(
        source,
        &[
            "filesAllowed",
            "filesForbidden",
            "expectedArtifacts",
            "verificationCommands",
            "maxFilesTouched",
        ],
    )?;
    let commands = source
        .get("verificationCommands")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .and_then(legion_contracts::workflow_board::cli_literal_argv)
                        .ok_or_else(|| {
                            blocked("Source task command is not losslessly representable")
                        })
                })
                .collect::<Result<Vec<_>>>()
        })
        .transpose()?;
    if task.verification_commands != commands
        || source["filesAllowed"] != json!(task.files_allowed)
        || source.get("filesForbidden")
            != task
                .files_forbidden
                .as_ref()
                .map(|value| json!(value))
                .as_ref()
        || source.get("expectedArtifacts")
            != task
                .expected_artifacts
                .as_ref()
                .map(|value| json!(value))
                .as_ref()
    {
        return Err(blocked("Task allow/deny/artifact/command contract differs"));
    }
    for name in [
        "filesAllowed",
        "filesForbidden",
        "expectedArtifacts",
        "verificationCommands",
        "maxFilesTouched",
    ] {
        let key = format!("{key}/contract/{name}");
        if row(manifest, &key)? != &field(source.get(name)) {
            return Err(blocked("Task contract source coverage is inconsistent"));
        }
        covered.insert(key);
    }
    Ok(())
}
fn relational(
    planning: &CardPlanningDetail,
    task: &legion_contracts::workflow_board::WorkflowBoardTaskContract,
) -> Result<()> {
    let row = planning
        .tasks
        .iter()
        .find(|row| row.task_id == task.task_id)
        .ok_or_else(|| blocked("Relational task is missing"))?;
    for (raw, expected) in [
        (
            &row.blocked_by_json,
            json!(task.blocked_by.clone().unwrap_or_default()),
        ),
        (
            &row.blocks_json,
            json!(task.blocks.clone().unwrap_or_default()),
        ),
        (&row.files_allowed_json, json!(task.files_allowed)),
        (
            &row.files_forbidden_json,
            json!(task.files_forbidden.clone().unwrap_or_default()),
        ),
        (
            &row.expected_artifacts_json,
            json!(task.expected_artifacts.clone().unwrap_or_default()),
        ),
        (
            &row.verification_commands_json,
            json!(task.verification_commands.clone().unwrap_or_default()),
        ),
    ] {
        if serde_json::from_str::<Value>(raw).ok() != Some(expected) {
            return Err(blocked(
                "Relational task contract differs from authored Plan",
            ));
        }
    }
    if row.title != task.title
        || row.parent_id != task.parent_id
        || json!(row.testing_method) != json!(task.testing_method)
    {
        return Err(blocked("Relational task identity or method differs"));
    }
    Ok(())
}

fn testing(
    plan: &Plan,
    task: &legion_contracts::workflow_board::WorkflowBoardTaskContract,
    methods: &[WorkflowBoardCliTestingMethod],
    key: &str,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
    pending: bool,
) -> Result<()> {
    let method = methods
        .iter()
        .filter(|method| method.task_id == task.task_id)
        .collect::<Vec<_>>();
    if method.len() != 1
        || task.testing_method != method[0].method
        || [&method[0].behavior, &method[0].test_interface]
            .iter()
            .any(|text| text.trim().is_empty() || text.len() > 8192)
    {
        return Err(blocked(
            "Actual task testing method or limitations differ or are unsupported",
        ));
    }
    if task.testing_limitations.as_deref()
        != super::ordered_testing::limitations(&method[0].limitations)?
    {
        return Err(blocked("Task testing limitations differ from exact source"));
    }
    super::ordered_testing::validate(plan, task, pending)?;
    let expected = json!({"behavior":method[0].behavior,"testInterface":method[0].test_interface});
    let mut actual = serde_json::to_value(&task.testing_intent)
        .map_err(|_| blocked("Task testing intent unavailable"))?;
    if task.testing_method != WorkflowBoardTaskTestingMethod::ExistingChecks
        && let Some(object) = actual.as_object_mut()
    {
        object.remove("orderEvidence");
    }
    if actual != expected
        || row(manifest, &format!("{key}/testing"))? != &json!({"preparationMethods":method})
    {
        return Err(blocked(
            "Task testing intent differs from source; no TestFirst default is accepted",
        ));
    }
    covered.insert(format!("{key}/testing"));
    Ok(())
}

fn source_task(
    obligation: &legion_contracts::workflow_board::WorkflowBoardCliPlanSourceObligation,
) -> Result<&Value> {
    let raw = obligation
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Source task payload unavailable"))?;
    keys(
        raw,
        &[
            "schemaVersion",
            "id",
            "title",
            "specId",
            "parentId",
            "blockedBy",
            "blocks",
            "contract",
            // Carried verbatim in the immutable source manifest as imported task context.
            "status",
            "type",
            "priority",
            "assignee",
            "notes",
            "adapter",
            "profile",
        ],
    )?;
    Ok(raw)
}

fn hierarchy(
    task: &legion_contracts::workflow_board::WorkflowBoardTaskContract,
    raw: &Value,
    draft: &Draft,
    key: &str,
    manifest: &Manifest,
    covered: &mut BTreeSet<String>,
) -> Result<()> {
    let parent = raw.get("parentId");
    let native_parent = task.parent_id.as_ref().map_or(Value::Null, |id| json!(id));
    if parent.unwrap_or(&Value::Null) != &native_parent
        || row(manifest, &format!("{key}/parentId"))? != &field(parent)
    {
        return Err(blocked("Task parentId hierarchy differs"));
    }
    covered.insert(format!("{key}/parentId"));
    for (name, native) in [
        ("specId", json!(draft.preparation_source.spec_id)),
        (
            "blockedBy",
            serde_json::to_value(&task.blocked_by).map_err(|_| blocked("Task deps unavailable"))?,
        ),
        (
            "blocks",
            serde_json::to_value(&task.blocks).map_err(|_| blocked("Task edges unavailable"))?,
        ),
    ] {
        let source = raw.get(name);
        if source.is_some_and(|value| value != &native || (name != "specId" && !value.is_array()))
            || (source.is_none() && !native.is_null())
            || row(manifest, &format!("{key}/{name}"))? != &field(source)
        {
            return Err(blocked("Task owner or dependency scope differs"));
        }
        covered.insert(format!("{key}/{name}"));
    }
    Ok(())
}
