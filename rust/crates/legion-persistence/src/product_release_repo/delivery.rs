use super::{Error, Result, baseline, digest, invalid, read_candidate, text};
use legion_contracts::workflow_board::release::{
    ProductReleaseAction, ProductReleaseDeliveryOperation, ProductReleaseDeliveryOutcome,
    ProductReleaseDeliveryOutcomeKind, ProductReleaseDeliveryStatus,
};
use rusqlite::{Connection, params};
use uuid::Uuid;
pub(super) fn list(
    conn: &Connection,
    project: &str,
) -> Result<Vec<ProductReleaseDeliveryOperation>> {
    let mut query=conn.prepare_cached("SELECT operation_json FROM product_release_delivery_operations WHERE project_id=?1 ORDER BY sequence LIMIT 100")?;
    let values = query
        .query_map([project], |r| r.get::<_, String>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(values
        .iter()
        .map(|v| serde_json::from_str(v))
        .collect::<std::result::Result<Vec<_>, _>>()?)
}
pub(super) fn supersede(conn: &Connection, project: &str) -> Result<()> {
    for mut op in list(conn, project)? {
        if op.status == ProductReleaseDeliveryStatus::Authorized {
            op.status = ProductReleaseDeliveryStatus::Superseded;
            save(conn, project, &op)?;
        }
    }
    Ok(())
}
fn save(conn: &Connection, project: &str, op: &ProductReleaseDeliveryOperation) -> Result<()> {
    conn.execute("UPDATE product_release_delivery_operations SET operation_json=?3 WHERE project_id=?1 AND operation_id=?2",params![project,op.operation_id,serde_json::to_string(op)?])?;
    Ok(())
}
fn current_candidate(
    conn: &Connection,
    project: &str,
) -> Result<legion_contracts::workflow_board::release::ProductReleaseCandidate> {
    let id: String = conn.query_row(
        "SELECT current_candidate_id FROM product_release_state WHERE project_id=?1",
        [project],
        |r| r.get(0),
    )?;
    read_candidate(conn, project, &id, baseline(conn, project)?.as_deref())
}
pub(super) fn apply(
    conn: &Connection,
    project: &str,
    action: &ProductReleaseAction,
    actor: &str,
    session: &str,
    now: &str,
    revision: u64,
) -> Result<()> {
    match action {
        ProductReleaseAction::AuthorizeDelivery {
            candidate_id,
            candidate_digest,
            operation,
            procedure,
        } => authorize(
            conn,
            project,
            candidate_id,
            candidate_digest,
            operation,
            procedure,
            actor,
            session,
            now,
            revision,
        )?,
        ProductReleaseAction::StartDelivery {
            operation_id,
            operation_digest,
        } => {
            let (mut op, authorized_session) = load(conn, project, operation_id, operation_digest)?;
            if op.status != ProductReleaseDeliveryStatus::Authorized
                || op.authorized_by != actor
                || authorized_session != session
            {
                return Err(invalid(
                    "delivery start requires the current authorizing actor and session",
                ));
            }
            require_current_scope(conn, project, &op)?;
            if list(conn, project)?.iter().any(uncertain) {
                return Err(invalid(
                    "an unresolved delivery operation requires reconciliation",
                ));
            }
            op.status = ProductReleaseDeliveryStatus::Started;
            op.started_by = Some(actor.into());
            op.started_at = Some(now.into());
            save(conn, project, &op)?;
        }
        ProductReleaseAction::RevokeDelivery {
            operation_id,
            operation_digest,
        } => {
            let (mut op, _) = load(conn, project, operation_id, operation_digest)?;
            if op.status != ProductReleaseDeliveryStatus::Authorized {
                return Err(invalid(
                    "only an unstarted authorization can be revoked; started operations require reconciliation",
                ));
            }
            op.status = ProductReleaseDeliveryStatus::Revoked;
            save(conn, project, &op)?;
        }
        action @ ProductReleaseAction::RecordDeliveryOutcome { .. } => {
            record_outcome(conn, project, action, actor, now)?;
        }
        _ => return Err(invalid("not a delivery operation action")),
    }
    conn.execute(
        "UPDATE product_release_state SET revision=revision+1 WHERE project_id=?1",
        [project],
    )?;
    Ok(())
}
fn record_outcome(
    conn: &Connection,
    project: &str,
    action: &ProductReleaseAction,
    actor: &str,
    now: &str,
) -> Result<()> {
    let ProductReleaseAction::RecordDeliveryOutcome {
        operation_id,
        operation_digest,
        outcome,
        artifact_identity,
        source_identity,
        destination,
        procedure,
        observation_summary,
        limitations,
        remote_identity,
    } = action
    else {
        return Err(invalid("not a delivery outcome"));
    };

    let (mut op, _) = load(conn, project, operation_id, operation_digest)?;
    if !uncertain(&op) {
        return Err(invalid(
            "delivery outcome requires a started or uncertain exact operation",
        ));
    }
    if *artifact_identity != op.artifact_identity
        || *source_identity != op.source_identity
        || *destination != op.destination
        || *procedure != op.procedure
    {
        return Err(invalid(
            "delivery observation does not match the authorized operation",
        ));
    }
    for value in [observation_summary, limitations] {
        text(value)?;
        if value.len() > 8192 {
            return Err(invalid("delivery outcome text exceeds bound"));
        }
    }
    if let Some(value) = remote_identity {
        text(value)?;
        if value.len() > 4096 {
            return Err(invalid("remote identity exceeds bound"));
        }
    }
    if op.outcomes.len() >= 100 && *outcome == ProductReleaseDeliveryOutcomeKind::Unknown {
        return Err(invalid("delivery outcome history limit reached"));
    }
    op.status = match outcome {
        ProductReleaseDeliveryOutcomeKind::Delivered => ProductReleaseDeliveryStatus::Delivered,
        ProductReleaseDeliveryOutcomeKind::Failed => ProductReleaseDeliveryStatus::Failed,
        ProductReleaseDeliveryOutcomeKind::NotPerformed => {
            ProductReleaseDeliveryStatus::NotPerformed
        }
        ProductReleaseDeliveryOutcomeKind::Unknown => ProductReleaseDeliveryStatus::Unknown,
    };
    op.outcomes.push(ProductReleaseDeliveryOutcome {
        sequence: u64::try_from(op.outcomes.len())
            .map_err(|_| invalid("outcome history length overflow"))?
            + 1,
        outcome: *outcome,
        observation_summary: observation_summary.clone(),
        limitations: limitations.clone(),
        remote_identity: remote_identity.clone(),
        observed_by: actor.into(),
        observed_at: now.into(),
    });
    save(conn, project, &op)?;
    Ok(())
}
pub(super) fn uncertain(op: &ProductReleaseDeliveryOperation) -> bool {
    matches!(
        op.status,
        ProductReleaseDeliveryStatus::Started | ProductReleaseDeliveryStatus::Unknown
    )
}
fn load(
    conn: &Connection,
    project: &str,
    id: &str,
    expected: &str,
) -> Result<(ProductReleaseDeliveryOperation, String)> {
    let (json,session):(String,String)=conn.query_row("SELECT operation_json,authorized_session FROM product_release_delivery_operations WHERE project_id=?1 AND operation_id=?2",params![project,id],|r|Ok((r.get(0)?,r.get(1)?)))?;
    let op: ProductReleaseDeliveryOperation = serde_json::from_str(&json)?;
    if op.digest != expected {
        return Err(invalid("delivery operation digest changed"));
    }
    Ok((op, session))
}
#[expect(
    clippy::too_many_arguments,
    reason = "Persists the exact immutable manual operation and its authenticated authority"
)]
fn authorize(
    conn: &Connection,
    project: &str,
    candidate_id: &str,
    candidate_digest: &str,
    operation: &str,
    procedure: &str,
    actor: &str,
    session: &str,
    now: &str,
    revision: u64,
) -> Result<()> {
    for value in [operation, procedure] {
        text(value)?;
        if value.len() > 8192 {
            return Err(invalid("delivery procedure exceeds bound"));
        }
    }
    let current = current_candidate(conn, project)?;
    if current.candidate_id != candidate_id || current.digest != candidate_digest {
        return Err(Error::InvalidTransition(
            "delivery authorization requires the exact current ready candidate".into(),
        ));
    }
    let exception_ids = super::exceptions::eligible_ids(&current, operation)?;
    let operations = list(conn, project)?;
    if operations.len() >= 100 {
        return Err(invalid("delivery operation limit reached"));
    }
    if operations.iter().any(uncertain) {
        return Err(invalid(
            "reconcile the unresolved delivery operation before retrying",
        ));
    }
    supersede(conn, project)?;
    let mut op = ProductReleaseDeliveryOperation {
        exception_ids,
        operation_id: format!("delivery-{}", Uuid::new_v4().simple()),
        digest: String::new(),
        candidate_id: candidate_id.into(),
        candidate_digest: candidate_digest.into(),
        artifact_identity: current.content.artifact_identity,
        source_identity: current.content.source_identity,
        destination: current.content.destination,
        operation: operation.into(),
        procedure: procedure.into(),
        authorized_by: actor.into(),
        authorized_at: now.into(),
        status: ProductReleaseDeliveryStatus::Authorized,
        started_by: None,
        started_at: None,
        outcomes: Vec::new(),
    };
    op.digest = digest(&(&op, session))?;
    conn.execute("INSERT INTO product_release_delivery_operations(project_id,operation_id,sequence,authorized_session,operation_json) VALUES(?1,?2,?3,?4,?5)",params![project,op.operation_id,revision+1,session,serde_json::to_string(&op)?])?;
    Ok(())
}

