#![forbid(unsafe_code)]
//! Markdown rendering helpers for Spec and Plan stage briefs.

use std::fmt::Write as _;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardAssistanceMode, WorkflowBoardPlanAlternative,
    WorkflowBoardPlanLensEntry, WorkflowBoardPlanningStrategy, WorkflowBoardTaskGranularity,
};

use crate::stage_brief::{BriefChallengeConcern, PlanBriefInput, SpecBriefInput};
use crate::stage_brief_sensors::{
    SensorFailureLog, extract_sensor_diagnostics, format_sensor_diagnostics_markdown,
};

pub(crate) fn assist_label(mode: WorkflowBoardAssistanceMode) -> &'static str {
    match mode {
        WorkflowBoardAssistanceMode::Guided => "guided",
        WorkflowBoardAssistanceMode::Balanced => "balanced",
        WorkflowBoardAssistanceMode::Direct => "direct",
    }
}

pub(crate) fn strategy_label(strategy: WorkflowBoardPlanningStrategy) -> &'static str {
    match strategy {
        WorkflowBoardPlanningStrategy::Outcomes => "outcomes",
        WorkflowBoardPlanningStrategy::RiskFirst => "risk-first",
        WorkflowBoardPlanningStrategy::ExpandContract => "expand-contract",
        WorkflowBoardPlanningStrategy::Custom => "custom",
    }
}

pub(crate) fn granularity_label(granularity: WorkflowBoardTaskGranularity) -> &'static str {
    match granularity {
        WorkflowBoardTaskGranularity::Coarse => "coarse",
        WorkflowBoardTaskGranularity::Balanced => "balanced",
        WorkflowBoardTaskGranularity::Fine => "fine",
    }
}

pub(crate) fn append_list_section(
    md: &mut String,
    heading: &str,
    items: &[String],
    empty_line: &str,
) {
    let _ = writeln!(md, "## {heading}");
    if items.is_empty() {
        let _ = writeln!(md, "{empty_line}\n");
    } else {
        for item in items {
            let _ = writeln!(md, "- {}", item.trim());
        }
        let _ = writeln!(md);
    }
}

pub(crate) fn append_code_list_section(
    md: &mut String,
    heading: &str,
    items: &[String],
    empty_line: &str,
) {
    let _ = writeln!(md, "## {heading}");
    if items.is_empty() {
        let _ = writeln!(md, "{empty_line}\n");
    } else {
        for item in items {
            let _ = writeln!(md, "- `{}`", item.trim());
        }
        let _ = writeln!(md);
    }
}

pub(crate) fn append_ac_section(md: &mut String, acs: &[WorkflowBoardAcceptanceCriterion]) {
    let _ = writeln!(md, "## Acceptance Criteria");
    if acs.is_empty() {
        let _ = writeln!(md, "- None specified.\n");
    } else {
        for ac in acs {
            let _ = writeln!(md, "- **{}**: {}", ac.id.trim(), ac.text.trim());
        }
        let _ = writeln!(md);
    }
}

