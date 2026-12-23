#![forbid(unsafe_code)]
//! Deterministic Spec and Plan stage brief assembly and SHA-256 digest calculation.

use std::fmt::Write as _;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardAssistanceMode, WorkflowBoardIntakeGoal,
    WorkflowBoardPlanAlternative, WorkflowBoardPlanLensEntry, WorkflowBoardPlanningStrategy,
    WorkflowBoardTaskGranularity,
};
use sha2::{Digest, Sha256};

use crate::stage_brief_render::{
    append_ac_section, append_code_list_section, append_list_section, append_plan_m2_context,
    assist_label, granularity_label, opt_non_empty, render_spec_brief_markdown, strategy_label,
};
pub use crate::stage_brief_sensors::{
    MAX_DIAGNOSTICS_PER_SENSOR, SensorDiagnostic, SensorFailureLog, SensorToolKind,
    extract_sensor_diagnostics, format_sensor_diagnostics_markdown, format_sensor_fix_prompt,
};

/// Challenge concern summary embedded in [`PlanBriefInput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefChallengeConcern {
    pub id: String,
    pub summary: String,
    pub disposition: String,
    pub operator_note: Option<String>,
}

/// Pure inputs required to assemble a deterministic Spec stage brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecBriefInput {
    pub card_id: String,
    pub card_title: String,
    pub card_description: String,
    pub project_id: String,
    pub workspace_root: String,
    pub worktree_path: Option<String>,
    pub branch: Option<String>,
    pub card_revision: u64,
    pub assistance_mode: WorkflowBoardAssistanceMode,
    pub intake_goal: Option<WorkflowBoardIntakeGoal>,
    pub current_spec_markdown: Option<String>,
    pub acceptance_criteria: Vec<WorkflowBoardAcceptanceCriterion>,
    pub constraints: Vec<String>,
    pub source_refs: Vec<String>,
    pub wireframes_index: Option<String>,
    pub unresolved_decisions: Vec<String>,
    pub expected_output_contract: String,
}

/// Rendered Spec brief markdown and its `"sha256:{hex}"` content digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledSpecBrief {
    pub markdown: String,
    pub brief_digest: String,
}

/// Pure inputs required to assemble a deterministic Plan stage brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanBriefInput {
    pub card_id: String,
    pub card_title: String,
    pub project_id: String,
    pub workspace_root: String,
    pub worktree_path: Option<String>,
    pub branch: Option<String>,
    pub spec_revision: u64,
    pub spec_digest: String,
    pub spec_brief: String,
    pub spec_markdown: String,
    pub acceptance_criteria: Vec<WorkflowBoardAcceptanceCriterion>,
    pub constraints: Vec<String>,
    pub unresolved_decisions: Vec<String>,
    pub source_refs: Vec<String>,
    pub wireframes_index: Option<String>,
    pub assistance_mode: WorkflowBoardAssistanceMode,
    pub planning_strategy: Option<WorkflowBoardPlanningStrategy>,
    pub strategy_rationale: Option<String>,
    pub task_granularity: Option<WorkflowBoardTaskGranularity>,
    pub exploration_summary: Option<String>,
    pub resolved_decisions: Vec<String>,
    pub challenge_receipt_summary: Option<String>,
    pub challenge_concerns: Vec<BriefChallengeConcern>,
    pub design_lenses: Vec<WorkflowBoardPlanLensEntry>,
    pub design_alternatives: Vec<WorkflowBoardPlanAlternative>,
    pub selected_alternative_id: Option<String>,
    pub selection_rationale: Option<String>,
    pub existing_tasks_summary: Vec<String>,
    pub expected_output_contract: String,
}

/// Rendered Plan brief markdown and its `"sha256:{hex}"` content digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledPlanBrief {
    pub markdown: String,
    pub brief_digest: String,
}

