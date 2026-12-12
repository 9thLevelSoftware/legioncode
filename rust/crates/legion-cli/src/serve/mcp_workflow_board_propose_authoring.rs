use super::{
    AppState, Arc, BoundStageContext, CLIENT_ONLY_REQUIRED_MESSAGE, Map, McpCallerContext,
    PatchValue, Value, WorkflowBoardAcceptanceCriterion, WorkflowBoardChallengeStepInput,
    WorkflowBoardExploreStepInput, WorkflowBoardIntakeGoal, WorkflowBoardUpdatePlanInput,
    WorkflowBoardUpdateSpecInput, WorkflowCardId, challenge_authority,
};

pub(super) async fn handle_spec_proposal(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    ctx: &BoundStageContext,
    obj: &Map<String, Value>,
    expected_revision: u64,
) -> Result<Value, String> {
    let board = state
        .runtime_http
        .workflow_board
        .as_ref()
        .ok_or_else(|| "Workflow board service is unavailable.".to_owned())?;
    let card_id = WorkflowCardId::new(&ctx.stage_run.card_id)
        .map_err(|err| format!("Invalid cardId: {err}"))?;
    let markdown = obj
        .get("markdown")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let brief = obj
        .get("brief")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| markdown.clone());

    let acceptance_criteria = if let Some(ac_val) = obj.get("acceptanceCriteria") {
        Some(
            serde_json::from_value::<Vec<WorkflowBoardAcceptanceCriterion>>(ac_val.clone())
                .map_err(|err| format!("Invalid acceptanceCriteria: {err}"))?,
        )
    } else if let Some(ref md) = markdown {
        let extracted = extract_ac_bullets_from_markdown(md);
        (!extracted.is_empty()).then_some(extracted)
    } else {
        None
    };

    let intake_goal = match obj.get("intakeGoal") {
        Some(val) if !val.is_null() => Some(
            serde_json::from_value::<WorkflowBoardIntakeGoal>(val.clone())
                .map_err(|err| format!("Invalid intakeGoal: {err}"))?,
        ),
        _ => None,
    };
    let input_paths = match obj.get("inputPaths") {
        Some(val) if !val.is_null() => Some(
            serde_json::from_value::<Vec<String>>(val.clone())
                .map_err(|err| format!("Invalid inputPaths: {err}"))?,
        ),
        _ => None,
    };
    let constraints = match obj.get("constraints") {
        Some(val) if !val.is_null() => Some(
            serde_json::from_value::<Vec<String>>(val.clone())
                .map_err(|err| format!("Invalid constraints: {err}"))?,
        ),
        _ => None,
    };
    let source_refs = match obj.get("sourceRefs") {
        Some(val) if !val.is_null() => Some(
            serde_json::from_value::<Vec<String>>(val.clone())
                .map_err(|err| format!("Invalid sourceRefs: {err}"))?,
        ),
        _ => None,
    };

    let input = WorkflowBoardUpdateSpecInput {
        preparation_obligations: None,
        brownfield_context: parse_brownfield_proposal(obj)?,
        card_id,
        expected_revision,
        title: obj.get("title").and_then(Value::as_str).map(str::to_owned),
        brief,
        intake_goal,
        input_paths,
        acceptance_criteria,
        constraints,
        source_refs,
        wireframes_index: PatchValue::Absent,
    };
    if !has_spec_proposal_fields(&input) {
        return Err(
            "A Spec proposal needs a recognized field, such as acceptanceCriteria with id and text."
                .to_owned(),
        );
    }
    let result = if let Some(authority) = &caller.draft_authority {
        let broker = state
            .managed_spec_mcp
            .as_deref()
            .ok_or("Native draft authority unavailable")?;
        board
            .update_spec_with_native_draft(&input, broker, authority)
            .await
    } else if input.brownfield_context.is_some() {
        board.propose_brownfield_spec(&input).await
    } else {
        board.update_spec(&input).await
    }
    .map_err(|err| err.message)?;
    serde_json::to_value(result).map_err(|err| format!("Failed serializing spec result: {err}"))
}

pub(super) fn has_spec_proposal_fields(input: &WorkflowBoardUpdateSpecInput) -> bool {
    input.title.is_some()
        || input.brief.is_some()
        || input.intake_goal.is_some()
        || input.input_paths.is_some()
        || input.acceptance_criteria.is_some()
        || input.constraints.is_some()
        || input.source_refs.is_some()
        || input.brownfield_context.is_some()
}

pub(super) fn parse_brownfield_proposal(
    obj: &Map<String, Value>,
) -> Result<Option<legion_contracts::workflow_board::WorkflowBoardBrownfieldInput>, String> {
    let Some(value) = obj.get("brownfieldContext") else {
        return Ok(None);
    };
    if obj
        .get("expectedRevision")
        .and_then(Value::as_u64)
        .is_none_or(|revision| revision == 0)
    {
        return Err(
            "Brownfield context requires the exact current expectedRevision from read_brief."
                .to_owned(),
        );
    }
    serde_json::from_value(value.clone())
        .map(Some)
        .map_err(|error| format!("Invalid brownfieldContext: {error}"))
}

