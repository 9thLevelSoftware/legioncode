use legion_contracts::workflow_board::{
    WorkflowBoardAssuranceStage as Stage, WorkflowBoardPlanDocument, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, WorkflowBoardRequiredPreventiveControl as Required,
    validate_required_preventive_controls,
};
use rusqlite::Connection;
use std::path::Path;

fn unavailable(reason: impl Into<String>) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        reason,
    )
}

fn requirements(raw: Option<&str>) -> Result<Vec<Required>, WorkflowBoardRequestError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| unavailable("Stored Plan assurance requirements are unreadable"))?;
    if value.get("requiredPreventiveControls").is_none() {
        return Ok(Vec::new());
    }
    let plan: WorkflowBoardPlanDocument = serde_json::from_value(value).map_err(|_| {
        unavailable("Stored required preventive controls are invalid or unsupported")
    })?;
    let controls = plan.required_preventive_controls.unwrap_or_default();
    validate_required_preventive_controls(&controls, Some(&plan.checks)).map_err(unavailable)?;
    Ok(controls)
}

pub(crate) fn require_stage_controls(
    raw: Option<&str>,
    stage: legion_contracts::workflow_board::WorkflowBoardStageRunStage,
) -> Result<(), WorkflowBoardRequestError> {
    use legion_contracts::workflow_board::WorkflowBoardStageRunStage as RunStage;
    let stage = match stage {
        RunStage::Execute => Stage::Execute,
        RunStage::Review => Stage::Review,
        RunStage::Spec | RunStage::Plan | RunStage::Ship => return Ok(()),
    };
    if requirements(raw)?
        .iter()
        .any(|required| required.stage == stage)
    {
        return Err(unavailable(format!(
            "Required networkDenied is unavailable on this {stage:?} provider route. Advisory instructions, post-run detection and acknowledgement cannot satisfy outbound IP network denial."
        )));
    }
    Ok(())
}

pub(crate) fn require_check_controls(
    raw: Option<&str>,
    check: &str,
    root: &Path,
    immutable: bool,
) -> Result<(), WorkflowBoardRequestError> {
    if !requirements(raw)?.iter().any(|required| {
        required.stage == Stage::Check && required.check_id.as_deref() == Some(check)
    }) {
        return Ok(());
    }
    if !immutable || !cfg!(target_os = "linux") {
        return Err(unavailable(format!(
            "Required networkDenied is unavailable for Check `{check}` on this route. Only an exact Linux copied-candidate Bubblewrap Check supplies outbound IP network denial; acknowledgement does not activate it."
        )));
    }
    crate::workflow_board_immutable_route::sandbox_digest(root).map_err(|error| {
        unavailable(format!(
            "Required networkDenied route is unavailable: {}",
            error.message
        ))
    })?;
    Ok(())
}

pub(crate) fn require_mutable_check_controls(
    conn: &Connection,
    card: &str,
    check: &str,
    root: &Path,
) -> Result<(), WorkflowBoardRequestError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT plan_json FROM workflow_board_cards WHERE card_id=?1",
            [card],
            |row| row.get(0),
        )
        .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?;
    require_check_controls(raw.as_deref(), check, root, false)?;
    require_check_plan_authority(conn, card, raw.as_deref())
}

pub(crate) fn require_planned_check_controls(
    conn: &Connection,
    card: &str,
    check: &str,
    root: &Path,
) -> Result<(), WorkflowBoardRequestError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT plan_json FROM workflow_board_cards WHERE card_id=?1",
            [card],
            |row| row.get(0),
        )
        .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?;
    let immutable =
        crate::workflow_board_immutable_route::selected(raw.as_deref(), check)?.is_some();
    require_check_controls(raw.as_deref(), check, root, immutable)?;
    require_check_plan_authority(conn, card, raw.as_deref())
}

pub(crate) fn require_check_plan_authority(
    conn: &Connection,
    card: &str,
    raw: Option<&str>,
) -> Result<(), WorkflowBoardRequestError> {
    let Some(raw) = raw else { return Ok(()) };
    let value: serde_json::Value = serde_json::from_str(raw)
        .map_err(|_| unavailable("Stored Plan assurance requirements are unreadable"))?;
    if value.get("requiredPreventiveControls").is_none() {
        return Ok(());
    }
    let current: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM workflow_board_cards card
         JOIN workflow_board_approvals approval ON approval.card_id=card.card_id
         WHERE card.card_id=?1 AND approval.gate='plan' AND approval.status='valid'
           AND approval.artifact_digest=card.plan_digest AND approval.plan_digest=card.plan_digest
           AND approval.spec_digest=card.spec_digest AND approval.tasks_digest=card.tasks_digest)",
            [card],
            |row| row.get(0),
        )
        .map_err(|error| crate::workflow_board_types::internal(error.to_string()))?;
    if !current {
        return Err(unavailable(
            "Required preventive controls need an exact current Plan approval before this Check can run, including after an explicit control removal.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use legion_contracts::workflow_board::WorkflowBoardUpdatePlanInput;
    use serde_json::json;

    #[test]
    fn preventive_controls_survive_older_edits_and_change_the_approved_plan_digest()
    -> Result<(), Box<dyn std::error::Error>> {
        let input: WorkflowBoardUpdatePlanInput = serde_json::from_value(
            json!({"cardId":"card","expectedRevision":1,"requiredPreventiveControls":[{"control":"networkDenied","stage":"execute"}]}),
        )?;
        let plan = crate::workflow_board_plan::build_merged_plan_doc(None, &input, "fixed-time");
        let older: WorkflowBoardUpdatePlanInput =
            serde_json::from_value(json!({"cardId":"card","expectedRevision":1}))?;
        let retained =
            crate::workflow_board_plan::build_merged_plan_doc(Some(&plan), &older, "fixed-time");
        assert_eq!(
            plan.required_preventive_controls,
            retained.required_preventive_controls
        );
        let render = |plan: &WorkflowBoardPlanDocument| {
            crate::workflow_board_render_plan::render_plan_markdown("card", "Title", plan)
        };
        assert_eq!(render(&plan), render(&retained));
        let removal: WorkflowBoardUpdatePlanInput = serde_json::from_value(
            json!({"cardId":"card","expectedRevision":1,"requiredPreventiveControls":[]}),
        )?;
        let cleared =
            crate::workflow_board_plan::build_merged_plan_doc(Some(&plan), &removal, "fixed-time");
        assert_ne!(
            legion_workflows::sha256_prefixed(render(&plan).as_bytes()),
            legion_workflows::sha256_prefixed(render(&cleared).as_bytes())
        );
        assert!(
            require_stage_controls(
                Some(&serde_json::to_string(&plan)?),
                legion_contracts::workflow_board::WorkflowBoardStageRunStage::Execute
            )
            .is_err()
        );
        assert!(
            require_stage_controls(
                Some(&serde_json::to_string(&cleared)?),
                legion_contracts::workflow_board::WorkflowBoardStageRunStage::Execute
            )
            .is_ok()
        );
        Ok(())
    }
}
