use super::{Result, blocked, hash};
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionDraft as Draft, WorkflowBoardCliPlanSourceObligationKind as PlanKind,
    WorkflowBoardCliSourceObligation as Row, WorkflowBoardCliSourceObligationKind as Kind,
};
use serde_json::json;
pub(super) fn recognized(row: &Row) -> bool {
    row.kind == Kind::SourceExtension
        && matches!(
            row.key.as_str(),
            "preparation/strategy"
                | "preparation/testingMethods"
                | "preparation/acceptanceMappings"
        )
}
pub(super) fn validate(draft: &Draft, row: &Row) -> Result<Option<String>> {
    if !recognized(row) {
        return Ok(None);
    }
    let plan = pending_manifest(draft)?;
    let source = row
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Plan-owned source value is unavailable"))?;
    let field = row
        .key
        .strip_prefix("preparation/")
        .ok_or_else(|| blocked("Plan source key is malformed"))?;
    let exact = if field == "strategy" {
        source.as_object().is_some_and(|o| !o.is_empty())
            && plan.obligations.iter().any(|r| {
                r.kind == PlanKind::Strategy
                    && r.key == field
                    && r.payload == Some(json!({"present":true,"value":source}))
            })
    } else if let Some(items) = source.as_array() {
        if items.is_empty() {
            plan.obligations.iter().any(|r| {
                r.kind == PlanKind::AcceptanceMethod
                    && r.key == field
                    && r.payload == Some(json!({"present":true,"value":source}))
            })
        } else {
            items.iter().enumerate().all(|(index, item)| {
                plan.obligations
                    .iter()
                    .filter(|r| {
                        r.kind == PlanKind::AcceptanceMethod
                            && r.key == format!("{field}/{index}")
                            && r.payload.as_ref() == Some(item)
                    })
                    .count()
                    == 1
            })
        }
    } else {
        false
    };
    if !exact {
        return Err(blocked(
            "Active Plan-owned source value has no exact pending Plan obligation",
        ));
    }
    Ok(Some(plan.digest.clone()))
}

fn pending_manifest(
    draft: &Draft,
) -> Result<&legion_contracts::workflow_board::WorkflowBoardCliPlanObligations> {
    let plan = draft.plan_obligations.as_ref().ok_or_else(|| {
        blocked("Plan-owned source semantics require an exact pending Plan manifest")
    })?;
    let explicit_absences = plan
        .obligations
        .iter()
        .filter(|item| {
            item.payload == Some(json!({"present":false}))
                && item
                    .blockers
                    .iter()
                    .any(|b| b.code == "source_field_absent")
        })
        .count();
    let mut unsigned = plan.clone();
    unsigned.digest.clear();
    if plan.digest != hash(&unsigned)?
        || plan.source_digest != draft.source_digest
        || plan.proposal_digest != draft.preparation_proposal_digest
        || plan.spec_id != draft.preparation_source.spec_id
        || plan.selected_spec
            != draft
                .spec_obligations
                .as_ref()
                .and_then(|m| m.selected_spec.clone())
        || plan.unavailable_count != explicit_absences
        || plan.obligations.is_empty()
        || plan.obligations.len() > 256
        || serde_json::to_vec(plan)
            .map_err(|_| blocked("Plan manifest cannot be encoded"))?
            .len()
            > 256 * 1024
    {
        return Err(blocked(
            "Pending Plan manifest is incomplete, stale or malformed",
        ));
    }
    let mut keys = std::collections::BTreeSet::new();
    for item in &plan.obligations {
        let payload = item
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Pending Plan source obligation is unavailable"))?;
        if item.key == "manifest/unavailable"
            || hash(payload)? != item.digest
            || serde_json::to_vec(payload)
                .map_err(|_| blocked("Plan obligation cannot be encoded"))?
                .len()
                > 16 * 1024
            || !keys.insert(&item.key)
            || !item.source_refs.iter().any(|r| {
                r.path == draft.preparation_source.path
                    && r.digest == draft.preparation_source.digest
            })
        {
            return Err(blocked("Pending Plan source identity is malformed"));
        }
    }
    Ok(plan)
}
