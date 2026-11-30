use crate::workflow_board_diff_glob::path_matches_pattern;
use crate::workflow_board_snapshot::{capture_check_source_inputs, is_board_metadata_relpath};
use crate::workflow_board_task_file_capture::{TaskFileIdentity, file_identity};
use crate::workflow_board_types::{internal, map_repo_err};
use legion_contracts::workflow_board::{
    WorkflowBoardRequestError, WorkflowBoardRequestErrorCode, WorkflowBoardTaskContract,
    WorkflowBoardTaskTestingOrderEvidence,
};
use legion_persistence::workflow_board_repo::types::StageRunRow;
use legion_persistence::workflow_board_repo::types_m3::CardExecutionDetail;
use legion_persistence::workflow_board_repo::{
    get_card_execution_detail, testing_order as repository,
};
use legion_workflows::sha256_prefixed;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

type Files = BTreeMap<String, Option<TaskFileIdentity>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StartCapture {
    capture_version: u32,
    binding_digest: String,
    approval_id: String,
    declaration: WorkflowBoardTaskTestingOrderEvidence,
    argv: Vec<String>,
    files: Files,
}

#[derive(Debug, Clone)]
pub(crate) struct CheckContext {
    stage_id: String,
    card_id: String,
    start: StartCapture,
    files: Files,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhaseCapture {
    capture_version: u32,
    receipt_id: String,
    sequence: i64,
    binding_digest: String,
    files: Files,
    source_digest: String,
    runner_digest: Option<String>,
    snapshot_digest: String,
    red_receipt_id: Option<String>,
    reason: Option<String>,
}

pub(crate) fn declaration(
    plan: Option<&str>,
    task_id: &str,
) -> Result<Option<WorkflowBoardTaskContract>, WorkflowBoardRequestError> {
    let Some(plan) = plan else { return Ok(None) };
    let value: serde_json::Value =
        serde_json::from_str(plan).map_err(|error| internal(error.to_string()))?;
    let Some(task) = value["tasks"].as_array().and_then(|tasks| {
        tasks
            .iter()
            .find(|task| task["taskId"].as_str() == Some(task_id))
    }) else {
        return Ok(None);
    };
    if task
        .get("testingIntent")
        .and_then(|intent| intent.get("orderEvidence"))
        .is_none()
    {
        return Ok(None);
    }
    let task: WorkflowBoardTaskContract = serde_json::from_value(task.clone())
        .map_err(|error| internal(format!("Invalid ordered check declaration: {error}")))?;
    Ok(Some(task))
}

fn binding(
    exec: &CardExecutionDetail,
    task: &WorkflowBoardTaskContract,
) -> Result<(String, String, Vec<String>), WorkflowBoardRequestError> {
    let order = task
        .testing_intent
        .as_ref()
        .and_then(|intent| intent.order_evidence())
        .ok_or_else(|| internal("Ordered check declaration missing"))?;
    let argv: Vec<String> = exec
        .planning
        .planned_checks
        .iter()
        .find(|check| check.check_id == order.check_id)
        .map(|check| serde_json::from_str(&check.argv_json))
        .transpose()
        .map_err(|error| internal(error.to_string()))?
        .ok_or_else(|| problem("The declared planned check is unavailable"))?;
    if !task
        .verification_commands
        .as_ref()
        .is_some_and(|commands| commands.contains(&argv))
    {
        return Err(problem(
            "The declared check must exactly match task verification argv",
        ));
    }
    for path in order.test_paths.iter().chain(&order.implementation_paths) {
        if is_board_metadata_relpath(path)
            || !task
                .files_allowed
                .iter()
                .any(|allowed| path_matches_pattern(path, allowed))
            || task
                .files_forbidden
                .iter()
                .flatten()
                .any(|forbidden| path_matches_pattern(path, forbidden))
        {
            return Err(problem(
                "Declared paths must be allowed task files outside workflow metadata",
            ));
        }
    }
    let approved = exec
        .planning
        .card_detail
        .approvals
        .iter()
        .filter(|approval| approval.gate == "plan" && approval.status == "valid")
        .max_by_key(|approval| approval.revision)
        .ok_or_else(|| problem("A current native Plan approval is required"))?;
    let bytes = serde_json::to_vec(&(
        task.task_id.as_str(),
        task.testing_method,
        order,
        &argv,
        &approved.id,
        &exec.planning.card_detail.card.spec_digest,
        &exec.planning.card_detail.card.plan_digest,
    ))
    .map_err(|error| internal(error.to_string()))?;
    Ok((sha256_prefixed(&bytes), approved.id.clone(), argv))
}

fn capture_files(
    root: &Path,
    declaration: &WorkflowBoardTaskTestingOrderEvidence,
) -> Result<Files, WorkflowBoardRequestError> {
    declaration
        .test_paths
        .iter()
        .chain(&declaration.implementation_paths)
        .map(|path| Ok((path.clone(), file_identity(root, path)?)))
        .collect()
}

pub(crate) fn prepare_start(
    root: &Path,
    exec: &CardExecutionDetail,
    task_id: &str,
) -> Result<Option<StartCapture>, WorkflowBoardRequestError> {
    let Some(task) = declaration(exec.planning.card_detail.card.plan_json.as_deref(), task_id)?
    else {
        return Ok(None);
    };
    let (binding_digest, approval_id, argv) = binding(exec, &task)?;
    let declaration = task
        .testing_intent
        .and_then(|intent| intent.order_evidence().cloned())
        .ok_or_else(|| internal("Ordered check declaration missing"))?;
    let files = capture_files(root, &declaration)?;
    Ok(Some(StartCapture {
        capture_version: 1,
        binding_digest,
        approval_id,
        declaration,
        argv,
        files,
    }))
}

pub(crate) fn save_start(
    conn: &Connection,
    stage: &StageRunRow,
    start: Option<&StartCapture>,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(start) = start else { return Ok(()) };
    let task = stage
        .task_id
        .as_deref()
        .ok_or_else(|| internal("Ordered check task missing"))?;
    repository::record_start(
        conn,
        &stage.id,
        &stage.card_id,
        task,
        &serde_json::to_string(start).map_err(|error| internal(error.to_string()))?,
    )
    .map_err(map_repo_err)?;
    let stored = read_start(conn, &stage.id, &stage.card_id, task)?;
    if stored.binding_digest != start.binding_digest {
        return Err(problem(
            "The attempt's frozen declaration differs from the approved Plan",
        ));
    }
    Ok(())
}

fn read_start(
    conn: &Connection,
    stage: &str,
    card: &str,
    task: &str,
) -> Result<StartCapture, WorkflowBoardRequestError> {
    let raw = repository::load_start(conn, stage, card, task)
        .map_err(map_repo_err)?
        .ok_or_else(|| {
            problem("The per-attempt start capture is missing; retry with the approved declaration")
        })?;
    let capture: StartCapture =
        serde_json::from_str(&raw).map_err(|error| internal(error.to_string()))?;
    if capture.capture_version != 1 {
        return Err(problem("Unsupported start capture version"));
    }
    Ok(capture)
}

pub(crate) fn resolve_check(
    conn: &Connection,
    card: &str,
    check: &str,
) -> Result<Option<CheckContext>, WorkflowBoardRequestError> {
    let exec = get_card_execution_detail(conn, card).map_err(map_repo_err)?;
    for row in exec
        .planning
        .tasks
        .iter()
        .filter(|task| task.status == "in_progress")
    {
        let Some(task) = declaration(
            exec.planning.card_detail.card.plan_json.as_deref(),
            &row.task_id,
        )?
        else {
            continue;
        };
        if task
            .testing_intent
            .as_ref()
            .and_then(|intent| intent.order_evidence())
            .is_none_or(|order| order.check_id != check)
        {
            continue;
        }
        let stage_id = row
            .active_stage_run_id
            .as_ref()
            .ok_or_else(|| problem("The task attempt is unavailable"))?;
        let start = read_start(conn, stage_id, card, &row.task_id)?;
        let (current, _, _) = binding(&exec, &task)?;
        if current != start.binding_digest {
            return Err(problem("The approved declaration changed after task start"));
        }
        return Ok(Some(CheckContext {
            stage_id: stage_id.clone(),
            card_id: card.into(),
            start,
            files: Files::new(),
        }));
    }
    Ok(None)
}

pub(crate) fn capture_check(
    root: &Path,
    context: Option<CheckContext>,
) -> Result<Option<CheckContext>, WorkflowBoardRequestError> {
    context
        .map(|mut context| {
            context.files = capture_files(root, &context.start.declaration)?;
            Ok(context)
        })
        .transpose()
}

pub(crate) fn verify_check(
    root: &Path,
    context: Option<&CheckContext>,
) -> Result<(), WorkflowBoardRequestError> {
    if let Some(context) = context
        && capture_files(root, &context.start.declaration)? != context.files
    {
        return Err(problem(
            "Declared task files changed while the check was running",
        ));
    }
    Ok(())
}

fn same_paths(paths: &[String], left: &Files, right: &Files) -> bool {
    paths.iter().all(|path| {
        left.contains_key(path) && right.contains_key(path) && left.get(path) == right.get(path)
    })
}

fn phase_captures(
    conn: &Connection,
    stage: &str,
    phase: &str,
) -> Result<Vec<PhaseCapture>, WorkflowBoardRequestError> {
    let rows = repository::phase_captures(conn, stage, phase).map_err(map_repo_err)?;
    if rows.len() > 128 {
        return Err(problem(
            "The bounded phase history is exhausted; start a reviewed new attempt",
        ));
    }
    let captures: Vec<PhaseCapture> = rows
        .iter()
        .map(|raw| serde_json::from_str(raw).map_err(|error| internal(error.to_string())))
        .collect::<Result<_, _>>()?;
    if captures.iter().any(|capture| capture.capture_version != 1) {
        return Err(problem("Unsupported phase capture version"));
    }
    Ok(captures)
}

#[expect(
    clippy::too_many_arguments,
    reason = "Binds a native subprocess outcome atomically to its existing receipt"
)]
pub(crate) fn record_check(
    conn: &Connection,
    context: Option<&CheckContext>,
    receipt_id: &str,
    sequence: i64,
    exit_code: Option<i64>,
    launched: bool,
    source: &str,
    runner: Option<&str>,
    snapshot: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(context) = context else {
        return Ok(());
    };
    let current = resolve_check(conn, &context.card_id, &context.start.declaration.check_id)?
        .ok_or_else(|| problem("The attempt no longer owns the check"))?;
    if current.stage_id != context.stage_id
        || current.start.binding_digest != context.start.binding_digest
    {
        return Err(problem("The task attempt changed during the check"));
    }
    let mut phase = "unqualified";
    let mut capture = PhaseCapture {
        capture_version: 1,
        receipt_id: receipt_id.into(),
        sequence,
        binding_digest: context.start.binding_digest.clone(),
        files: context.files.clone(),
        source_digest: source.into(),
        runner_digest: runner.map(str::to_owned),
        snapshot_digest: snapshot.into(),
        red_receipt_id: None,
        reason: Some("No eligible ordered red/green transition was observed".into()),
    };
    let tests_present = context.start.declaration.test_paths.iter().all(|path| {
        context
            .files
            .get(path)
            .and_then(Option::as_ref)
            .is_some_and(|file| file.bytes > 0)
    });
    if launched && runner.is_some() && tests_present {
        let same_implementation = same_paths(
            &context.start.declaration.implementation_paths,
            &context.start.files,
            &context.files,
        );
        if exit_code.is_some_and(|code| code > 0) && same_implementation {
            phase = "red";
            capture.reason = None;
        }
        if exit_code == Some(0) && !same_implementation {
            let reds = phase_captures(conn, &context.stage_id, "red")?;
            if let Some(red) = reds.iter().find(|red| {
                red.binding_digest == capture.binding_digest
                    && red.sequence < sequence
                    && red.runner_digest == capture.runner_digest
                    && same_paths(
                        &context.start.declaration.test_paths,
                        &red.files,
                        &capture.files,
                    )
            }) {
                phase = "green";
                capture.reason = None;
                capture.red_receipt_id = Some(red.receipt_id.clone());
            }
        }
    }
    repository::record_phase(
        conn,
        receipt_id,
        &context.stage_id,
        phase,
        &serde_json::to_string(&capture).map_err(|error| internal(error.to_string()))?,
    )
    .map_err(map_repo_err)
}

