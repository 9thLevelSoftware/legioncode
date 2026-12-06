#![forbid(unsafe_code)]
//! `argv`-only planned check runner with scrubbed child environment, credential-scrubbed logs,
//! snapshot digest binding, and `record_check_receipt` persistence.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use legion_contracts::workflow_board::{
    WorkflowBoardCliImportProvenance, WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
    is_valid_argv_command,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::check_source_captures::record_source_bound_check_receipt;
use legion_persistence::workflow_board_repo::product_governance::validate_current_plan_product_governance;
use legion_persistence::workflow_board_repo::types_m3::{
    CardExecutionDetail, RecordCheckReceiptInput,
};
use legion_persistence::workflow_board_repo::{
    get_card_detail, get_card_planning_detail, get_cli_import_by_card,
};
use legion_workflows::scrub::scrub_feedback_text;
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::process::Command;
use uuid::Uuid;

#[path = "workflow_board_manual_check_claim.rs"]
pub(crate) mod manual_claim;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_check_identity::CheckLaunchIdentity;
use crate::workflow_board_check_process::{CheckLifecycle, OwnedCheckProcess};
use crate::workflow_board_cli_render::render_imported_card_json;
use crate::workflow_board_execute_admission::{
    check_checkout_is_unfenced, checkout_has_other_active_writer, checkout_identity,
};
use crate::workflow_board_fs::{
    ensure_confined_card_dir, resolve_card_workspace_root, validate_safe_card_id,
};
use crate::workflow_board_journal::{
    JournaledWriteSpec, ensure_confined_deliverable_target, finalize_staged_files,
    stage_and_write_temp_files,
};
use crate::workflow_board_locks::{acquire_card_lock, acquire_checkout_dispatch};
use crate::workflow_board_render::{parse_stored_spec_fields, render_card_json};
use crate::workflow_board_snapshot::{
    capture_check_source_inputs, compute_product_snapshot_digest, reconcile_card_and_snapshot,
    reconcile_evidence_source_captures, resolve_head_commit_sha,
};
use crate::workflow_board_types::{db_lock_err, internal, map_repo_err};

const MAX_EXCERPT_CHARS: usize = 4096;
pub(crate) const MAX_CHECK_STREAM_BYTES: u64 = 1024 * 1024;
pub(crate) const MAX_CHECK_DURATION: Duration = Duration::from_mins(15);

/// Executes a planned `argv`-only check directly in the card worktree (zero shell, scrubbed env)
/// and records a snapshot-bound `CheckReceipt`.
pub(crate) async fn run_planned_check_impl(
    orchestrator: &Arc<Orchestrator>,
    card_id_raw: &str,
    check_id_raw: &str,
    expected_revision: Option<u64>,
    notify_project: impl Fn(&str),
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    let card_id = validate_safe_card_id(card_id_raw)?;
    let check_id = check_id_raw.trim();
    if check_id.is_empty() {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            "checkId cannot be empty",
        ));
    }
    let _card_guard = acquire_card_lock(orchestrator, card_id).await;
    let workspace = {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        manual_check_workspace(&conn, card_id)?
    };
    let checkout = workspace
        .to_str()
        .and_then(checkout_identity)
        .ok_or_else(checkout_changed)?;
    let _checkout_guard = acquire_checkout_dispatch(orchestrator, &checkout).await;
    let validate_workspace = |conn: &rusqlite::Connection| {
        if manual_check_workspace(conn, card_id)? != workspace {
            return Err(checkout_changed());
        }
        Ok(())
    };
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        validate_workspace(&conn)?;
        check_checkout_is_unfenced(&conn, &checkout)?;
        if checkout_has_other_active_writer(&conn, &checkout, card_id)? {
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidStageTransition,
                "Another card owns this checkout for Execute. Settle or reconcile its attempt before running the planned check.",
            ));
        }
    }
    let prepared = prepare_planned_check_run(
        orchestrator,
        card_id,
        check_id,
        expected_revision,
        &utc_now_iso(),
        &notify_project,
    )?;
    if prepared.ws_root.canonicalize().ok().as_ref() != Some(&workspace) {
        return Err(checkout_changed());
    }
    let prepared = PreparedCheckRun {
        ws_root: workspace.clone(),
        manual_checkout: Some(checkout),
        ..prepared
    };
    let receipt_id = format!("rcpt-{}", Uuid::new_v4().simple());
    run_prepared_check(
        orchestrator,
        card_id,
        check_id,
        prepared,
        &receipt_id,
        None,
        None,
        validate_workspace,
        notify_project,
    )
    .await
}

