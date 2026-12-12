use super::{
    CardPlanningDetail, ComparisonAuthority, HashMap, JournaledWriteSpec, OwnedExploreAnswer,
    WorkflowBoardExploreAction, WorkflowBoardExploreStepInput, WorkflowBoardRequestError,
    WorkflowBoardRequestErrorCode, build_exploration_seeds, changes_exploration_commitment,
    enum_as_str, get_card_planning_detail, map_repo_err, parse_stored_spec_fields,
    render_card_json, resolve_card_workspace_root, sha256_prefixed,
};

pub(super) fn prepare_explore_answers(
    planning: &CardPlanningDetail,
    input: &WorkflowBoardExploreStepInput,
) -> Result<Vec<OwnedExploreAnswer>, WorkflowBoardRequestError> {
    let raw_answers = input.answers.as_deref().unwrap_or(&[]);
    let by_id: HashMap<&str, _> = planning
        .decisions
        .iter()
        .map(|d| (d.decision_id.as_str(), d))
        .collect();
    let legacy_advice = !matches!(
        planning.card_detail.card.intake_goal.as_deref(),
        Some("greenfield" | "audit" | "maintenance")
    );

    let mut out = Vec::with_capacity(raw_answers.len());
    for ans in raw_answers {
        let effective = ans.effective_action().ok_or_else(|| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InvalidInput,
                "explore answer requires action or choice",
            )
        })?;
        let action_str = enum_as_str(&effective).unwrap_or_else(|| "unsure".to_owned());
        let existing = by_id.get(ans.decision_id.trim()).copied();
        let val = ans
            .answer
            .as_deref()
            .or(ans.note.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let recommendation = if effective == WorkflowBoardExploreAction::Recommend {
            val.clone()
                .or_else(|| existing.and_then(|d| d.recommendation.clone()))
                .or_else(|| {
                    legacy_advice.then(|| format!(
                        "Recommended approach for `{}`: preserve transactional consistency and minimal surface area.",
                        ans.decision_id.trim()
                    ))
                })
        } else {
            None
        };
        let rationale = if effective == WorkflowBoardExploreAction::Explain {
            val.clone()
                .or_else(|| existing.and_then(|d| d.rationale.clone()))
                .or_else(|| {
                    legacy_advice.then(|| format!(
                    "Tradeoff explanation for `{}`: resolving this decision clarifies spec acceptance boundaries before Plan.",
                    ans.decision_id.trim()
                ))
                })
        } else if effective == WorkflowBoardExploreAction::Recommend && recommendation.is_none() {
            Some(
                "A recommendation needs evidence about this decision's options and tradeoffs."
                    .to_owned(),
            )
        } else {
            None
        };
        let answer = (effective == WorkflowBoardExploreAction::Edit)
            .then_some(val)
            .flatten();
        let commitment_changed = changes_exploration_commitment(
            &action_str,
            answer.as_deref(),
            existing.map(|decision| (decision.status.as_str(), decision.answer.as_deref())),
        );
        out.push(OwnedExploreAnswer {
            decision_id: ans.decision_id.trim().to_owned(),
            action: action_str,
            answer,
            prompt: existing
                .map(|d| d.prompt.clone())
                .filter(|p| !p.is_empty())
                .or_else(|| Some(format!("Decision {}", ans.decision_id.trim()))),
            recommendation,
            rationale,
            commitment_changed,
        });
    }
    Ok(out)
}

pub(crate) fn render_next_card_json_write(
    planning: &CardPlanningDetail,
    now_iso: &str,
    mutate: impl FnOnce(&mut legion_persistence::workflow_board_repo::types::CardRow),
) -> Result<Vec<JournaledWriteSpec>, WorkflowBoardRequestError> {
    let fields = parse_stored_spec_fields(&planning.card_detail.card.spec_json);
    let mut next_card = planning.card_detail.card.clone();
    next_card.revision += 1;
    now_iso.clone_into(&mut next_card.updated_at);
    mutate(&mut next_card);
    let card_json = render_card_json(&next_card, &fields)?;
    Ok(vec![JournaledWriteSpec {
        key: "card.json".to_owned(),
        bytes: card_json.as_bytes().to_vec(),
        expected_digest: sha256_prefixed(card_json.as_bytes()),
        revision: Some(next_card.revision),
    }])
}

pub(super) fn comparison_preflight(
    conn: &rusqlite::Connection,
    comparison: ComparisonAuthority<'_>,
    now: &str,
) -> Result<(), WorkflowBoardRequestError> {
    if let Some((choice, actor)) = comparison {
        crate::workflow_board_approvals::require_approval_session(
            conn,
            actor.subject,
            Some(actor.session),
        )?;
        legion_persistence::workflow_board_repo::cli_adoption_comparison_mapping::selection_input(
            conn, choice, actor, now,
        )
        .map_err(map_repo_err)?;
    }
    Ok(())
}

pub(super) fn require_comparison_source(
    conn: &rusqlite::Connection,
    card: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let detail = legion_persistence::workflow_board_repo::get_card_detail(conn, card)
        .map_err(map_repo_err)?;
    let root = resolve_card_workspace_root(conn, &detail.card)?;
    crate::workflow_board_cli_source_guard::require_current(conn, card, &root)
}

pub(super) fn exploration_seeds(
    planning: &CardPlanningDetail,
    action: Option<&str>,
    answers: &[OwnedExploreAnswer],
) -> Vec<crate::workflow_board_intake::SeedDecisionData> {
    let card = &planning.card_detail.card;
    let fields = parse_stored_spec_fields(&card.spec_json);
    let missing = fields
        .intake_analysis
        .as_ref()
        .map_or_default(|a| a.missing_decisions.clone());
    let can_seed = card.stage == "spec"
        && !matches!(card.status.as_str(), "completed" | "shipped")
        && !matches!(action, Some("pause" | "resume"));
    if can_seed && planning.decisions.is_empty() && answers.is_empty() {
        build_exploration_seeds(
            &card.title,
            card.intake_goal.as_deref(),
            &card.brief,
            !fields.acceptance_criteria.is_empty(),
            &missing,
        )
    } else {
        Vec::new()
    }
}

pub(super) fn require_source_exploration_route(
    conn: &rusqlite::Connection,
    input: &WorkflowBoardExploreStepInput,
) -> Result<(), WorkflowBoardRequestError> {
    let planning = get_card_planning_detail(conn, input.card_id.as_str()).map_err(map_repo_err)?;
    if planning.card_detail.card.stage != "spec"
        && legion_persistence::workflow_board_repo::cli_source_revision::current_ref(
            conn,
            input.card_id.as_str(),
        )
        .map_err(map_repo_err)?
        .is_some()
        && prepare_explore_answers(&planning, input)?
            .iter()
            .any(|answer| answer.commitment_changed)
    {
        legion_persistence::workflow_board_repo::cli_source_return::require_explicit_route(
            conn,
            input.card_id.as_str(),
            "spec",
        )
        .map_err(map_repo_err)?;
    }
    Ok(())
}
