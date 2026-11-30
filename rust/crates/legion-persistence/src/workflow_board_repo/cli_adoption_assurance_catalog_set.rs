use super::{Binding, Draft, Entry, Result, blocked, catalog_for_binding};
use legion_contracts::workflow_board::{
    WorkflowBoardCliAssuranceSourceKind as Kind,
    WorkflowBoardComponentAssuranceSourceSubject as Subject,
};
use std::collections::BTreeSet;
pub struct AssuranceCatalogBinding {
    pub binding_digest: String,
    pub subjects: Vec<Subject>,
}
pub fn catalog_for_bindings(draft: &Draft, bindings: &[Binding]) -> Result<Vec<Entry>> {
    if bindings.is_empty() || bindings.len() > 16 {
        return Err(blocked("Complete bounded Assurance bindings required"));
    }
    let manifest = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| blocked("Assurance source unavailable"))?;
    let plan = manifest
        .records
        .iter()
        .find(|row| row.kind == Kind::Plan)
        .and_then(|row| row.payload.as_ref())
        .ok_or_else(|| blocked("Original Assurance Plan unavailable"))?;
    let validators = plan["validators"]
        .as_array()
        .ok_or_else(|| blocked("Original validators unavailable"))?;
    if validators.len() != bindings.len()
        || (bindings.len() != 1
            && manifest
                .records
                .iter()
                .filter(|row| row.kind == Kind::AcceptanceMethod)
                .any(|row| {
                    row.payload.as_ref().is_some_and(|raw| {
                        raw["methods"]
                            .as_array()
                            .is_some_and(|methods| methods.len() != 1)
                    })
                }))
        || manifest
            .records
            .iter()
            .filter(|row| row.kind == Kind::AcceptanceMethod)
            .count()
            != bindings.len()
    {
        return Err(blocked(
            "Every original Assurance validator and method must be bound",
        ));
    }
    let mut criteria = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut output = Vec::new();
    for (validator, binding) in validators.iter().zip(bindings) {
        let subject = &binding.input.subject;
        if validator["id"] != subject.validator_id
            || validator["acceptanceIds"] != serde_json::json!([subject.criterion_id])
            || !criteria.insert(subject.criterion_id.clone())
            || !ids.insert(&subject.validator_id)
        {
            return Err(blocked(
                "Assurance set order, overlap or criterion coverage differs",
            ));
        }
        output.extend(catalog_for_binding(draft, binding)?);
    }
    if bindings.len() > 1 {
        let declared: Vec<String> = serde_json::from_value(plan["acceptanceIds"].clone())
            .map_err(|_| blocked("Plan criteria unavailable"))?;
        if declared.len() != criteria.len()
            || declared.into_iter().collect::<BTreeSet<_>>() != criteria
        {
            return Err(blocked(
                "Partial Assurance criterion coverage is unsupported",
            ));
        }
    }
    legion_contracts::workflow_board::exact_whole_file_knowledge(plan)
        .map_err(|message| blocked(&message))?;
    if plan["security"]["mode"] != "adapter-default"
        || [
            "sources",
            "sinks",
            "transformations",
            "tasks",
            "externalCalls",
        ]
        .iter()
        .any(|field| {
            plan["security"][field]
                .as_array()
                .is_none_or(|items| !items.is_empty())
        })
        || plan["delivery"]["artifacts"]
            .as_array()
            .is_none_or(|items| !items.is_empty())
    {
        return Err(blocked(
            "Knowledge, information-flow and delivery semantics remain unsupported",
        ));
    }
    Ok(output)
}
