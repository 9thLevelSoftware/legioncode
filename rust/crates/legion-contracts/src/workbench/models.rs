//! Context Engineering and Harness Engineering DTOs (`workbench.ts`).

use serde::{Deserialize, Serialize};

use crate::ids::{ProjectId, ProviderDriverKind, ProviderInstanceId, WorkflowCardId};

use super::validators::{
    deserialize_opt_string, deserialize_opt_trimmed_non_empty, deserialize_present_some,
    deserialize_present_trimmed_non_empty, deserialize_trimmed_non_empty,
    deserialize_trimmed_non_empty_vec,
};

/// Operator-controlled workspace autonomy mode (`legion-ide` authority model).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyMode {
    /// Operator drives every step manually; no autonomous agent loop actions.
    Manual,
    /// Agent proposes contracts and drafts; operator approves every action.
    Assist,
    /// Agent executes bounded tasks within approved contracts; human gates escalate.
    Delegate,
    /// Agent runs bounded `Planner -> Generator -> Evaluator` loops on qualified runtimes.
    Automate,
}

impl AutonomyMode {
    /// Returns the canonical wire string for this autonomy mode.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Assist => "assist",
            Self::Delegate => "delegate",
            Self::Automate => "automate",
        }
    }
}

/// Blast-radius categories requiring explicit human confirmation regardless of autonomy mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HumanGateCategory {
    /// Authentication, session tokens, or identity boundaries.
    Auth,
    /// Billing, subscriptions, or payment processing flows.
    Payments,
    /// Authorization scopes, RBAC, or OS/sandbox permissions.
    Permissions,
    /// Irreversible schema drops, truncates, or destructive data migrations.
    DestructiveMigrations,
    /// Final merge/push/release delivery ship gate.
    DeliveryShip,
    /// Promoting a Codify lesson proposal into repository rules, skills, or evals.
    CodifyPromote,
}

/// Layer 2 Context Engineering report summarizing repo-map health, tool budget, and freshness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextPackReport {
    /// Relative path to root `AGENTS.md` / `CLAUDE.md` repo map (`null` when absent).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub repo_map_path: Option<String>,
    /// Line count of the primary repo map (`>= 0`).
    pub repo_map_lines: u64,
    /// Whether `repo_map_lines` fits within the configured progressive-disclosure budget.
    pub repo_map_within_budget: bool,
    /// Active skill names loaded for the scoped context.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub skills_loaded: Vec<String>,
    /// Number of MCP tools exposed after stage/mode scoping (`>= 0`).
    pub exposed_mcp_tools_count: u64,
    /// SHA-256 digest of the workspace `BaselineManifest` (`null` before capture).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub baseline_digest: Option<String>,
    /// Source paths or links detected as stale or broken since baseline capture.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub stale_sources: Vec<String>,
    /// Context-poisoning or oversized-payload warnings surfaced before turn launch.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty_vec")]
    pub poisoning_warnings: Vec<String>,
    /// Optional owning project identifier.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub project_id: Option<ProjectId>,
    /// Optional bound workflow card identifier.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub card_id: Option<WorkflowCardId>,
    /// Optional bound workflow run identifier.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_trimmed_non_empty"
    )]
    pub run_id: Option<String>,
    /// Optional snapshot generation ISO-8601 timestamp.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub generated_at: Option<String>,
}

/// Verdict configured on a `PreToolUse` / command-policy harness rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarnessRuleVerdict {
    /// Permit matching invocations without prompting.
    Allow,
    /// Escalate matching invocations for operator confirmation.
    Ask,
    /// Block matching invocations deterministically.
    Deny,
    /// Disable the rule explicitly via human override.
    Off,
}

/// Human-authored rule override stored in `.harness/policy.json` or project settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessRuleOverride {
    /// Rule identifier (`e.g. "no-rm-rf"`).
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub rule_id: String,
    /// Configured override verdict.
    pub verdict: HarnessRuleVerdict,
    /// Optional command or path match pattern (`null` when targeting the built-in rule pattern).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub pattern: Option<String>,
    /// Optional human rationale (`null` when omitted).
    #[serde(deserialize_with = "deserialize_opt_string")]
    pub reason: Option<String>,
}

/// Classification distinguishing deterministic checks from model/eval graders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorKind {
    /// Deterministic compiler, linter, hook-test, or argv verification check.
    Computational,
    /// Fresh-context LLM reviewer or cassette/live evaluation grader.
    Inferential,
}

/// Current execution status of a registered workbench sensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SensorStatus {
    /// Registered and awaiting execution.
    Idle,
    /// Currently running.
    Running,
    /// Latest run passed cleanly.
    Passed,
    /// Latest run failed.
    Failed,
    /// Intentionally skipped for the current scope.
    Skipped,
    /// Backing binary or fixture is unavailable on this host.
    Unavailable,
}

/// Summary of a computational or inferential sensor surfaced in `HarnessHealthReport`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorSummary {
    /// Stable sensor identifier.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub sensor_id: String,
    /// Human-readable sensor label.
    #[serde(deserialize_with = "deserialize_trimmed_non_empty")]
    pub label: String,
    /// Sensor category (`computational` vs `inferential`).
    pub kind: SensorKind,
    /// Latest status.
    pub status: SensorStatus,
    /// Cumulative pass count in the active scope.
    pub pass_count: u64,
    /// Cumulative fail count in the active scope.
    pub fail_count: u64,
    /// ISO-8601 timestamp of last execution (`null` if never run).
    #[serde(deserialize_with = "deserialize_opt_string")]
    pub last_run_at: Option<String>,
    /// Actionable summary or failure detail (`null` when clean).
    #[serde(deserialize_with = "deserialize_opt_string")]
    pub detail: Option<String>,
}