fn manual_check_workspace(
    conn: &rusqlite::Connection,
    card: &str,
) -> Result<PathBuf, WorkflowBoardRequestError> {
    let card = get_card_detail(conn, card).map_err(map_repo_err)?.card;
    resolve_card_workspace_root(conn, &card)?
        .canonicalize()
        .map_err(|_| checkout_changed())
}

fn checkout_changed() -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        "The planned-check workspace changed or is unavailable. Refresh the card and run the check again.",
    )
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "One owned execution and transactional receipt boundary preserves authority ordering"
)]
pub(crate) async fn run_prepared_check(
    orchestrator: &Arc<Orchestrator>,
    card_id: &str,
    check_id: &str,
    prepared: PreparedCheckRun,
    receipt_id: &str,
    identity: Option<&CheckLaunchIdentity>,
    expected_source: Option<&str>,
    validate: impl Fn(&rusqlite::Connection) -> Result<(), WorkflowBoardRequestError>,
    notify_project: impl Fn(&str),
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    let PreparedCheckRun {
        ws_root,
        card_dir,
        argv,
        card_revision,
        project_id,
        prepared_snapshot,
        immutable_candidate,
        manual_checkout,
    } = prepared;
    let source_inputs = capture_check_source_inputs(&ws_root)?;
    let order_context = {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        crate::workflow_board_testing_order::resolve_check(&conn, card_id, check_id)?
    };
    let order_context =
        crate::workflow_board_testing_order::capture_check(&ws_root, order_context)?;
    validate_frozen_preparation(
        &ws_root,
        &argv,
        &prepared_snapshot,
        &source_inputs,
        expected_source,
        identity,
    )?;
    {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        validate(&conn)?;
        let current = get_card_detail(&conn, card_id).map_err(map_repo_err)?;
        crate::workflow_board_assurance::require_check_controls(
            current.card.plan_json.as_deref(),
            check_id,
            &ws_root,
            immutable_candidate.is_some(),
        )?;
        crate::workflow_board_assurance::require_check_plan_authority(
            &conn,
            card_id,
            current.card.plan_json.as_deref(),
        )?;
        legion_persistence::workflow_board_repo::method_catalog::validate_check_selection(
            &conn, card_id, check_id,
        )
        .map_err(map_repo_err)?;
    }

    let immutable_sandbox = immutable_candidate
        .as_ref()
        .map(|_| crate::workflow_board_immutable_route::sandbox_digest(&ws_root))
        .transpose()?;
    let CheckExecution {
        output: exec_out,
        launch_failure,
        runner_digest,
    } = if let Some(error) =
        crate::protected_inputs::check_card_verification_tampering(&ws_root, &card_dir)
    {
        let stderr_scrubbed = scrub_feedback_text(&error.message, &[], 16_384).text;
        CheckExecution {
            output: ScrubbedExecOutput {
                exit_code: None,
                stdout_digest: None,
                stdout_scrubbed: String::new(),
                stderr_excerpt: bound_excerpt(&stderr_scrubbed),
                stderr_scrubbed,
                stdout_excerpt: None,
                duration_ms: 0,
            },
            launch_failure: Some(error),
            runner_digest: None,
        }
    } else if let Some(candidate) = &immutable_candidate {
        if identity.is_some() {
            return Err(internal(
                "Immutable candidate Checks require explicit manual execution",
            ));
        }
        let launched_at = Instant::now();
        let runner = CheckLaunchIdentity::capture(&ws_root, &argv[0])?;
        let (output, _) = match crate::workflow_board_immutable_route::execute(
            &ws_root, candidate, &argv,
        )
        .await
        {
            Ok(output) => output,
            Err(error) => {
                let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
                legion_persistence::workflow_board_repo::check_source_captures::stale_check_runner_captures(&conn, card_id, &[check_id.to_owned()], &utc_now_iso()).map_err(map_repo_err)?;
                notify_project(&project_id);
                return Err(error);
            }
        };
        let stdout_scrubbed =
            scrub_feedback_text(&String::from_utf8_lossy(&output.stdout), &[], 16_384).text;
        let stderr_scrubbed =
            scrub_feedback_text(&String::from_utf8_lossy(&output.stderr), &[], 16_384).text;
        CheckExecution {
            output: ScrubbedExecOutput {
                exit_code: output.exit_code.map(i64::from),
                stdout_digest: Some(legion_workflows::sha256_prefixed(&output.stdout)),
                stdout_excerpt: bound_excerpt(&stdout_scrubbed),
                stderr_excerpt: bound_excerpt(&stderr_scrubbed),
                stdout_scrubbed,
                stderr_scrubbed,
                duration_ms: i64::try_from(launched_at.elapsed().as_millis()).unwrap_or(i64::MAX),
            },
            launch_failure: None,
            runner_digest: Some(runner.digest),
        }
    } else if let Some(identity) = identity {
        execute_frozen_check(&ws_root, &argv, identity).await?
    } else {
        let manual = manual_checkout
            .as_deref()
            .map(|checkout| manual_claim::ManualCheck {
                orchestrator,
                card_id,
                check_id,
                receipt_id,
                checkout,
                card_revision,
                snapshot: &prepared_snapshot,
                source: &source_inputs,
            });
        execute_captured_check(&ws_root, &argv, manual.as_ref()).await?
    };
    let commit_sha = verify_check_source_inputs(
        orchestrator,
        card_id,
        &ws_root,
        &project_id,
        &prepared_snapshot,
        &source_inputs,
        &notify_project,
    )?;
    let runner_digest = runner_digest.as_deref();
    if let Some(expected) = runner_digest {
        verify_check_runner_identity(
            orchestrator,
            card_id,
            &ws_root,
            &argv[0],
            expected,
            &notify_project,
        )?;
    }
    crate::workflow_board_testing_order::verify_check(&ws_root, order_context.as_ref())?;
    let finished_iso = utc_now_iso();
    let log_rel = write_scrubbed_check_log(
        &card_dir,
        check_id,
        receipt_id,
        &source_inputs,
        runner_digest,
        &exec_out,
        immutable_candidate.as_ref(),
    )?;
    let status = if exec_out.exit_code == Some(0) {
        "passed"
    } else {
        "failed"
    };

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let receipt_tx =
        rusqlite::Transaction::new_unchecked(&conn, rusqlite::TransactionBehavior::Immediate)
            .map_err(|error| internal(error.to_string()))?;
    validate(&conn)?;
    legion_persistence::workflow_board_repo::method_catalog::validate_check_selection(
        &conn, card_id, check_id,
    )
    .map_err(map_repo_err)?;
    let rev_id = format!("rev-{}", Uuid::new_v4().simple());
    let mut detail = record_source_bound_check_receipt(
        &conn,
        &RecordCheckReceiptInput {
            card_id,
            revision_id: &rev_id,
            receipt_id,
            expected_revision: card_revision,
            check_id,
            argv: &argv,
            status,
            exit_code: exec_out.exit_code,
            log_ref: Some(&log_rel),
            stdout_excerpt: exec_out.stdout_excerpt.as_deref(),
            stderr_excerpt: exec_out.stderr_excerpt.as_deref(),
            duration_ms: Some(exec_out.duration_ms),
            snapshot_digest: &prepared_snapshot,
            commit_sha: commit_sha.as_deref(),
        },
        &source_inputs,
        runner_digest,
        exec_out.stdout_digest.as_deref(),
        &finished_iso,
    )
    .map_err(map_repo_err)?;
    if let Some(candidate) = &immutable_candidate {
        crate::workflow_board_immutable_route::capture(&ws_root, candidate)?;
        let sandbox = immutable_sandbox
            .as_deref()
            .ok_or_else(|| internal("Immutable sandbox identity missing"))?;
        if crate::workflow_board_immutable_route::sandbox_digest(&ws_root)? != sandbox {
            return Err(internal(
                "Immutable sandbox changed before receipt admission",
            ));
        }
        crate::workflow_board_immutable_route::record(&conn, receipt_id, candidate, sandbox)?;
        detail = legion_persistence::workflow_board_repo::get_card_execution_detail(&conn, card_id)
            .map_err(map_repo_err)?;
    }
    crate::workflow_board_testing_order::record_check(
        &conn,
        order_context.as_ref(),
        receipt_id,
        detail.planning.card_detail.card.revision,
        exec_out.exit_code,
        launch_failure.is_none(),
        &source_inputs,
        runner_digest,
        &prepared_snapshot,
    )?;
    receipt_tx
        .commit()
        .map_err(|error| internal(error.to_string()))?;
    sync_card_json_file(&card_dir, &detail.planning.card_detail.card)?;
    notify_project(&project_id);
    match launch_failure {
        Some(error) => Err(error),
        None => Ok(detail),
    }
}

