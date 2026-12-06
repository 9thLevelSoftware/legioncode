use super::{Comparison, Result, assess_source, blocked};
use crate::workflow_board_repo::{
    self as repo, cli_adoption_decision_mapping as graph,
    decision_delegation::{self, DecisionPrincipal},
};
use legion_contracts::workflow_board::{
    WorkflowBoardCliComparisonSelection as Selection, WorkflowBoardExploreAction,
    WorkflowBoardExploreAnswerInput, WorkflowBoardExploreStepInput,
    WorkflowBoardSelectCliComparisonOptionInput as Input,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

fn sql(source: rusqlite::Error) -> repo::WorkflowBoardRepoError {
    repo::WorkflowBoardRepoError::Sqlite {
        operation: "cli_comparison_mapping",
        source,
    }
}
fn encode(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| blocked("Comparison subject cannot be encoded"))
}
fn source(
    conn: &Connection,
    card: &str,
) -> Result<(String, Vec<Comparison>, graph::CliDecisionMappingSubject)> {
    let draft = repo::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Comparison source adoption missing"))?;
    let manifest = repo::cli_adoption_spec_mapping::manifest(&draft)?;
    let comparisons = assess_source(&draft)?;
    let subject = graph::mapping_subject(conn, card, manifest)?
        .ok_or_else(|| blocked("Exact source graph mapping is required"))?;
    Ok((manifest.digest.clone(), comparisons, subject))
}
fn digest(
    manifest: &str,
    comparisons: &[Comparison],
    subject: &graph::CliDecisionMappingSubject,
) -> Result<String> {
    Ok(repo::invalidation_digests::compute_prefixed_sha256(
        encode(&(manifest, comparisons, subject))?.as_bytes(),
    ))
}

pub fn record_mapping(
    conn: &Connection,
    card: &str,
    subject: &graph::CliDecisionMappingSubject,
    now: &str,
) -> Result<()> {
    let draft = repo::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Comparison source adoption missing"))?;
    let comparisons = assess_source(&draft)?;
    if comparisons.is_empty() {
        return Ok(());
    }
    let manifest = repo::cli_adoption_spec_mapping::manifest(&draft)?;
    let hash = digest(&manifest.digest, &comparisons, subject)?;
    conn.execute("INSERT INTO workflow_board_cli_comparison_mappings(card_id,manifest_digest,graph_subject_json,comparisons_json,mapping_digest,mapping_revision,recorded_by,recorded_by_session,recorded_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(card_id) DO UPDATE SET manifest_digest=excluded.manifest_digest,graph_subject_json=excluded.graph_subject_json,comparisons_json=excluded.comparisons_json,mapping_digest=excluded.mapping_digest,mapping_revision=excluded.mapping_revision,recorded_by=excluded.recorded_by,recorded_by_session=excluded.recorded_by_session,recorded_at=excluded.recorded_at",params![card,manifest.digest,encode(subject)?,encode(&comparisons)?,hash,subject.mapping_revision,subject.recorded_by,subject.recorded_by_session,now]).map_err(sql)?;
    conn.execute(
        "DELETE FROM workflow_board_cli_comparison_selections WHERE card_id=?1",
        [card],
    )
    .map_err(sql)?;
    Ok(())
}