pub(crate) fn render_spec_brief_markdown(input: &SpecBriefInput) -> String {
    let mut md = String::new();
    let _ = writeln!(md, "# Spec Brief: {}\n", input.card_title.trim());
    let _ = writeln!(md, "## Metadata");
    let _ = writeln!(md, "- Card ID: `{}`", input.card_id.trim());
    let _ = writeln!(md, "- Project ID: `{}`", input.project_id.trim());
    let _ = writeln!(md, "- Card Revision: `{}`", input.card_revision);
    let _ = writeln!(
        md,
        "- Assistance Mode: `{}`",
        assist_label(input.assistance_mode)
    );
    if let Some(goal) = input.intake_goal {
        let _ = writeln!(md, "- Intake Goal: `{goal:?}`");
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

    let _ = writeln!(md, "## Current Problem / Description");
    if input.card_description.trim().is_empty() {
        let _ = writeln!(md, "_No initial brief provided._\n");
    } else {
        let _ = writeln!(md, "{}\n", input.card_description.trim());
    }

    if let Some(existing) = input
        .current_spec_markdown
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(md, "## Prior / Current Spec Draft (`spec.md`)");
        let _ = writeln!(md, "```markdown\n{existing}\n```\n");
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

    append_spec_output_contract(&mut md, &input.expected_output_contract);
    md
}

fn append_spec_output_contract(md: &mut String, custom: &str) {
    let _ = writeln!(md, "## Expected Spec Output Contract");
    let _ = writeln!(
        md,
        "- For an unapproved change, maintenance, audit or codebase draft, investigate repository facts before asking business preferences. A normal bound Spec proposal can append `brownfieldContext` with the exact current `expectedRevision` from read_brief. Include observations with sourcePaths and limitations, preservation linked to observationIds, intendedChanges, and uncertainties with investigation, owner and revisitWhen. Existing IDs can only repeat identical records. Preserve prior source identities and ask the user to revisit stale observations or accepted intent. These statements record authored source inspection and require human review.\n"
    );
    let _ = writeln!(
        md,
        "- Use exact workspace-relative paths such as `src/session.ts` in `sourcePaths`. Cite only files you inspected."
    );
    let _ = writeln!(
        md,
        "- Save an observable requirement as an item in `acceptanceCriteria` on a `spec` proposal. Use its stable `id` (such as `AC-01`) and its observable `text`."
    );
    let _ = writeln!(
        md,
        "- A minimal Spec proposal looks like this; replace every value with your own: `{{ \"stage\": \"spec\", \"kind\": \"spec\", \"expectedRevision\": 3, \"title\": \"...\", \"brief\": \"...\", \"acceptanceCriteria\": [{{ \"id\": \"AC-01\", \"text\": \"...\" }}], \"constraints\": [\"...\"] }}`."
    );
    let _ = writeln!(
        md,
        "- When a proposal is rejected, the error names the field to correct. Fix that field and propose again in the same turn; the authorization lasts until the turn ends."
    );
    let _ = writeln!(
        md,
        "- If `legion_workflow_board_propose` is missing or does not allow kind `spec` in this turn, put the complete draft in your reply and tell the user to choose **Authorize draft proposals** on the card, which starts another turn here."
    );
    let _ = writeln!(
        md,
        "- Save a reviewable draft in this turn even when a product question stays open. Record the assumption you made in `constraints` and ask the question in your reply."
    );
    let _ = writeln!(
        md,
        "- To raise a challenge concern, send a separate `challenge` proposal with `action` set to `start` and new concerns marked `unresolved`. Use the current revision after each accepted proposal."
    );
    let _ = writeln!(
        md,
        "- For challenge `synthesize`, copy the concerns from `card.challengeReceipt.concerns`. Keep each `id`, `summary`, and `disposition` verbatim, along with the recorded `answer` or `reason` and any other recorded concern fields."
    );
    if custom.trim().is_empty() {
        let _ = writeln!(
            md,
            "- Use `legion_workflow_board_read_brief` and `legion_workflow_board_propose` (`stage: \"spec\"`)."
        );
        let _ = writeln!(
            md,
            "- Never self-approve the spec or run `git commit` on `.legion/workflows/`."
        );
    } else {
        let _ = writeln!(md, "{}", custom.trim());
    }
}

pub(crate) fn append_plan_m2_context(md: &mut String, input: &PlanBriefInput) {
    if let Some(exp) = input
        .exploration_summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(md, "## Guided Exploration Summary\n{exp}\n");
    }
    if !input.resolved_decisions.is_empty() {
        append_list_section(
            md,
            "Resolved Decisions",
            &input.resolved_decisions,
            "- None.",
        );
    }
    if let Some(ch_sum) = input
        .challenge_receipt_summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(md, "## Challenge Summary\n{ch_sum}\n");
    }
    append_challenge_concerns(md, &input.challenge_concerns);
    append_lenses_section(md, &input.design_lenses);
    append_alternatives_section(
        md,
        &input.design_alternatives,
        input.selected_alternative_id.as_deref(),
        input.selection_rationale.as_deref(),
    );
    if !input.existing_tasks_summary.is_empty() {
        append_list_section(
            md,
            "Existing Tasks Summary",
            &input.existing_tasks_summary,
            "- None.",
        );
    }
}

