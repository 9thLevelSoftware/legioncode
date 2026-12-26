#![forbid(unsafe_code)]
//! Live Server I/O Engine for `legioncode serve`.

pub mod acp_protocol_io;
pub mod acp_registry;
pub mod acp_subprocess;
pub mod aegis_bridge;
mod aegis_bridge_cli;
mod aegis_bridge_parse;
pub mod antigravity_account;
mod approvals;
mod archive_artifacts;
pub mod archive_service;
mod codify_board_synthesis;
pub mod codify_service;
pub mod codify_templates;
pub mod context_pack;
mod context_pack_scan;
pub mod device_hub;
mod driver_resolver;
pub mod error;
pub mod git_checkpoints;
pub mod git_checkpoints_cli;
pub mod http_api;
mod http_api_routes;
pub mod http_auth;
pub mod http_auth_admin;
pub mod http_auth_guard;
mod http_env;
pub mod http_integrations;
pub mod http_integrations_scm;
pub mod http_mcp_signin;
pub mod http_peer_pairing;
pub mod http_peer_relay;
pub mod http_peer_relay_client;
pub mod http_preview_tunnel;
pub mod http_projects;
pub mod http_projects_models;
pub mod http_projects_read;
pub mod http_traces;
pub mod http_workspace_folders;
pub mod non_acp_http;
mod non_acp_managed_spec;
pub mod non_acp_subprocess;
pub mod non_acp_subprocess_loop;
pub mod non_acp_subprocess_proto;
pub mod non_acp_turn_sink;
pub mod outbox_checkpoints;
pub mod outbox_executor;
pub mod outbox_extra;
pub mod outbox_state;
pub mod outbox_turn_dispatch;
pub mod preview_browser;
pub mod preview_browser_catalog;
pub mod preview_browser_diag;
mod preview_browser_resize;
pub mod preview_cdp;
pub mod project_setup_output;
pub mod protected_inputs;
pub mod provider_probe;
pub mod qualification;
pub mod replay_driver;
mod scheduled_task_edit;
mod scheduled_task_schedule;
mod scheduled_task_store;
pub mod scheduled_tasks;
pub mod startup_auto_pull;
pub mod static_assets;
pub mod static_assets_http;
pub mod storage_cleanup;
mod stream_coalescer;
pub mod terminal_runtime;
pub mod terminal_session;
pub mod thread_launcher;
mod thread_launcher_reuse;
mod thread_launcher_sync;
mod thread_launcher_types;
mod thread_launcher_workspace;
pub mod turn_events;
pub mod turn_events_builders;
pub mod turn_events_updates;
pub mod workbench_gates;
pub mod workbench_sensors;
pub mod workbench_service;
pub mod workflow_board;
mod workflow_board_amend_ops;
mod workflow_board_approvals;
mod workflow_board_assurance;
mod workflow_board_briefs;
mod workflow_board_briefs_m3;
mod workflow_board_brownfield;
mod workflow_board_challenge;
mod workflow_board_check_identity;
mod workflow_board_check_process;
mod workflow_board_checks;
mod workflow_board_cli_acceptance;
mod workflow_board_cli_adoption;
mod workflow_board_cli_adoption_compatibility;
mod workflow_board_cli_adoption_review;
mod workflow_board_cli_assistance;
mod workflow_board_cli_assurance_source;
mod workflow_board_cli_check_translation;
mod workflow_board_cli_comparisons;
mod workflow_board_cli_comparisons_adoption;
mod workflow_board_cli_component_assurance;
mod workflow_board_cli_decision_adoption;
mod workflow_board_cli_import;
mod workflow_board_cli_import_seeds;
mod workflow_board_cli_locks;
mod workflow_board_cli_method_completion;
mod workflow_board_cli_method_history;
mod workflow_board_cli_plan_mapping;
mod workflow_board_cli_plan_obligations;
mod workflow_board_cli_planning_decisions;
mod workflow_board_cli_preparation;
mod workflow_board_cli_preparation_decisions;
mod workflow_board_cli_render;
mod workflow_board_cli_restore;
mod workflow_board_cli_scan;
mod workflow_board_cli_scan_meta;
mod workflow_board_cli_scan_tasks;
mod workflow_board_cli_source_guard;
mod workflow_board_cli_spec_mapping;
mod workflow_board_cli_spec_obligations;
mod workflow_board_cli_strategy;
mod workflow_board_cli_task_scope;
mod workflow_board_cli_testing;
mod workflow_board_cli_yaml;
mod workflow_board_cli_yaml_flow;
pub mod workflow_board_component_assurance;
pub mod workflow_board_component_catalog;
mod workflow_board_create;
mod workflow_board_decision_followup;
mod workflow_board_decisions;
mod workflow_board_delivery_commit;
mod workflow_board_diff;
mod workflow_board_diff_glob;
mod workflow_board_dispatch_packet;
mod workflow_board_exec_ops;
mod workflow_board_execute_admission;
mod workflow_board_execute_outcome;
mod workflow_board_explore_challenge;
mod workflow_board_fs;
mod workflow_board_hydration;
mod workflow_board_hydration_m2;
mod workflow_board_hydration_m3;
mod workflow_board_hydration_plan;
mod workflow_board_hydration_ship;
mod workflow_board_immutable_check;
mod workflow_board_immutable_route;
mod workflow_board_intake;
mod workflow_board_intake_sources;
pub mod workflow_board_journal;
mod workflow_board_locks;
mod workflow_board_m3_api;
mod workflow_board_mutations;
mod workflow_board_plan;
mod workflow_board_plan_inputs;
mod workflow_board_preparation;
mod workflow_board_product_source_admission;
pub mod workflow_board_recovery;
mod workflow_board_render;
mod workflow_board_render_plan;
mod workflow_board_reply_json;
mod workflow_board_required_outputs;
mod workflow_board_retirement;
mod workflow_board_review_parse;
mod workflow_board_review_source;
mod workflow_board_risk_probe;
mod workflow_board_ship_ops;
mod workflow_board_snapshot;
mod workflow_board_spec_approve;
mod workflow_board_spec_readiness;
mod workflow_board_stage;
mod workflow_board_stage_exec;
mod workflow_board_stage_m3;
mod workflow_board_stage_m3_policy;
mod workflow_board_stage_m3_preflight;
mod workflow_board_stage_mcp;
mod workflow_board_stage_prep;
mod workflow_board_stage_resources;
mod workflow_board_task_file_capture;
mod workflow_board_task_settlement;
mod workflow_board_testing_order;
mod workflow_board_turn_observer;
mod workflow_board_types;
mod workflow_board_usage;
pub mod workflow_driver;
pub mod workflow_driver_forge;
pub mod workflow_driver_pump;

