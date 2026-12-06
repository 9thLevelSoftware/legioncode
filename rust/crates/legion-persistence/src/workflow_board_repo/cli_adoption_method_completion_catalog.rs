use super::{Draft, Manifest, Plan, Result, blocked, hash};
use legion_contracts::workflow_board::{
    AcceptanceMethodKind, WorkflowBoardAcceptanceBoundary as Boundary,
    WorkflowBoardAcceptancePhase as Phase, WorkflowBoardCliHistoricalMethodChoices as History,
    WorkflowBoardCliMethodHistoryState as State, WorkflowBoardCliPlanSourceObligationKind as Kind,
    WorkflowBoardEvidenceMethod, WorkflowBoardExpectedObservation,
};
use serde_json::{Value, json};
fn keys(value: &Value, allowed: &[&str]) -> Result<()> {
    if value
        .as_object()
        .is_none_or(|o| o.keys().any(|k| !allowed.contains(&k.as_str())))
    {
        return Err(blocked(
            "Unsupported source method fields require a separate mapping",
        ));
    }
    Ok(())
}
pub(super) fn history<'a>(draft: &'a Draft, manifest: &Manifest) -> Result<&'a History> {
    let history = draft
        .historical_method_choices
        .as_ref()
        .ok_or_else(|| blocked("Original historical method choice capture is unavailable"))?;
    let mut unsigned = history.clone();
    unsigned.digest.clear();
    if history.digest != hash(&unsigned)?
        || history.source_digest != draft.source_digest
        || history.spec_id != manifest.spec_id
        || serde_json::to_vec(history)
            .map_err(|_| blocked("Historical methods cannot be encoded"))?
            .len()
            > 128 * 1024
    {
        return Err(blocked(
            "Historical method choices are malformed or foreign",
        ));
    }
    match history.state {
        State::Absent => {
            if history.receipt.is_some() || history.source_file_digest.is_some() {
                return Err(blocked("Historical absence capture is contradictory"));
            }
        }
        State::Captured => validate_captured_history(history, manifest)?,
        State::Unavailable => {
            return Err(blocked(
                "Historical method source exceeded its capture bound",
            ));
        }
    }
    Ok(history)
}
pub(super) fn bindings(draft: &Draft, manifest: &Manifest, plan: &Plan) -> Result<Vec<Value>> {
    history(draft, manifest)?;
    let source: Vec<_> = manifest
        .obligations
        .iter()
        .filter(|r| r.kind == Kind::AcceptanceMethod && r.key.starts_with("acceptanceMappings/"))
        .collect();
    let catalog = plan
        .acceptance_method_catalog
        .as_ref()
        .ok_or_else(|| blocked("Source methods require an authored native catalog"))?;
    if source.is_empty() || source.len() != catalog.len() || !plan.ac_mappings.is_empty() {
        return Err(blocked(
            "Complete manual/external catalog coverage without legacy or Check substitutes is required",
        ));
    }
    validate_task_checks(plan)?;
    let mut bindings = vec![];
    let mut criteria = std::collections::BTreeSet::new();
    for (criterion_order, (row, entry)) in source.iter().zip(catalog).enumerate() {
        let mapping = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Source method mapping unavailable"))?;
        keys(
            mapping,
            &[
                "criterionId",
                "taskIds",
                "methods",
                "methodSelection",
                "notApplicableWhen",
            ],
        )?;
        if !criteria.insert(&entry.criterion_id) {
            return Err(blocked(
                "Duplicate source criterion catalogs are unsupported",
            ));
        }
        let mut method_ids = std::collections::BTreeSet::new();
        let methods = mapping["methods"]
            .as_array()
            .ok_or_else(|| blocked("Source options unavailable"))?;
        if mapping["criterionId"] != entry.criterion_id
            || methods.len() != entry.methods.len()
            || methods.is_empty()
            || methods.len() > 8
            || super::source_selection(mapping, methods.len()).is_err()
        {
            return Err(blocked(
                "Source option order, identity or selection policy differs",
            ));
        }
        for (method_order, (source, method)) in methods.iter().zip(&entry.methods).enumerate() {
            if !method_ids.insert(&method.id) {
                return Err(blocked(
                    "Source method identities must be unique within the criterion",
                ));
            }
            validate_option(mapping, source, method, plan)?;
            bindings.push(json!({"criterionId":entry.criterion_id,"criterionOrder":criterion_order,"mappingKey":row.key,"mappingDigest":row.digest,"methodId":method.id,"methodOrder":method_order,"sourceMethodDigest":hash(source)?,"nativeMethodDigest":hash(method)?,"sourceSelectionPolicy":mapping["methodSelection"],"verdict":"nativeCompletionConfirmed"}));
        }
    }
    if bindings.len() > 128 {
        return Err(blocked("Method completion permits at most128 options"));
    }
    Ok(bindings)
}
pub(super) fn validate_option(
    mapping: &Value,
    source: &Value,
    method: &legion_contracts::workflow_board::AcceptanceMethodOption,
    plan: &Plan,
) -> Result<()> {
    keys(source, &["id", "kind", "procedure", "expectedObservation"])?;
    let (kind, evidence) = match source["kind"].as_str() {
        Some("manual") => (
            AcceptanceMethodKind::Manual,
            WorkflowBoardEvidenceMethod::Manual,
        ),
        Some("external") => (
            AcceptanceMethodKind::External,
            WorkflowBoardEvidenceMethod::External,
        ),
        _ => {
            return Err(blocked(
                "Only source manual/external options have a covered native completion route",
            ));
        }
    };
    let operational = method.operational_mapping().map_err(blocked)?;
    let procedure = operational
        .acceptance_procedure
        .as_ref()
        .ok_or_else(|| blocked("Native acceptance procedure unavailable"))?;
    legion_contracts::workflow_board::validate_acceptance_procedure(procedure)
        .map_err(|e| blocked(&e))?;
    let ids = &method.task_ids;
    if source["id"] != method.id
        || method.id.is_empty()
        || method.id.trim() != method.id
        || method.id.len() > 256
        || method.kind != kind
        || operational.method != evidence
        || operational.criterion_id != mapping["criterionId"].as_str().unwrap_or("")
        || mapping["taskIds"] != json!(ids)
        || ids.is_empty()
        || ids.len() > 100
        || ids.iter().collect::<std::collections::BTreeSet<_>>().len() != ids.len()
        || ids
            .iter()
            .any(|id| !plan.tasks.iter().any(|t| t.task_id == *id))
    {
        return Err(blocked(
            "Native method identity, kind or responsible task scope differs",
        ));
    }
    if procedure.id != method.id
        || source["procedure"] != procedure.procedure
        || procedure.expected_observation
            != (WorkflowBoardExpectedObservation::Observation {
                text: source["expectedObservation"]
                    .as_str()
                    .ok_or_else(|| blocked("Source expected result unavailable"))?
                    .into(),
            })
        || procedure
            .applicability_condition
            .as_ref()
            .map_or(Value::Null, |s| json!(s))
            != mapping
                .get("notApplicableWhen")
                .cloned()
                .unwrap_or(Value::Null)
    {
        return Err(blocked(
            "Source procedure, expected result or applicability changed",
        ));
    }
    if procedure.phase != Phase::PreDelivery
        || procedure.boundary != Boundary::Real
        || procedure.observation_window.is_some()
        || operational.procedure.is_some()
        || operational.external_ref.is_some()
        || operational.command.is_some()
        || operational.check_ids.is_some()
        || operational.limitations.is_some()
        || (kind == AcceptanceMethodKind::Manual && operational.external_source.is_some())
    {
        return Err(blocked(
            "Only explicitly authored real pre-delivery human procedures without imported evidence are supported",
        ));
    }
    Ok(())
}