pub fn current_mapping(conn: &Connection, card: &str) -> Result<(String, Vec<Comparison>, u64)> {
    let (manifest, comparisons, subject) = source(conn, card)?;
    let expected = digest(&manifest, &comparisons, &subject)?;
    let saved:Option<(String,String,String,u64)>=conn.query_row("SELECT mapping_digest,graph_subject_json,comparisons_json,mapping_revision FROM workflow_board_cli_comparison_mappings WHERE card_id=?1",[card],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(sql)?;
    let Some((hash, graph, raw, revision)) = saved else {
        return Err(blocked("Comparison source mapping missing"));
    };
    if hash != expected
        || graph != encode(&subject)?
        || raw != encode(&comparisons)?
        || revision != subject.mapping_revision
    {
        return Err(blocked("Comparison source mapping changed"));
    }
    Ok((hash, comparisons, revision))
}

pub fn selection_input(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
) -> Result<WorkflowBoardExploreStepInput> {
    decision_delegation::require_human(conn, actor, now)?;
    let card = repo::cards::load_card_row(conn, input.card_id.as_str())?;
    if card.project_id != input.project_id.as_str()
        || card.revision != i64::try_from(input.expected_revision).unwrap_or(i64::MAX)
        || card.stage != "spec"
        || !matches!(card.status.as_str(), "active" | "blocked")
        || card.archived_at.is_some()
    {
        return Err(blocked(
            "Comparison selection requires this current draft Spec",
        ));
    }
    let (hash, comparisons, _) = current_mapping(conn, input.card_id.as_str())?;
    let comparison = comparisons
        .iter()
        .find(|c| c.id == input.comparison_id)
        .ok_or_else(|| blocked("Comparison identity not mapped"))?;
    if hash != input.expected_mapping_digest
        || input.rationale.trim().is_empty()
        || input.rationale.len() > 8192
        || !comparison
            .alternatives
            .iter()
            .any(|a| a.id == input.option_id)
    {
        return Err(blocked(
            "Comparison mapping, option or rationale is invalid",
        ));
    }
    let answer = encode(&(
        "legioncode-cli-comparison-choice/v1",
        &hash,
        &input.comparison_id,
        &input.option_id,
        &input.rationale,
    ))?;
    Ok(WorkflowBoardExploreStepInput {
        card_id: input.card_id.clone(),
        expected_revision: input.expected_revision,
        action: None,
        continue_round: Some(true),
        answers: Some(vec![WorkflowBoardExploreAnswerInput {
            decision_id: comparison.decision_id.clone(),
            action: Some(WorkflowBoardExploreAction::Edit),
            choice: None,
            answer: Some(answer),
            note: None,
        }]),
    })
}

pub fn record_selection(
    conn: &Connection,
    input: &Input,
    actor: DecisionPrincipal<'_>,
    now: &str,
    answer: &str,
) -> Result<()> {
    decision_delegation::require_human(conn, actor, now)?;
    let (hash, comparisons, mapped_revision) = current_mapping(conn, input.card_id.as_str())?;
    let comparison = comparisons
        .iter()
        .find(|c| c.id == input.comparison_id)
        .ok_or_else(|| blocked("Comparison identity changed"))?;
    let revision:u64=conn.query_row("SELECT r.resolution_revision FROM workflow_board_decision_graph_resolutions r JOIN workflow_board_decisions d USING(card_id,decision_id) WHERE r.card_id=?1 AND r.decision_id=?2 AND r.invalidated=0 AND d.answer=?3 AND d.status IN ('resolved','accepted') AND d.last_action='edit'",params![input.card_id.as_str(),comparison.decision_id,answer],|r|r.get(0)).map_err(sql)?;
    if hash != input.expected_mapping_digest
        || revision <= mapped_revision
        || revision != input.expected_revision.saturating_add(1)
    {
        return Err(blocked("Comparison needs a fresh native option choice"));
    }
    conn.execute("INSERT INTO workflow_board_cli_comparison_selections(card_id,comparison_id,mapping_digest,option_id,rationale,answer,resolution_revision,recorded_by,recorded_by_session,recorded_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10) ON CONFLICT(card_id,comparison_id) DO UPDATE SET mapping_digest=excluded.mapping_digest,option_id=excluded.option_id,rationale=excluded.rationale,answer=excluded.answer,resolution_revision=excluded.resolution_revision,recorded_by=excluded.recorded_by,recorded_by_session=excluded.recorded_by_session,recorded_at=excluded.recorded_at",params![input.card_id.as_str(),input.comparison_id,hash,input.option_id,input.rationale,answer,revision,actor.subject,actor.session,now]).map_err(sql)?;
    Ok(())
}

pub fn require_current(conn: &Connection, card: &str) -> Result<Vec<Selection>> {
    selections(conn, card, true)
}
pub fn current_selections(conn: &Connection, card: &str) -> Result<Vec<Selection>> {
    selections(conn, card, false)
}
fn selections(conn: &Connection, card: &str, complete: bool) -> Result<Vec<Selection>> {
    let Some(draft) = repo::cli_adoption_spec_mapping::adoption(conn, card)? else {
        return Ok(vec![]);
    };
    if assess_source(&draft)?.is_empty() {
        return Ok(vec![]);
    }
    let (hash, comparisons, mapped_revision) = current_mapping(conn, card)?;
    let mut selections = Vec::new();
    for comparison in comparisons {
        let row:Option<(Selection,String,String)>=conn.query_row("SELECT comparison_id,option_id,rationale,resolution_revision,recorded_by,recorded_at,answer,mapping_digest FROM workflow_board_cli_comparison_selections WHERE card_id=?1 AND comparison_id=?2",params![card,comparison.id],|r|Ok((Selection{comparison_id:r.get(0)?,option_id:r.get(1)?,rationale:r.get(2)?,resolution_revision:r.get(3)?,recorded_by:r.get(4)?,recorded_at:r.get(5)?},r.get(6)?,r.get(7)?))).optional().map_err(sql)?;
        let Some((selection, answer, mapping)) = row else {
            if !complete {
                continue;
            }
            return Err(blocked(
                "Every comparison needs an explicit native human option choice",
            ));
        };
        let valid:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM workflow_board_decision_graph_resolutions r JOIN workflow_board_decisions d USING(card_id,decision_id) WHERE r.card_id=?1 AND r.decision_id=?2 AND r.invalidated=0 AND r.resolution_revision=?3 AND d.answer=?4 AND d.status IN ('resolved','accepted') AND d.last_action='edit')",params![card,comparison.decision_id,selection.resolution_revision,answer],|r|r.get(0)).map_err(sql)?;
        let canonical = encode(&(
            "legioncode-cli-comparison-choice/v1",
            &hash,
            &selection.comparison_id,
            &selection.option_id,
            &selection.rationale,
        ))?;
        if answer != canonical
            || !valid
            || mapping != hash
            || selection.resolution_revision <= mapped_revision
            || selection.recorded_by.trim().is_empty()
            || selection.rationale.trim().is_empty()
            || !comparison
                .alternatives
                .iter()
                .any(|a| a.id == selection.option_id)
        {
            return Err(blocked("Native comparison choice is stale or invalid"));
        }
        selections.push(selection);
    }
    Ok(selections)
}
