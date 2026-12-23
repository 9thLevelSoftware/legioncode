use super::mcp_workflow_board::BoundStageContext;
use serde_json::{Map, Value};
pub(super) fn tools(
    name: &dyn Fn(&str) -> String,
    authority: &legion_server_runtime::NativeStageDraftAuthority,
) -> Vec<Value> {
    let plan =
        authority.stage() == legion_contracts::workflow_board::WorkflowBoardStageDraftStage::Plan;
    let mut tools = super::mcp_workflow_board::list_board_tools(name);
    for tool in &mut tools {
        if !tool["name"]
            .as_str()
            .is_some_and(|name| name.ends_with("workflow_board_propose"))
        {
            continue;
        }
        tool["description"]=Value::String("Propose a Spec draft or bounded Challenge concern/synthesis for this exact running Spec thread. Send fields at the top level with stage spec, kind spec or challenge, and the current expectedRevision from read_brief. Human decisions, approvals and stage completion require the human client.".into());
        if plan {
            tool["description"]=Value::String("Propose reviewable Plan sections for this exact running Plan thread and accepted Spec. Send recognized sections at the top level with stage plan, kind plan and current expectedRevision from read_brief. Task execution status, human decisions, approvals and stage completion are unavailable.".into());
        }
        let schema = &mut tool["inputSchema"];
        if let Some(properties) = schema["properties"].as_object_mut() {
            properties.retain(|key, _| {
                if plan {
                    return matches!(
                        key.as_str(),
                        "cardId"
                            | "stage"
                            | "kind"
                            | "expectedRevision"
                            | "lenses"
                            | "alternatives"
                            | "selectedAlternativeId"
                            | "selectionRationale"
                            | "reviseAlternativesFeedback"
                            | "strategy"
                            | "strategyRationale"
                            | "strategyMetadata"
                            | "granularity"
                            | "tasks"
                            | "checks"
                            | "acMappings"
                            | "preparationArtifacts"
                            | "acceptanceMethodCatalog"
                            | "exclusiveResources"
                            | "immutableCheckCandidates"
                    );
                }
                matches!(
                    key.as_str(),
                    "cardId"
                        | "stage"
                        | "kind"
                        | "expectedRevision"
                        | "title"
                        | "brief"
                        | "markdown"
                        | "acceptanceCriteria"
                        | "constraints"
                        | "action"
                        | "concerns"
                        | "brownfieldContext"
                )
            });
            properties.insert(
                "stage".into(),
                serde_json::json!({"type":"string","enum":[if plan {"plan"} else {"spec"}]}),
            );
            properties.insert(
                "kind".into(),
                serde_json::json!({"type":"string","enum":authority.allowed_proposal_kinds()}),
            );
        }
        schema["required"] = serde_json::json!(["stage", "kind", "expectedRevision"]);
        schema["additionalProperties"] = Value::Bool(false);
        simplify(schema);
    }
    tools
}
/// Codex replaces a schema it cannot represent with an opaque input, which hides every field
/// name from the model. The server still enforces the conditional rules removed here.
fn simplify(schema: &mut Value) {
    match schema {
        Value::Object(map) => {
            map.remove("allOf");
            if let Some(kind) = map.get("type").and_then(Value::as_array).and_then(|types| {
                types
                    .iter()
                    .find(|kind| kind.as_str() != Some("null"))
                    .cloned()
            }) {
                map.insert("type".into(), kind);
            }
            map.values_mut().for_each(simplify);
        }
        Value::Array(items) => items.iter_mut().for_each(simplify),
        _ => {}
    }
}
/// Decodes a proposal and names the exact field that is missing or malformed.
pub(super) fn decode<T: serde::de::DeserializeOwned>(
    label: &str,
    value: Value,
) -> Result<T, String> {
    serde_path_to_error::deserialize(value).map_err(|error| {
        let path = error.path().to_string();
        let detail = error.into_inner();
        if path == "." {
            format!("Invalid {label}: {detail}")
        } else {
            format!("Invalid {label} at `{path}`: {detail}")
        }
    })
}
pub(super) fn authenticate(
    state: &super::AppState,
    token: &str,
    thread: Option<&str>,
) -> Option<super::mcp_milestones::McpCallerContext> {
    let broker = state.managed_spec_mcp.as_ref()?;
    let conn = state.orchestrator.sink().db().lock().ok()?;
    let authority = broker.draft_authority(&conn, token).ok().flatten()?;
    if thread.is_some_and(|thread| thread != authority.thread_id()) {
        return None;
    }
    Some(super::mcp_milestones::McpCallerContext {
        session_id: None,
        subject: Some(authority.subject()),
        thread_id: Some(authority.thread_id().into()),
        has_thread_scope: true,
        managed_stage_run_id: None,
        draft_authority: Some(authority),
    })
}
pub(super) fn validate_request(
    ctx: &BoundStageContext,
    obj: &Map<String, Value>,
    authority: &legion_server_runtime::NativeStageDraftAuthority,
) -> Result<(), String> {
    let stage = match authority.stage() {
        legion_contracts::workflow_board::WorkflowBoardStageDraftStage::Spec => "spec",
        legion_contracts::workflow_board::WorkflowBoardStageDraftStage::Plan => "plan",
    };
    if ctx.stage_run.stage != stage || ctx.stage_run.status != "running" {
        return Err(format!(
            "This draft authorization covers a running {stage} stage, which is no longer active."
        ));
    }
    if obj.get("stage").and_then(Value::as_str) != Some(stage) {
        return Err(format!("`stage` must be \"{stage}\"."));
    }
    if !obj
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|kind| authority.allowed_proposal_kinds().contains(&kind))
    {
        return Err(format!(
            "`kind` must be one of: {}.",
            authority.allowed_proposal_kinds().join(", ")
        ));
    }
    if obj.contains_key("delegatedDecision") {
        return Err("Remove `delegatedDecision`; a draft proposal cannot carry one.".into());
    }
    if obj
        .get("expectedRevision")
        .and_then(Value::as_u64)
        .is_none_or(|rev| rev == 0)
    {
        return Err(format!(
            "`expectedRevision` must be the card's current revision, {}.",
            ctx.planning.card_detail.card.revision
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use legion_contracts::workflow_board::WorkflowBoardUpdatePlanInput;
    use serde_json::json;

    #[test]
    fn rejected_plan_fields_are_named_by_their_exact_path() {
        for (section, path, detail) in [
            (
                json!({"acMappings": [{"method": "automated", "checkIds": ["C1"]}]}),
                "acMappings[0]",
                "criterionId",
            ),
            (json!({"granularity": "small"}), "granularity", "balanced"),
            (
                json!({"tasks": [{"taskId": "T1", "title": "One", "filesAllowed": ["a.js"], "testingMethod": "tdd"}]}),
                "tasks[0]",
                "test-first",
            ),
        ] {
            let mut payload = section;
            payload["cardId"] = json!("card");
            payload["expectedRevision"] = json!(1);
            let error = decode::<WorkflowBoardUpdatePlanInput>("Plan proposal", payload)
                .expect_err("invalid section");
            assert!(error.contains(path) && error.contains(detail), "{error}");
        }
    }

    #[test]
    fn draft_schema_keeps_field_names_without_conditional_rules() {
        let tool = super::super::mcp_workflow_board::list_board_tools(&str::to_owned)
            .into_iter()
            .find(|tool| tool["name"] == "workflow_board_propose")
            .expect("propose tool");
        let mut schema = tool["inputSchema"].clone();
        simplify(&mut schema);
        assert!(!schema.to_string().contains("allOf"));
        assert_eq!(
            schema["properties"]["selectedAlternativeId"]["type"],
            "string"
        );
        assert_eq!(
            schema["properties"]["acMappings"]["items"]["required"],
            json!(["criterionId", "method"])
        );
    }
}