pub(in crate::workflow_board_repo) fn validate_task_checks(plan: &Plan) -> Result<()> {
    let commands: Vec<_> = plan
        .tasks
        .iter()
        .flat_map(|t| t.verification_commands.iter().flatten())
        .collect();
    let mut ids = std::collections::BTreeSet::new();
    for check in &plan.checks {
        let owners: Vec<_> = plan
            .tasks
            .iter()
            .filter(|task| {
                task.verification_commands
                    .as_ref()
                    .is_some_and(|cmds| cmds.contains(&check.argv))
            })
            .collect();
        if owners.len() != 1 || check.owner_task_id.as_deref() != Some(owners[0].task_id.as_str()) {
            return Err(blocked(
                "Independent task Check requires its exact unique source task owner",
            ));
        }
        if !ids.insert(&check.id)
            || check.criterion_id.is_some()
            || check.description.as_deref() != Some("exit code 0")
            || !commands.iter().any(|argv| **argv == check.argv)
        {
            return Err(blocked(
                "Independent task Checks must match source commands without substituting acceptance evidence",
            ));
        }
    }
    if commands
        .iter()
        .any(|argv| plan.checks.iter().filter(|c| c.argv == **argv).count() != 1)
    {
        return Err(blocked("Exact task command Check coverage is required"));
    }
    Ok(())
}

