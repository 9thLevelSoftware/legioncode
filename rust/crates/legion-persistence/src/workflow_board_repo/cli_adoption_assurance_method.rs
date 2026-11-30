use super::{WorkflowBoardRepoError as Error, cli_component_assurance::Binding};
use legion_contracts::workflow_board::{
    AcceptanceMethodCatalogEntry as Entry, AcceptanceMethodKind, AcceptanceMethodOption,
    AssuranceMethodDefinition, AssuranceResultPredicate, WorkflowBoardAcceptanceBoundary,
    WorkflowBoardAcceptancePhase, WorkflowBoardCliAdoptionDraft as Draft,
    WorkflowBoardCliAssuranceSourceKind as Kind, WorkflowBoardPlanDocument as Plan,
};
use rusqlite::Connection;
use serde_json::Value;
#[path = "cli_adoption_assurance_catalog_set.rs"]
mod set;
pub use set::{AssuranceCatalogBinding, catalog_for_bindings};
type Result<T> = std::result::Result<T, Error>;
fn blocked(message: &str) -> Error {
    Error::PreconditionFailed(message.into())
}
fn hash(value: &impl serde::Serialize) -> Result<String> {
    Ok(super::invalidation_digests::compute_prefixed_sha256(
        &serde_json::to_vec(value).map_err(|_| blocked("Assurance source cannot encode"))?,
    ))
}