/// Computes `"sha256:{hex}"` over `bytes`.
#[must_use]
pub fn sha256_prefixed(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity("sha256:".len() + digest.len() * 2);
    out.push_str("sha256:");
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Deterministically builds the Spec stage brief markdown and SHA-256 digest.
#[must_use]
pub fn build_spec_brief(input: &SpecBriefInput) -> AssembledSpecBrief {
    let markdown = render_spec_brief_markdown(input);
    let brief_digest = sha256_prefixed(markdown.as_bytes());
    AssembledSpecBrief {
        markdown,
        brief_digest,
    }
}

/// Deterministically builds the Plan stage brief markdown and SHA-256 digest.
#[must_use]
pub fn build_plan_brief(input: &PlanBriefInput) -> AssembledPlanBrief {
    let mut md = String::new();
    let _ = writeln!(md, "# Plan Brief: {}\n", input.card_title.trim());
    let _ = writeln!(md, "## Metadata");
    let _ = writeln!(md, "- Card ID: `{}`", input.card_id.trim());
    let _ = writeln!(md, "- Project ID: `{}`", input.project_id.trim());
    let _ = writeln!(md, "- Approved Spec Revision: `{}`", input.spec_revision);
    let _ = writeln!(md, "- Approved Spec Digest: `{}`", input.spec_digest.trim());
    let _ = writeln!(
        md,
        "- Assistance Mode: `{}`",
        assist_label(input.assistance_mode)
    );
    if let Some(strategy) = input.planning_strategy {
        let _ = writeln!(md, "- Planning Strategy: `{}`", strategy_label(strategy));
    }
    if let Some(rat) = input
        .strategy_rationale
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(md, "- Strategy Rationale: {rat}");
    }
    if let Some(gran) = input.task_granularity {
        let _ = writeln!(md, "- Task Granularity: `{}`", granularity_label(gran));
    }
    let _ = writeln!(md, "- Workspace Root: `{}`", input.workspace_root.trim());
    let _ = writeln!(
        md,
        "- Worktree Path: `{}`",
        opt_non_empty(input.worktree_path.as_deref(), "(none)")
    );
    let _ = writeln!(
        md,
        "- Branch: `{}`\n",
        opt_non_empty(input.branch.as_deref(), "(default)")
    );

    let _ = writeln!(md, "## Approved Spec Summary");
    if input.spec_brief.trim().is_empty() {
        let _ = writeln!(md, "_No brief summary provided._\n");
    } else {
        let _ = writeln!(md, "{}\n", input.spec_brief.trim());
    }

    append_ac_section(&mut md, &input.acceptance_criteria);
    append_list_section(
        &mut md,
        "Constraints",
        &input.constraints,
        "- None specified.",
    );
    append_list_section(
        &mut md,
        "Unresolved Decisions",
        &input.unresolved_decisions,
        "- None.",
    );
    append_plan_m2_context(&mut md, input);
    append_code_list_section(&mut md, "Source References", &input.source_refs, "- None.");

    let _ = writeln!(md, "## Wireframes");
    match input
        .wireframes_index
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(idx) => {
            let _ = writeln!(md, "- Index: `{idx}`\n");
        }
        None => {
            let _ = writeln!(md, "- None (non-UI or wireframes omitted).\n");
        }
    }

    let _ = writeln!(md, "## Approved Spec Deliverable (`spec.md`)");
    let _ = writeln!(md, "```markdown\n{}\n```\n", input.spec_markdown.trim_end());
    append_expected_contract(&mut md, &input.expected_output_contract);

    let brief_digest = sha256_prefixed(md.as_bytes());
    AssembledPlanBrief {
        markdown: md,
        brief_digest,
    }
}