fn validate_captured_history(history: &History, manifest: &Manifest) -> Result<()> {
    let receipt = history
        .receipt
        .as_ref()
        .ok_or_else(|| blocked("Historical acceptance source is unavailable"))?;
    let header = receipt
        .receipt
        .as_ref()
        .ok_or_else(|| blocked("Historical acceptance source is unstructured"))?;
    if receipt.truncated
        || header.spec_id != manifest.spec_id
        || header.schema_version != "legion-cli-acceptance-receipt/v1"
        || receipt.source_path != history.source_path
        || Some(&receipt.source_digest) != history.source_file_digest.as_ref()
        || receipt.source_document["entries"].as_array().map(Vec::len)
            != Some(receipt.entries.len())
    {
        return Err(blocked(
            "Historical method choices are incomplete or foreign",
        ));
    }
    let mut criteria = std::collections::BTreeSet::new();
    for (index, entry) in receipt.entries.iter().enumerate() {
        let raw = &receipt.source_document["entries"][index];
        if !criteria.insert(&entry.criterion_id)
            || raw["id"] != entry.criterion_id
            || raw["status"] != json!(entry.source_status)
            || raw.get("methodId").cloned().unwrap_or(Value::Null) != json!(entry.method_id)
            || raw.get("evidenceRef").cloned().unwrap_or(Value::Null) != json!(entry.evidence_ref)
            || raw.get("evidenceDigest").cloned().unwrap_or(Value::Null)
                != json!(entry.evidence_digest)
            || raw.get("note").cloned().unwrap_or(Value::Null) != json!(entry.note)
        {
            return Err(blocked(
                "Historical choice projection differs from exact original entries",
            ));
        }
        if !manifest
            .obligations
            .iter()
            .filter_map(|r| r.payload.as_ref())
            .any(|m| m["criterionId"] == entry.criterion_id)
        {
            return Err(blocked(
                "Historical criterion is outside selected source scope",
            ));
        }

        if let Some(method) = &entry.method_id {
            let found = manifest
                .obligations
                .iter()
                .filter(|r| {
                    r.kind == Kind::AcceptanceMethod && r.key.starts_with("acceptanceMappings/")
                })
                .filter_map(|r| r.payload.as_ref())
                .any(|m| {
                    m["criterionId"] == entry.criterion_id
                        && m["methods"]
                            .as_array()
                            .is_some_and(|ms| ms.iter().any(|v| v["id"] == *method))
                });
            if !found {
                return Err(blocked(
                    "Historical method choice is outside exact source options",
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn source_draft(
    draft: &Draft,
    manifest: &Manifest,
    plan: &Plan,
) -> Result<legion_contracts::workflow_board::WorkflowBoardCliMethodCatalogDraft> {
    use legion_contracts::workflow_board::{
        WorkflowBoardCliImportMethodSelection as Selection,
        WorkflowBoardCliMethodCatalogCriterionDraft as Criterion,
        WorkflowBoardCliMethodCatalogDraft as Output, WorkflowBoardCliNativeMethodField as Field,
    };
    let history = history(draft, manifest)?;
    let mut criteria = vec![];
    let mut ids = std::collections::BTreeSet::new();
    let mut count = 0;
    for row in manifest
        .obligations
        .iter()
        .filter(|r| r.kind == Kind::AcceptanceMethod && r.key.starts_with("acceptanceMappings/"))
    {
        let source = row
            .payload
            .as_ref()
            .ok_or_else(|| blocked("Source method options unavailable"))?;
        keys(
            source,
            &[
                "criterionId",
                "taskIds",
                "methods",
                "methodSelection",
                "notApplicableWhen",
            ],
        )?;
        let id = source["criterionId"]
            .as_str()
            .filter(|s| !s.is_empty() && s.trim() == *s && s.len() <= 256)
            .ok_or_else(|| blocked("Exact source criterion unavailable"))?;
        let task_ids: Vec<String> = serde_json::from_value(source["taskIds"].clone())
            .map_err(|_| blocked("Exact responsible tasks unavailable"))?;
        if !ids.insert(id)
            || task_ids.is_empty()
            || task_ids.len() > 100
            || task_ids
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != task_ids.len()
            || task_ids
                .iter()
                .any(|id| !plan.tasks.iter().any(|t| t.task_id == *id))
        {
            return Err(blocked(
                "Source method responsible scope is foreign or ambiguous",
            ));
        }
        let values = source["methods"]
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= 8)
            .ok_or_else(|| blocked("Complete ordered source options unavailable"))?;
        let selection: Selection =
            serde_json::from_value(json!(super::source_selection(source, values.len())?))
                .map_err(|_| blocked("Source selection unavailable"))?;
        if selection == Selection::SoleMethod && values.len() != 1 {
            return Err(blocked("Source sole method policy is contradictory"));
        }
        let methods = source_methods(values)?;
        count += methods.len();
        let condition = source_applicability(source)?;
        criteria.push(Criterion {
            criterion_id: id.into(),
            task_ids,
            not_applicable_when: condition,
            method_selection: selection,
            source_key: row.key.clone(),
            source_digest: row.digest.clone(),
            methods,
        });
    }
    if criteria.is_empty() || criteria.len() > 100 || count > 128 {
        return Err(blocked(
            "Complete source method catalog exceeds supported bounds",
        ));
    }
    let result = Output {
        source_digest: draft.source_digest.clone(),
        manifest_digest: manifest.digest.clone(),
        historical_digest: history.digest.clone(),
        required_local_fields: vec![Field::Phase, Field::Boundary, Field::Fixtures, Field::Route],
        criteria,
    };
    if serde_json::to_vec(&result)
        .map_err(|_| blocked("Source catalog cannot be encoded"))?
        .len()
        > 256 * 1024
    {
        return Err(blocked("Source catalog draft exceeds256KiB"));
    }
    Ok(result)
}
fn text(value: &Value, key: &str, limit: usize) -> Result<String> {
    value[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= limit)
        .map(str::to_owned)
        .ok_or_else(|| blocked("Exact source method text unavailable"))
}

fn source_methods(
    values: &[Value],
) -> Result<Vec<legion_contracts::workflow_board::WorkflowBoardCliHumanMethodDraft>> {
    use legion_contracts::workflow_board::{
        WorkflowBoardCliHumanMethodDraft as Method, WorkflowBoardCliHumanMethodKind as HumanKind,
    };
    let mut methods = vec![];
    let mut method_ids = std::collections::BTreeSet::new();
    for value in values {
        keys(value, &["id", "kind", "procedure", "expectedObservation"])?;
        let method: Method = Method {
            id: text(value, "id", 256)?,
            kind: match value["kind"].as_str() {
                Some("manual") => HumanKind::Manual,
                Some("external") => HumanKind::External,
                _ => return Err(blocked("Source method has no covered explicit human route")),
            },
            procedure: text(value, "procedure", 8192)?,
            expected_observation: text(value, "expectedObservation", 8192)?,
            source_digest: hash(value)?,
        };
        if method.id.trim() != method.id || !method_ids.insert(method.id.clone()) {
            return Err(blocked("Source method IDs must be exact and distinct"));
        }
        methods.push(method);
    }
    Ok(methods)
}

fn source_applicability(source: &Value) -> Result<Option<String>> {
    source
        .get("notApplicableWhen")
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= 8192)
                .map(str::to_owned)
                .ok_or_else(|| blocked("Source applicability unavailable"))
        })
        .transpose()
}