fn validate_frozen_preparation(
    root: &Path,
    argv: &[String],
    snapshot: &str,
    source: &str,
    expected_source: Option<&str>,
    identity: Option<&CheckLaunchIdentity>,
) -> Result<(), WorkflowBoardRequestError> {
    if expected_source.is_some_and(|expected| {
        expected != source || compute_product_snapshot_digest(root) != snapshot
    }) {
        return Err(internal("Verification source changed before dispatch"));
    }
    if let Some(identity) = identity {
        let current = CheckLaunchIdentity::capture(root, &argv[0])?;
        if current.digest != identity.digest {
            return Err(internal("Verification runner changed before dispatch"));
        }
    }
    Ok(())
}

fn verify_check_runner_identity(
    orchestrator: &Orchestrator,
    card_id: &str,
    workspace_root: &Path,
    program: &str,
    expected: &str,
    notify_project: &impl Fn(&str),
) -> Result<(), WorkflowBoardRequestError> {
    if CheckLaunchIdentity::capture(workspace_root, program)
        .is_ok_and(|current| current.digest == expected)
    {
        return Ok(());
    }
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    reconcile_evidence_source_captures(
        &conn,
        card_id,
        workspace_root,
        &utc_now_iso(),
        notify_project,
    )?;
    Err(WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ExternalEditDetected,
        "The planned check's executable or launch environment changed during the run. Rerun the check against the intended toolchain.",
    ))
}