fn append_expected_contract(md: &mut String, custom: &str) {
    let _ = writeln!(md, "## Expected Plan Output Contract");
    if !custom.trim().is_empty() {
        let _ = writeln!(md, "{}\n", custom.trim());
    }
    let _ = writeln!(
        md,
        "- For this native card, first call `legion_workflow_board_read_brief`. If it advertises `plan` in `allowedProposalKinds`, use `legion_workflow_board_propose` with `stage: \"plan\"`, `kind: \"plan\"`, the current `expectedRevision`, and recognized Plan sections at the top level. Re-read after each accepted proposal."
    );
    let _ = writeln!(
        md,
        "- If the bound Plan tools are unavailable in this turn, put the complete draft in your reply and tell the user to choose **Authorize draft proposals** on the card, which starts another turn here. Local CLI planning applies only to a separately identified CLI-owned workflow; do not substitute it or direct native metadata edits for this card's bound proposal."
    );
    let _ = writeln!(
        md,
        "- Propose task contracts without task execution `status`. Human approval, acceptance evidence and stage completion are separate operations; this draft grant does not authorize them."
    );
    let _ = writeln!(
        md,
        "- Address all six design lenses in the `lenses` array. Use the exact `lens` values `ux`, `functional`, `architecture`, `quality`, `infrastructure`, and `delivery`. Include `applicable` and provide `summary` when true or `reason` when false."
    );
    let _ = writeln!(
        md,
        "- Compare two materially different design alternatives. Each `alternatives` item requires `id`, `title`, `summary`, and a `tradeoffs` string. Put your preferred ID in `selectedAlternativeId` and explain the choice in `selectionRationale`."
    );
    let _ = writeln!(
        md,
        "- In a complete Plan proposal send `strategy`, `granularity`, `tasks`, `checks`, and `acMappings` together with the lenses and alternatives. Link each accepted `AC-*` in `acMappings` to its evidence method and, for automated evidence, its `checkIds`. Each item uses `criterionId` and `method` set to `automated`, `manual`, or `external`; `manual` also needs `procedure` and `external` needs `externalSource`. `granularity` is `coarse`, `balanced`, or `fine`."
    );
    let _ = writeln!(
        md,
        "- Every task needs `taskId`, `title`, `filesAllowed`, and `testingMethod` set to `test-first`, `regression-first`, or `existing-checks`. Use `blockedBy` for prerequisites. Each planned check uses an `id` and a direct `argv` array."
    );
    let _ = writeln!(
        md,
        "- A task finishes only when every planned check listed in its `verificationCommands` passes, and tasks that wait for it cannot start before then. List only checks that can pass using this task's own files plus the work of earlier tasks. Put new tests in the same task as the code that makes them pass; a task that only adds tests for later work must use a check that passes on its own."
    );
    let _ = writeln!(
        md,
        "- List exact workspace-relative file paths with slash separators in `filesAllowed` and `filesForbidden`, such as `src/session.ts`."
    );
    let _ = writeln!(
        md,
        "- A minimal complete proposal looks like this; replace every value with your own: `{{ \"stage\": \"plan\", \"kind\": \"plan\", \"expectedRevision\": 7, \"lenses\": [{{ \"lens\": \"ux\", \"applicable\": false, \"reason\": \"...\" }}, {{ \"lens\": \"functional\", \"applicable\": true, \"summary\": \"...\" }}], \"alternatives\": [{{ \"id\": \"a\", \"title\": \"...\", \"summary\": \"...\", \"tradeoffs\": \"...\" }}, {{ \"id\": \"b\", \"title\": \"...\", \"summary\": \"...\", \"tradeoffs\": \"...\" }}], \"selectedAlternativeId\": \"a\", \"selectionRationale\": \"...\", \"strategy\": \"outcomes\", \"granularity\": \"balanced\", \"tasks\": [{{ \"taskId\": \"T1\", \"title\": \"...\", \"blockedBy\": [], \"filesAllowed\": [\"src/a.ts\"], \"testingMethod\": \"test-first\" }}], \"checks\": [{{ \"id\": \"C1\", \"argv\": [\"npm\", \"test\"] }}], \"acMappings\": [{{ \"criterionId\": \"AC-01\", \"method\": \"automated\", \"checkIds\": [\"C1\"] }}] }}`. List all six lenses."
    );
    let _ = writeln!(
        md,
        "- When a proposal is rejected, the error names the field to correct. Fix that field and propose again in the same turn; the authorization lasts until the turn ends."
    );
    let _ = writeln!(
        md,
        "- Supply `strategyRationale` for `custom`. Supply `uncertainty` and `probeTaskId` in `strategyMetadata` for `risk-first`, or `compatibilityWindow`, `transitionStep`, and `retirementPrereq` for `expand-contract`."
    );
    let _ = writeln!(
        md,
        "- Share an exact `filesAllowed` path only when an explicit dependency path orders the tasks. Keep unordered tasks' allowed paths disjoint and respect each task's forbidden paths."
    );
    let _ = writeln!(
        md,
        "- Do NOT run `git commit` or auto-commit deliverables under `.legion/workflows/`."
    );
}
