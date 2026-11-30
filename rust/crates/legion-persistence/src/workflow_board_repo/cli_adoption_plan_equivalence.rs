use super::{Result, blocked};
use crate::workflow_board_repo::types_m2::CardPlanningDetail;
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliPlanObligations as Manifest,
    WorkflowBoardCliPlanSourceObligationKind as Kind, WorkflowBoardPlanDocument as Plan,
};
use serde_json::{Value, json};
#[path = "cli_adoption_plan_artifacts.rs"]
mod artifacts;
#[path = "cli_adoption_expand_strategy.rs"]
mod expand_strategy;
#[path = "cli_adoption_plan_methods.rs"]
mod methods;
#[path = "cli_adoption_ordered_testing.rs"]
mod ordered_testing;
#[path = "cli_adoption_risk_strategy.rs"]
mod risk_strategy;
#[path = "cli_adoption_plan_tasks.rs"]
mod tasks;

pub(super) fn keys(value: &Value, allowed: &[&str]) -> Result<()> {
    let Some(object) = value.as_object() else {
        return Err(blocked("Unsupported Plan source fields remain unmapped"));
    };
    let unsupported: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !allowed.contains(key))
        .take(8)
        .collect();
    if !unsupported.is_empty() {
        return Err(blocked(&format!(
            "Unsupported Plan source fields remain unmapped: {}",
            unsupported.join(", ")
        )));
    }
    Ok(())
}
pub(super) fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone())
        .map_err(|_| blocked("Plan source cannot map exactly to native semantics"))
}
pub(super) fn field(value: Option<&Value>) -> Value {
    value.map_or_else(
        || json!({"present":false}),
        |value| json!({"present":true,"value":value}),
    )
}
pub(super) fn row<'a>(manifest: &'a Manifest, key: &str) -> Result<&'a Value> {
    manifest
        .obligations
        .iter()
        .find(|row| row.key == key)
        .and_then(|row| row.payload.as_ref())
        .ok_or_else(|| blocked("Exact Plan obligation coverage is unavailable"))
}

pub(super) fn validate(
    planning: &CardPlanningDetail,
    draft: &Draft,
    manifest: &Manifest,
) -> Result<()> {
    let raw = planning
        .card_detail
        .card
        .plan_json
        .as_deref()
        .ok_or_else(|| blocked("Authored native Plan is required"))?;
    let plan: Plan =
        serde_json::from_str(raw).map_err(|_| blocked("Authored native Plan is malformed"))?;
    validate_proposal(&plan, draft, manifest, Some(planning))
}

pub(super) fn validate_proposal(
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    planning: Option<&CardPlanningDetail>,
) -> Result<()> {
    validate_plan_body(plan, draft, manifest, planning, false, false)
}
pub(super) fn validate_method_input_proposal(
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
) -> Result<()> {
    validate_plan_body(plan, draft, manifest, None, true, false)
}
pub(super) fn validate_pending_proposal(
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    pending_methods: bool,
) -> Result<()> {
    validate_plan_body(plan, draft, manifest, None, pending_methods, true)
}
fn validate_plan_body(
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    planning: Option<&CardPlanningDetail>,
    pending_methods: bool,
    pending_strategy: bool,
) -> Result<()> {
    if plan
        .immutable_check_candidates
        .as_ref()
        .is_some_and(|value| !value.is_empty())
    {
        return Err(blocked(
            "Additional native Check boundaries require separate exact source mapping",
        ));
    }
    let mut covered = std::collections::BTreeSet::new();
    tasks::validate(
        planning,
        plan,
        draft,
        manifest,
        &mut covered,
        pending_strategy,
    )?;
    strategy(planning, plan, manifest, &mut covered, pending_strategy)?;
    if pending_methods {
        pending_method_inputs(plan, draft, manifest, &mut covered)?;
    } else {
        methods::validate(planning, plan, draft, manifest, &mut covered)?;
    }
    artifacts::validate(plan, draft, manifest, &mut covered)?;
    let spec = draft
        .spec_obligations
        .as_ref()
        .ok_or_else(|| blocked("Spec source ancestry is unavailable"))?;
    let assessment = spec
        .obligations
        .iter()
        .find(|row| row.key == "assessment")
        .and_then(|row| row.payload.as_ref())
        .ok_or_else(|| blocked("Spec applicability ancestry is unavailable"))?;
    if row(manifest, "assessment/stageDecisions")? != &field(assessment.get("stageDecisions")) {
        return Err(blocked(
            "Plan applicability differs from confirmed Spec source",
        ));
    }
    covered.insert("assessment/stageDecisions".into());
    let selected = row(manifest, "selectedSpec")?;
    if selected["present"] != true
        || selected.pointer("/value/path").and_then(Value::as_str)
            != manifest
                .selected_spec
                .as_ref()
                .map(|source| source.path.as_str())
        || manifest.selected_spec != spec.selected_spec
    {
        return Err(blocked(
            "Selected Plan source identity differs from confirmed Spec",
        ));
    }
    covered.insert("selectedSpec".into());
    for row in &manifest.obligations {
        if super::super::cli_adoption_comparison_mapping::exact_plan_row(draft, row)? {
            covered.insert(row.key.clone());
        }
    }
    if covered.len() != manifest.obligations.len()
        || manifest.obligations.iter().any(|row| {
            !covered.contains(&row.key)
                || (row.kind == Kind::SourceExtension && row.key != "preparation/comparisons")
        })
    {
        return Err(blocked(
            "Unmapped, ambiguous or unsupported Plan source obligations remain",
        ));
    }
    Ok(())
}

