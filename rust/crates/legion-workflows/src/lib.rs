#![forbid(unsafe_code)]
//! Durable workflows runtime and local-only agent feedback support.

pub mod definitions;
pub mod definitions_fs;
pub mod definitions_reload;
pub mod engine;
pub mod engine_agent;
pub mod engine_agent_turns;
pub mod engine_ops;
pub mod engine_queries;
pub mod engine_replay;
pub mod engine_replay_ext;
pub mod engine_step;
pub mod engine_sweep;
pub mod engine_triggers;
pub mod engine_wait;
pub mod feedback;
pub mod feedback_types;
pub mod hermes_yaml;
mod hermes_yaml_ast;
mod hermes_yaml_exec;
mod hermes_yaml_nodes;
pub mod hermes_yaml_parser;
mod hermes_yaml_scalars;
mod hermes_yaml_template;
mod hermes_yaml_validate;
pub mod hooks_util;
pub mod journal;
pub mod js_boa;
pub mod js_boa_loader;
pub mod js_driver;
pub mod js_prelude;
pub mod js_prelude_api;
pub mod js_prelude_driver;
pub mod js_prelude_schemas;
pub mod js_specs;
pub mod js_step_forge;
pub mod js_step_ops;
pub mod js_worker;
pub mod js_worker_probe;
pub mod mail_deliver;
pub mod schema;
pub mod schema_validate;
pub mod scrub;
pub mod stage_brief;
pub mod stage_brief_m3;
mod stage_brief_render;
mod stage_brief_sensor_parsers;
pub mod stage_brief_sensors;
pub mod stage_driver_common;
pub mod stage_entropy_cleanup;
pub mod stage_execute;
pub mod stage_goal_loop;
mod stage_goal_loop_exec;
mod stage_goal_loop_gates;
mod stage_goal_loop_helpers;
pub mod stage_plan;
pub mod stage_review;
pub mod stage_spec;
pub mod store;
pub mod store_ops;
pub mod store_queries;
pub mod store_refs_kv;
pub mod store_run_ext;
pub mod time;
pub mod trace;
pub mod trace_types;
pub mod traits;
pub mod traits_forge;
pub mod triggers_hooks;
pub mod ts_lexer;
pub mod ts_strip;
pub mod ts_strip_decls;
pub mod ts_strip_expr;
pub mod ts_strip_helpers;
pub mod ts_strip_types;
pub mod types;
pub mod types_extra;
pub mod waits_mail;
pub mod waits_queries;

pub use engine::{WorkflowBodyDriver, WorkflowDefinition, WorkflowEngine};
pub use engine_agent::{AgentStepOptions, AgentStepOutcome};
pub use engine_replay::ReplayContext;
pub use engine_step::{EngineControl, PassOutcome, RunEndInfo, StepExecContext};
pub use hermes_yaml::{
    CompiledHermesWorkflow, compile_hermes_yaml, compile_hermes_yaml_named, import_hermes_yaml,
};
pub use journal::{JournalEntry, WorkflowJournal};
pub use schema::ensure_workflow_and_feedback_schema;
pub use stage_brief::{
    AssembledPlanBrief, AssembledSpecBrief, BriefChallengeConcern, PlanBriefInput, SpecBriefInput,
    build_plan_brief, build_spec_brief, sha256_prefixed,
};
pub use stage_brief_m3::{
    AssembledExecuteBrief, AssembledReviewBrief, ExecuteBriefInput, ReviewBriefInput,
    build_execute_brief, build_execute_brief_with_sensors, build_review_brief,
};
pub use stage_brief_sensors::{
    MAX_DIAGNOSTICS_PER_SENSOR, SensorDiagnostic, SensorFailureLog, SensorToolKind,
    extract_sensor_diagnostics, format_sensor_diagnostics_markdown, format_sensor_fix_prompt,
};
pub use stage_execute::{
    ExecuteStageDriver, WORKFLOW_BOARD_EXECUTE_NAME, WORKFLOW_BOARD_EXECUTE_VERSION,
};
pub use stage_goal_loop::{
    ComputationalSensorSpec, DEFAULT_GOAL_MAX_REPAIRS, DEFAULT_GOAL_MAX_TURNS,
    EntropyCleanupStageDriver, GOAL_STATUS_COMPLETED, GOAL_STATUS_HUMAN_GATE_REJECTED,
    GOAL_STATUS_MAX_TURNS_REACHED, GOAL_STATUS_REPAIR_LIMIT_REACHED, GoalLoopCheckpointCursor,
    GoalLoopOptions, GoalLoopOutcome, GoalSensorRunner, SensorEvalResult,
    WORKFLOW_ENTROPY_CLEANUP_NAME, WORKFLOW_ENTROPY_CLEANUP_VERSION, detect_human_gate_categories,
    entropy_cleanup_definition, entropy_cleanup_scheduled_definition, execute_goal_loop,
    list_goal_loop_cursors, rewind_goal_loop_to_cursor,
};
pub use stage_plan::{
    PlanStageDriver, WORKFLOW_BOARD_PLAN_NAME, WORKFLOW_BOARD_PLAN_VERSION,
    builtin_stage_definitions,
};
pub use stage_review::{
    ReviewStageDriver, WORKFLOW_BOARD_REVIEW_NAME, WORKFLOW_BOARD_REVIEW_VERSION,
};
pub use stage_spec::{SpecStageDriver, WORKFLOW_BOARD_SPEC_NAME, WORKFLOW_BOARD_SPEC_VERSION};
pub use store::WorkflowStore;
pub use traits::{
    PullRequestQuery, PullRequestStanding, UnavailableAgentDriver, UnavailableForgeDriver,
    WorkflowAgentDriver, WorkflowForgeDriver,
};
pub use triggers_hooks::{
    WebhookKeyFn, check_triggers, daily_trigger, every_trigger, issues_opened_trigger,
    pull_requests_opened_trigger,
};
pub use ts_strip::{
    ExternalImport, ExternalImportKind, StrippedSource, detect_external_imports, strip_typescript,
};
pub use types::{
    SignalDelivery, WorkflowCounts, WorkflowDefinitionChangeResult, WorkflowDefinitionFile,
    WorkflowDefinitionFiles, WorkflowDefinitionProblem, WorkflowDefinitionState, WorkflowError,
    WorkflowRun, WorkflowRunDetail, WorkflowRunReference, WorkflowRunStatus, WorkflowRunsSnapshot,
    WorkflowStepKind, WorkflowStepStatus,
};