pub fn catalog_for_binding(draft: &Draft, binding: &Binding) -> Result<Vec<Entry>> {
    let subject = &binding.input.subject;
    let manifest = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| blocked("Assurance source manifest unavailable"))?;
    let mut unsigned = manifest.clone();
    unsigned.digest.clear();
    if hash(&unsigned)? != manifest.digest
        || subject.source_digest != draft.source_digest
        || subject.assurance_manifest_digest != manifest.digest
        || draft.spec_obligations.as_ref().map(|value| &value.digest)
            != Some(&subject.spec_manifest_digest)
        || manifest.unavailable_count != 0
        || manifest.omitted_source_count != 0
    {
        return Err(blocked(
            "Assurance binding source manifests are stale or incomplete",
        ));
    }
    let mappings: Vec<_> = manifest
        .records
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod)
        .collect();
    let plans: Vec<_> = manifest
        .records
        .iter()
        .filter(|row| row.kind == Kind::Plan)
        .collect();
    if mappings.is_empty()
        || mappings.len() > 16
        || plans.len() != 1
        || manifest.records.iter().any(|row| {
            !matches!(
                row.kind,
                Kind::Plan | Kind::AcceptanceMethod | Kind::Approval
            )
        })
    {
        return Err(blocked(
            "Only one scoped sole Assurance source is supported",
        ));
    }
    let mapping = mappings
        .iter()
        .find(|row| row.key == subject.source_method_key)
        .ok_or_else(|| blocked("Original Assurance method missing"))?;
    let plan = plans[0];
    if mapping.key != subject.source_method_key
        || mapping.source_spec != plan.source_spec
        || mapping.source_spec_id.as_deref() != Some(manifest.spec_id.as_str())
        || plan.source_spec_id.as_deref() != Some(manifest.spec_id.as_str())
        || plan.source_path != subject.source_plan_path
        || plan.source.as_ref().map(|source| &source.digest) != Some(&subject.source_plan_sha256)
    {
        return Err(blocked("Assurance binding source identities differ"));
    }
    let raw = mapping
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Original Assurance mapping unavailable"))?;
    if mapping.payload_digest.as_ref() != Some(&hash(raw)?) {
        return Err(blocked("Assurance mapping commitment differs"));
    }
    let (tasks, method) = source_method(raw, subject)?;
    validate_plan_scope(plan, &tasks, subject, &manifest.spec_id)?;
    if hash(method)?.strip_prefix("sha256:") != Some(subject.source_method_sha256.as_str()) {
        return Err(blocked("Original Assurance method digest differs"));
    }
    let expected = method["expectedObservation"]
        .as_str()
        .filter(|text| !text.trim().is_empty() && text.len() <= 16_384)
        .ok_or_else(|| blocked("Exact Assurance expected observation unavailable"))?;
    Ok(vec![Entry {
        criterion_id: subject.criterion_id.clone(),
        methods: vec![AcceptanceMethodOption {
            id: subject.method_id.clone(),
            kind: AcceptanceMethodKind::Assurance,
            task_ids: tasks,
            mapping: None,
            assurance: Some(AssuranceMethodDefinition {
                expected_observation: expected.into(),
                phase: WorkflowBoardAcceptancePhase::PreDelivery,
                boundary: WorkflowBoardAcceptanceBoundary::Real,
                predicate: AssuranceResultPredicate::AssuranceResult {
                    validator_id: subject.validator_id.clone(),
                    asset_entry_id: subject.asset_entry_id.clone(),
                    asset_entry_digest: subject.asset_entry_digest.clone(),
                    binding_digest: binding.binding_digest.clone(),
                },
            }),
        }],
    }])
}
fn validate_plan_scope(
    plan: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceRecord,
    tasks: &[String],
    subject: &legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject,
    spec_id: &str,
) -> Result<()> {
    let plan_payload = plan
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Original Assurance Plan unavailable"))?;
    if plan.payload_digest.as_ref() != Some(&hash(plan_payload)?)
        || plan_payload["specId"] != spec_id
        || plan_payload["acceptanceIds"]
            .as_array()
            .is_none_or(|ids| !ids.contains(&serde_json::json!(subject.criterion_id)))
        || plan_payload["taskIds"].as_array().is_none_or(|ids| {
            tasks
                .iter()
                .any(|task| !ids.contains(&serde_json::json!(task)))
        })
        || plan_payload["validators"].as_array().is_none_or(|values| {
            let selected: Vec<_> = values
                .iter()
                .filter(|value| value["id"] == subject.validator_id)
                .collect();
            selected.len() != 1
                || selected[0]["extensionRef"] != "extension:json-contract"
                || selected[0]["extensionCheckId"] != "json-contract"
                || selected[0]["componentSha256"]
                    != "32b51a1486ea078d8ec3941a52b0d6f7f2b8e6b095c702af60ce1c809ba58e87"
                || selected[0]["acceptanceIds"] != serde_json::json!([subject.criterion_id])
        })
    {
        return Err(blocked(
            "Assurance Plan and method scopes or pinned validator differ",
        ));
    }
    Ok(())
}
fn source_method<'a>(
    raw: &'a Value,
    subject: &legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject,
) -> Result<(Vec<String>, &'a Value)> {
    let object = raw
        .as_object()
        .ok_or_else(|| blocked("Assurance mapping malformed"))?;
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "criterionId" | "taskIds" | "methods" | "methodSelection" | "notApplicableWhen"
        )
    }) || raw
        .get("notApplicableWhen")
        .is_some_and(|value| !value.is_null())
        || raw["criterionId"] != subject.criterion_id
    {
        return Err(blocked("Unsupported Assurance mapping semantics"));
    }
    let method = original_method(raw)?;
    if method.as_object().is_none_or(|object| {
        object.keys().any(|key| {
            !matches!(
                key.as_str(),
                "id" | "kind" | "validatorId" | "expectedObservation"
            )
        })
    }) || method["kind"] != "assurance"
        || method["id"] != subject.method_id
        || method["validatorId"] != subject.validator_id
    {
        return Err(blocked("Assurance source method differs"));
    }
    let tasks: Vec<String> = serde_json::from_value(raw["taskIds"].clone())
        .map_err(|_| blocked("Assurance task scope unavailable"))?;
    let unique: std::collections::BTreeSet<_> = tasks.iter().collect();
    if tasks.is_empty()
        || tasks.len() > 100
        || unique.len() != tasks.len()
        || tasks.iter().any(|id| id.trim().is_empty())
    {
        return Err(blocked(
            "Assurance requires exact distinct responsible tasks",
        ));
    }
    Ok((tasks, method))
}
/// Selects the original validator definition without granting current method authority.
pub fn original_method(raw: &Value) -> Result<&Value> {
    let methods = raw["methods"]
        .as_array()
        .filter(|values| (1..=2).contains(&values.len()))
        .ok_or_else(|| blocked("Only sole Assurance or one task Check alternative is supported"))?;
    super::cli_adoption_method_completion::source_selection(raw, methods.len())?;
    let assurance: Vec<_> = methods
        .iter()
        .filter(|method| method["kind"] == "assurance")
        .collect();
    if assurance.len() != 1
        || (methods.len() == 2
            && methods
                .iter()
                .filter(|method| method["kind"] == "task_check")
                .count()
                != 1)
        || methods
            .iter()
            .any(|method| method["id"].as_str().is_none_or(|id| id.trim().is_empty()))
        || (methods.len() == 2 && methods[0]["id"] == methods[1]["id"])
    {
        return Err(blocked(
            "Exact distinct Assurance and task Check identities required",
        ));
    }
    Ok(assurance[0])
}
pub fn require_catalog(
    conn: &Connection,
    card: &str,
    draft: &Draft,
    plan: &Plan,
) -> Result<AssuranceCatalogBinding> {
    let bindings = super::cli_component_assurance::current_bindings(conn, card)?;
    if bindings.is_empty() {
        return Err(blocked("Current Assurance binding unavailable"));
    }
    let expected = catalog_for_bindings(draft, &bindings)?;
    let actual: Vec<_> = plan
        .acceptance_method_catalog
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|entry| Entry {
            criterion_id: entry.criterion_id.clone(),
            methods: entry
                .methods
                .iter()
                .filter(|method| method.kind == AcceptanceMethodKind::Assurance)
                .cloned()
                .collect(),
        })
        .collect();
    if actual != expected || !plan.ac_mappings.is_empty() {
        return Err(blocked(
            "Native Assurance catalog differs from exact current binding",
        ));
    }
    validate_source_catalog(
        draft,
        draft
            .plan_obligations
            .as_ref()
            .ok_or_else(|| blocked("Source Plan unavailable"))?,
        plan,
    )?;
    Ok(AssuranceCatalogBinding {
        binding_digest: super::cli_component_assurance::current_set(conn, card)?
            .map_or_else(|| bindings[0].binding_digest.clone(), |set| set.set_digest),
        subjects: bindings
            .into_iter()
            .map(|binding| binding.input.subject)
            .collect(),
    })
}
pub(super) fn validate_mixed_option(
    draft: &Draft,
    criterion: &str,
    method: &AcceptanceMethodOption,
) -> Result<()> {
    let source = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| blocked("Original Assurance source unavailable"))?;
    let original = source
        .records
        .iter()
        .find(|row| {
            row.kind == Kind::AcceptanceMethod
                && row
                    .payload
                    .as_ref()
                    .is_some_and(|raw| raw["criterionId"] == criterion)
        })
        .ok_or_else(|| blocked("Original Assurance method unavailable"))?;
    validate_catalog_member(
        draft,
        source,
        original,
        &Entry {
            criterion_id: criterion.into(),
            methods: vec![method.clone()],
        },
    )
}