fn verify_check_source_inputs(
    orchestrator: &Orchestrator,
    card_id: &str,
    workspace_root: &Path,
    project_id: &str,
    prepared_snapshot: &str,
    source_inputs: &str,
    notify_project: &impl Fn(&str),
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let commit_sha_before_snapshot = resolve_head_commit_sha(workspace_root);
    let observed_snapshot_digest = compute_product_snapshot_digest(workspace_root);
    let commit_sha = resolve_head_commit_sha(workspace_root);
    let observed_source_inputs = match capture_check_source_inputs(workspace_root) {
        Ok(capture) => capture,
        Err(error) => {
            reconcile_after_check_input_change(
                orchestrator,
                card_id,
                workspace_root,
                project_id,
                notify_project,
            )?;
            return Err(error);
        }
    };
    if observed_snapshot_digest != prepared_snapshot
        || commit_sha_before_snapshot != commit_sha
        || source_inputs != observed_source_inputs
    {
        reconcile_after_check_input_change(
            orchestrator,
            card_id,
            workspace_root,
            project_id,
            notify_project,
        )?;
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ExternalEditDetected,
            "Workspace source changed while the planned check was running; rerun the check against the reconciled snapshot",
        ));
    }
    Ok(commit_sha)
}

fn reconcile_after_check_input_change(
    orchestrator: &Orchestrator,
    card_id: &str,
    workspace_root: &Path,
    project_id: &str,
    notify_project: &impl Fn(&str),
) -> Result<(), WorkflowBoardRequestError> {
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let _ = reconcile_card_and_snapshot(&conn, card_id, workspace_root, &utc_now_iso())?;
    drop(conn);
    notify_project(project_id);
    Ok(())
}

struct ScrubbedExecOutput {
    exit_code: Option<i64>,
    stdout_digest: Option<String>,
    stdout_scrubbed: String,
    stderr_scrubbed: String,
    stdout_excerpt: Option<String>,
    stderr_excerpt: Option<String>,
    duration_ms: i64,
}

struct CheckExecution {
    output: ScrubbedExecOutput,
    launch_failure: Option<WorkflowBoardRequestError>,
    runner_digest: Option<String>,
}

pub(crate) struct ReleaseCheckOutput {
    pub exit_code: Option<i64>,
    pub stdout_digest: Option<String>,
    pub stdout_excerpt: Option<String>,
    pub stderr_excerpt: Option<String>,
}

