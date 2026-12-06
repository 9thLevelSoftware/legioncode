#![forbid(unsafe_code)]
//! Built-in proposal-only scheduled entropy cleanup workflow (`workbench.entropyCleanup@1`).

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::engine::{WorkflowBodyDriver, WorkflowDefinition};
use crate::engine_agent::AgentStepOptions;
use crate::engine_replay::ReplayContext;
use crate::engine_step::{PassControl, PassOutcome, StepRetry};
use crate::traits::{AgentLaunch, AgentModel, BoxFuture};
use crate::triggers_hooks::TriggerDef;

/// Canonical built-in workflow name for scheduled proposal-only entropy cleanup.
pub const WORKFLOW_ENTROPY_CLEANUP_NAME: &str = "workbench.entropyCleanup";
/// Canonical built-in workflow version for [`WORKFLOW_ENTROPY_CLEANUP_NAME`].
pub const WORKFLOW_ENTROPY_CLEANUP_VERSION: i64 = 1;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntropyCleanupPayload {
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    workspace_root: Option<String>,
    #[serde(default)]
    drift_detected: Option<bool>,
    #[serde(default)]
    findings: Vec<String>,
    #[serde(default)]
    proposed_patch: Option<String>,
    #[serde(default)]
    model_selection: Option<AgentModel>,
    #[serde(default)]
    environment_id: Option<String>,
    #[serde(default)]
    launch: Option<AgentLaunch>,
}

/// Native Rust [`WorkflowBodyDriver`] for `workbench.entropyCleanup@1` (strictly proposal-only; never auto-merges).
#[derive(Debug, Default, Clone, Copy)]
pub struct EntropyCleanupStageDriver;

impl WorkflowBodyDriver for EntropyCleanupStageDriver {
    fn run_pass<'a>(&'a self, ctx: &'a mut ReplayContext) -> BoxFuture<'a, PassOutcome> {
        Box::pin(async move { run_entropy_cleanup_pass(ctx).await })
    }
}

async fn run_entropy_cleanup_pass(ctx: &mut ReplayContext) -> PassOutcome {
    let payload: EntropyCleanupPayload = match serde_json::from_value(ctx.input.clone()) {
        Ok(p) => p,
        Err(err) => {
            return PassOutcome::Faulted(format!(
                "Invalid {WORKFLOW_ENTROPY_CLEANUP_NAME} payload: {err}"
            ));
        }
    };
    let scan_summary = match run_entropy_scan_step(ctx, &payload).await {
        Ok(val) => val,
        Err(PassControl::Suspend) => return PassOutcome::Suspended,
        Err(PassControl::Stop { skipped, reason }) => {
            return PassOutcome::Stopped { skipped, reason };
        }
        Err(PassControl::Fault(err)) => return PassOutcome::Faulted(err),
    };
    let drift_detected = payload
        .drift_detected
        .or_else(|| scan_summary.get("driftDetected").and_then(Value::as_bool))
        .unwrap_or_else(|| {
            !payload.findings.is_empty()
                || payload.proposed_patch.is_some()
                || scan_summary
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty() && s.trim() != "clean")
        });

    if !drift_detected {
        return PassOutcome::Completed(json!({
            "status": "clean",
            "proposalOnly": true,
            "autoMerged": false,
            "summary": scan_summary,
        }));
    }
    request_entropy_human_review(ctx, &payload, &scan_summary)
}

