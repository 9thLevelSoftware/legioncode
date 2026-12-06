use super::{WorkflowBoardRepoError as Error, cli_adoption_decision_mapping as decisions};
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliDesignComparison as Comparison,
    WorkflowBoardCliPlanningDecisionKind as Kind,
};
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}

pub fn assess_source(draft: &Draft) -> Result<Vec<Comparison>> {
    let manifest = super::cli_adoption_spec_mapping::manifest(draft)?;
    let rows: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.key == "preparation/comparisons")
        .collect();
    if rows.is_empty() {
        return Ok(vec![]);
    }
    if rows.len() != 1 {
        return Err(blocked("Comparison source identity is ambiguous"));
    }
    let value = rows[0]
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Comparison payload is unavailable"))?;
    let comparisons: Vec<Comparison> = serde_json::from_value(value.clone())
        .map_err(|_| blocked("Comparison source requires exact supported binary records"))?;
    if comparisons.len() > 128
        || serde_json::to_vec(value).map_or(true, |bytes| bytes.len() > 16 * 1024)
    {
        return Err(blocked(
            "Comparison source exceeds its complete bounded payload",
        ));
    }
    if comparisons.is_empty() {
        return Ok(comparisons);
    }
    let proposal = decisions::assess_source(draft)?
        .ok_or_else(|| blocked("Comparisons require exact structured source decisions"))?;
    let mut ids = BTreeSet::new();
    let mut nodes = BTreeSet::new();
    for comparison in &comparisons {
        if !ids.insert(&comparison.id)
            || !nodes.insert(&comparison.decision_id)
            || comparison.id.trim() != comparison.id
            || comparison.id.is_empty()
        {
            return Err(blocked(
                "Each comparison must have its own exact Design decision",
            ));
        }
        let decision = proposal
            .decisions
            .iter()
            .find(|node| node.id == comparison.decision_id)
            .and_then(|node| node.planning.as_ref())
            .ok_or_else(|| blocked("Comparison Design decision is unavailable"))?;
        if decision.kind!=Kind::Design || decision.resolution.as_ref().is_some_and(|r|r.disposition==legion_contracts::workflow_board::WorkflowBoardCliPlanningDisposition::Deferred) {
            return Err(blocked("Comparisons require non-deferred Design decisions without a second option vocabulary"));
        }
        validate_comparison(comparison)?;
    }
    Ok(comparisons)
}

fn validate_comparison(value: &Comparison) -> Result<()> {
    if ![
        "context",
        "requirements",
        "user-experience",
        "functional-design",
        "architecture",
        "nfr-design",
        "infrastructure-design",
        "delivery-handoff",
    ]
    .contains(&value.stage_id.as_str())
        || value.revision_count.is_some_and(|revision| revision != 1)
        || value
            .rationale
            .as_deref()
            .is_none_or(|text| text.trim().is_empty())
        || value
            .selected_option_id
            .as_ref()
            .is_none_or(|id| !value.alternatives.iter().any(|option| &option.id == id))
    {
        return Err(blocked(
            "Comparison historical stage, revision or explicit choice is unsupported",
        ));
    }
    let [first, second] = &value.alternatives;
    if first.id == second.id {
        return Err(blocked("Comparison alternatives must be distinct"));
    }
    for alternative in &value.alternatives {
        if [
            &alternative.id,
            &alternative.name,
            &alternative.behavior,
            &alternative.testing_approach,
        ]
        .into_iter()
        .chain(alternative.usage_example.iter())
        .chain(alternative.constraints.iter())
        .chain(alternative.failure_implications.iter())
        .chain(alternative.tradeoffs.iter())
        .any(|text| text.trim().is_empty())
            || alternative.id.trim() != alternative.id
        {
            return Err(blocked(
                "Comparison alternative fields must preserve nonempty exact source values",
            ));
        }
    }
    if value
        .recommendation
        .as_ref()
        .is_some_and(|text| text.trim().is_empty())
    {
        return Err(blocked("Comparison recommendation is blank"));
    }
    Ok(())
}

#[path = "cli_adoption_comparison_authority.rs"]
mod authority;
pub use authority::{
    current_mapping, current_selections, record_mapping, record_selection, require_current,
    selection_input,
};

pub fn source_comparisons(conn: &rusqlite::Connection, card: &str) -> Result<Vec<Comparison>> {
    let draft = super::cli_adoption_spec_mapping::adoption(conn, card)?
        .ok_or_else(|| blocked("Comparison source missing"))?;
    assess_source(&draft)
}

pub fn exact_plan_row(
    draft: &Draft,
    row: &legion_contracts::workflow_board::WorkflowBoardCliPlanSourceObligation,
) -> Result<bool> {
    if row.key != "preparation/comparisons" {
        return Ok(false);
    }
    let manifest = super::cli_adoption_spec_mapping::manifest(draft)?;
    let source = manifest
        .obligations
        .iter()
        .find(|source| source.key == row.key)
        .ok_or_else(|| blocked("Plan comparison row has no exact Spec source"))?;
    if row.kind!=legion_contracts::workflow_board::WorkflowBoardCliPlanSourceObligationKind::SourceExtension||row.payload!=source.payload||row.digest!=source.digest||row.source_refs!=source.source_refs{return Err(blocked("Plan comparison differs from exact original Spec source"));}
    assess_source(draft)?;
    Ok(true)
}