pub(crate) async fn execute_release_check(
    root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
) -> Result<ReleaseCheckOutput, WorkflowBoardRequestError> {
    let output = execute_frozen_check(root, argv, identity).await?.output;
    Ok(ReleaseCheckOutput {
        exit_code: output.exit_code,
        stdout_digest: output.stdout_digest,
        stdout_excerpt: output
            .stdout_excerpt
            .map(|text| text.chars().take(256).collect()),
        stderr_excerpt: output
            .stderr_excerpt
            .map(|text| text.chars().take(256).collect()),
    })
}

async fn execute_captured_check(
    ws_root: &Path,
    argv: &[String],
    manual: Option<&manual_claim::ManualCheck<'_>>,
) -> Result<CheckExecution, WorkflowBoardRequestError> {
    let launched_at = Instant::now();
    let (execution, runner_digest) = match CheckLaunchIdentity::capture(ws_root, &argv[0]) {
        Ok(identity) => (
            execute_argv_with_claim(ws_root, argv, &identity, manual).await,
            Some(identity.digest),
        ),
        Err(error) => (Err(error), None),
    };
    let (output, launch_failure) = match execution {
        Ok(output) => (output, None),
        Err(error) if error.code == WorkflowBoardRequestErrorCode::LaunchFailed => {
            let stderr_scrubbed = scrub_feedback_text(&error.message, &[], 16_384).text;
            let output = ScrubbedExecOutput {
                exit_code: None,
                stdout_digest: None,
                stdout_scrubbed: String::new(),
                stderr_excerpt: bound_excerpt(&stderr_scrubbed),
                stderr_scrubbed,
                stdout_excerpt: None,
                duration_ms: i64::try_from(launched_at.elapsed().as_millis()).unwrap_or(i64::MAX),
            };
            (output, Some(error))
        }
        Err(error) => return Err(error),
    };
    Ok(CheckExecution {
        output,
        launch_failure,
        runner_digest,
    })
}

async fn execute_argv_with_claim(
    root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
    manual: Option<&manual_claim::ManualCheck<'_>>,
) -> Result<ScrubbedExecOutput, WorkflowBoardRequestError> {
    let Some(manual) = manual else {
        return execute_argv_scrubbed(root, argv, identity, None).await;
    };
    let lifecycle = CheckLifecycle::new();
    let claim = manual.claim(argv, &identity.digest)?;
    let outcome = execute_argv_scrubbed(root, argv, identity, Some(&lifecycle)).await;
    manual.settle(&claim, &lifecycle)?;
    outcome
}

async fn execute_frozen_check(
    root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
) -> Result<CheckExecution, WorkflowBoardRequestError> {
    Ok(CheckExecution {
        output: execute_argv_scrubbed(root, argv, identity, None).await?,
        launch_failure: None,
        runner_digest: Some(identity.digest.clone()),
    })
}

async fn execute_argv_scrubbed(
    ws_root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
    lifecycle: Option<&CheckLifecycle>,
) -> Result<ScrubbedExecOutput, WorkflowBoardRequestError> {
    if !is_valid_argv_command(argv) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            "Planned check command must be a valid non-shell argv list",
        ));
    }
    let started = Instant::now();
    let mut cmd = Command::new(&identity.program);
    #[cfg(unix)]
    cmd.arg0(&argv[0]);
    cmd.args(&argv[1..])
        .current_dir(ws_root)
        .env_clear()
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.envs(identity.environment.iter().map(|(key, value)| (key, value)));

    let execution_error = |detail| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::LaunchFailed,
            format!("Failed to execute planned check `{}`: {detail}", argv[0]),
        )
    };
    let mut process = match lifecycle {
        Some(lifecycle) => OwnedCheckProcess::spawn_observed(&mut cmd, lifecycle),
        None => OwnedCheckProcess::spawn(&mut cmd),
    }
    .map_err(|error| execution_error(error.to_string()))?;
    let (owned_job, child) = process.parts();
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| execution_error("stdout pipe unavailable".to_owned()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| execution_error("stderr pipe unavailable".to_owned()))?;
    let collected = crate::workflow_board_check_process::collect(
        owned_job.wait(child),
        async {
            tokio::try_join!(
                read_check_output(stdout, "stdout"),
                read_check_output(stderr, "stderr"),
            )
        },
        || owned_job.terminate(),
    )
    .await;
    if collected.is_err() && lifecycle.is_some() {
        let _ = process.finish_cleanup().await;
    }
    let (status, stdout, stderr) = collected.map_err(|error| execution_error(error.to_string()))?;
    let duration_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    let stdout_scrubbed = scrub_feedback_text(&String::from_utf8_lossy(&stdout), &[], 16_384).text;
    let stderr_scrubbed = scrub_feedback_text(&String::from_utf8_lossy(&stderr), &[], 16_384).text;
    let stdout_excerpt = bound_excerpt(&stdout_scrubbed);
    let stderr_excerpt = bound_excerpt(&stderr_scrubbed);

    Ok(ScrubbedExecOutput {
        exit_code: status.code().map(i64::from),
        stdout_digest: Some(legion_workflows::sha256_prefixed(&stdout)),
        stdout_scrubbed,
        stderr_scrubbed,
        stdout_excerpt,
        stderr_excerpt,
        duration_ms,
    })
}