fn append_challenge_concerns(md: &mut String, concerns: &[BriefChallengeConcern]) {
    if concerns.is_empty() {
        return;
    }
    let _ = writeln!(md, "## Challenge Concerns & Operator Dispositions");
    for c in concerns {
        let note = c
            .operator_note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_default(|s| format!(" — `{s}`"));
        let _ = writeln!(
            md,
            "- **{}** [{}]: {}{}",
            c.id.trim(),
            c.disposition.trim(),
            c.summary.trim(),
            note
        );
    }
    let _ = writeln!(md);
}

fn append_lenses_section(md: &mut String, lenses: &[WorkflowBoardPlanLensEntry]) {
    if lenses.is_empty() {
        return;
    }
    let _ = writeln!(md, "## Design Lenses");
    for l in lenses {
        let state = match l.applicable {
            Some(true) => format!("applicable: {}", l.summary.as_deref().unwrap_or("").trim()),
            Some(false) => format!(
                "not-applicable: {}",
                l.reason.as_deref().unwrap_or("").trim()
            ),
            None => "undecided".to_owned(),
        };
        let _ = writeln!(md, "- {:?}: {}", l.lens, state);
    }
    let _ = writeln!(md);
}

fn append_alternatives_section(
    md: &mut String,
    alts: &[WorkflowBoardPlanAlternative],
    selected_id: Option<&str>,
    rationale: Option<&str>,
) {
    if alts.is_empty() && selected_id.is_none() {
        return;
    }
    let _ = writeln!(md, "## Design Alternatives");
    for alt in alts {
        let _ = writeln!(
            md,
            "- **{}** (`{}`): {} (Tradeoffs: {})",
            alt.title.trim(),
            alt.id.trim(),
            alt.summary.trim(),
            alt.tradeoffs.trim()
        );
    }
    if let Some(sel) = selected_id.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = writeln!(md, "- Selected Alternative: `{sel}`");
    }
    if let Some(rat) = rationale.map(str::trim).filter(|s| !s.is_empty()) {
        let _ = writeln!(md, "- Selection Rationale: {rat}");
    }
    let _ = writeln!(md);
}

pub(crate) fn opt_non_empty<'a>(val: Option<&'a str>, fallback: &'a str) -> &'a str {
    val.map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}

fn looks_like_raw_sensor_dump(item: &str) -> bool {
    item.contains('\n')
        || item.contains("[ah guard]")
        || item.contains("PreToolUse deny")
        || item.contains("error TS")
        || item.contains("error[E")
        || item.trim_start().starts_with("FAIL ")
        || item.trim_start().starts_with("× ")
}

pub(crate) fn append_receipt_or_sensor_section(
    md: &mut String,
    heading: &str,
    items: &[String],
    empty_line: &str,
) {
    let _ = writeln!(md, "## {heading}");
    if items.is_empty() {
        let _ = writeln!(md, "{empty_line}\n");
        return;
    }
    for item in items {
        let trimmed = item.trim();
        if looks_like_raw_sensor_dump(trimmed) {
            let diags = extract_sensor_diagnostics("check", trimmed);
            let rendered = format_sensor_diagnostics_markdown(&diags);
            if !rendered.is_empty() {
                md.push_str(&rendered);
                continue;
            }
        }
        let _ = writeln!(md, "- {trimmed}");
    }
    let _ = writeln!(md);
}

pub(crate) fn append_sensor_failures_section(md: &mut String, failures: &[SensorFailureLog]) {
    if failures.is_empty() {
        return;
    }
    let _ = writeln!(md, "## Actionable Sensor Fix Prompts");
    for failure in failures {
        let hint = failure
            .tool_hint
            .as_deref()
            .unwrap_or(failure.sensor_id.as_str());
        let diags = extract_sensor_diagnostics(hint, &failure.raw_output);
        let _ = writeln!(md, "### Sensor `{}`", failure.sensor_id.trim());
        let rendered = format_sensor_diagnostics_markdown(&diags);
        if rendered.is_empty() {
            let _ = writeln!(md, "- No failure output recorded.");
        } else {
            md.push_str(&rendered);
        }
    }
    let _ = writeln!(md);
}