pub(super) fn require_local_route(
    conn: &Connection,
    project: &str,
    action: &ProductReleaseAction,
    native: bool,
) -> Result<()> {
    let (ProductReleaseAction::StartDelivery {
        operation_id,
        operation_digest,
    }
    | ProductReleaseAction::RecordDeliveryOutcome {
        operation_id,
        operation_digest,
        ..
    }) = action
    else {
        return Ok(());
    };
    let (operation, _) = load(conn, project, operation_id, operation_digest)?;
    let local = operation
        .operation
        .starts_with("local-immutable-artifact/v1:");
    if local != native {
        return Err(invalid(
            "The reserved local target operation requires the native target adapter and queried outcome; ordinary manual delivery cannot stand in for it",
        ));
    }
    Ok(())
}

fn require_current_scope(
    conn: &Connection,
    project: &str,
    op: &ProductReleaseDeliveryOperation,
) -> Result<()> {
    let current = current_candidate(conn, project)?;
    if current.candidate_id != op.candidate_id || current.digest != op.candidate_digest {
        return Err(invalid("delivery candidate or readiness changed"));
    }
    if super::exceptions::eligible_ids(&current, &op.operation)? != op.exception_ids {
        return Err(invalid(
            "delivery exception authorization changed; authorize the exact operation again",
        ));
    }
    Ok(())
}
pub fn require_local_target_dispatch(
    conn: &Connection,
    project: &str,
    expected: &ProductReleaseDeliveryOperation,
) -> Result<()> {
    let (current, _) = load(conn, project, &expected.operation_id, &expected.digest)?;
    if current != *expected
        || current.status != ProductReleaseDeliveryStatus::Started
        || !current
            .operation
            .starts_with("local-immutable-artifact/v1:")
    {
        return Err(invalid(
            "Exact started native local target attempt required",
        ));
    }
    require_current_scope(conn, project, &current)
}