async fn run_entropy_scan_step(
    ctx: &mut ReplayContext,
    payload: &EntropyCleanupPayload,
) -> Result<Value, PassControl> {
    if let Some(ref model) = payload.model_selection {
        let ws = payload.workspace_root.as_deref().unwrap_or(".");
        let brief = format!(
            "Run read-only dead-code, lint, and documentation-hygiene audit in `{ws}`.\n\
             Produce a reviewable cleanup proposal ONLY. Never run `git commit`, never merge, and never modify `.harness/`."
        );
        let opts = AgentStepOptions {
            brief,
            title: Some("Entropy Cleanup Audit".to_owned()),
            returns_schema: None,
            model: Some(model.clone()),
            project: payload.project_id.clone(),
            environment: payload.environment_id.clone(),
            thread: None,
            issue: None,
            launch: payload.launch.clone(),
            timeout_ms: None,
            quiet_ms: None,
        };
        return ctx.agent("entropy_scan", &opts).await.map(|(val, _)| val);
    }
    let findings = payload.findings.clone();
    let patch = payload.proposed_patch.clone();
    let explicit_drift = payload.drift_detected;
    ctx.step("entropy_scan", None, StepRetry::default(), |_sctx| {
        let f = findings.clone();
        let p = patch.clone();
        Box::pin(async move {
            let has_drift = explicit_drift.unwrap_or(!f.is_empty() || p.is_some());
            Ok(json!({
                "driftDetected": has_drift,
                "findings": f,
                "proposedPatch": p,
                "proposalOnly": true,
                "autoMerged": false,
            }))
        })
    })
    .await
}

fn request_entropy_human_review(
    ctx: &mut ReplayContext,
    payload: &EntropyCleanupPayload,
    scan_summary: &Value,
) -> PassOutcome {
    let choices = vec!["approve_proposal".to_owned(), "dismiss".to_owned()];
    let ask_data = json!({
        "workflow": WORKFLOW_ENTROPY_CLEANUP_NAME,
        "projectId": payload.project_id,
        "proposalOnly": true,
        "autoMerged": false,
        "findings": payload.findings,
        "proposedPatch": payload.proposed_patch,
        "scanSummary": scan_summary,
    });
    let answer = match ctx.ask(
        "entropy_cleanup_review",
        "Review Entropy Cleanup Proposal (never auto-merged)",
        &choices,
        Some(&ask_data),
        None,
    ) {
        Ok(ans) => ans,
        Err(PassControl::Suspend) => return PassOutcome::Suspended,
        Err(PassControl::Stop { skipped, reason }) => {
            return PassOutcome::Stopped { skipped, reason };
        }
        Err(PassControl::Fault(err)) => return PassOutcome::Faulted(err),
    };
    let choice = answer
        .as_ref()
        .and_then(|v| v.get("choice"))
        .and_then(Value::as_str)
        .unwrap_or("dismiss");
    let status = if choice == "approve_proposal" {
        "proposal_approved"
    } else {
        "proposal_dismissed"
    };
    PassOutcome::Completed(json!({
        "status": status,
        "choice": choice,
        "proposalOnly": true,
        "autoMerged": false,
        "summary": scan_summary,
    }))
}

/// Returns the built-in opt-in `workbench.entropyCleanup@1` [`WorkflowDefinition`].
#[must_use]
pub fn entropy_cleanup_definition() -> WorkflowDefinition {
    WorkflowDefinition {
        name: WORKFLOW_ENTROPY_CLEANUP_NAME.to_owned(),
        version: WORKFLOW_ENTROPY_CLEANUP_VERSION,
        payload_schema: entropy_cleanup_payload_schema(),
        returns_schema: None,
        resume_after_ms: Vec::new(),
        triggers: Vec::new(),
        has_on_end: false,
        driver: Arc::new(EntropyCleanupStageDriver),
    }
}

/// Returns `workbench.entropyCleanup@1` bound to an explicit `daily` or `every` [`TriggerDef`].
#[must_use]
pub fn entropy_cleanup_scheduled_definition(trigger: TriggerDef) -> WorkflowDefinition {
    let mut def = entropy_cleanup_definition();
    def.triggers = vec![trigger];
    def
}

fn entropy_cleanup_payload_schema() -> Map<String, Value> {
    json!({
        "type": "object",
        "properties": {
            "projectId": { "type": ["string", "null"] },
            "workspaceRoot": { "type": ["string", "null"] },
            "driftDetected": { "type": ["boolean", "null"] },
            "findings": { "type": "array", "items": { "type": "string" } },
            "proposedPatch": { "type": ["string", "null"] },
            "modelSelection": { "type": ["object", "null"] },
            "environmentId": { "type": ["string", "null"] },
            "launch": { "type": ["object", "null"] }
        }
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}