pub fn has_source_assurance(
    manifest: &legion_contracts::workflow_board::WorkflowBoardCliPlanObligations,
) -> bool {
    manifest
        .obligations
        .iter()
        .filter(|row| row.key.starts_with("acceptanceMappings/"))
        .filter_map(|row| row.payload.as_ref())
        .any(|value| {
            value["methods"]
                .as_array()
                .is_some_and(|methods| methods.iter().any(|method| method["kind"] == "assurance"))
        })
}
pub fn validate_pending(
    draft: &Draft,
    manifest: &legion_contracts::workflow_board::WorkflowBoardCliPlanObligations,
    plan: &Plan,
) -> Result<()> {
    super::cli_adoption_method_completion::catalog::validate_task_checks(plan)?;
    if !plan.ac_mappings.is_empty()
        || plan
            .acceptance_method_catalog
            .as_ref()
            .is_some_and(|values| !values.is_empty())
    {
        return Err(blocked("Pending Assurance cannot invent native mappings"));
    }
    let source = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| blocked("Original Assurance capture unavailable"))?;
    let mappings: Vec<_> = source
        .records
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod)
        .collect();
    let plans: Vec<_> = source
        .records
        .iter()
        .filter(|row| row.kind == Kind::Plan)
        .collect();
    let rows: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.key.starts_with("acceptanceMappings/"))
        .collect();
    if super::cli_adoption_method_completion::has_source_automated_method(manifest)
        && mappings.len() != 1
    {
        return Err(blocked("Mixed Assurance is limited to one exact criterion"));
    }
    if !(1..=16).contains(&mappings.len())
        || plans.len() != 1
        || rows.len() != mappings.len()
        || rows
            .iter()
            .zip(&mappings)
            .any(|(a, b)| a.payload != b.payload)
        || source.unavailable_count != 0
        || source.omitted_source_count != 0
        || source.records.iter().any(|row| {
            !matches!(
                row.kind,
                Kind::Plan | Kind::AcceptanceMethod | Kind::Approval
            ) || row.source_spec_id.as_deref() != Some(source.spec_id.as_str())
        })
    {
        return Err(blocked(
            "Only complete selected sole Assurance methods are pending-representable",
        ));
    }
    let mut criteria = std::collections::BTreeSet::new();
    let mut validators = std::collections::BTreeSet::new();
    let raw_plan = plans[0]
        .payload
        .as_ref()
        .ok_or_else(|| blocked("Plan payload unavailable"))?;
    if raw_plan["validators"]
        .as_array()
        .is_none_or(|values| values.len() != mappings.len())
    {
        return Err(blocked(
            "Every source validator requires a pending sole method",
        ));
    }
    for mapping in mappings {
        let raw = mapping
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Original method unavailable"))?;
        if !criteria.insert(
            raw["criterionId"]
                .as_str()
                .ok_or_else(|| blocked("Criterion id unavailable"))?
                .to_owned(),
        ) || !validators.insert(
            original_method(raw)?["validatorId"]
                .as_str()
                .ok_or_else(|| blocked("Validator id unavailable"))?
                .to_owned(),
        ) {
            return Err(blocked(
                "Overlapping pending Assurance criteria unsupported",
            ));
        }
        validate_pending_mapping(raw, plans[0], plan, &source.spec_id)?;
    }
    if super::cli_adoption_method_completion::has_source_automated_method(manifest) {
        super::cli_adoption_method_completion::validate_mixed_input_plan(draft, manifest, plan)?;
    }
    validate_pending_coverage(&criteria, raw_plan)
}
fn validate_pending_coverage(
    criteria: &std::collections::BTreeSet<String>,
    raw_plan: &Value,
) -> Result<()> {
    if criteria.len() > 1
        && raw_plan["acceptanceIds"].as_array().is_none_or(|values| {
            values.len() != criteria.len()
                || values
                    .iter()
                    .any(|value| value.as_str().is_none_or(|id| !criteria.contains(id)))
        })
    {
        return Err(blocked("Partial pending Assurance coverage unsupported"));
    }
    Ok(())
}
fn validate_pending_mapping(
    raw: &Value,
    original_plan: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceRecord,
    plan: &Plan,
    spec_id: &str,
) -> Result<()> {
    let subject = legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject {
        source_digest: String::new(),
        assurance_manifest_digest: String::new(),
        spec_manifest_digest: String::new(),
        source_plan_path: String::new(),
        source_plan_sha256: String::new(),
        source_method_key: String::new(),
        source_method_sha256: String::new(),
        criterion_id: raw["criterionId"]
            .as_str()
            .ok_or_else(|| blocked("Assurance criterion unavailable"))?
            .into(),
        method_id: original_method(raw)?["id"]
            .as_str()
            .ok_or_else(|| blocked("Assurance method unavailable"))?
            .into(),
        validator_id: original_method(raw)?["validatorId"]
            .as_str()
            .ok_or_else(|| blocked("Assurance validator unavailable"))?
            .into(),
        asset_entry_id: String::new(),
        asset_entry_digest: String::new(),
    };
    let (tasks, method) = source_method(raw, &subject)?;
    if method["expectedObservation"]
        .as_str()
        .is_none_or(|text| text.trim().is_empty() || text.len() > 16_384)
        || tasks
            .iter()
            .any(|id| !plan.tasks.iter().any(|task| task.task_id == *id))
    {
        return Err(blocked("Assurance source scope or observation unavailable"));
    }
    validate_plan_scope(original_plan, &tasks, &subject, spec_id)
}

