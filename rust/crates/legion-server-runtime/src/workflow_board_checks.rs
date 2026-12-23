#![forbid(unsafe_code)]
//! `argv`-only planned check runner with scrubbed child environment, credential-scrubbed logs,
//! snapshot digest binding, and `record_check_receipt` persistence.

#[path = "workflow_board_checks_execution.rs"]
mod execution;
pub(crate) use execution::execute_release_check;
use execution::{
    bound_excerpt, execute_argv_scrubbed, execute_captured_check, execute_frozen_check,
    write_scrubbed_check_log,
};
#[path = "workflow_board_checks_preparation.rs"]
mod preparation;
pub(crate) use preparation::prepare_planned_check_run;
use preparation::{
    checkout_changed, manual_check_workspace, validate_frozen_preparation,
    verify_check_runner_identity, verify_check_source_inputs,
};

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
    let checked = run_prepared_check(
        orchestrator,
        card_id,
        check_id,
        prepared,
        &receipt_id,
        None,
        None,
        validate_workspace,
        &notify_project,
    )
    .await?;
    finish_held_tasks(orchestrator, card_id, check_id, checked, &notify_project)
}

fn finish_held_tasks(
    orchestrator: &Arc<Orchestrator>,
    card_id: &str,
    check_id: &str,
    checked: CardExecutionDetail,
    notify_project: impl Fn(&str),
) -> Result<CardExecutionDetail, WorkflowBoardRequestError> {
    let passed = checked
        .planning
        .planned_checks
        .iter()
        .any(|check| check.check_id == check_id && check.status == "passed");
    if !passed {
        return Ok(checked);
    }
    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    let settled = crate::workflow_board_task_settlement::finish_tasks_held_by_checks(
        &conn,
        card_id,
        &utc_now_iso(),
    )?;
    let card = &settled.planning.card_detail.card;
    if card.revision != checked.planning.card_detail.card.revision {
        let root = resolve_card_workspace_root(&conn, card)?;
        sync_card_json_file(&ensure_confined_card_dir(&root, card_id)?, card)?;
        notify_project(&card.project_id);
    }
    Ok(settled)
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

#[cfg(test)]
#[path = "workflow_board_checks/tests.rs"]
mod tests;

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
