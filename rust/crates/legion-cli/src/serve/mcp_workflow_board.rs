//! Scoped MCP board context & brief reader (`workflow_board_read_brief`).

use std::sync::Arc;

use legion_contracts::ids::WorkflowCardId;
use legion_contracts::workflow_board::{WorkflowBoardGetArtifactInput, WorkflowBoardGetCardInput};
use legion_persistence::workflow_board_repo::{
    CardPlanningDetail, StageRunRow, get_card_planning_detail, get_latest_stage_run_for_thread,
    get_stage_run_by_workflow_run_id, load_stage_run_by_id,
};
use serde_json::{Value, json};

use super::AppState;
use super::mcp_milestones::McpCallerContext;
use super::mcp_workflow_board_role::WorkflowStageRole;

pub(super) struct BoundStageContext {
    pub(super) stage_run: StageRunRow,
    pub(super) planning: CardPlanningDetail,
}

impl BoundStageContext {
    pub(super) fn is_paused(&self) -> bool {
        self.stage_run.status == "paused" || self.planning.card_detail.card.status == "paused"
    }

    pub(super) fn allowed_proposal_kinds(
        &self,
        requires_delegation: bool,
    ) -> &'static [&'static str] {
        if self.is_paused() {
            return &[];
        }
        WorkflowStageRole::for_stage(&self.stage_run.stage)
            .map_or(&[], |role| role.proposal_kinds(requires_delegation))
    }
}

pub(super) fn list_board_tools(name: &dyn Fn(&str) -> String) -> Vec<Value> {
    static DEFINITIONS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
    DEFINITIONS
        .get_or_init(|| {
            serde_json::from_str(include_str!("mcp_workflow_board_tools.json"))
                .expect("bundled workflow board tool definitions must be valid JSON")
        })
        .iter()
        .cloned()
        .map(|mut tool| {
            let suffix = tool["name"]
                .as_str()
                .expect("workflow board tool suffix is required");
            tool["name"] = Value::String(name(suffix));
            tool
        })
        .collect()
}

pub(super) fn resolve_bound_stage_context(
    state: &AppState,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<BoundStageContext, String> {
    if !caller.has_thread_scope {
        return Err("Workflow board MCP tools require an active thread-scoped session.".to_owned());
    }
    let thread_id = caller
        .thread_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            "Workflow board MCP tools require a bound thread id in session or headers.".to_owned()
        })?;
    if let Some(sub) = caller.subject.as_deref()
        && let Some(sub_tid) = sub.strip_prefix("thread:").map(str::trim)
        && !sub_tid.is_empty()
        && sub_tid != thread_id
    {
        return Err(format!(
            "Thread scope mismatch: session `{sub}` cannot access thread `{thread_id}`."
        ));
    }

    let conn = state
        .orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| "Database lock poisoned.".to_owned())?;

    // A chat can run several stages, so its latest run is not always the one being drafted.
    let mut stage_run = match &caller.draft_authority {
        Some(authority) => load_stage_run_by_id(&conn, authority.stage_run_id()).map(Some),
        None => get_latest_stage_run_for_thread(&conn, thread_id),
    }
    .map_err(|err| format!("Failed loading workflow board stage run: {err}"))?;

    if stage_run.is_none() {
        let proj_json: Option<String> = conn
            .query_row(
                "SELECT payload_json FROM orchestration_v2_projection_threads WHERE thread_id = ?1 LIMIT 1",
                rusqlite::params![thread_id],
                |row| row.get(0),
            )
            .ok();
        if let Some(raw) = proj_json
            && let Ok(parsed) = serde_json::from_str::<Value>(&raw)
            && let Some(wf_run_id) = parsed
                .get("workflowRun")
                .and_then(|wf| wf.get("runId"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        {
            stage_run = get_stage_run_by_workflow_run_id(&conn, wf_run_id)
                .map_err(|err| format!("Failed loading stage run for workflow run: {err}"))?;
        }
    }

    let stage_run = stage_run.ok_or_else(|| {
        format!(
            "Thread `{thread_id}` is not an active workflow-board stage thread; board tools are restricted to bound stage runs."
        )
    })?;

    if let Some(managed) = &caller.managed_stage_run_id
        && (managed != &stage_run.id || stage_run.stage != "spec" || stage_run.status != "running")
    {
        return Err("Managed Spec authorization no longer matches this run.".to_owned());
    }

    if !matches!(
        stage_run.status.as_str(),
        "pending" | "launching" | "running" | "paused"
    ) {
        return Err(format!(
            "Bound workflow-board stage run `{}` is `{}` and no longer active.",
            stage_run.id, stage_run.status
        ));
    }

    if let Some(requested_card) = args
        .get("cardId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        && requested_card != stage_run.card_id
    {
        return Err(format!(
            "Cross-card access refused: thread `{thread_id}` is bound to card `{}`, not `{requested_card}`.",
            stage_run.card_id
        ));
    }

    let planning = get_card_planning_detail(&conn, &stage_run.card_id)
        .map_err(|err| format!("Failed loading card `{}`: {err}", stage_run.card_id))?;

    Ok(BoundStageContext {
        stage_run,
        planning,
    })
}

pub(super) fn handle_read_brief(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    args: &Value,
) -> Result<Value, String> {
    let ctx = resolve_bound_stage_context(state, caller, args)?;
    let board = state
        .runtime_http
        .workflow_board
        .as_ref()
        .ok_or_else(|| "Workflow board service is unavailable.".to_owned())?;
    let card_id = WorkflowCardId::new(&ctx.stage_run.card_id)
        .map_err(|err| format!("Invalid bound cardId: {err}"))?;

    let detail = board
        .get_card_detail(&WorkflowBoardGetCardInput {
            card_id: card_id.clone(),
            project_id: None,
        })
        .map_err(|err| err.message)?;

    let brief_key = match ctx.stage_run.stage.as_str() {
        "plan" => "plan-brief.md",
        "execute" => "execute-brief.md",
        "review" => "review-brief.md",
        "ship" => "ship-brief.md",
        _ => "spec-brief.md",
    };

    let brief_artifact = board
        .get_artifact(&WorkflowBoardGetArtifactInput {
            card_id,
            key: Some(brief_key.to_owned()),
            kind: None,
        })
        .ok();

    let requires_delegation = caller.managed_stage_run_id.is_some();
    let allowed = if let Some(authority) = &caller.draft_authority {
        authority.allowed_proposal_kinds().to_vec()
    } else {
        ctx.allowed_proposal_kinds(requires_delegation).to_vec()
    };
    Ok(json!({
        "cardId": ctx.stage_run.card_id,
        "stage": ctx.stage_run.stage,
        "stageRunId": ctx.stage_run.id,
        "stageStatus": ctx.stage_run.status,
        "role": WorkflowStageRole::for_stage(&ctx.stage_run.stage).map(WorkflowStageRole::name),
        "allowedProposalKinds": allowed,
        "proposalRequiresDelegation": requires_delegation,
        "revision": detail.summary.revision,
        "briefArtifactKey": brief_artifact.as_ref().map(|a| a.key.as_str()),
        "briefMarkdown": brief_artifact.as_ref().map(|a| a.content.as_str()),
        "card": detail,
    }))
}
