#![forbid(unsafe_code)]
//! Bounded `Planner -> Generator -> Evaluator` goal loop types, human-gate classification,
//! and checkpoint time-travel cursor inspection.

use legion_contracts::workbench::HumanGateCategory;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::journal::{JournalEntryStatus, WorkflowJournal};
use crate::stage_brief_sensors::SensorDiagnostic;
use crate::traits::{AgentLaunch, AgentModel, BoxFuture};
use crate::types::WorkflowError;

pub use crate::stage_entropy_cleanup::{
    EntropyCleanupStageDriver, WORKFLOW_ENTROPY_CLEANUP_NAME, WORKFLOW_ENTROPY_CLEANUP_VERSION,
    entropy_cleanup_definition, entropy_cleanup_scheduled_definition,
};
pub use crate::stage_goal_loop_exec::execute_goal_loop;

/// Default maximum bounded repair attempts before sticky `REPAIR_LIMIT_REACHED`.
pub const DEFAULT_GOAL_MAX_REPAIRS: u32 = 2;
/// Default maximum agent turns (planner + generator + evaluator passes) per goal loop.
pub const DEFAULT_GOAL_MAX_TURNS: u32 = 8;

/// Terminal status when all computational sensors and evaluator checks pass.
pub const GOAL_STATUS_COMPLETED: &str = "COMPLETED";
/// Sticky terminal status when repair attempts reach `max_repairs` without passing.
pub const GOAL_STATUS_REPAIR_LIMIT_REACHED: &str = "REPAIR_LIMIT_REACHED";
/// Sticky terminal status when total agent turns reach `max_turns` without passing.
pub const GOAL_STATUS_MAX_TURNS_REACHED: &str = "MAX_TURNS_REACHED";
/// Terminal status when an operator rejects a blast-radius human gate (`ask`).
pub const GOAL_STATUS_HUMAN_GATE_REJECTED: &str = "HUMAN_GATE_REJECTED";

const fn default_max_repairs() -> u32 {
    DEFAULT_GOAL_MAX_REPAIRS
}

const fn default_max_turns() -> u32 {
    DEFAULT_GOAL_MAX_TURNS
}

/// Deterministic computational sensor specification executed before the inferential evaluator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputationalSensorSpec {
    /// Stable sensor identifier (e.g. `"typecheck"`, `"oxlint"`, `"cargo-test"`).
    pub sensor_id: String,
    /// Optional human-readable label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Argv-only command vector (`program` + arguments; never passed to a shell).
    #[serde(default)]
    pub argv: Vec<String>,
    /// Optional tool family hint (`"tsc"`, `"oxlint"`, `"cargo"`, `"vitest"`, `"ah"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_hint: Option<String>,
}

/// Result captured from executing one [`ComputationalSensorSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorEvalResult {
    /// Matching sensor identifier.
    pub sensor_id: String,
    /// `true` when exit status / assertion succeeded.
    pub passed: bool,
    /// Captured stdout/stderr or diagnostic text.
    #[serde(default)]
    pub raw_output: String,
    /// Optional workspace paths observed as modified during verification.
    #[serde(default)]
    pub touched_paths: Vec<String>,
    /// Optional git checkpoint ref captured after sensor execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_ref: Option<String>,
}

/// Custom computational sensor executor callback for native Rust callers and tests.
pub type GoalSensorRunner = dyn Fn(
        &ComputationalSensorSpec,
        u32,
        &Value,
    ) -> BoxFuture<'static, Result<SensorEvalResult, String>>
    + Send
    + Sync;

