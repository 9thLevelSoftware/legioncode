#![forbid(unsafe_code)]
//! Guided exploration (`exploreStep`) and bounded challenge (`challengeStep`) service handlers.

use std::collections::HashMap;
use std::sync::Arc;

use legion_contracts::workflow_board::{
    WorkflowBoardExploreAction, WorkflowBoardExploreAnswerInput, WorkflowBoardExploreStepInput,
    WorkflowBoardExploreStepResult, WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::decision_delegation::{self, DelegatedDecision};
use legion_persistence::workflow_board_repo::exploration::changes_exploration_commitment;
use legion_persistence::workflow_board_repo::types_m2::{
    CardPlanningDetail, ExploreAnswerInput, ExploreStepInput, SeedDecisionInput,
};
use legion_persistence::workflow_board_repo::{
    card_has_remaining_blocker, explore_step, get_card_planning_detail, seed_exploration_decisions,
};
use legion_workflows::sha256_prefixed;
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_fs::{
    ensure_confined_card_dir, enumerate_artifact_keys, resolve_card_workspace_root,
    validate_safe_card_id,
};
use crate::workflow_board_hydration_m2::to_card_detail_from_planning;
use crate::workflow_board_intake::build_exploration_seeds;
use crate::workflow_board_journal::{JournaledWriteSpec, execute_journaled_writes};
use crate::workflow_board_locks::acquire_card_lock;
use crate::workflow_board_recovery::reconcile_card_external_edits;
use crate::workflow_board_render::{parse_stored_spec_fields, render_card_json};
use crate::workflow_board_types::{
    check_revision, db_lock_err, enum_as_str, internal, map_repo_err, parse_expected_rev,
};

struct OwnedExploreAnswer {
    decision_id: String,
    action: String,
    answer: Option<String>,
    prompt: Option<String>,
    recommendation: Option<String>,
    rationale: Option<String>,
    commitment_changed: bool,
}

pub(crate) async fn explore_step_impl(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardExploreStepInput,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardExploreStepResult, WorkflowBoardRequestError> {
    explore_with_authority(orchestrator, input, None, notify_project).await
}

pub(crate) async fn explore_with_authority(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardExploreStepInput,
    delegation: Option<DelegatedDecision<'_>>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardExploreStepResult, WorkflowBoardRequestError> {
    explore_with_optional_comparison(orchestrator, input, delegation, None, None, notify_project)
        .await
}

pub(crate) async fn explore_with_comparison(
    orchestrator: &Arc<Orchestrator>,
    input: &legion_contracts::workflow_board::WorkflowBoardSelectCliComparisonOptionInput,
    actor: decision_delegation::DecisionPrincipal<'_>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardExploreStepResult, WorkflowBoardRequestError> {
    let canonical = {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        legion_persistence::workflow_board_repo::cli_adoption_comparison_mapping::selection_input(
            &conn,
            input,
            actor,
            &utc_now_iso(),
        )
        .map_err(map_repo_err)?
    };
    explore_with_optional_comparison(
        orchestrator,
        &canonical,
        None,
        Some((input, actor)),
        None,
        notify_project,
    )
    .await
}

type ComparisonAuthority<'a> = Option<(
    &'a legion_contracts::workflow_board::WorkflowBoardSelectCliComparisonOptionInput,
    decision_delegation::DecisionPrincipal<'a>,
)>;

type RevisionAuthority<'a> = Option<(
    &'a legion_contracts::workflow_board::WorkflowBoardSettleDecisionRevisionInput,
    decision_delegation::DecisionPrincipal<'a>,
)>;

pub(crate) async fn explore_with_decision_revision(
    orchestrator: &Arc<Orchestrator>,
    input: &legion_contracts::workflow_board::WorkflowBoardSettleDecisionRevisionInput,
    actor: decision_delegation::DecisionPrincipal<'_>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardExploreStepResult, WorkflowBoardRequestError> {
    let canonical = {
        let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
        legion_persistence::workflow_board_repo::decision_revision::acceptance_input(
            &conn,
            input,
            actor,
            &utc_now_iso(),
        )
        .map_err(map_repo_err)?
    };
    explore_with_optional_comparison(
        orchestrator,
        &canonical,
        None,
        None,
        Some((input, actor)),
        notify_project,
    )
    .await
}