async fn read_check_output(stream: impl AsyncRead + Unpin, name: &str) -> io::Result<Vec<u8>> {
    let mut capture = Vec::new();
    let received = stream
        .take(MAX_CHECK_STREAM_BYTES + 1)
        .read_to_end(&mut capture)
        .await?;
    if received as u64 > MAX_CHECK_STREAM_BYTES {
        return Err(io::Error::other(format!(
            "{name} exceeded its {MAX_CHECK_STREAM_BYTES}-byte output limit"
        )));
    }
    Ok(capture)
}

fn bound_excerpt(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut out: String = trimmed.chars().take(MAX_EXCERPT_CHARS).collect();
    if trimmed.chars().count() > MAX_EXCERPT_CHARS {
        out.push_str("\n...[truncated]");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn planned_check_rejects_output_over_limit() -> Result<(), Box<dyn std::error::Error>> {
        let workspace = tempfile::tempdir()?;
        fs::write(
            workspace.path().join("emit.mjs"),
            "process.stdout.write(Buffer.alloc(1024 * 1024 + 1, 0x78));\n",
        )?;
        let launch = CheckLaunchIdentity::capture(workspace.path(), "node")?;
        let result = execute_argv_scrubbed(
            workspace.path(),
            &["node".into(), "emit.mjs".into()],
            &launch,
            None,
        )
        .await;
        assert!(
            matches!(result, Err(error) if error.code == WorkflowBoardRequestErrorCode::LaunchFailed
                && error.message.contains("output limit")),
            "a check exceeding its output limit must fail with a useful diagnostic"
        );
        Ok(())
    }
}

fn write_scrubbed_check_log(
    card_dir: &Path,
    check_id: &str,
    receipt_id: &str,
    source_inputs: &str,
    runner_digest: Option<&str>,
    exec_out: &ScrubbedExecOutput,
    immutable: Option<&legion_contracts::workflow_board::WorkflowBoardImmutableCheckCandidate>,
) -> Result<String, WorkflowBoardRequestError> {
    let safe_check = check_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    let rel = format!("logs/{safe_check}-{receipt_id}.log");
    let target = card_dir
        .join("logs")
        .join(format!("{safe_check}-{receipt_id}.log"));
    let safe_target = ensure_confined_deliverable_target(card_dir, &target, true)?;
    let mut content = format!(
        "effective_assurance: {}\nexit_code: {:?}\nduration_ms: {}\nsource_input_digest: {source_inputs}\ncheck_runner_digest: {}\nassurance: mutable-source endpoint comparison\nsource_boundary: Git tracked and nonignored files, or non-Git files within 64000-entry and 768-MiB capture budgets; Git and workflow metadata excluded\nlimitations: ignored dependencies, external inputs, indirect toolchain dependencies, transient reverted edits and process isolation are outside this capture\n\n=== STDOUT ===\n{}\n\n=== STDERR ===\n{}\n",
        serde_json::to_string(&crate::workflow_board_assurance::successful_check_profile(
            immutable.is_some()
        ))
        .map_err(|e| internal(e.to_string()))?,
        exec_out.exit_code,
        exec_out.duration_ms,
        runner_digest.unwrap_or("unavailable"),
        exec_out.stdout_scrubbed,
        exec_out.stderr_scrubbed
    );
    if let Some(candidate) = immutable {
        content.insert_str(0, &format!("immutable_input: {}\nimmutable_boundary: private copied read-only candidate file; host /usr interpreter and toolchain remain mutable; no workspace or credential bind; nonzero results are unverified\n", serde_json::to_string(candidate).map_err(|e| internal(e.to_string()))?));
    }
    fs::write(&safe_target, content)
        .map_err(|e| internal(format!("Failed writing check log `{rel}`: {e}")))?;
    Ok(rel)
}

pub(crate) fn sync_card_json_file(
    card_dir: &Path,
    card: &legion_persistence::workflow_board_repo::types::CardRow,
) -> Result<(), WorkflowBoardRequestError> {
    let target = card_dir.join("card.json");
    let safe = ensure_confined_deliverable_target(card_dir, &target, true)?;
    let tmp = card_dir.join(format!("card.json.sync-{}.tmp", Uuid::new_v4().simple()));
    let safe_tmp = ensure_confined_deliverable_target(card_dir, &tmp, true)?;
    let fields = parse_stored_spec_fields(&card.spec_json);
    let rendered = match card
        .import_provenance_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<WorkflowBoardCliImportProvenance>(raw).ok())
    {
        Some(prov) => render_imported_card_json(card, &fields, &prov)?,
        None => render_card_json(card, &fields)?,
    };
    fs::write(&safe_tmp, rendered.as_bytes())
        .map_err(|e| internal(format!("Failed writing temp card.json: {e}")))?;
    fs::rename(&safe_tmp, &safe).map_err(|e| internal(format!("Failed syncing card.json: {e}")))
}

