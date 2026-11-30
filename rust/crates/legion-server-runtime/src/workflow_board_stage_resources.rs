use crate::workflow_board_execute_admission::ACTIVE_EXECUTE_WRITERS;
use crate::workflow_board_types::internal;
use legion_contracts::workflow_board::{
    WorkflowBoardExclusiveResource as Resource, WorkflowBoardPlanDocument,
    WorkflowBoardRequestError as Error, WorkflowBoardRequestErrorCode as Code,
};
use legion_persistence::workflow_board_repo::types::{CardRow, StageRunRow};
use rusqlite::{Connection, OptionalExtension as _, params};

type Result<T> = std::result::Result<T, Error>;
type Reservation = (String, String, String);

fn conflict(message: impl Into<String>) -> Error {
    Error::new(Code::ContractConflict, message)
}

fn sql(error: &rusqlite::Error) -> Error {
    internal(error.to_string())
}

fn planned(card: &CardRow, task_id: &str) -> Result<Vec<Resource>> {
    let Some(raw) = &card.plan_json else {
        return Ok(Vec::new());
    };
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| conflict("Resource declarations in the approved Plan cannot be read"))?;
    if value.get("exclusiveResources").is_none() {
        return Ok(Vec::new());
    }
    let plan: WorkflowBoardPlanDocument = serde_json::from_value(value)
        .map_err(|_| conflict("The approved Plan contains malformed exclusive resources"))?;
    let resources = plan
        .exclusive_resources
        .ok_or_else(|| conflict("Approved resource declarations unavailable"))?;
    legion_contracts::workflow_board::validate_workflow_board_resources(
        &resources,
        Some(&plan.tasks),
    )
    .map_err(conflict)?;
    Ok(resources
        .into_iter()
        .filter(|resource| resource.task_id == task_id)
        .collect())
}

fn assigned(conn: &Connection, stage: &str) -> Result<Vec<Reservation>> {
    let mut statement = conn.prepare_cached(
        "SELECT resource_kind,resource_key,plan_digest FROM workflow_board_stage_resource_reservations
         WHERE stage_run_id=?1 ORDER BY resource_kind,resource_key",
    ).map_err(|error| sql(&error))?;
    statement
        .query_map([stage], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|error| sql(&error))?
        .collect::<std::result::Result<_, _>>()
        .map_err(|error| sql(&error))
}

pub(crate) fn reserve(
    conn: &Connection,
    card: &CardRow,
    stage: &StageRunRow,
    fresh: bool,
) -> Result<()> {
    let Some(task) = stage
        .task_id
        .as_deref()
        .filter(|_| stage.stage == "execute")
    else {
        return Ok(());
    };
    let resources = planned(card, task)?;
    if resources.is_empty() && fresh {
        return Ok(());
    }
    if !fresh {
        return verify_plan_reservations(conn, card, stage, &resources);
    }
    let digest = card
        .plan_digest
        .as_deref()
        .ok_or_else(|| conflict("Shared resource reservations require the exact approved Plan"))?;
    for resource in &resources {
        let kind = resource.kind.as_str();
        let owner: Option<(String, String)> = conn.query_row(
            &format!("SELECT stage.card_id,stage.id {ACTIVE_EXECUTE_WRITERS}
              AND stage.id<>?3 AND stage.id IN (
                SELECT reservation.stage_run_id FROM workflow_board_stage_resource_reservations reservation
                WHERE reservation.resource_kind=?1 AND reservation.resource_key=?2
              ) ORDER BY stage.id LIMIT 1"),
            params![kind,resource.key,stage.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional().map_err(|error| sql(&error))?;
        if let Some((card, attempt)) = owner {
            return Err(conflict(format!(
                "Exclusive workflow resource {kind}/{} is reserved by card {card}, attempt {attempt}. Settle that attempt before dispatching this task.",
                resource.key
            )));
        }
        conn.execute(
            "INSERT INTO workflow_board_stage_resource_reservations(stage_run_id,plan_digest,resource_kind,resource_key) VALUES(?1,?2,?3,?4)",
            params![stage.id, digest, kind, resource.key],
        ).map_err(|error| sql(&error))?;
    }
    Ok(())
}

fn verify_plan_reservations(
    conn: &Connection,
    card: &CardRow,
    stage: &StageRunRow,
    resources: &[Resource],
) -> Result<()> {
    let mut expected = resources
        .iter()
        .map(|resource| {
            (
                resource.kind.as_str().into(),
                resource.key.clone(),
                card.plan_digest.clone().unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>();
    expected.sort();
    if assigned(conn, &stage.id)? != expected {
        return Err(conflict(
            "The Execute attempt has a different approved resource reservation; reconcile the earlier attempt before starting again",
        ));
    }
    Ok(())
}

pub(crate) fn packet_context(
    conn: &Connection,
    stage: &StageRunRow,
) -> Result<Option<serde_json::Value>> {
    let claims = assigned(conn, &stage.id)?;
    Ok((!claims.is_empty()).then(|| {
        serde_json::json!({
            "scope": "environment",
            "stageRunId": stage.id,
            "exclusiveResources": claims.into_iter().map(|(kind, key, plan_digest)| {
                serde_json::json!({"kind":kind, "key":key, "planDigest":plan_digest})
            }).collect::<Vec<_>>(),
        })
    }))
}