async fn explore_with_optional_comparison(
    orchestrator: &Arc<Orchestrator>,
    input: &WorkflowBoardExploreStepInput,
    delegation: Option<DelegatedDecision<'_>>,
    comparison: ComparisonAuthority<'_>,
    revision: RevisionAuthority<'_>,
    notify_project: impl Fn(&str),
) -> Result<WorkflowBoardExploreStepResult, WorkflowBoardRequestError> {
    let card_id = validate_safe_card_id(input.card_id.as_str())?;
    let _card_guard = acquire_card_lock(orchestrator, card_id).await;
    let now_iso = utc_now_iso();
    let expected_rev_i64 = parse_expected_rev(input.expected_revision)?;

    let conn = orchestrator.sink().db().lock().map_err(|_| db_lock_err())?;
    require_source_exploration_route(&conn, input)?;
    comparison_preflight(&conn, comparison, &now_iso)?;
    let invalidated = reconcile_card_external_edits(&conn, card_id, &now_iso)?;
    let planning = get_card_planning_detail(&conn, card_id).map_err(map_repo_err)?;
    let card = &planning.card_detail.card;
    if invalidated {
        notify_project(&card.project_id);
    }
    check_revision(card_id, card.revision, input.expected_revision)?;

    let delegated_input = delegation
        .map(|authority| delegated_explore_input(&conn, &planning, input, authority))
        .transpose()?;
    let input = delegated_input.as_ref().unwrap_or(input);
    let owned_answers = prepare_authorized_answers(&planning, input, revision)?;
    if revision.is_none() {
        require_unreviewed_choice_changes(&conn, card, &owned_answers)?;
    }
    let _product_guard = crate::workflow_board_product_source_admission::admit(
        orchestrator,
        &conn,
        card,
        owned_answers.iter().any(|answer| answer.commitment_changed),
    )?;
    let action_str = input.action.and_then(|a| enum_as_str(&a));
    let ws_root = resolve_card_workspace_root(&conn, card)?;
    let card_dir = ensure_confined_card_dir(&ws_root, card_id)?;

    let seeds = if revision.is_some() {
        vec![]
    } else {
        exploration_seeds(&planning, action_str.as_deref(), &owned_answers)
    };
    let regressing_to_spec =
        card.stage != "spec" && owned_answers.iter().any(|answer| answer.commitment_changed);
    let resume_has_blocker = (regressing_to_spec
        || (action_str.as_deref() == Some("resume") && card.status == "paused"))
        && card_has_remaining_blocker(&conn, card_id, "spec").map_err(map_repo_err)?;
    let card_writes = render_next_card_json_write(&planning, &now_iso, |c| {
        if regressing_to_spec {
            "spec".clone_into(&mut c.stage);
            "active".clone_into(&mut c.status);
            c.blocker_reason = None;
            c.next_action = Some("explore_spec".to_owned());
        }
        if action_str.as_deref() == Some("pause") {
            "paused".clone_into(&mut c.status);
            c.next_action = Some("resume_exploration".to_owned());
        } else if (action_str.as_deref() == Some("resume") && c.status == "paused")
            || regressing_to_spec
        {
            if resume_has_blocker {
                "blocked".clone_into(&mut c.status);
            } else {
                "active".clone_into(&mut c.status);
                c.blocker_reason = None;
            }
            c.next_action = Some("explore_spec".to_owned());
        }
    })?;

    let persist = |tx: &rusqlite::Connection| {
        persist_explore_tx(
            tx,
            card_id,
            &card_dir,
            &card_writes,
            expected_rev_i64,
            action_str.as_deref(),
            input.continue_round,
            &seeds,
            &owned_answers,
            &now_iso,
            delegation.map(|authority| (input, authority)),
            comparison,
            revision,
        )
    };
    let updated = persist(&conn)?;

    notify_project(&updated.card_detail.card.project_id);
    let keys = enumerate_artifact_keys(&ws_root, card_id);
    let detail = to_card_detail_from_planning(&updated, keys)?;
    let exploration = detail
        .exploration
        .clone()
        .ok_or_else(|| internal("Exploration state missing after exploreStep"))?;
    Ok(WorkflowBoardExploreStepResult {
        card_id: detail.summary.card_id.clone(),
        revision: detail.summary.revision,
        round_index: exploration.round_index,
        pending_round_prompt: exploration.pending_round_prompt,
        paused: exploration.paused,
        decisions: exploration.decisions.clone(),
        exploration,
        card: detail,
    })
}