/// Re-journals `card.json` and `import-provenance.json` on disk after CLI policy acknowledgement.
pub(crate) fn sync_cli_policy_deliverables(
    conn: &rusqlite::Connection,
    ws_root: &Path,
    card_id: &str,
    now_iso: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(cli_row) = get_cli_import_by_card(conn, card_id).map_err(map_repo_err)? else {
        return Ok(());
    };
    let detail = get_card_detail(conn, card_id).map_err(map_repo_err)?;
    let provenance: WorkflowBoardCliImportProvenance =
        serde_json::from_str(&cli_row.import_provenance_json)
            .map_err(|e| internal(format!("Invalid persisted CLI provenance JSON: {e}")))?;
    let fields = parse_stored_spec_fields(&detail.card.spec_json);
    let card_json = render_imported_card_json(&detail.card, &fields, &provenance)?;
    let prov_json = serde_json::to_string_pretty(&provenance)
        .map_err(|e| internal(format!("Failed to serialize import-provenance.json: {e}")))?;
    let card_dir = ensure_confined_card_dir(ws_root, card_id)?;
    let rev = Some(detail.card.revision);
    let writes = vec![
        JournaledWriteSpec {
            key: "card.json".to_owned(),
            bytes: card_json.as_bytes().to_vec(),
            expected_digest: legion_workflows::sha256_prefixed(card_json.as_bytes()),
            revision: rev,
        },
        JournaledWriteSpec {
            key: "import-provenance.json".to_owned(),
            bytes: prov_json.as_bytes().to_vec(),
            expected_digest: legion_workflows::sha256_prefixed(prov_json.as_bytes()),
            revision: rev,
        },
    ];
    let staged = stage_and_write_temp_files(conn, card_id, &card_dir, &writes, now_iso)?;
    finalize_staged_files(conn, &staged, now_iso)
}

pub(crate) struct PreparedCheckRun {
    pub(crate) immutable_candidate:
        Option<legion_contracts::workflow_board::WorkflowBoardImmutableCheckCandidate>,
    pub(crate) ws_root: PathBuf,
    card_dir: PathBuf,
    pub(crate) argv: Vec<String>,
    card_revision: i64,
    pub(crate) project_id: String,
    pub(crate) prepared_snapshot: String,
    manual_checkout: Option<String>,
}

