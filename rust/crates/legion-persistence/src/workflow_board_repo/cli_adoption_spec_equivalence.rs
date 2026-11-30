use super::{Result, blocked};
use crate::workflow_board_repo::types::CardRow;
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion as Criterion, WorkflowBoardCliAdoptionDraft as Draft,
    WorkflowBoardCliSourceObligation as Row, WorkflowBoardCliSourceObligationKind as Kind,
    WorkflowBoardCliSpecObligations as Manifest,
    WorkflowBoardPreparationApplicability as Applicability,
    WorkflowBoardPreparationArtifact as Artifact, WorkflowBoardPreparationObligations as Model,
    WorkflowBoardPreparationStage as Stage,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
fn keys(value: &Value, allowed: &[&str]) -> Result<()> {
    let Some(object) = value.as_object() else {
        return Err(blocked(
            "Unsupported source fields cannot be declared equivalent",
        ));
    };
    let unsupported: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !allowed.contains(key))
        .take(8)
        .collect();
    if !unsupported.is_empty() {
        return Err(blocked(&format!(
            "Unsupported source fields cannot be declared equivalent: {}",
            unsupported.join(", ")
        )));
    }
    Ok(())
}
fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone())
        .map_err(|_| blocked("Source obligation cannot map to the native model"))
}
fn payload(row: &Row) -> Result<&Value> {
    row.payload
        .as_ref()
        .ok_or_else(|| blocked("Source obligation is unavailable"))
}
fn kind_rows(manifest: &Manifest, kind: Kind) -> impl Iterator<Item = &Row> {
    manifest.obligations.iter().filter(move |r| r.kind == kind)
}

pub(super) fn validate(
    conn: &rusqlite::Connection,
    card: &CardRow,
    draft: &Draft,
    manifest: &Manifest,
) -> Result<()> {
    super::super::cli_adoption_decision_mapping::require_current(conn, &card.card_id, manifest)?;
    super::super::cli_adoption_comparison_mapping::require_current(conn, &card.card_id)?;
    let spec: Value = serde_json::from_str(&card.spec_json)
        .map_err(|_| blocked("Current native Spec is malformed"))?;
    let origin_title = super::super::cli_source_revision::original_title_for_current(conn, card)?;
    validate_proposal(
        origin_title.as_deref().unwrap_or(&card.title),
        &card.brief,
        &spec,
        draft,
        manifest,
    )
}

pub(super) fn validate_proposal(
    title: &str,
    brief: &str,
    spec: &Value,
    draft: &Draft,
    manifest: &Manifest,
) -> Result<()> {
    let model: Model = decode(
        spec.get("preparationObligations")
            .ok_or_else(|| blocked("Authored native preparation is required"))?,
    )?;
    validate_knowledge(&model, manifest)?;
    validate_lineage(draft, manifest)?;
    super::super::cli_adoption_decision_mapping::validate_pending_source_ids(
        draft,
        &model.unresolved_decision_ids,
    )?;
    let criteria: Vec<Criterion> = decode(
        spec.get("acceptanceCriteria")
            .ok_or_else(|| blocked("Authored criteria are required"))?,
    )?;
    if model.stage_decisions.len() != 8
        || kind_rows(manifest, Kind::Assessment).count() != 1
        || kind_rows(manifest, Kind::Applicability).count() != 8
        || kind_rows(manifest, Kind::Artifact).count() != model.spec_artifacts.len()
        || kind_rows(manifest, Kind::Criterion).count() != criteria.len()
        || criteria.is_empty()
        || kind_rows(manifest, Kind::DecisionReference).count() != 1
    {
        return Err(blocked(
            "Spec source coverage is incomplete or contains unresolved obligations",
        ));
    }
    let mut stages = BTreeSet::new();
    let mut artifacts = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for row in &manifest.obligations {
        let value = payload(row)?;
        match row.kind {
            Kind::Assessment => assessment(value, draft, &model, manifest)?,
            Kind::AssessmentLineage | Kind::Decision => {}
            Kind::Applicability => {
                let stage = applicability(value, &model)?;
                if !stages.insert(stage) {
                    return Err(blocked("Duplicate applicability obligation"));
                }
            }
            Kind::Artifact => {
                let artifact = artifact(value, &model)?;
                if !artifacts.insert(artifact.id.clone()) {
                    return Err(blocked("Duplicate artifact obligation"));
                }
            }
            Kind::Criterion => {
                let id = criterion(value, &criteria)?;
                if !ids.insert(id) {
                    return Err(blocked("Duplicate criterion obligation"));
                }
            }
            Kind::KnowledgeInput => input(row, value, manifest, &model)?,
            Kind::DecisionReference => references(value, manifest)?,
            Kind::SourceExtension if row.key == "selectedSpec/decisions" => {
                if !super::super::cli_adoption_decision_mapping::selected_payload_matches(
                    value, manifest,
                ) {
                    return Err(blocked(
                        "Selected Spec decision payload differs from exact source obligations",
                    ));
                }
            }
            Kind::SourceExtension => extension(row, value, title, brief, draft, spec)?,
            Kind::DecisionUnknown => {
                return Err(blocked(
                    "Source decision semantics require a separate exact native mapping",
                ));
            }
        }
    }
    if !Stage::ALL.iter().all(|s| stages.contains(s))
        || model.spec_artifacts.iter().any(|a| !a.stage.is_spec())
    {
        return Err(blocked("Foreign or missing Spec preparation scope"));
    }
    require_selected_fields(manifest)?;
    let input_count = manifest
        .obligations
        .iter()
        .filter(|r| r.kind == Kind::KnowledgeInput && r.key.starts_with("specArtifacts/"))
        .count();
    if input_count
        != model
            .spec_artifacts
            .iter()
            .map(|a| a.inputs.len())
            .sum::<usize>()
    {
        return Err(blocked("Source input coverage is incomplete"));
    }
    Ok(())
}