fn prepare_authorized_answers(
    planning: &CardPlanningDetail,
    input: &WorkflowBoardExploreStepInput,
    revision: RevisionAuthority<'_>,
) -> Result<Vec<OwnedExploreAnswer>, WorkflowBoardRequestError> {
    let mut answers = prepare_explore_answers(planning, input)?;
    if revision.is_some() {
        let answer = answers
            .first_mut()
            .ok_or_else(|| internal("Reviewed decision answer missing"))?;
        answer.rationale = input
            .answers
            .as_ref()
            .and_then(|a| a.first())
            .and_then(|a| a.note.clone());
    }
    Ok(answers)
}

fn require_unreviewed_choice_changes(
    conn: &rusqlite::Connection,
    card: &legion_persistence::workflow_board_repo::CardRow,
    answers: &[OwnedExploreAnswer],
) -> Result<(), WorkflowBoardRequestError> {
    use legion_persistence::workflow_board_repo::{WorkflowBoardRepoError, decision_revision};
    for answer in answers {
        if answer.commitment_changed
            && decision_revision::requires_review(
                conn,
                &card.project_id,
                &card.card_id,
                &answer.decision_id,
            )
            .map_err(map_repo_err)?
        {
            return Err(map_repo_err(WorkflowBoardRepoError::PreconditionFailed(
                decision_revision::REQUIRED.into(),
            )));
        }
    }
    Ok(())
}

