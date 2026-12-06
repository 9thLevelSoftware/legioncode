use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::types_m3::{ProposeAmendmentInput, RetryStepInput};
use super::{
    WorkflowBoardRepoError as Error, effective_execute_plan_approval, get_card_planning_detail,
};
type Result<T> = std::result::Result<T, Error>;

fn invalid(message: &str) -> Error {
    Error::InvalidStateTransition(message.into())
}

fn intent_route(conn: &Connection, card: &str) -> Result<()> {
    let card = card.trim();
    let linked: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM product_card_capabilities WHERE card_id=?1) OR EXISTS(SELECT 1 FROM workflow_board_cards WHERE card_id=?1 AND system_design_required=1)",
            [card],
            |row| row.get(0),
        )
        .map_err(|source| Error::Sqlite {
            operation: "classify_intent_product_link",
            source,
        })?;
    if linked {
        return Err(invalid(
            "Intent changes on a Product-governed card require a revised Product baseline. Open Product, propose the revised intent, submit it for review, and obtain human acceptance before changing dependent work.",
        ));
    }
    Ok(())
}

pub(super) fn validate_retry(conn: &Connection, input: &RetryStepInput<'_>) -> Result<()> {
    match input.change_disposition {
        None => return Ok(()),
        Some("defect") => {}
        Some("intentChange") => {
            intent_route(conn, input.card_id)?;
            return Err(invalid(
                "Intent change requires a Spec amendment and review, not retryStep",
            ));
        }
        Some("implementationRefinement") => {
            return Err(invalid(
                "Implementation refinement requires a Plan amendment and reapproval, not retryStep",
            ));
        }
        Some(_) => return Err(invalid("Unknown change disposition")),
    }
    if !matches!(input.step_kind, "task" | "check")
        || input.target_id.is_none_or(|value| value.trim().is_empty())
        || input
            .reason
            .is_none_or(|value| value.trim().is_empty() || value.len() > 8192)
    {
        return Err(invalid(
            "Defect recovery requires an exact current task/check and a bounded nonempty reason",
        ));
    }
    let planning = get_card_planning_detail(conn, input.card_id.trim())?;
    if !planning
        .card_detail
        .approvals
        .iter()
        .any(|approval| approval.gate == "spec" && approval.status == "valid")
        || effective_execute_plan_approval(false, &planning.card_detail.approvals).is_none()
    {
        return Err(invalid(
            "Defect recovery requires current native Spec and Plan approval; resolve governing changes first",
        ));
    }
    if planning.card_detail.stage_runs.iter().any(|run| {
        matches!(
            run.status.as_str(),
            "pending" | "launching" | "running" | "paused"
        )
    }) {
        return Err(invalid(
            "Reconcile the active card attempt before declaring defect recovery",
        ));
    }
    Ok(())
}

pub(super) fn validate_amendment(
    conn: &Connection,
    input: &ProposeAmendmentInput<'_>,
) -> Result<()> {
    match input.change_disposition {
        None => Ok(()),
        Some("implementationRefinement") if input.target_stage == "plan" => Ok(()),
        Some("implementationRefinement") => Err(invalid(
            "Implementation refinement preserves accepted Spec/Product and must target Plan reapproval",
        )),
        Some("defect") => Err(invalid(
            "Defect recovery preserves governing approval; use exact task/check retryStep instead of amendment",
        )),
        Some("intentChange") => {
            intent_route(conn, input.card_id)?;
            if input.target_stage != "spec" {
                return Err(invalid(
                    "Intent change must target Spec review, not only Plan amendment",
                ));
            }
            Ok(())
        }
        Some(_) => Err(invalid("Unknown change disposition")),
    }
}

pub(super) fn amendment_payload(input: &ProposeAmendmentInput<'_>) -> Result<String> {
    let Some(disposition) = input.change_disposition else {
        return Ok(input.proposed_changes_json.into());
    };
    let mut value: Value =
        serde_json::from_str(input.proposed_changes_json).map_err(|source| Error::Json {
            operation: "read_disposition_amendment",
            source,
        })?;
    value
        .as_object_mut()
        .ok_or_else(|| invalid("Classified amendment requires an object payload"))?
        .insert("changeDisposition".into(), json!(disposition));
    Ok(value.to_string())
}

pub(super) fn stale_defect_evidence(
    conn: &Connection,
    input: &RetryStepInput<'_>,
    now: &str,
) -> Result<()> {
    if input.change_disposition != Some("defect") {
        return Ok(());
    }
    let card_id = input.card_id.trim();
    let reason = format!(
        "defect_retry:{}:{}",
        input.step_kind,
        input.target_id.unwrap_or_default().trim()
    );
    // Task/check independence is not established by ownership alone; task fixes invalidate the card's shared evidence.
    let check = if input.step_kind == "check" {
        input.target_id.map(str::trim)
    } else {
        None
    };
    let apply = |sql: &str| {
        conn.execute(sql, params![card_id, now, reason, check])
            .map_err(|source| Error::Sqlite {
                operation: "invalidate_defect_evidence",
                source,
            })
    };
    apply(
        "UPDATE workflow_board_planned_checks SET status='stale',stale_reason=?3,updated_at=?2 WHERE card_id=?1 AND status IN ('passed','failed') AND (?4 IS NULL OR check_id=?4)",
    )?;
    apply(
        "UPDATE workflow_board_check_receipts SET status='stale',stale_reason=?3,invalidated_at=?2,updated_at=?2 WHERE card_id=?1 AND status IN ('passed','failed') AND (?4 IS NULL OR check_id=?4 OR json(argv_json)=json((SELECT argv_json FROM workflow_board_planned_checks WHERE card_id=?1 AND check_id=?4)))",
    )?;
    apply(
        "UPDATE workflow_board_ac_evidence SET status='stale',stale_reason=?3,updated_at=?2 WHERE card_id=?1 AND status IN ('pass','fail','not_applicable') AND (?4 IS NULL OR EXISTS(SELECT 1 FROM json_each(check_ids_json) WHERE value=?4) OR json(command_argv_json)=json((SELECT argv_json FROM workflow_board_planned_checks WHERE card_id=?1 AND check_id=?4)))",
    )?;
    conn.execute("UPDATE workflow_board_review_runs SET status='stale',verdict='stale',stale_reason=?3,updated_at=?2 WHERE card_id=?1 AND status IN ('pending','running','completed','failed')",params![card_id,now,reason]).map_err(|source|Error::Sqlite{operation:"invalidate_defect_review",source})?;
    super::invalidation::stale_approvals_for_gates(conn, card_id, &["delivery"], &reason, now)?;
    Ok(())
}
