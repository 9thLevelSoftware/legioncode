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
        if let Some(rules) = schema["allOf"].as_array_mut() {
            rules.retain(|rule| (rule["if"]["properties"]["kind"]["const"] == "challenge") != plan);
        }
    }
    tools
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
    if ctx.stage_run.stage != stage
        || ctx.stage_run.status != "running"
        || obj.get("stage").and_then(Value::as_str) != Some(stage)
        || !obj
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|kind| authority.allowed_proposal_kinds().contains(&kind))
        || obj.contains_key("delegatedDecision")
        || obj
            .get("expectedRevision")
            .and_then(Value::as_u64)
            .is_none_or(|rev| rev == 0)
    {
        return Err("Native draft proposals require exact authorized running stage scope, explicit permitted kind and current expectedRevision".into());
    }
    Ok(())
}