fn delegated_explore_input(
    conn: &rusqlite::Connection,
    planning: &CardPlanningDetail,
    input: &WorkflowBoardExploreStepInput,
    authority: DelegatedDecision<'_>,
) -> Result<WorkflowBoardExploreStepInput, WorkflowBoardRequestError> {
    let grant = decision_delegation::authorize(
        conn,
        &input.card_id,
        input.expected_revision,
        authority,
        &utc_now_iso(),
    )
    .map_err(map_repo_err)?;
    let pending_round = planning
        .exploration_rounds
        .iter()
        .max_by_key(|round| round.round_index)
        .is_some_and(|round| round.pending_continue_prompt);
    Ok(WorkflowBoardExploreStepInput {
        card_id: input.card_id.clone(),
        expected_revision: input.expected_revision,
        action: None,
        continue_round: pending_round.then_some(true),
        answers: Some(vec![WorkflowBoardExploreAnswerInput {
            decision_id: grant.decision_id,
            action: Some(WorkflowBoardExploreAction::Edit),
            choice: None,
            answer: Some(grant.frozen_answer),
            note: None,
        }]),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "Coordinates journaled card.json write with decision seeding and explore_step inside one transaction"
)]
fn persist_explore_tx(
    conn: &rusqlite::Connection,
    card_id: &str,
    card_dir: &std::path::Path,
    card_writes: &[JournaledWriteSpec],
    expected_rev_i64: i64,
    action: Option<&str>,
    continue_round: Option<bool>,
    seeds: &[crate::workflow_board_intake::SeedDecisionData],
    owned_answers: &[OwnedExploreAnswer],
    now_iso: &str,
    delegation: Option<(&WorkflowBoardExploreStepInput, DelegatedDecision<'_>)>,
    comparison: ComparisonAuthority<'_>,
    revision: RevisionAuthority<'_>,
) -> Result<CardPlanningDetail, WorkflowBoardRequestError> {
    let rev_id = format!("rev-{}", Uuid::new_v4().simple());
    execute_journaled_writes(conn, card_id, card_dir, card_writes, now_iso, |tx| {
        let atomic_tx = tx
            .unchecked_transaction()
            .map_err(|e| internal(format!("Failed starting exploration transaction: {e}")))?;
        comparison_preflight(&atomic_tx, comparison, now_iso)?;
        if comparison.is_some() {
            require_comparison_source(&atomic_tx, card_id)?;
        }
        if let Some((input, authority)) = delegation {
            decision_delegation::consume(
                &atomic_tx,
                &input.card_id,
                input.expected_revision,
                authority,
                &utc_now_iso(),
            )
            .map_err(map_repo_err)?;
        }
        if !seeds.is_empty() {
            let dep_slices: Vec<Vec<&str>> = seeds
                .iter()
                .map(|s| s.depends_on.iter().map(String::as_str).collect())
                .collect();
            let seed_refs: Vec<SeedDecisionInput<'_>> = seeds
                .iter()
                .zip(dep_slices.iter())
                .map(|(s, deps)| SeedDecisionInput {
                    decision_id: &s.decision_id,
                    prompt: &s.prompt,
                    recommendation: s.recommendation.as_deref(),
                    rationale: s.rationale.as_deref(),
                    depends_on: deps.as_slice(),
                })
                .collect();
            seed_exploration_decisions(&atomic_tx, card_id, &seed_refs, now_iso)
                .map_err(map_repo_err)?;
        }
        let ans_refs: Vec<ExploreAnswerInput<'_>> = owned_answers
            .iter()
            .map(|a| ExploreAnswerInput {
                decision_id: &a.decision_id,
                action: &a.action,
                answer: a.answer.as_deref(),
                prompt: a.prompt.as_deref(),
                recommendation: a.recommendation.as_deref(),
                rationale: a.rationale.as_deref(),
            })
            .collect();
        let explore = ExploreStepInput {
            card_id,
            revision_id: &rev_id,
            expected_revision: expected_rev_i64,
            action,
            continue_round,
            answers: &ans_refs,
        };
        let detail = if let Some((input, actor)) = revision {
            legion_persistence::workflow_board_repo::decision_revision::accept_exploration(
                &atomic_tx,
                input,
                actor,
                &explore,
                now_iso,
                &utc_now_iso(),
            )
        } else {
            explore_step(&atomic_tx, &explore, now_iso)
        }
        .map_err(map_repo_err)?;
        if let Some((choice, actor)) = comparison {
            let answer = owned_answers
                .first()
                .and_then(|a| a.answer.as_deref())
                .ok_or_else(|| internal("Comparison answer missing"))?;
            legion_persistence::workflow_board_repo::cli_adoption_comparison_mapping::record_selection(&atomic_tx,choice,actor,now_iso,answer).map_err(map_repo_err)?;
        }
        if comparison.is_some() {
            require_comparison_source(&atomic_tx, card_id)?;
        }
        atomic_tx
            .commit()
            .map_err(|e| internal(format!("Failed committing exploration transaction: {e}")))?;
        Ok(detail)
    })
}

fn prepare_explore_answers(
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

fn comparison_preflight(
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
fn require_comparison_source(
    conn: &rusqlite::Connection,
    card: &str,
) -> Result<(), WorkflowBoardRequestError> {
    let detail = legion_persistence::workflow_board_repo::get_card_detail(conn, card)
        .map_err(map_repo_err)?;
    let root = resolve_card_workspace_root(conn, &detail.card)?;
    crate::workflow_board_cli_source_guard::require_current(conn, card, &root)
}

fn exploration_seeds(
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

fn require_source_exploration_route(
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
