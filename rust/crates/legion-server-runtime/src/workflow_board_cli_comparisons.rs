use std::collections::BTreeSet;
use std::path::Path;

use legion_contracts::workflow_board::{
    WorkflowBoardCliComparisonAuthorityBoundary as Boundary,
    WorkflowBoardCliComparisonPreview as Preview, WorkflowBoardCliDesignAlternative as Alternative,
    WorkflowBoardCliDesignComparison as Comparison,
    WorkflowBoardCliImportPreparationReview as Review,
};
use serde_json::Value;

#[path = "workflow_board_cli_comparisons/sources.rs"]
mod sources;

pub(super) fn diagnostic(
    diagnostics: &mut Vec<String>,
    field: &str,
    code: &str,
    message: impl std::fmt::Display,
) {
    if diagnostics.len() < 64 {
        diagnostics.push(format!("{field}: [{code}] {message}"));
    } else if diagnostics.len() == 64 {
        diagnostics.push("[diagnostic_limit] Additional comparison diagnostics omitted".into());
    }
}

pub(crate) fn inspect(
    root: &Path,
    cli: &str,
    review: &Review,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Option<Preview> {
    let source = review.source_document.get("comparisons");
    let history_present = sources::has_history(root, cli, &review.assessment.spec_id);
    if source.is_none() && !history_present {
        return None;
    }
    let mut preview = Preview {
        comparisons: vec![],
        history: vec![],
        diagnostics: vec![],
        history_truncated: false,
        authority_boundary: Boundary::HistoricalSource,
    };
    let decisions = if history_present
        || source
            .and_then(Value::as_array)
            .is_some_and(|entries| !entries.is_empty())
    {
        sources::decision_ids(root, cli, parts, &mut preview.diagnostics)
    } else {
        BTreeSet::new()
    };
    if let Some(source) = source {
        if let Some(entries) = source.as_array().filter(|entries| {
            entries.len() <= 128
                && serde_json::to_vec(source).is_ok_and(|bytes| bytes.len() <= 256 * 1024)
        }) {
            let mut ids = BTreeSet::new();
            for (index, value) in entries.iter().enumerate() {
                let field = format!("comparisons[{index}]");
                if let Some(comparison) = parse(value, &field, &decisions, &mut preview.diagnostics)
                {
                    if !ids.insert(comparison.id.trim().to_owned()) {
                        diagnostic(
                            &mut preview.diagnostics,
                            &field,
                            "duplicate_comparison",
                            &comparison.id,
                        );
                    }
                    preview.comparisons.push(comparison);
                }
            }
        } else {
            diagnostic(
                &mut preview.diagnostics,
                "comparisons",
                "comparison_structure",
                "Expected an array within 128 comparisons and 256 KiB; inspect the original source",
            );
        }
    }
    sources::history(
        root,
        cli,
        &review.assessment.spec_id,
        parts,
        &decisions,
        &mut preview,
    );
    Some(preview)
}

pub(super) fn parse(
    value: &Value,
    field: &str,
    decisions: &BTreeSet<String>,
    diagnostics: &mut Vec<String>,
) -> Option<Comparison> {
    let comparison = match serde_json::from_value::<Comparison>(value.clone()) {
        Ok(comparison) => comparison,
        Err(error) => {
            diagnostic(diagnostics, field, "comparison_structure", error);
            return None;
        }
    };
    if [
        "recommendation",
        "selectedOptionId",
        "rationale",
        "revisionCount",
    ]
    .iter()
    .any(|field| value.get(field).is_some_and(Value::is_null))
        || value
            .get("alternatives")
            .and_then(Value::as_array)
            .is_some_and(|alternatives| {
                alternatives
                    .iter()
                    .any(|alternative| alternative.get("usageExample").is_some_and(Value::is_null))
            })
    {
        diagnostic(
            diagnostics,
            field,
            "comparison_structure",
            "Optional source fields contain null; inspect the original fields and distinguish absence from malformed values",
        );
    }
    validate(&comparison, field, decisions, diagnostics);
    Some(comparison)
}

fn alternative_has_blank(alternative: &Alternative) -> bool {
    [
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
}

fn validate(
    comparison: &Comparison,
    field: &str,
    decisions: &BTreeSet<String>,
    diagnostics: &mut Vec<String>,
) {
    if [&comparison.id, &comparison.decision_id]
        .into_iter()
        .chain(comparison.recommendation.iter())
        .chain(comparison.selected_option_id.iter())
        .chain(comparison.rationale.iter())
        .any(|text| text.trim().is_empty())
        || comparison.alternatives.iter().any(alternative_has_blank)
    {
        diagnostic(
            diagnostics,
            field,
            "blank_text",
            "Comparison text contains a blank source field; inspect its alternatives and selection",
        );
    }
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
    .contains(&comparison.stage_id.as_str())
    {
        diagnostic(diagnostics, field, "unknown_stage", &comparison.stage_id);
    }
    if !decisions.contains(comparison.decision_id.trim()) {
        diagnostic(
            diagnostics,
            field,
            "decision_reference_unavailable",
            format!(
                "Locate canonical decision {} in discuss/DISCUSS.md",
                comparison.decision_id
            ),
        );
    }
    let [first, second] = &comparison.alternatives;
    if first.id.trim() == second.id.trim() || first.behavior.trim() == second.behavior.trim() {
        diagnostic(
            diagnostics,
            field,
            "indistinct_alternatives",
            "Original source requires two distinct alternative IDs and behaviors",
        );
    }
    validate_selection(comparison, field, diagnostics);
}

fn validate_selection(comparison: &Comparison, field: &str, diagnostics: &mut Vec<String>) {
    if let Some(selected) = &comparison.selected_option_id {
        if !comparison
            .alternatives
            .iter()
            .any(|alternative| alternative.id.trim() == selected.trim())
        {
            diagnostic(diagnostics, field, "unknown_selection", selected);
        }
        if comparison
            .rationale
            .as_deref()
            .is_none_or(|text| text.trim().is_empty())
        {
            diagnostic(
                diagnostics,
                field,
                "missing_rationale",
                "Inspect the source human rationale for the historical selection",
            );
        }
    } else {
        diagnostic(
            diagnostics,
            field,
            "selection_unrecorded",
            "Source selection is unrecorded. Inspect the recommendation before choosing an alternative",
        );
    }
    if comparison.revision_count.is_some_and(|count| count != 1) {
        diagnostic(
            diagnostics,
            field,
            "unsupported_revision_marker",
            "Original CLI schema supports revisionCount=1; retain this marker as source history",
        );
    }
}