fn validate_knowledge(model: &Model, manifest: &Manifest) -> Result<()> {
    if model.knowledge_sources.iter().any(|source| {
        !legion_contracts::workflow_board::is_valid_preparation_knowledge_path(&source.path)
    }) {
        return Err(blocked(
            "Preparation knowledge violates the source read policy",
        ));
    }
    let knowledge = manifest
        .obligations
        .iter()
        .find(|row| row.kind == Kind::KnowledgeInput && row.key == "knowledge")
        .map(payload)
        .transpose()?
        .cloned()
        .unwrap_or_else(|| json!([]));
    if json!(model.knowledge_sources.iter().map(|source|json!({"path":source.path,"digest":source.digest.strip_prefix("sha256:").unwrap_or("")})).collect::<Vec<_>>()) != knowledge {
        return Err(blocked("Native knowledge sources differ from exact preparation declarations"));
    }
    Ok(())
}

fn validate_lineage(draft: &Draft, manifest: &Manifest) -> Result<()> {
    use legion_contracts::workflow_board::WorkflowBoardCliSpecLineage;

    let mut rows = kind_rows(manifest, Kind::AssessmentLineage);
    let Some(predecessor) = draft.preparation_source.predecessor_spec_id.as_deref() else {
        return if rows.next().is_none() {
            Ok(())
        } else {
            Err(blocked("Spec lineage has no selected predecessor"))
        };
    };
    let row = rows
        .next()
        .ok_or_else(|| blocked("Exact predecessor Spec lineage is unavailable"))?;
    let lineage: WorkflowBoardCliSpecLineage = decode(payload(row)?)?;
    if let Some(reason) = lineage.blocker {
        return Err(blocked(&reason));
    }
    let first = lineage
        .specs
        .first()
        .ok_or_else(|| blocked("Selected Spec lineage is unavailable"))?;
    if rows.next().is_some()
        || !(2..=16).contains(&lineage.specs.len())
        || first.spec_id != draft.preparation_source.spec_id
        || Some(&first.spec) != manifest.selected_spec.as_ref()
        || first.predecessor_spec_id.as_deref() != Some(predecessor)
        || first.original_input_fingerprint.as_deref()
            != Some(draft.preparation_source.input_fingerprint.as_str())
        || first.preparation.as_ref().is_none_or(|source| {
            source.path != draft.preparation_source.path
                || source.digest != draft.preparation_source.digest
        })
    {
        return Err(blocked(
            "Spec lineage does not bind the selected source and predecessor",
        ));
    }
    let mut seen = BTreeSet::new();
    for (index, node) in lineage.specs.iter().enumerate() {
        let next = lineage
            .specs
            .get(index + 1)
            .map(|next| next.spec_id.as_str());
        if !seen.insert(&node.spec_id)
            || node.predecessor_spec_id.as_deref() != next
            || !row.source_refs.contains(&node.spec)
            || node
                .preparation
                .as_ref()
                .is_some_and(|source| !row.source_refs.contains(source))
            || node.preparation.is_some() != node.original_input_fingerprint.is_some()
            || (next.is_some() && node.preparation.is_none())
        {
            return Err(blocked(
                "Spec lineage is missing, cyclic or not bound to exact source bytes",
            ));
        }
    }
    Ok(())
}
fn require_selected_fields(manifest: &Manifest) -> Result<()> {
    for required in [
        "schemaVersion",
        "id",
        "workflowPolicyVersion",
        "decisions",
        "title",
        "problem",
    ] {
        if !manifest
            .obligations
            .iter()
            .any(|r| r.key == format!("selectedSpec/{required}"))
        {
            return Err(blocked("Exact selected Spec source fields are unavailable"));
        }
    }
    Ok(())
}
fn assessment(value: &Value, draft: &Draft, model: &Model, manifest: &Manifest) -> Result<()> {
    keys(
        value,
        &[
            "schemaVersion",
            "policyVersion",
            "specId",
            "inputFingerprint",
            "predecessorSpecId",
            "stageDecisions",
            "unresolvedDecisions",
        ],
    )?;
    if value["schemaVersion"] != "legion-cli-workflow-assessment/v1"
        || value["policyVersion"] != 2
        || value["specId"] != draft.preparation_source.spec_id
        || value["inputFingerprint"] != draft.preparation_source.input_fingerprint
        || value.get("predecessorSpecId").filter(|v| !v.is_null())
            != draft
                .preparation_source
                .predecessor_spec_id
                .as_ref()
                .map(|s| Value::String(s.clone()))
                .as_ref()
        || value["unresolvedDecisions"] != json!(model.unresolved_decision_ids)
    {
        return Err(blocked("Source assessment is incompatible or unresolved"));
    }
    let inputs = model
        .spec_artifacts
        .iter()
        .flat_map(|artifact| artifact.inputs.iter())
        .map(|input| {
            let digest = input.digest.as_str();
            (
                input.path.as_str(),
                digest.strip_prefix("sha256:").unwrap_or(digest),
            )
        });
    match legion_contracts::workflow_board::preparation_input_fingerprint(inputs) {
        Ok(expected) if expected == draft.preparation_source.input_fingerprint => {}
        Ok(_) => {
            return Err(blocked(
                "Preparation input fingerprint does not match its captured inputs",
            ));
        }
        Err(error) => return Err(blocked(&error.to_string())),
    }
    let decisions = value["stageDecisions"]
        .as_array()
        .ok_or_else(|| blocked("Source applicability is unavailable"))?;
    if decisions.len() != 8 {
        return Err(blocked(
            "All eight source applicability decisions are required",
        ));
    }
    for decision in decisions {
        applicability(decision, model)?;
        if kind_rows(manifest, Kind::Applicability)
            .filter(|r| r.payload.as_ref() == Some(decision))
            .count()
            != 1
        {
            return Err(blocked("Assessment/applicability source identity differs"));
        }
    }
    Ok(())
}
fn applicability(value: &Value, model: &Model) -> Result<Stage> {
    keys(value, &["stage", "decision", "rationale", "evidenceRefs"])?;
    let stage: Stage = decode(&value["stage"])?;
    let decision = match value["decision"].as_str() {
        Some("required") => Applicability::Required,
        Some("not_applicable") => Applicability::NotApplicable,
        _ => return Err(blocked("Unsupported source applicability verdict")),
    };
    if model
        .stage_decisions
        .iter()
        .filter(|d| {
            d.stage == stage
                && d.decision == decision
                && value["rationale"] == d.rationale
                && value["evidenceRefs"] == json!(d.evidence_refs)
        })
        .count()
        != 1
    {
        return Err(blocked(
            "Native applicability/rationale/evidence differs from the exact source",
        ));
    }
    Ok(stage)
}
fn artifact<'a>(value: &Value, model: &'a Model) -> Result<&'a Artifact> {
    keys(value, &["source", "nativeProposal"])?;
    let source = &value["source"];
    keys(source, &["stage", "path", "digest", "inputs", "fields"])?;
    let proposed: Artifact = decode(&value["nativeProposal"])?;
    let current = model
        .spec_artifacts
        .iter()
        .find(|a| a.id == proposed.id)
        .ok_or_else(|| blocked("Native artifact subject is foreign or missing"))?;
    if current != &proposed
        || current.version != 1
        || !current.stage.is_spec()
        || source["path"] != current.path
        || source["stage"]
            != serde_json::to_value(current.stage)
                .map_err(|_| blocked("Artifact stage cannot be encoded"))?
        || source["digest"].as_str().map(|d| format!("sha256:{d}")) != Some(current.digest.clone())
        || source["fields"] != json!(current.fields)
    {
        return Err(blocked(
            "Native artifact identity/version/content differs from the source proposal",
        ));
    }
    let inputs = source["inputs"]
        .as_array()
        .ok_or_else(|| blocked("Source artifact inputs are malformed"))?;
    if inputs.len() != current.inputs.len() {
        return Err(blocked("Native artifact inputs differ"));
    }
    for (source, input) in inputs.iter().zip(&current.inputs) {
        input_equivalent(source, input, model)?;
    }
    Ok(current)
}
fn input_equivalent(
    source: &Value,
    input: &legion_contracts::workflow_board::WorkflowBoardPreparationInput,
    model: &Model,
) -> Result<()> {
    keys(source, &["path", "digest"])?;
    if source["path"] != input.path
        || source["digest"].as_str().map(|d| format!("sha256:{d}")) != Some(input.digest.clone())
    {
        return Err(blocked("Source input path or digest differs"));
    }
    let Some(producer) = input.producer.as_ref() else {
        return if model
            .knowledge_sources
            .iter()
            .any(|source| source.path == input.path && source.digest == input.digest)
            && !model
                .spec_artifacts
                .iter()
                .any(|artifact| artifact.path.eq_ignore_ascii_case(&input.path))
        {
            Ok(())
        } else {
            Err(blocked(
                "Source input has no exact governed producer or declared knowledge source",
            ))
        };
    };
    if model
        .spec_artifacts
        .iter()
        .filter(|a| {
            a.id == producer.artifact_id
                && a.version == producer.version
                && a.path == input.path
                && a.digest == input.digest
        })
        .count()
        != 1
    {
        return Err(blocked(
            "Source input is foreign or not governed by its exact native producer",
        ));
    }
    Ok(())
}
fn criterion(value: &Value, criteria: &[Criterion]) -> Result<String> {
    keys(
        value,
        &["id", "statement", "notApplicableWhen", "kind", "priority"],
    )?;
    let id = value["id"]
        .as_str()
        .ok_or_else(|| blocked("Source criterion ID is unavailable"))?;
    let current = criteria
        .iter()
        .find(|c| c.id == id)
        .ok_or_else(|| blocked("Source criterion is foreign"))?;
    let condition = value.get("notApplicableWhen").filter(|v| !v.is_null());
    let exact = |field: &str, native: Option<Value>| {
        value.get(field).filter(|v| !v.is_null()) == native.as_ref()
    };
    if value["statement"] != current.text
        || condition
            != current
                .not_applicable_when
                .as_ref()
                .map(|s| Value::String(s.clone()))
                .as_ref()
        || !exact("kind", current.kind.map(|kind| json!(kind)))
        || !exact("priority", current.priority.map(|priority| json!(priority)))
    {
        return Err(blocked(
            "Criterion content, kind, priority or applicability differs",
        ));
    }
    Ok(id.into())
}
fn input(row: &Row, value: &Value, manifest: &Manifest, model: &Model) -> Result<()> {
    if row.key == "knowledge" {
        return Ok(());
    }
    let parts: Vec<_> = row.key.split('/').collect();
    if parts.len() != 4 || parts[0] != "specArtifacts" || parts[2] != "inputs" {
        return Err(blocked(
            "Knowledge/trust semantics have no native equivalent in this slice",
        ));
    }
    let index = parts[3]
        .parse::<usize>()
        .map_err(|_| blocked("Source input key is malformed"))?;
    let prefix = format!("specArtifacts/{}:", parts[1]);
    let owner = kind_rows(manifest, Kind::Artifact)
        .find(|r| r.key.starts_with(&prefix))
        .ok_or_else(|| blocked("Source input owner is unavailable"))?;
    let current = artifact(payload(owner)?, model)?;
    let input = current
        .inputs
        .get(index)
        .ok_or_else(|| blocked("Source input is foreign"))?;
    input_equivalent(value, input, model)
}
fn references(value: &Value, manifest: &Manifest) -> Result<()> {
    keys(
        value,
        &["unresolvedBlockingIds", "diagnostics", "structurallyValid"],
    )?;
    super::super::cli_adoption_decision_mapping::validate_references(value, manifest)
}
fn extension(
    row: &Row,
    value: &Value,
    title: &str,
    brief: &str,
    draft: &Draft,
    spec: &Value,
) -> Result<()> {
    if row.key == "preparation/comparisons" {
        super::super::cli_adoption_comparison_mapping::assess_source(draft)?;
        return Ok(());
    }
    if super::plan_deferral::validate(draft, row)?.is_some() {
        return Ok(());
    }
    let equivalent = match row.key.as_str() {
        "selectedSpec/schemaVersion" => value == "legion-cli-spec/v1",
        "selectedSpec/id" => value == &draft.preparation_source.spec_id,
        "selectedSpec/workflowPolicyVersion" => value == 2,
        "selectedSpec/decisions" => value == &json!([]),
        "selectedSpec/title" => value == title,
        "selectedSpec/problem" => value == brief,
        "selectedSpec/mustNotChange" => {
            value == &spec["constraints"]
                || (value == &json!([])
                    && spec["constraints"]
                        == json!([legion_contracts::workflow_board::CLI_IMPORT_DEFAULT_CONSTRAINT]))
        }
        // Carried verbatim in the immutable source manifest and shown as imported source context.
        "selectedSpec/status"
        | "selectedSpec/mustBeTrue"
        | "selectedSpec/outOfScope"
        | "selectedSpec/personas"
        | "selectedSpec/happyPath"
        | "selectedSpec/failureCases"
        | "selectedSpec/stories"
        | "selectedSpec/wireframesIndex"
        | "selectedSpec/frozenAt"
        | "selectedSpec/frozenBy" => row.payload.is_some(),
        _ => false,
    };
    if !equivalent {
        return Err(blocked(&format!(
            "Source extension {} has no exact supported native equivalent",
            row.key
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_criterion_equivalence_refuses_extra_semantics_and_changed_applicability() -> Result<()>
    {
        let criteria = vec![Criterion {
            kind: None,
            priority: None,
            id: "AC-1".into(),
            text: "Persists".into(),
            not_applicable_when: Some("Feature disabled".into()),
        }];
        let exact =
            json!({"id":"AC-1","statement":"Persists","notApplicableWhen":"Feature disabled"});
        assert_eq!(criterion(&exact, &criteria)?, "AC-1");
        for key in ["kind", "priority", "unsupported"] {
            let mut extra = exact.clone();
            extra[key] = json!("source meaning");
            assert!(criterion(&extra, &criteria).is_err());
        }
        let mut changed = exact.clone();
        changed["notApplicableWhen"] = json!("Always");
        assert!(criterion(&changed, &criteria).is_err());
        changed = exact.clone();
        changed["statement"] = json!("Changed");
        assert!(criterion(&changed, &criteria).is_err());
        changed = exact.clone();
        changed["id"] = json!("foreign");
        assert!(criterion(&changed, &criteria).is_err());
        let typed = vec![Criterion {
            kind: Some(
                legion_contracts::workflow_board::WorkflowBoardAcceptanceCriterionKind::Behavior,
            ),
            priority: Some(legion_contracts::workflow_board::WorkflowBoardAcceptancePriority::P0),
            ..criteria[0].clone()
        }];
        let mut declared = exact;
        declared["kind"] = json!("behavior");
        declared["priority"] = json!("P0");
        assert_eq!(criterion(&declared, &typed)?, "AC-1");
        let mut absent = declared.clone();
        if let Some(object) = absent.as_object_mut() {
            object.remove("kind");
        }
        assert!(criterion(&absent, &typed).is_err());
        let mut reprioritized = declared;
        reprioritized["priority"] = json!("P1");
        assert!(criterion(&reprioritized, &typed).is_err());
        Ok(())
    }
    #[test]
    fn artifact_identity_scope_and_versions_must_be_exact() -> Result<()> {
        let native = json!({"id":"artifact-context","version":1,"stage":"context","path":"context.md","digest":format!("sha256:{}","a".repeat(64)),"inputs":[],"fields":{}});
        let model: Model = decode(
            &json!({"schemaVersion":"legioncode-preparation/v1","stageDecisions":[],"specArtifacts":[native],"unresolvedDecisionIds":[]}),
        )?;
        let source = json!({"source":{"stage":"context","path":"context.md","digest":"a".repeat(64),"inputs":[],"fields":{}},"nativeProposal":native});
        artifact(&source, &model)?;
        for field in ["version", "stage", "path", "digest", "id"] {
            let mut changed = model.clone();
            let current = &mut changed.spec_artifacts[0];
            match field {
                "version" => current.version = 2,
                "stage" => current.stage = Stage::Architecture,
                "path" => current.path = "foreign.md".into(),
                "digest" => current.digest = format!("sha256:{}", "b".repeat(64)),
                _ => current.id = "foreign".into(),
            }
            assert!(artifact(&source, &changed).is_err(), "{field}");
        }
        let mut extra = source;
        extra["source"]["unsupported"] = json!(true);
        assert!(artifact(&extra, &model).is_err());
        Ok(())
    }
}