pub(crate) fn completion_problem(
    conn: &Connection,
    root: &Path,
    card_dir: &Path,
    stage: &StageRunRow,
    exec: &CardExecutionDetail,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let Some(task) = declaration(
        exec.planning.card_detail.card.plan_json.as_deref(),
        stage.task_id.as_deref().unwrap_or(""),
    )?
    else {
        return Ok(None);
    };
    let missing = || {
        Some("Ordered native check evidence needs a launched failing check before implementation changes and a later passing check with unchanged declared test bytes for this exact attempt".into())
    };
    let start = match read_start(conn, &stage.id, &stage.card_id, &task.task_id) {
        Ok(capture) => capture,
        Err(error) if error.code == WorkflowBoardRequestErrorCode::ContractConflict => {
            return Ok(Some(error.message));
        }
        Err(error) => return Err(error),
    };
    let (current, _, _) = binding(exec, &task)?;
    if current != start.binding_digest {
        return Ok(missing());
    }
    let greens = phase_captures(conn, &stage.id, "green")?;
    if greens.is_empty() {
        return Ok(missing());
    }
    let Ok(files) = capture_files(root, &start.declaration) else {
        return Ok(Some("Ordered native check evidence: declared files are unavailable for safe current capture".into()));
    };
    let Ok(source) = capture_check_source_inputs(root) else {
        return Ok(Some(
            "Ordered native check evidence: current source capture is unavailable".into(),
        ));
    };
    let Ok(runner) =
        crate::workflow_board_check_identity::CheckLaunchIdentity::capture(root, &start.argv[0])
    else {
        return Ok(Some(
            "Ordered native check evidence: the recorded runner is unavailable".into(),
        ));
    };
    for green in greens {
        if green.binding_digest == current
            && green.files == files
            && green.source_digest == source
            && green.runner_digest.as_deref() == Some(runner.digest.as_str())
            && repository::current_receipt_matches(conn, &green.receipt_id, &source, &runner.digest)
                .map_err(map_repo_err)?
        {
            let reds = phase_captures(conn, &stage.id, "red")?;
            let Some(red) = reds.iter().find(|red| {
                Some(&red.receipt_id) == green.red_receipt_id.as_ref()
                    && red.sequence < green.sequence
                    && red.binding_digest == current
                    && red.runner_digest == green.runner_digest
                    && same_paths(&start.declaration.test_paths, &red.files, &green.files)
            }) else {
                continue;
            };
            let key = format!("baselines/{}.testing-order.json", stage.id);
            let bytes=serde_json::to_vec_pretty(&serde_json::json!({"scope":"orderedNativeCheckEvidence","limitations":["Declared local file endpoints and observed check outcomes only; relevance, methodology, ignored or external dependencies, transient reverted changes and process isolation are not attested"],"stageRunId":stage.id,"taskId":task.task_id,"start":start,"red":red,"green":green})).map_err(|error|internal(error.to_string()))?;
            crate::workflow_board_journal::execute_journaled_writes(
                conn,
                &stage.card_id,
                card_dir,
                &[crate::workflow_board_journal::JournaledWriteSpec {
                    key,
                    expected_digest: sha256_prefixed(&bytes),
                    bytes,
                    revision: None,
                }],
                &crate::outbox_state::utc_now_iso(),
                |_| Ok(()),
            )?;
            return Ok(None);
        }
    }
    Ok(missing())
}

fn problem(message: &str) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ContractConflict,
        format!("Ordered native check evidence: {message}"),
    )
}
