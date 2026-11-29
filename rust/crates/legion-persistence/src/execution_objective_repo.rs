//! Durable bounded Execute scope and idempotent dispatch reservations.
use crate::product_target_repo::ProductTargetError as Error;
use crate::workflow_board_repo::{
    WriteTx, effective_execute_plan_approval, get_card_planning_detail,
    verify_task_claim_preconditions,
};
use legion_contracts::permissions::EnvironmentScope;
use legion_contracts::workflow_board::objective::{
    AuthorizeExecutionObjectiveInput, ExecutionObjective, ExecutionObjectiveStatus,
    ObjectiveCheckoutBinding, ObjectiveDispatch, ObjectiveTask,
};
use rusqlite::{Connection, OptionalExtension, params};
pub mod process_owner;
pub mod release_checks;
pub mod release_integration;
mod retry;
pub mod review;
pub mod ship;
pub mod verification;
type Result<T> = std::result::Result<T, Error>;
fn invalid(message: impl Into<String>) -> Error {
    Error::InvalidInput(message.into())
}
fn repo(error: impl std::fmt::Display) -> Error {
    invalid(error.to_string())
}
fn status(value: ExecutionObjectiveStatus) -> &'static str {
    match value {
        ExecutionObjectiveStatus::Running => "running",
        ExecutionObjectiveStatus::Paused => "paused",
        ExecutionObjectiveStatus::Blocked => "blocked",
        ExecutionObjectiveStatus::ExecutionComplete => "executionComplete",
        ExecutionObjectiveStatus::Cancelled => "cancelled",
    }
}
fn save(c: &Connection, value: &ExecutionObjective) -> Result<()> {
    c.execute("INSERT INTO workflow_execution_objectives(objective_id,project_id,status,snapshot_json) VALUES(?1,?2,?3,?4) ON CONFLICT(objective_id) DO UPDATE SET status=excluded.status,snapshot_json=excluded.snapshot_json",params![value.objective_id,value.project_id,status(value.status),serde_json::to_string(value)?])?;
    Ok(())
}
pub fn get_objective(c: &Connection, id: &str) -> Result<ExecutionObjective> {
    let raw: String = c.query_row(
        "SELECT snapshot_json FROM workflow_execution_objectives WHERE objective_id=?1",
        [id],
        |r| r.get(0),
    )?;
    Ok(serde_json::from_str(&raw)?)
}
fn baseline(c: &Connection, project: &str) -> Result<Option<String>> {
    Ok(c.query_row(
        "SELECT accepted_baseline_id FROM product_target_state WHERE project_id=?1",
        [project],
        |r| r.get(0),
    )
    .optional()?
    .flatten())
}
fn authority(c: &Connection, actor: &str, session: &str, now: i64) -> Result<()> {
    if !crate::auth_records::active_human_session_grants(
        c,
        actor,
        session,
        EnvironmentScope::OrchestrationOperate,
        now,
    )
    .map_err(repo)?
    {
        return Err(invalid(
            "Execution continuation requires a current persisted human operate grant; sign in and authorize again",
        ));
    }
    Ok(())
}
pub fn authorize_objective(
    c: &Connection,
    actor: &str,
    session: &str,
    input: &AuthorizeExecutionObjectiveInput,
    now: i64,
) -> Result<ExecutionObjective> {
    let tx = WriteTx::begin(c)?;
    authority(c, actor, session, now)?;
    if input.objective_id.trim().is_empty()
        || input.environment_id.trim().is_empty()
        || input.card_ids.is_empty()
        || input.card_ids.len() > 100
        || (input.wait_for_change_acceptance == Some(true) && input.card_ids.len() > 20)
        || !(1..=100).contains(&input.max_dispatches)
    {
        return Err(invalid(
            "Specify an objective, environment, 1-100 cards and 1-100 dispatches. Waiting for change acceptance supports up to 20 cards.",
        ));
    }
    let mut tasks = Vec::new();
    for id in &input.card_ids {
        let p = get_card_planning_detail(c, id).map_err(repo)?;
        if p.card_detail.card.project_id != input.project_id
            || p.card_detail.card.stage != "execute"
            || p.card_detail.card.archived_at.is_some()
        {
            return Err(invalid(
                "Every selected card must be an active Execute card in this project",
            ));
        }
        let approval = effective_execute_plan_approval(false, &p.card_detail.approvals)
            .ok_or_else(|| {
                invalid("Every selected card requires a current native Plan approval")
            })?;
        for t in p.tasks {
            if t.status == "in_progress" || t.attempt_count > 0 && t.status != "completed" {
                return Err(invalid(
                    "Reconcile existing task attempts before authorizing continuation",
                ));
            }
            let task = ObjectiveTask {
                card_id: id.clone(),
                task_id: t.task_id,
                contract_digest: t
                    .contract_digest
                    .ok_or_else(|| invalid("Task contract digest is required"))?,
                approval_id: approval.id.clone(),
                launch_config_digest: launch_config_digest(c, &p.card_detail.card)?,
            };
            if tasks.contains(&task) {
                return Err(invalid("Duplicate cards are not permitted"));
            }
            tasks.push(task);
        }
    }
    if tasks.is_empty() {
        return Err(invalid("Selected scope has no tasks"));
    }
    let (review, pending_reviews) = review::bind(c, input)?;
    let value = ExecutionObjective {
        release_checks: None,
        release_integration: None,
        objective_id: input.objective_id.clone(),
        project_id: input.project_id.clone(),
        environment_id: input.environment_id.clone(),
        baseline_id: baseline(c, &input.project_id)?,
        actor: actor.into(),
        session_id: session.into(),
        tasks,
        max_dispatches: input.max_dispatches,
        checkout_bindings: std::collections::BTreeMap::new(),
        process_owners: std::collections::BTreeMap::new(),
        revision: 1,
        status: ExecutionObjectiveStatus::Running,
        blocker: None,
        verification: verification::bind(c, input)?,
        review,
        pending_reviews,
        completed_reviews: Vec::new(),
        wait_for_change_acceptance: input.wait_for_change_acceptance.filter(|enabled| *enabled),
        accepted_changes: Vec::new(),
    };
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM workflow_execution_objectives WHERE objective_id=?1)",
        [&input.objective_id],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(invalid(
            "Objective already exists; inspect or resume its original scope",
        ));
    }
    save(c, &value)?;
    tx.commit()?;
    Ok(value)
}