pub use acp_registry::{AcpDriverSpec, AcpProcessRegistry};
pub use acp_subprocess::{AcpTurnInput, execute_acp_turn};
mod managed_spec_mcp;
mod native_stage_draft;
mod workflow_board_chat;
mod workflow_board_chat_failure;
mod workflow_board_stage_draft;
pub use device_hub::{DeviceHubBackend, DeviceHubProcessState, LocalDeviceHubManager};
pub use driver_resolver::apply_claude_resume_env;
pub use error::ServerRuntimeError;
pub use git_checkpoints::{
    CaptureCheckpointRequest, CapturedCheckpoint, GitCheckpointEngine, RollbackExecutionOutcome,
};
pub use http_api::{RuntimeHttpState, runtime_api_router, runtime_full_router};
pub use http_auth::{AuthenticatedPrincipal, authenticate_headers};
pub use http_auth_guard::{authorize_request, authorize_scopes};
pub use http_env::assets::SignedHttpUrl;
pub use http_mcp_signin::{McpOAuthFlowConfig, McpSignInRegistry};
pub use http_peer_relay_client::{
    relay_peer_thread_history, relay_peer_thread_item, relay_peer_thread_stream,
};
pub use http_projects_models::{HttpProject, HttpProjectSnapshot};
pub use http_projects_read::{
    ProjectScriptAction, ProjectSettingsOverride, apply_saved_project_settings,
    read_project_with_saved_settings, resolve_project_scripts_value,
};
pub use http_traces::{format_redacted_access_log, normalize_otlp_payload};
pub use http_workspace_folders::{
    add_task_folder_repository_service, get_workspace_task_folder_service,
    list_workspace_folders_service, scan_workspace_folders_service,
};
pub use managed_spec_mcp::ManagedSpecMcp;
pub use native_stage_draft::{
    ChatFeatureAuthority, NativeStageDraftAuthority, NativeStageDraftMcp,
};
pub use non_acp_http::{NonAcpHttpDriver, NonAcpHttpTurnInput, execute_non_acp_http_turn};
pub use non_acp_subprocess::{
    NonAcpProcessRegistry, NonAcpSubprocessInput, execute_non_acp_subprocess_turn,
};
pub use non_acp_subprocess_proto::NonAcpSubprocessKind;
pub use outbox_executor::{ProviderDriverMode, RuntimeOutboxExecutor};
pub use outbox_state::utc_now_iso;
pub use preview_browser::{
    PreviewAction, PreviewBrowserRuntime, PreviewLaunchDiagnostic, diagnose_browser_launch_failure,
    discover_browser_executable,
};
pub use preview_browser_catalog::{
    ChromeArchiveSpec, ChromePlatform, MANAGED_CHROME_VERSION, all_chrome_archive_specs,
    chrome_archive_spec,
};
pub use preview_cdp::{CdpConnection, CdpKeyEventParams, CdpMouseEventParams};
pub use project_setup_output::{
    OUTPUT_LINE_MAX_LENGTH, PARTIAL_LINE_MAX_LENGTH, SetupScriptLineBuffer,
};
pub use provider_probe::{ProviderProbeResult, ProviderProbeService, ProviderProbeTarget};
pub use replay_driver::{ReplayTurnInput, execute_dev_replay_turn, select_dev_replay_scenario};
pub use startup_auto_pull::{
    AutoPullOutcome, AutoPullProjectSpec, GitStatusFetchOptions, StatusFetchCoordinator,
    auto_pull_projects,
};
pub use static_assets::{serve_workspace_asset_file, static_assets_router};
pub use static_assets_http::{
    is_workspace_preview_entry_path, resolve_previewable_workspace_asset,
};
pub use storage_cleanup::{
    CleanupGitStatusRunner, ForkPullRequestRef, OsCleanupGitStatusRunner, WorktreeCleanupCandidate,
    WorktreeCleanupEntry, contains_non_dangling_nested_git_repo, evaluate_and_clean_worktrees,
    find_merged_pr_in_head_repository, is_dangling_gitfile,
};
pub use terminal_runtime::TerminalRuntime;
pub use terminal_session::{TerminalOpenRequest, TerminalOpenResult, TerminalSnapshotResult};
pub use thread_launcher::{
    LaunchThreadRequest, LaunchThreadResult, ThreadLaunchError, ThreadLauncher,
    parse_interaction_mode_strict, parse_runtime_mode_strict, resolve_default_model_selection,
    resolve_default_runtime_mode,
};
pub use turn_events::{TurnEmitContext, commit_runtime_events};
pub use workbench_service::WorkbenchService;
pub use workflow_board::ProjectWorkflowBoardService;
pub use workflow_board_recovery::{WriteJournalRecoveryReport, reconcile_incomplete_write_journal};
pub use workflow_driver::OrchestratorWorkflowAgentDriver;
pub use workflow_driver_forge::ScmWorkflowForgeDriver;
pub use workflow_driver_pump::{MilestoneHubWorkflowSink, start_orchestration_milestone_pump};

/// Crate version reported by `legion-server-runtime`.
pub const SERVER_RUNTIME_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Returns the crate version string for `legion-server-runtime`.
pub const fn server_runtime_version() -> &'static str {
    SERVER_RUNTIME_VERSION
}

pub mod workflow_board_verification_output;

mod workflow_board_cli_verification_output;

mod workflow_board_local_delivery;
pub use workflow_board_local_delivery::{LocalDeliveryAttempt, LocalDeliveryTarget};

mod workflow_board_cli_reconciliation;

pub mod architecture_service;
pub mod tile_assistant;
pub mod tile_context;
pub mod tile_generator_models;
pub mod tile_provider;
pub mod tile_provider_discovery;

mod architecture_cache;
mod architecture_projection;