/// Replay cursor linking a `WorkflowJournal` sequence entry to an optional git `checkpointRef`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalLoopCheckpointCursor {
    /// Goal step name owning this cursor.
    pub goal_name: String,
    /// Loop phase (`"planner"`, `"generator"`, `"sensors"`, `"human_gate"`, `"evaluator"`).
    pub phase: String,
    /// 1-based cumulative turn index within the goal loop.
    pub turn_index: u32,
    /// 0-based repair attempt index (`0` = initial attempt, `1..=max_repairs` = repairs).
    pub repair_index: u32,
    /// Monotonic `workflow_engine_journal.seq` at cursor capture time.
    pub journal_seq: i64,
    /// Journal entry key (`goal/<name>/cursor/<idx>`).
    pub entry_key: String,
    /// Optional hidden git checkpoint ref (`refs/legion/checkpoints/...` or commit SHA).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_ref: Option<String>,
}

/// Configuration for [`execute_goal_loop`] and JS `Legion.goal(name, opts)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalLoopOptions {
    /// Primary objective / control contract summary handed to the loop.
    #[serde(alias = "prompt", alias = "brief")]
    pub goal_prompt: String,
    /// Optional explicit prompt override for the `Planner` phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planner_prompt: Option<String>,
    /// Optional prompt for the fresh-context inferential `Evaluator` phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluator_prompt: Option<String>,
    /// Skip dedicated `Planner` agent turn (e.g. single `agent_task` `goal_mode` nodes).
    #[serde(default)]
    pub skip_planner: bool,
    /// Maximum repair retries after initial attempt (defaults to `2`).
    #[serde(default = "default_max_repairs")]
    pub max_repairs: u32,
    /// Maximum total agent turns across planner, generator, and evaluator.
    #[serde(default = "default_max_turns")]
    pub max_turns: u32,
    /// Deterministic computational sensors run before the inferential evaluator.
    #[serde(default)]
    pub computational_sensors: Vec<ComputationalSensorSpec>,
    /// Contract-declared blast-radius human gates requiring explicit `ask` approval.
    #[serde(default)]
    pub human_gate_categories: Vec<HumanGateCategory>,
    /// Initial known touched workspace paths to evaluate against blast-radius gates.
    #[serde(default)]
    pub touched_paths: Vec<String>,
    /// Optional initial baseline/checkpoint git ref.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_ref: Option<String>,
    /// Optional JSON Schema enforced on generator structured output (`result_contract`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Map<String, Value>>,
    /// Optional JSON Schema enforced on evaluator structured output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluator_schema: Option<Map<String, Value>>,
    /// When `true`, reaching `REPAIR_LIMIT_REACHED` also pauses the run with sticky journal lock.
    #[serde(default)]
    pub pause_on_repair_limit: bool,
    /// Optional model override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<AgentModel>,
    /// Optional project ID or workspace directory path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Optional linked environment ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// Optional thread launch strategy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<AgentLaunch>,
    /// Optional timeout per turn / human gate in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<i64>,
}

/// Final or sticky-halted outcome returned by [`execute_goal_loop`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalLoopOutcome {
    /// Outcome status (`COMPLETED`, `REPAIR_LIMIT_REACHED`, `MAX_TURNS_REACHED`, `HUMAN_GATE_REJECTED`).
    pub status: String,
    /// Planner output, if the planner phase ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Value>,
    /// Latest generator output value.
    pub output: Value,
    /// Number of repair passes consumed (`0..=max_repairs`).
    pub repairs_used: u32,
    /// Configured `max_repairs` budget.
    pub max_repairs: u32,
    /// Total agent turns executed across planner, generator, and evaluator.
    pub turns_used: u32,
    /// Triggered human-gate categories that were evaluated.
    #[serde(default)]
    pub triggered_human_gates: Vec<HumanGateCategory>,
    /// Actionable sensor diagnostics from the final failed pass, if any.
    #[serde(default)]
    pub diagnostics: Vec<SensorDiagnostic>,
    /// Evaluator summary or failure reason, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Recorded replay/checkpoint cursors across every phase and repair attempt.
    #[serde(default)]
    pub cursors: Vec<GoalLoopCheckpointCursor>,
}