fn stop(c: &Connection, o: &mut ExecutionObjective, reason: impl Into<String>) -> Result<()> {
    o.status = ExecutionObjectiveStatus::Blocked;
    o.blocker = Some(reason.into());
    o.revision += 1;
    save(c, o)
}
fn validate_scope(
    c: &Connection,
    o: &ExecutionObjective,
    environment: &str,
    now: i64,
) -> Result<()> {
    authority(c, &o.actor, &o.session_id, now)?;
    if environment != o.environment_id {
        return Err(invalid("Objective belongs to another environment"));
    }
    if baseline(c, &o.project_id)? != o.baseline_id {
        return Err(invalid(
            "Accepted Product baseline changed; authorize a new objective",
        ));
    }
    for t in &o.tasks {
        let p = get_card_planning_detail(c, &t.card_id).map_err(repo)?;
        if p.card_detail.card.project_id != o.project_id || p.card_detail.card.archived_at.is_some()
        {
            return Err(invalid("Selected card left authorized project scope"));
        }
        if launch_config_digest(c, &p.card_detail.card)? != t.launch_config_digest {
            return Err(invalid(
                "Selected provider, runtime or prepared workspace changed; authorize a new objective",
            ));
        }
        let current = effective_execute_plan_approval(false, &p.card_detail.approvals);
        if current.is_none_or(|a| a.id != t.approval_id) {
            return Err(invalid(
                "Selected Plan approval changed; authorize a new objective",
            ));
        }
        if !p.tasks.iter().any(|row| {
            row.task_id == t.task_id
                && row.contract_digest.as_deref() == Some(t.contract_digest.as_str())
        }) {
            return Err(invalid(
                "Selected task contract changed; authorize a new objective",
            ));
        }
    }
    Ok(())
}
fn outstanding(c: &Connection, o: &ExecutionObjective) -> Result<Option<ObjectiveDispatch>> {
    let row:Option<(u32,String,String,String)>=c.query_row("SELECT sequence,card_id,task_id,stable_launch_key FROM workflow_objective_dispatches WHERE objective_id=?1 AND state='reserved' ORDER BY sequence LIMIT 1",[&o.objective_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional()?;
    row.map(|(sequence, card_id, task_id, stable_launch_key)| {
        let p = get_card_planning_detail(c, &card_id).map_err(repo)?;
        Ok(ObjectiveDispatch {
            objective_id: o.objective_id.clone(),
            sequence,
            card_id,
            task_id,
            expected_revision: p.card_detail.card.revision,
            stable_launch_key,
        })
    })
    .transpose()
}
fn settle_reservation(
    c: &Connection,
    d: &ObjectiveDispatch,
    allow_retried_terminal: bool,
) -> Result<bool> {
    let task_status: String = c.query_row(
        "SELECT status FROM workflow_board_tasks WHERE card_id=?1 AND task_id=?2",
        params![d.card_id, d.task_id],
        |r| r.get(0),
    )?;
    let stage:Option<String>=c.query_row("SELECT status FROM workflow_board_stage_runs WHERE card_id=?1 AND stable_launch_key=?2 ORDER BY attempt DESC LIMIT 1",params![d.card_id,d.stable_launch_key],|r|r.get(0)).optional()?;
    if task_status == "completed" && stage.is_none() {
        return Err(invalid(
            "Task completed outside its reserved attempt; inspect before continuing",
        ));
    }
    if task_status == "completed" && stage.as_deref() == Some("completed") {
        c.execute("UPDATE workflow_objective_dispatches SET state='completed' WHERE objective_id=?1 AND sequence=?2",params![d.objective_id,d.sequence])?;
        return Ok(true);
    }
    if allow_retried_terminal && retry::retire_retried_terminal_attempt(c, d)? {
        return Ok(true);
    }
    if stage
        .as_deref()
        .is_some_and(|s| matches!(s, "failed" | "cancelled" | "interrupted"))
        || matches!(
            task_status.as_str(),
            "failed" | "blocked" | "skipped" | "cancelled"
        )
    {
        return Err(invalid(
            "Authorized attempt failed or requires intervention; inspect its task and resume explicitly",
        ));
    }
    Ok(false)
}
fn next_ready(c: &Connection, o: &ExecutionObjective) -> Result<Option<ObjectiveDispatch>> {
    let mut remaining = false;
    let mut blocker = None;
    for selected in &o.tasks {
        let p = get_card_planning_detail(c, &selected.card_id).map_err(repo)?;
        let task = p
            .tasks
            .iter()
            .find(|t| t.task_id == selected.task_id)
            .ok_or_else(|| invalid("Task no longer exists"))?;
        if task.status == "completed" {
            continue;
        }
        remaining = true;
        if task.status != "todo" {
            blocker = Some(format!(
                "Task {} is {}; inspect before continuing",
                task.task_id, task.status
            ));
            continue;
        }
        match verify_task_claim_preconditions(
            c,
            &selected.card_id,
            p.card_detail.card.revision,
            &selected.task_id,
        ) {
            Ok(_) => {
                return Ok(Some(ObjectiveDispatch {
                    objective_id: o.objective_id.clone(),
                    sequence: 0,
                    card_id: selected.card_id.clone(),
                    task_id: selected.task_id.clone(),
                    expected_revision: p.card_detail.card.revision,
                    stable_launch_key: String::new(),
                }));
            }
            Err(error) => blocker = Some(error.to_string()),
        }
    }
    if remaining {
        return Err(invalid(
            blocker.unwrap_or_else(|| "No authorized task is ready".into()),
        ));
    }
    Ok(None)
}
pub fn prepare_dispatch(
    c: &Connection,
    id: &str,
    environment: &str,
    now: i64,
) -> Result<Option<ObjectiveDispatch>> {
    prepare_dispatch_with_verification(c, id, environment, now, |_, _, _| {
        Err(invalid(
            "The selected verification check requires native source and runner validation.",
        ))
    })
}

pub fn prepare_dispatch_with_verification(
    c: &Connection,
    id: &str,
    environment: &str,
    now: i64,
    verify: impl FnOnce(
        &Connection,
        &ExecutionObjective,
        &legion_contracts::workflow_board::objective::ObjectiveVerification,
    ) -> Result<String>,
) -> Result<Option<ObjectiveDispatch>> {
    let tx = WriteTx::begin(c)?;
    let mut o = get_objective(c, id)?;
    if o.status != ExecutionObjectiveStatus::Running || o.release_checks.is_some() {
        return Ok(None);
    }
    if let Err(error) = validate_scope(c, &o, environment, now) {
        stop(c, &mut o, error.to_string())?;
        tx.commit()?;
        return Ok(None);
    }
    if o.review
        .as_ref()
        .is_some_and(|review| review.dispatch_claim.is_some() && review.review_id.is_none())
    {
        tx.commit()?;
        return Ok(None);
    }
    if let Some(d) = outstanding(c, &o)? {
        match settle_reservation(c, &d, false) {
            Ok(false) => {
                tx.commit()?;
                return Ok(Some(d));
            }
            Ok(true) => {}
            Err(error) => {
                stop(c, &mut o, error.to_string())?;
                tx.commit()?;
                return Ok(None);
            }
        }
    }
    if let Err(error) = validate_project_dispatch_idle(c, &o.project_id, None) {
        stop(c, &mut o, error.to_string())?;
        tx.commit()?;
        return Ok(None);
    }
    let next = match next_ready(c, &o) {
        Ok(next) => next,
        Err(error) => {
            stop(c, &mut o, error.to_string())?;
            tx.commit()?;
            return Ok(None);
        }
    };
    let Some(mut d) = next else {
        if let Some(gate) = &o.verification {
            if gate.automatic == Some(true) && gate.dispatch_claim.is_none() {
                tx.commit()?;
                return Ok(None);
            }
            match verify(c, &o, gate) {
                Ok(receipt) => {
                    if let Some(gate) = &mut o.verification {
                        gate.receipt_id = Some(receipt);
                    }
                }
                Err(error) => {
                    stop(c, &mut o, error.to_string())?;
                    tx.commit()?;
                    return Ok(None);
                }
            }
        }
        if o.review
            .as_ref()
            .is_some_and(|review| review.review_id.is_none())
            || o.wait_for_change_acceptance == Some(true)
        {
            save(c, &o)?;
            tx.commit()?;
            return Ok(None);
        }
        o.status = ExecutionObjectiveStatus::ExecutionComplete;
        o.revision += 1;
        save(c, &o)?;
        tx.commit()?;
        return Ok(None);
    };
    let count: u32 = c.query_row(
        "SELECT COUNT(*) FROM workflow_objective_dispatches WHERE objective_id=?1",
        [id],
        |r| r.get(0),
    )?;
    if count >= o.max_dispatches {
        stop(
            c,
            &mut o,
            "Dispatch limit reached; inspect completed scope and authorize remaining work",
        )?;
        tx.commit()?;
        return Ok(None);
    }
    d.sequence = count + 1;
    d.stable_launch_key = format!("objective:{}:{}", id, d.sequence);
    c.execute("INSERT INTO workflow_objective_dispatches(objective_id,sequence,card_id,task_id,stable_launch_key,state) VALUES(?1,?2,?3,?4,?5,'reserved')",params![id,d.sequence,d.card_id,d.task_id,d.stable_launch_key])?;
    o.revision += 1;
    save(c, &o)?;
    tx.commit()?;
    Ok(Some(d))
}
pub fn set_objective_status(
    c: &Connection,
    actor: &str,
    session: &str,
    id: &str,
    revision: u64,
    status: ExecutionObjectiveStatus,
    now: i64,
) -> Result<ExecutionObjective> {
    let tx = WriteTx::begin(c)?;
    authority(c, actor, session, now)?;
    let mut o = get_objective(c, id)?;
    if o.revision != revision {
        return Err(invalid("Objective revision changed; refresh before acting"));
    }
    if matches!(
        o.status,
        ExecutionObjectiveStatus::ExecutionComplete | ExecutionObjectiveStatus::Cancelled
    ) || !matches!(
        status,
        ExecutionObjectiveStatus::Running
            | ExecutionObjectiveStatus::Paused
            | ExecutionObjectiveStatus::Cancelled
    ) {
        return Err(invalid("Objective transition is not permitted"));
    }
    if status == ExecutionObjectiveStatus::Running {
        o.actor = actor.into();
        o.session_id = session.into();
        validate_scope(c, &o, &o.environment_id, now)?;
        if matches!(
            o.status,
            ExecutionObjectiveStatus::Blocked | ExecutionObjectiveStatus::Paused
        ) && let Some(dispatch) = outstanding(c, &o)?
        {
            settle_reservation(c, &dispatch, true)?;
        }
    }
    o.status = status;
    o.blocker = None;
    o.revision += 1;
    save(c, &o)?;
    tx.commit()?;
    Ok(o)
}
pub fn block_objective(c: &Connection, id: &str, reason: &str) -> Result<()> {
    let tx = WriteTx::begin(c)?;
    let mut o = get_objective(c, id)?;
    if o.status == ExecutionObjectiveStatus::Running {
        stop(c, &mut o, reason)?;
    }
    tx.commit()?;
    Ok(())
}
pub fn running_objective_ids(c: &Connection) -> Result<Vec<String>> {
    let mut q=c.prepare_cached("SELECT objective_id FROM workflow_execution_objectives WHERE status='running' ORDER BY objective_id")?;
    Ok(q.query_map([], |r| r.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?)
}

pub fn validate_dispatch_authority(
    c: &Connection,
    key: &str,
    card: &str,
    task: &str,
    environment: &str,
    now: i64,
) -> Result<()> {
    let id:String=c.query_row("SELECT objective_id FROM workflow_objective_dispatches WHERE stable_launch_key=?1 AND card_id=?2 AND task_id=?3 AND state='reserved'",params![key,card,task],|r|r.get(0))?;
    let objective = get_objective(c, &id)?;
    if objective.status != ExecutionObjectiveStatus::Running {
        return Err(invalid("Execution objective is paused or stopped"));
    }
    validate_scope(c, &objective, environment, now)?;
    validate_project_dispatch_idle(c, &objective.project_id, Some(key))
}

fn launch_config_digest(
    c: &Connection,
    card: &crate::workflow_board_repo::types::CardRow,
) -> Result<String> {
    if card.model_selection_json.is_none() || card.runtime_mode.is_none() {
        return Err(invalid(
            "Set an explicit provider/model and runtime mode before authorizing continuation",
        ));
    }
    let strategy: serde_json::Value = serde_json::from_str(&card.workspace_strategy_json)?;
    if strategy.get("type").and_then(serde_json::Value::as_str) == Some("worktree")
        && card.worktree_path.is_none()
    {
        return Err(invalid(
            "Prepare the card worktree before authorizing continuation",
        ));
    }
    let project = crate::project_store::find_project_by_id_or_workspace(c, &card.project_id)
        .map_err(repo)?
        .ok_or_else(|| invalid("Project no longer exists"))?;
    let bytes = serde_json::to_vec(
        &serde_json::json!({"projectRoot":project.workspace_root,"workspace":strategy,"worktree":card.worktree_path,"branch":card.branch,"model":card.model_selection_json,"runtime":card.runtime_mode,"interaction":card.interaction_mode}),
    )?;
    Ok(crate::workflow_board_repo::invalidation_digests::compute_prefixed_sha256(&bytes))
}
pub fn bind_objective_checkouts(
    c: &Connection,
    id: &str,
    bindings: std::collections::BTreeMap<String, ObjectiveCheckoutBinding>,
) -> Result<ExecutionObjective> {
    let mut o = get_objective(c, id)?;
    if o.revision != 1 || !o.checkout_bindings.is_empty() {
        return Err(invalid("Objective checkout binding is immutable"));
    }
    o.checkout_bindings = bindings;
    save(c, &o)?;
    Ok(o)
}
pub fn running_project_objective_ids(c: &Connection, project: &str) -> Result<Vec<String>> {
    let mut q=c.prepare_cached("SELECT objective_id FROM workflow_execution_objectives WHERE status='running' AND project_id=?1 ORDER BY objective_id")?;
    Ok(q.query_map([project], |r| r.get(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?)
}
pub fn objective_version(c: &Connection, project: &str) -> Result<u64> {
    Ok(c.query_row("SELECT COALESCE(SUM(CAST(json_extract(snapshot_json,'$.revision') AS INTEGER)),0) FROM workflow_execution_objectives WHERE project_id=?1",[project],|r|r.get(0))?)
}

fn validate_project_dispatch_idle(
    c: &Connection,
    project: &str,
    own_key: Option<&str>,
) -> Result<()> {
    let active:Option<String>=c.query_row("SELECT s.card_id FROM workflow_board_stage_runs s JOIN workflow_board_cards c ON c.card_id=s.card_id WHERE c.project_id=?1 AND s.stage='execute' AND s.status IN ('pending','launching','running','paused') AND (?2 IS NULL OR s.stable_launch_key<>?2) ORDER BY s.created_at LIMIT 1",params![project,own_key],|r|r.get(0)).optional()?;
    if let Some(card) = active {
        return Err(invalid(format!(
            "Project Execute attempt on {card} is active or uncertain; settle or reconcile it before continuing"
        )));
    }
    Ok(())
}

pub fn validate_manual_execute_admission(c: &Connection, project: &str) -> Result<()> {
    let running:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM workflow_execution_objectives WHERE project_id=?1 AND status='running')",[project],|r|r.get(0))?;
    if running {
        return Err(invalid(
            "Continue approved work owns this project; pause or cancel its objective before starting manual Execute",
        ));
    }
    let active:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_stage_runs s JOIN workflow_objective_dispatches d ON d.stable_launch_key=s.stable_launch_key JOIN workflow_execution_objectives o ON o.objective_id=d.objective_id WHERE o.project_id=?1 AND s.status IN ('pending','launching','running','paused'))",[project],|r|r.get(0))?;
    if active {
        return Err(invalid(
            "An objective Execute attempt is active or uncertain; settle or reconcile it before manual Execute",
        ));
    }
    Ok(())
}