pub(crate) fn prepare_planned_check_run(
    orchestrator: &Orchestrator,
    card_id: &str,
    check_id: &str,
    expected_revision: Option<u64>,
    now_iso: &str,
    notify_project: &impl Fn(&str),
) -> Result<PreparedCheckRun, WorkflowBoardRequestError> {
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
    let card = &planning.card_detail.card;
    if let Some(exp) = expected_revision
        && i64::try_from(exp).ok() != Some(card.revision)
    {
        let cur = u64::try_from(card.revision.max(1)).unwrap_or(1);
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::RevisionConflict,
            format!("Revision conflict on card `{card_id}`: expected {exp}, current {cur}"),
        )
        .with_current_revision(cur));
    }
    crate::workflow_board_assurance::require_card_supported(&conn, card_id)?;
    let ws_root = resolve_card_workspace_root(&conn, card)?;
    let immutable =
        crate::workflow_board_immutable_route::selected(card.plan_json.as_deref(), check_id)?
            .is_some();
    crate::workflow_board_assurance::require_check_controls(
        card.plan_json.as_deref(),
        check_id,
        &ws_root,
        immutable,
    )?;
    crate::workflow_board_assurance::require_check_plan_authority(
        &conn,
        card_id,
        card.plan_json.as_deref(),
    )?;
    crate::workflow_board_execute_admission::reject_cli_source_marker_for_check(
        &conn, card_id, &ws_root,
    )?;
    let (invalidated, prepared_snapshot) =
        reconcile_card_and_snapshot(&conn, card_id, &ws_root, now_iso)?;
    if invalidated {
        notify_project(&card.project_id);
    }
    let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
    let card = &planning.card_detail.card;
    if matches!(card.status.as_str(), "paused" | "completed" | "shipped") {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidStageTransition,
            format!(
                "Cannot run planned check while card status is `{}`",
                card.status
            ),
        ));
    }
    validate_current_plan_product_governance(&conn, card_id).map_err(map_repo_err)?;
    let check = planning
        .planned_checks
        .iter()
        .find(|c| c.check_id == check_id)
        .ok_or_else(|| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                format!("Planned check `{check_id}` does not exist on card `{card_id}`"),
            )
        })?;
    let argv: Vec<String> = serde_json::from_str(&check.argv_json).map_err(|e| {
        internal(format!(
            "Invalid persisted argv_json on check `{check_id}`: {e}"
        ))
    })?;
    if !is_valid_argv_command(&argv) {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InvalidInput,
            format!("Planned check `{check_id}` has unsafe or invalid argv command"),
        ));
    }
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;
    Ok(PreparedCheckRun {
        immutable_candidate: crate::workflow_board_immutable_route::selected(
            card.plan_json.as_deref(),
            check_id,
        )?,
        ws_root,
        card_dir,
        argv,
        card_revision: card.revision,
        project_id: card.project_id.clone(),
        prepared_snapshot,
        manual_checkout: None,
    })
}

pub(crate) struct OwnedOutputCheckExecution {
    pub(crate) lifecycle: CheckLifecycle,
    pub(crate) owner: legion_persistence::workflow_board_repo::planned_check_claims::Claim,
    pub(crate) exit_code: Option<i64>,
    pub(crate) stdout_digest: Option<String>,
}
pub(crate) async fn execute_owned_output_check(
    root: &Path,
    argv: &[String],
    identity: &CheckLaunchIdentity,
    manual: &manual_claim::ManualCheck<'_>,
    revalidate: impl FnOnce() -> Result<(), WorkflowBoardRequestError>,
) -> Result<OwnedOutputCheckExecution, WorkflowBoardRequestError> {
    let lifecycle = CheckLifecycle::new();
    {
        let conn = manual
            .orchestrator
            .sink()
            .db()
            .lock()
            .map_err(|_| db_lock_err())?;
        crate::workflow_board_assurance::require_mutable_check_controls(
            &conn,
            manual.card_id,
            manual.check_id,
            root,
        )?;
    }
    let owner = manual.claim(argv, &identity.digest)?;
    if let Err(error) = revalidate() {
        manual.reject_before_spawn(&owner)?;
        return Err(error);
    }
    let result = execute_argv_scrubbed(root, argv, identity, Some(&lifecycle)).await;
    let output = match result {
        Ok(output) => output,
        Err(error) => {
            manual.settle(&owner, &lifecycle)?;
            return Err(error);
        }
    };
    manual_claim::confirm_ended(&lifecycle)?;
    Ok(OwnedOutputCheckExecution {
        lifecycle,
        owner,
        exit_code: output.exit_code,
        stdout_digest: output.stdout_digest,
    })
}