/// Classifies touched paths and explicit contract gates into deduplicated [`HumanGateCategory`] blockers.
#[must_use]
pub fn detect_human_gate_categories(
    touched_paths: &[String],
    explicit: &[HumanGateCategory],
) -> Vec<HumanGateCategory> {
    let mut found: Vec<HumanGateCategory> = Vec::new();
    let mut push_unique = |cat: HumanGateCategory| {
        if !found.contains(&cat) {
            found.push(cat);
        }
    };
    for &cat in explicit {
        push_unique(cat);
    }
    for raw in touched_paths {
        let norm = raw.trim().replace('\\', "/").to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if path_matches_any(
            &norm,
            &[
                "auth",
                "login",
                "oauth",
                "jwt",
                "passkey",
                "sso",
                "credential",
                "secrets",
            ],
        ) {
            push_unique(HumanGateCategory::Auth);
        }
        if path_matches_any(
            &norm,
            &[
                "payment",
                "payments",
                "billing",
                "stripe",
                "invoice",
                "checkout",
                "subscription",
            ],
        ) {
            push_unique(HumanGateCategory::Payments);
        }
        if norm.starts_with(".harness/")
            || norm == ".harness"
            || path_matches_any(
                &norm,
                &[
                    "permission",
                    "permissions",
                    "rbac",
                    "acl",
                    "policy",
                    "capabilities",
                ],
            )
        {
            push_unique(HumanGateCategory::Permissions);
        }
        if path_matches_any(
            &norm,
            &[
                "migration",
                "migrations",
                "drop_table",
                "truncate",
                "destructive",
            ],
        ) {
            push_unique(HumanGateCategory::DestructiveMigrations);
        }
    }
    found
}

fn path_matches_any(norm_path: &str, needles: &[&str]) -> bool {
    norm_path
        .split(['/', '.', '-', '_'])
        .any(|seg| !seg.is_empty() && needles.contains(&seg))
}

/// Reads all recorded [`GoalLoopCheckpointCursor`] entries for `run_id` (optionally scoped to `goal_name`).
pub fn list_goal_loop_cursors(
    journal: &WorkflowJournal,
    run_id: &str,
    goal_name: Option<&str>,
) -> Result<Vec<GoalLoopCheckpointCursor>, WorkflowError> {
    let entries = journal.list_entries(run_id)?;
    let prefix = goal_name.map(|n| format!("goal/{n}/cursor/"));
    let mut cursors = Vec::new();
    for entry in entries {
        let matches = match &prefix {
            Some(p) => entry.entry_key.starts_with(p),
            None => entry.entry_key.starts_with("goal/") && entry.entry_key.contains("/cursor/"),
        };
        if matches
            && entry.status == JournalEntryStatus::Completed
            && let Some(raw) = entry.payload_json
            && let Ok(mut cursor) = serde_json::from_str::<GoalLoopCheckpointCursor>(&raw)
        {
            cursor.journal_seq = entry.seq;
            cursors.push(cursor);
        }
    }
    Ok(cursors)
}

/// Rewinds `WorkflowJournal` entries after `max_seq` for Checkpoint Time-Travel Replay while
/// keeping sticky `REPAIR_LIMIT_REACHED` and `repairs_used` counters intact when `preserve_sticky_limits` is `true`.
pub fn rewind_goal_loop_to_cursor(
    journal: &WorkflowJournal,
    run_id: &str,
    max_seq: i64,
    preserve_sticky_limits: bool,
) -> Result<usize, WorkflowError> {
    let entries = journal.list_entries(run_id)?;
    let mut removed = 0usize;
    for entry in entries {
        if entry.seq <= max_seq {
            continue;
        }
        if preserve_sticky_limits
            && (entry.entry_key.ends_with("/limit_reached")
                || entry.entry_key.ends_with("/repairs_used"))
        {
            continue;
        }
        journal.delete_entry(run_id, &entry.entry_key)?;
        removed += 1;
    }
    Ok(removed)
}