pub(super) fn build_bound_payload(
    ctx: &BoundStageContext,
    obj: &Map<String, Value>,
    expected_revision: u64,
) -> Value {
    let mut payload = obj.clone();
    payload.remove("stage");
    payload.remove("kind");
    payload.insert(
        "cardId".to_owned(),
        Value::String(ctx.stage_run.card_id.clone()),
    );
    payload.insert(
        "expectedRevision".to_owned(),
        Value::from(expected_revision),
    );
    Value::Object(payload)
}

pub(super) async fn handle_explore_or_challenge_proposal(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    ctx: &BoundStageContext,
    obj: &Map<String, Value>,
    expected_revision: u64,
    kind: &str,
) -> Result<Value, String> {
    let board = state
        .runtime_http
        .workflow_board
        .as_ref()
        .ok_or_else(|| "Workflow board service is unavailable.".to_owned())?;
    let payload_val = build_bound_payload(ctx, obj, expected_revision);

    match kind {
        "explore" => {
            let input: WorkflowBoardExploreStepInput = serde_json::from_value(payload_val)
                .map_err(|err| format!("Invalid explore payload: {err}"))?;
            if input.resolves_decision() {
                return Err(CLIENT_ONLY_REQUIRED_MESSAGE.to_owned());
            }
            let result = board
                .explore_step(&input)
                .await
                .map_err(|err| err.message)?;
            serde_json::to_value(result)
                .map_err(|err| format!("Failed serializing explore result: {err}"))
        }
        "challenge" => {
            let input: WorkflowBoardChallengeStepInput = serde_json::from_value(payload_val)
                .map_err(|err| format!("Invalid challenge payload: {err}"))?;
            let prior = ctx
                .planning
                .challenges
                .first()
                .filter(|row| row.status != "stale");
            challenge_authority::validate(&input, prior.map(|row| row.concerns_json.as_str()))?;
            let result = if let Some(authority) = &caller.draft_authority {
                let broker = state
                    .managed_spec_mcp
                    .as_deref()
                    .ok_or("Native draft authority unavailable")?;
                board
                    .challenge_with_native_draft(&input, broker, authority)
                    .await
            } else {
                board.challenge_step(&input).await
            }
            .map_err(|err| err.message)?;
            serde_json::to_value(result)
                .map_err(|err| format!("Failed serializing challenge result: {err}"))
        }
        other => Err(format!("Unsupported proposal kind `{other}`.")),
    }
}

pub(super) async fn handle_plan_proposal(
    state: &Arc<AppState>,
    caller: &McpCallerContext,
    ctx: &BoundStageContext,
    obj: &Map<String, Value>,
    expected_revision: u64,
) -> Result<Value, String> {
    let board = state
        .runtime_http
        .workflow_board
        .as_ref()
        .ok_or_else(|| "Workflow board service is unavailable.".to_owned())?;
    if obj.contains_key("plan") || obj.contains_key("planMarkdown") {
        return Err(
            "Send Plan sections at the top level, such as lenses, tasks, checks and acMappings"
                .into(),
        );
    }
    let payload_val = build_bound_payload(ctx, obj, expected_revision);
    let input: WorkflowBoardUpdatePlanInput = serde_json::from_value(payload_val)
        .map_err(|err| format!("Invalid updatePlan payload: {err}"))?;
    if serde_json::to_value(&input)
        .map_err(|err| format!("Failed encoding native Plan update: {err}"))?
        .as_object()
        .is_none_or(|fields| fields.len() <= 2)
    {
        return Err("The proposal must include a recognized Plan section".into());
    }
    if input
        .tasks
        .as_ref()
        .is_some_and(|tasks| tasks.iter().any(|task| task.status.is_some()))
    {
        return Err("Plan proposals cannot set task execution status".into());
    }
    let result = if let Some(authority) = &caller.draft_authority {
        let broker = state
            .managed_spec_mcp
            .as_ref()
            .ok_or("Native draft broker unavailable")?;
        board
            .update_plan_with_native_draft(&input, broker, authority)
            .await
    } else {
        board.update_plan(&input).await
    }
    .map_err(|err| err.message)?;
    serde_json::to_value(result).map_err(|err| format!("Failed serializing plan result: {err}"))
}

pub(super) fn extract_ac_bullets_from_markdown(md: &str) -> Vec<WorkflowBoardAcceptanceCriterion> {
    let mut out = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        let body = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .map(str::trim);
        let Some(body) = body else {
            continue;
        };
        let Some((id_part, text_part)) = body.split_once(':') else {
            continue;
        };
        let id = id_part.trim().trim_matches('`');
        let text = text_part.trim();
        if id.starts_with("AC-") && !text.is_empty() {
            out.push(WorkflowBoardAcceptanceCriterion {
                kind: None,
                priority: None,
                not_applicable_when: None,
                id: id.to_owned(),
                text: text.to_owned(),
            });
        }
    }
    out
}