pub fn validate_source_catalog(
    draft: &Draft,
    manifest: &legion_contracts::workflow_board::WorkflowBoardCliPlanObligations,
    plan: &Plan,
) -> Result<()> {
    if !super::cli_adoption_method_completion::has_source_automated_method(manifest) {
        super::cli_adoption_method_completion::catalog::validate_task_checks(plan)?;
    }
    let entries = plan
        .acceptance_method_catalog
        .as_ref()
        .filter(|entries| (1..=16).contains(&entries.len()))
        .ok_or_else(|| blocked("Complete Assurance criterion catalog required"))?;
    if super::cli_adoption_method_completion::has_source_automated_method(manifest)
        && entries.len() != 1
    {
        return Err(blocked("Mixed Assurance is limited to one exact criterion"));
    }
    let source = draft
        .assurance_source
        .as_ref()
        .ok_or_else(|| blocked("Assurance source unavailable"))?;
    let originals: Vec<_> = source
        .records
        .iter()
        .filter(|row| row.kind == Kind::AcceptanceMethod)
        .collect();
    let rows: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|row| row.key.starts_with("acceptanceMappings/"))
        .collect();
    if rows.len() != entries.len()
        || originals.len() != entries.len()
        || rows
            .iter()
            .zip(&originals)
            .any(|(a, b)| a.payload != b.payload)
        || !plan.ac_mappings.is_empty()
    {
        return Err(blocked(
            "Assurance source cannot substitute or omit original mappings",
        ));
    }
    let validators = source
        .records
        .iter()
        .find(|row| row.kind == Kind::Plan)
        .and_then(|row| row.payload.as_ref())
        .and_then(|plan| plan["validators"].as_array())
        .ok_or_else(|| blocked("Original validators unavailable"))?;
    if validators.len() != entries.len()
        || validators.iter().zip(entries).any(|(validator, entry)| {
            validator["acceptanceIds"] != serde_json::json!([entry.criterion_id])
        })
    {
        return Err(blocked("Complete source validator order must be preserved"));
    }
    for entry in entries {
        let original = originals
            .iter()
            .find(|row| {
                row.payload
                    .as_ref()
                    .is_some_and(|raw| raw["criterionId"] == entry.criterion_id)
            })
            .ok_or_else(|| blocked("Original Assurance method unavailable"))?;
        if original
            .payload
            .as_ref()
            .and_then(|raw| raw["methods"].as_array())
            .is_none_or(|methods| methods.len() != entry.methods.len())
        {
            return Err(blocked(
                "Every original method alternative must be preserved exactly",
            ));
        }
        validate_catalog_member(draft, source, original, entry)?;
    }
    if super::cli_adoption_method_completion::has_source_automated_method(manifest) {
        super::cli_adoption_method_completion::validate_source_catalog(draft, manifest, plan)?;
    }
    Ok(())
}
pub(super) fn validate_catalog_member(
    draft: &Draft,
    source: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSource,
    original: &legion_contracts::workflow_board::WorkflowBoardCliAssuranceSourceRecord,
    entry: &Entry,
) -> Result<()> {
    let methods: Vec<_> = entry
        .methods
        .iter()
        .filter(|method| method.kind == AcceptanceMethodKind::Assurance)
        .collect();
    let method = methods
        .first()
        .filter(|_| methods.len() == 1)
        .ok_or_else(|| blocked("One exact Assurance source method required"))?;
    let assurance = method
        .assurance
        .as_ref()
        .ok_or_else(|| blocked("Typed Assurance predicate unavailable"))?;
    let AssuranceResultPredicate::AssuranceResult {
        validator_id,
        asset_entry_id,
        asset_entry_digest,
        binding_digest,
    } = &assurance.predicate;
    let subject = legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject {
        source_digest: draft.source_digest.clone(),
        assurance_manifest_digest: source.digest.clone(),
        spec_manifest_digest: draft
            .spec_obligations
            .as_ref()
            .ok_or_else(|| blocked("Spec manifest unavailable"))?
            .digest
            .clone(),
        source_plan_path: String::new(),
        source_plan_sha256: String::new(),
        source_method_key: original.key.clone(),
        source_method_sha256: String::new(),
        criterion_id: entry.criterion_id.clone(),
        method_id: method.id.clone(),
        validator_id: validator_id.clone(),
        asset_entry_id: asset_entry_id.clone(),
        asset_entry_digest: asset_entry_digest.clone(),
    };
    let (tasks, raw) = source_method(
        original
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Assurance payload unavailable"))?,
        &subject,
    )?;
    if method.kind != AcceptanceMethodKind::Assurance
        || method.mapping.is_some()
        || method.task_ids != tasks
        || raw["expectedObservation"] != assurance.expected_observation
        || assurance.phase != WorkflowBoardAcceptancePhase::PreDelivery
        || assurance.boundary != WorkflowBoardAcceptanceBoundary::Real
        || binding_digest.is_empty()
    {
        return Err(blocked("Native Assurance source method differs"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn assurance_source_preserves_sole_choice_and_exact_scope() -> Result<()> {
        let subject =
            legion_contracts::workflow_board::WorkflowBoardComponentAssuranceSourceSubject {
                source_digest: String::new(),
                assurance_manifest_digest: String::new(),
                spec_manifest_digest: String::new(),
                source_plan_path: String::new(),
                source_plan_sha256: String::new(),
                source_method_key: String::new(),
                source_method_sha256: String::new(),
                criterion_id: "AC".into(),
                method_id: "price".into(),
                validator_id: "native-price".into(),
                asset_entry_id: String::new(),
                asset_entry_digest: String::new(),
            };
        let original = json!({"criterionId":"AC","taskIds":["task"],"methods":[{"id":"price","kind":"assurance","validatorId":"native-price","expectedObservation":"original observation"}]});
        let (tasks, method) = source_method(&original, &subject)?;
        assert_eq!(tasks, ["task"]);
        assert_eq!(method["expectedObservation"], "original observation");
        let mut sole = original.clone();
        sole["methodSelection"] = json!("sole_method");
        assert!(source_method(&sole, &subject).is_ok());
        sole["methodSelection"] = json!("explicit_method");
        assert!(source_method(&sole, &subject).is_ok());
        let mut alternatives = original.clone();
        alternatives["methodSelection"] = json!("explicit_method");
        alternatives["methods"] = json!([
            {"id":"check","kind":"task_check","taskId":"task","command":"git diff --exit-code","expectedObservation":"Input preserved"},
            original["methods"][0]
        ]);
        assert_eq!(
            source_method(&alternatives, &subject)?.1,
            &original["methods"][0]
        );
        alternatives["methodSelection"] = json!("sole_method");
        assert!(source_method(&alternatives, &subject).is_err());
        for change in [
            "wrong-kind",
            "foreign-validator",
            "duplicate-task",
            "unknown",
            "conditional",
            "alternative",
        ] {
            let mut changed = original.clone();
            match change {
                "wrong-kind" => changed["methods"][0]["kind"] = json!("external"),
                "foreign-validator" => changed["methods"][0]["validatorId"] = json!("foreign"),
                "duplicate-task" => changed["taskIds"] = json!(["task", "task"]),
                "unknown" => changed["pass"] = json!(true),
                "conditional" => changed["notApplicableWhen"] = json!("locally ignored"),
                "alternative" => {
                    changed["methods"] = json!([original["methods"][0], original["methods"][0]]);
                }
                _ => return Err(blocked("Unknown fixture mutation")),
            }
            assert!(source_method(&changed, &subject).is_err(), "{change}");
        }
        Ok(())
    }
}