fn strategy(
    planning: Option<&CardPlanningDetail>,
    plan: &Plan,
    manifest: &Manifest,
    covered: &mut std::collections::BTreeSet<String>,
    pending_strategy: bool,
) -> Result<()> {
    let source = &row(manifest, "strategy")?["value"];
    if source["kind"] == "risk-first" {
        return risk_strategy::validate(planning, plan, manifest, covered);
    }
    if source["kind"] == "expand-contract" {
        return expand_strategy::validate(planning, plan, manifest, covered, pending_strategy);
    }
    keys(source, &["kind", "rationale", "granularity", "outcomes"])?;
    if !matches!(source["kind"].as_str(), Some("outcomes" | "custom"))
        || source
            .get("granularity")
            .is_some_and(|value| !matches!(value.as_str(), Some("coarse" | "balanced" | "fine")))
        || source
            .get("rationale")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
    {
        return Err(blocked(
            "Source strategy and rationale must be explicit and optional granularity must be recognized",
        ));
    }
    let strategy: Value = serde_json::to_value(plan.strategy)
        .map_err(|_| blocked("Native strategy cannot be encoded"))?;
    let granularity: Value = serde_json::to_value(plan.granularity)
        .map_err(|_| blocked("Native granularity cannot be encoded"))?;
    if strategy != source["kind"]
        || granularity != source["granularity"]
        || plan.strategy_rationale.as_ref().map(|value| json!(value))
            != source.get("rationale").cloned()
    {
        return Err(blocked("Native strategy differs from exact source"));
    }
    let source_outcomes = source["outcomes"]
        .as_array()
        .ok_or_else(|| blocked("Source outcomes are unavailable"))?;
    let mut outcomes = Vec::new();
    for outcome in source_outcomes {
        keys(outcome, &["id", "statement", "acceptanceIds", "taskIds"])?;
        outcomes.push(json!({"id":outcome["id"],"statement":outcome["statement"],"criterionIds":outcome["acceptanceIds"],"taskIds":outcome["taskIds"]}));
    }
    let expected = json!({"outcomes":outcomes});
    if serde_json::to_value(&plan.strategy_metadata)
        .map_err(|_| blocked("Native strategy metadata cannot be encoded"))?
        != expected
    {
        return Err(blocked(
            "Native outcome groups or additional strategy semantics differ",
        ));
    }
    if let Some(planning) = planning {
        let design = planning
            .plan_design
            .as_ref()
            .ok_or_else(|| blocked("Native Plan design is unavailable"))?;
        if json!(design.strategy) != strategy
            || json!(design.granularity) != granularity
            || design.strategy_rationale != plan.strategy_rationale
            || serde_json::from_str::<Value>(&design.strategy_metadata_json).ok() != Some(expected)
        {
            return Err(blocked(
                "Native relational strategy differs from authored Plan",
            ));
        }
    }
    for (key, value) in [
        ("strategy", field(Some(source))),
        ("strategy/kind", field(source.get("kind"))),
        ("strategy/granularity", field(source.get("granularity"))),
        ("strategy/outcomes", source["outcomes"].clone()),
    ] {
        if row(manifest, key)? != &value {
            return Err(blocked("Strategy source coverage is inconsistent"));
        }
        covered.insert(key.into());
    }
    Ok(())
}

fn pending_method_inputs(
    plan: &Plan,
    draft: &Draft,
    manifest: &Manifest,
    covered: &mut std::collections::BTreeSet<String>,
) -> Result<()> {
    if plan
        .acceptance_method_catalog
        .as_ref()
        .is_some_and(|c| !c.is_empty())
        || !plan.ac_mappings.is_empty()
    {
        return Err(blocked(
            "Pending method input cannot invent native procedures",
        ));
    }
    if crate::workflow_board_repo::cli_adoption_assurance_method::has_source_assurance(manifest) {
        crate::workflow_board_repo::cli_adoption_assurance_method::validate_pending(draft,manifest,plan)?;
    } else if manifest
        .obligations
        .iter()
        .any(|row| row.key == "integrationSource/planApproval")
        && crate::workflow_board_repo::cli_adoption_method_completion::only_source_integration_methods(manifest)
    {
        crate::workflow_board_repo::cli_adoption_method_completion::validate_integration_input_plan(draft,manifest,plan)?;
        covered.insert("integrationSource/planApproval".into());
    } else if crate::workflow_board_repo::cli_adoption_method_completion::has_source_automated_method(manifest) {
        crate::workflow_board_repo::cli_adoption_method_completion::validate_mixed_input_plan(draft,manifest,plan)?;
        if manifest.obligations.iter().any(|row|row.key=="integrationSource/planApproval"){covered.insert("integrationSource/planApproval".into());}
    } else {
        crate::workflow_board_repo::cli_adoption_method_completion::source_catalog_draft(draft, manifest, plan)?;
    }
    for row in manifest.obligations.iter().filter(|row| {
        row.kind == Kind::AcceptanceMethod
            && (row.key.starts_with("acceptanceMappings/")
                || row.key.starts_with("testingMethods/"))
    }) {
        covered.insert(row.key.clone());
    }
    Ok(())
}
