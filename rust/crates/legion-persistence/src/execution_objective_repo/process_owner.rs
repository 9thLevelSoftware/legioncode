use super::{Result, get_objective, save, stop};
use legion_contracts::workflow_board::objective::ObjectiveProcessOwner;
use rusqlite::{Connection, OptionalExtension, params};
#[cfg(test)]
#[path = "process_owner_tests.rs"]
mod tests;

pub fn record(c: &Connection, epoch: &str, thread: &str, run: &str) -> Result<()> {
    let binding:Option<(String,String,String,String,bool)>=c.query_row("SELECT d.objective_id,d.stable_launch_key,s.id,r.run_id,COALESCE(t.project_id=o.project_id AND json_extract(t.payload_json,'$.workflowRun.workflow')=r.workflow AND json_extract(t.payload_json,'$.workflowRun.environmentId')=json_extract(o.snapshot_json,'$.environmentId'),0) FROM orchestration_v2_projection_threads t JOIN workflow_runs r ON r.run_id=json_extract(t.payload_json,'$.workflowRun.runId') JOIN workflow_objective_dispatches d ON d.stable_launch_key=r.idempotency_key JOIN workflow_execution_objectives o ON o.objective_id=d.objective_id JOIN workflow_board_stage_runs s ON s.stable_launch_key=d.stable_launch_key AND s.card_id=d.card_id AND s.task_id=d.task_id WHERE t.thread_id=?1 AND d.state='reserved' AND s.stage='execute'",[thread],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))).optional()?;
    let Some((id, key, stage, workflow, valid_origin)) = binding else {
        return Ok(());
    };
    let tx = super::WriteTx::begin(c)?;
    if !valid_origin {
        return Err(super::invalid(
            "Objective provider thread has incompatible workflow origin; inspect its exact launch before retrying",
        ));
    }
    let mut objective = get_objective(c, &id)?;
    if let Some(existing) = objective.process_owners.get(&key) {
        if existing.provider_run_id != run {
            if !replaceable(c, existing, &stage, thread, &workflow, run)? {
                return Err(super::invalid(
                    "Objective reservation still owns an active, uncertain or incompatible provider run; reconcile its original attempt before starting another turn",
                ));
            }
        } else if existing.epoch != epoch {
            return Err(super::invalid(
                "Original process-bound provider attempt belongs to a previous host process; inspect and reconcile its uncertain outcome before retrying",
            ));
        } else {
            return Ok(());
        }
    }
    if !objective.process_owners.contains_key(&key)
        && objective.process_owners.len() >= objective.max_dispatches as usize
    {
        return Err(super::invalid(
            "Objective process ownership exceeds its authorized dispatch budget",
        ));
    }
    objective.process_owners.insert(
        key,
        ObjectiveProcessOwner {
            epoch: epoch.into(),
            stage_run_id: stage,
            thread_id: thread.into(),
            workflow_run_id: workflow,
            provider_run_id: run.into(),
        },
    );
    save(c, &objective)?;
    tx.commit()?;
    Ok(())
}

fn replaceable(
    c: &Connection,
    owner: &ObjectiveProcessOwner,
    stage: &str,
    thread: &str,
    workflow: &str,
    run: &str,
) -> Result<bool> {
    if owner.stage_run_id != stage || owner.thread_id != thread || owner.workflow_run_id != workflow
    {
        return Ok(false);
    }
    Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM orchestration_v2_projection_runs previous JOIN orchestration_v2_projection_runs next ON next.thread_id=previous.thread_id WHERE previous.run_id=?1 AND previous.thread_id=?2 AND previous.status IN ('completed','failed','interrupted','cancelled','rolled_back') AND previous.completed_at IS NOT NULL AND next.run_id=?3 AND next.status IN ('preparing','queued','starting','running','waiting'))",params![owner.provider_run_id,thread,run],|row|row.get(0))?)
}

pub fn reconcile(c: &Connection, id: &str, epoch: &str) -> Result<()> {
    let mut objective = get_objective(c, id)?;
    for (key, owner) in &objective.process_owners {
        if owner.epoch == epoch {
            continue;
        }
        let unresolved:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM workflow_objective_dispatches d JOIN workflow_board_stage_runs s ON s.stable_launch_key=d.stable_launch_key AND s.card_id=d.card_id AND s.task_id=d.task_id JOIN orchestration_v2_projection_runs r ON r.run_id=?6 AND r.thread_id=?4 WHERE d.objective_id=?1 AND d.stable_launch_key=?2 AND d.state='reserved' AND s.id=?3 AND s.thread_id=?4 AND s.workflow_run_id=?5 AND s.status IN ('pending','launching','running','paused') AND r.status NOT IN ('completed','interrupted','failed','cancelled','rolled_back'))",params![id,key,owner.stage_run_id,owner.thread_id,owner.workflow_run_id,owner.provider_run_id],|row|row.get(0))?;
        if unresolved {
            let reason = format!(
                "Host process changed while Execute attempt `{}` had a nonterminal process-bound provider run `{}`. Its outcome is uncertain; inspect and reconcile the original task/thread before retrying. No second turn was started.",
                owner.stage_run_id, owner.provider_run_id
            );
            stop(c, &mut objective, reason)?;
            break;
        }
    }
    Ok(())
}