/// Health state reported by `aegis-harness` (`ah doctor`) canary probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AegisCanaryState {
    /// `ah` is installed, `.harness/` is initialized, and canary checks pass.
    Healthy,
    /// One or more canary checks or hook fixtures failed.
    Degraded,
    /// `ah` is installed or native guard is active, but `.harness/` is not initialized.
    Uninitialized,
    /// `ah` CLI is not installed on `PATH`.
    Unavailable,
}

/// Combined `.harness/` canary and `.harness/metrics.jsonl` (`ah stats`) status summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AegisCanaryStatus {
    /// Whether the `ah` binary was found on `PATH`.
    pub available: bool,
    /// Whether `.harness/` exists in the project workspace.
    pub initialized: bool,
    /// Overall canary state.
    pub state: AegisCanaryState,
    /// Detected `ah` CLI version (`null` when unavailable).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub cli_version: Option<String>,
    /// Relative path to `.harness/policy.json` (`null` when absent).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub policy_path: Option<String>,
    /// Total canary checks evaluated.
    pub total_checks: u64,
    /// Passing canary checks count.
    pub passed_checks: u64,
    /// Recorded `deny` incidents from `.harness/metrics.jsonl`.
    pub denied_incidents: u64,
    /// Recorded `ask` escalations from `.harness/metrics.jsonl`.
    pub asked_incidents: u64,
    /// ISO-8601 timestamp of last canary probe (`null` if never probed).
    #[serde(deserialize_with = "deserialize_opt_string")]
    pub checked_at: Option<String>,
    /// Diagnostic summary message (`null` when nominal).
    #[serde(deserialize_with = "deserialize_opt_string")]
    pub message: Option<String>,
}

/// Isolation backend verified during runtime qualification (`ouroboros`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxBackend {
    /// Linux `bubblewrap` namespace sandbox.
    Bwrap,
    /// macOS `sandbox-exec` Seatbelt profile.
    Seatbelt,
    /// Containerized Docker isolation.
    Docker,
    /// Isolated worktree/directory copy fallback.
    Copy,
}

impl SandboxBackend {
    /// Returns the wire string representation of this sandbox backend.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bwrap => "bwrap",
            Self::Seatbelt => "seatbelt",
            Self::Docker => "docker",
            Self::Copy => "copy",
        }
    }
}

/// Qualification outcome for a provider runtime instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualificationStatus {
    /// Binary identity and sandbox probe succeeded; eligible for `Automate` loops.
    Qualified,
    /// Runtime works with reduced isolation (e.g. `copy` fallback).
    Degraded,
    /// Qualification probe failed.
    Failed,
    /// Not yet probed.
    Unverified,
}

impl QualificationStatus {
    /// Returns the wire string representation of this qualification status.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Qualified => "qualified",
            Self::Degraded => "degraded",
            Self::Failed => "failed",
            Self::Unverified => "unverified",
        }
    }
}

/// Persisted runtime qualification receipt for a provider instance (`ouroboros`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeQualificationRecord {
    /// Qualified provider instance slug.
    pub provider_instance_id: ProviderInstanceId,
    /// Optional underlying provider driver kind.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub driver: Option<ProviderDriverKind>,
    /// Resolved executable path (`null` when unresolved).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub executable_path: Option<String>,
    /// Reported CLI/runtime version (`null` when unavailable).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub runtime_version: Option<String>,
    /// SHA-256 hex digest of the provider binary (`null` when unavailable).
    #[serde(deserialize_with = "deserialize_opt_trimmed_non_empty")]
    pub binary_sha256: Option<String>,
    /// Verified sandbox backend.
    pub sandbox_backend: SandboxBackend,
    /// Qualification outcome.
    pub status: QualificationStatus,
    /// Optional diagnostic detail from the qualification probe.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present_some"
    )]
    pub detail: Option<String>,
    /// ISO-8601 timestamp when qualification completed.
    pub verified_at: String,
}

/// Layer 3 Harness Engineering health report returned by `workbench.getHarnessHealth`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessHealthReport {
    /// Project identifier.
    pub project_id: ProjectId,
    /// Active workspace autonomy mode.
    pub autonomy_mode: AutonomyMode,
    /// Whether `.harness/` directory is present in the project workspace.
    pub harness_present: bool,
    /// Effective human-authored rule overrides.
    pub policy_overrides: Vec<HarnessRuleOverride>,
    /// `aegis-harness` canary and incident metrics summary.
    pub canary: AegisCanaryStatus,
    /// Recorded runtime qualification receipts.
    pub qualifications: Vec<RuntimeQualificationRecord>,
    /// Deterministic computational sensor summaries.
    pub computational_sensors: Vec<SensorSummary>,
    /// Fresh-context inferential sensor summaries.
    pub inferential_sensors: Vec<SensorSummary>,
    /// Active blast-radius human gates blocking autonomous progression.
    pub active_human_gates: Vec<HumanGateCategory>,
    /// ISO-8601 generation timestamp.
    pub generated_at: String,
}
