use crate::workflow_board_cli_scan::{ScannedCliProject, ScannedTask};
use legion_contracts::workflow_board::{
    WorkflowBoardCliAdoptionBlocker as Blocker, WorkflowBoardCliImportPreparationReview as Review,
    WorkflowBoardCliNativePreparationProposal as Proposal,
    WorkflowBoardCliPlanObligations as Manifest, WorkflowBoardCliPlanObligationsSchema as Schema,
    WorkflowBoardCliPlanSourceObligation as Obligation,
    WorkflowBoardCliPlanSourceObligationKind as Kind, WorkflowBoardCliSourceInput as Source,
    WorkflowBoardRequestError as Error,
};
use legion_workflows::sha256_prefixed as hash;
use serde_json::{Value, json};

fn encode(value: &impl serde::Serialize) -> Result<Vec<u8>, Error> {
    serde_json::to_vec(value).map_err(|_| {
        crate::workflow_board_cli_adoption::conflict("Plan source obligations cannot be encoded")
    })
}
fn blocker(key: &str, code: &str, message: &str) -> Blocker {
    Blocker {
        field: key.into(),
        code: code.into(),
        message: message.into(),
    }
}
#[derive(Default)]
struct Builder {
    rows: Vec<Obligation>,
    omitted: Vec<String>,
}
impl Builder {
    fn add(
        &mut self,
        kind: Kind,
        key: String,
        payload: Value,
        refs: &[Source],
        missing: bool,
    ) -> Result<(), Error> {
        let bytes = encode(&payload)?;
        let digest = hash(&bytes);
        if self.rows.len() >= 255 {
            self.omitted.push(digest);
            return Ok(());
        }
        let mut blockers = vec![blocker(
            &key,
            "native_plan_mapping_required",
            "Exact Plan source obligation requires explicit native mapping; source authority remains unverified",
        )];
        if missing {
            blockers.push(blocker(
                &key,
                "source_field_absent",
                "Source fact is absent; no native default or approval is inferred",
            ));
        }
        let payload = if bytes.len() <= 16 * 1024 {
            Some(payload)
        } else {
            blockers.push(blocker(
                &key,
                "source_payload_unavailable",
                "Source payload exceeds 16 KiB; its exact digest remains unmapped",
            ));
            None
        };
        self.rows.push(Obligation {
            kind,
            key,
            digest,
            source_refs: refs.to_vec(),
            payload,
            blockers,
        });
        Ok(())
    }
    fn field(
        &mut self,
        kind: Kind,
        key: &str,
        value: Option<&Value>,
        refs: &[Source],
    ) -> Result<(), Error> {
        let payload = value.map_or_else(
            || json!({"present":false}),
            |value| json!({"present":true,"value":value}),
        );
        self.add(kind, key.into(), payload, refs, value.is_none())
    }
}

pub(crate) fn build(
    scan: &ScannedCliProject,
    proposal: &Proposal,
    proposal_digest: &str,
) -> Result<Manifest, Error> {
    let review = scan
        .spec_manifest
        .iter()
        .find(|entry| entry.spec_id == scan.spec_id)
        .and_then(|entry| entry.preparation_review.as_ref())
        .ok_or_else(|| {
            crate::workflow_board_cli_adoption::conflict(
                "Exact selected Plan preparation is required",
            )
        })?;
    let selected_spec = scan
        .source_spec
        .get("path")
        .and_then(Value::as_str)
        .and_then(|path| {
            scan.source_input_manifest
                .files
                .iter()
                .find(|file| file.path == path)
        })
        .cloned();
    let mut refs = vec![Source {
        path: proposal.source.path.clone(),
        digest: proposal.source.digest.clone(),
    }];
    refs.extend(selected_spec.clone());
    let mut rows = Builder::default();
    rows.field(
        Kind::TaskOwnership,
        "selectedSpec",
        selected_spec.as_ref().map(|_| &scan.source_spec),
        &refs,
    )?;
    add_tasks(&mut rows, scan, review, &refs)?;
    add_strategy(&mut rows, &review.source_document, &refs)?;
    add_methods(&mut rows, &review.source_document, &refs)?;
    add_integration_source(&mut rows, scan, &review.source_document, &refs)?;
    add_artifacts(&mut rows, review, proposal, &refs)?;
    add_extensions(&mut rows, &review.source_document, &refs)?;
    let mut manifest = Manifest {
        schema_version: Schema::V1,
        source_digest: scan.source_digest.clone(),
        proposal_digest: proposal_digest.into(),
        spec_id: scan.spec_id.clone(),
        selected_spec,
        obligations: rows.rows,
        unavailable_count: 0,
        digest: String::new(),
    };
    bound(&mut manifest, rows.omitted)?;
    manifest.digest = hash(&encode(&manifest)?);
    Ok(manifest)
}

fn add_integration_source(
    rows: &mut Builder,
    scan: &ScannedCliProject,
    source: &Value,
    base_refs: &[Source],
) -> Result<(), Error> {
    let integration = source["acceptanceMappings"]
        .as_array()
        .is_some_and(|mappings| {
            mappings.iter().any(|mapping| {
                mapping["methods"].as_array().is_some_and(|methods| {
                    methods
                        .iter()
                        .any(|method| method["kind"] == "integration_check")
                })
            })
        });
    if !integration {
        return Ok(());
    }
    let path = format!("{}/workflow/plan-approval.yaml", scan.source_cli_dir);
    let captured = scan
        .source_input_manifest
        .files
        .iter()
        .find(|file| file.path == path);
    let mut refs = base_refs.to_vec();
    refs.extend(captured.cloned());
    rows.add(
        Kind::AcceptanceMethod,
        "integrationSource/planApproval".into(),
        json!({"source":captured,"document":scan.source_plan_approval}),
        &refs,
        captured.is_none() || scan.source_plan_approval.is_none(),
    )
}

fn add_tasks(
    rows: &mut Builder,
    scan: &ScannedCliProject,
    review: &Review,
    refs: &[Source],
) -> Result<(), Error> {
    let selected: Vec<_> = scan
        .tasks
        .iter()
        .filter(|task| task.source_spec_id.as_deref() == Some(scan.spec_id.as_str()))
        .collect();
    if selected.is_empty() {
        rows.field(Kind::Task, "tasks", None, refs)?;
    }
    for (index, task) in selected.iter().enumerate() {
        let mut task_refs = refs.to_vec();
        if let Some(source) = scan
            .source_input_manifest
            .files
            .iter()
            .find(|file| file.path == task.source_path)
        {
            task_refs.push(source.clone());
        }
        let key = format!("tasks/{index}:{}", task.id);
        add_task_fields(rows, task, &review.source_document, &key, &task_refs)?;
        if task_refs.len() == refs.len() {
            rows.field(
                Kind::SourceExtension,
                &format!("{key}/capturedSource"),
                None,
                &task_refs,
            )?;
        }
    }
    for (index, refusal) in scan.task_scope_refusals.iter().enumerate() {
        rows.add(
            Kind::TaskOwnership,
            format!("taskScopeRefusals/{index}"),
            json!({"refusal":refusal}),
            refs,
            true,
        )?;
    }
    Ok(())
}

fn add_task_fields(
    rows: &mut Builder,
    task: &ScannedTask,
    source: &Value,
    key: &str,
    refs: &[Source],
) -> Result<(), Error> {
    rows.add(
        Kind::Task,
        key.into(),
        task.source_document.clone(),
        refs,
        false,
    )?;
    rows.field(
        Kind::TaskOwnership,
        &format!("{key}/specId"),
        task.source_document.get("specId"),
        refs,
    )?;
    for field in ["parentId", "blockedBy", "blocks"] {
        rows.field(
            Kind::TaskHierarchy,
            &format!("{key}/{field}"),
            task.source_document.get(field),
            refs,
        )?;
    }
    for field in [
        "filesAllowed",
        "filesForbidden",
        "verificationCommands",
        "expectedArtifacts",
        "maxFilesTouched",
    ] {
        rows.field(
            Kind::TaskContract,
            &format!("{key}/contract/{field}"),
            task.source_document
                .get("contract")
                .and_then(|value| value.get(field)),
            refs,
        )?;
    }
    add_task_testing(rows, task, source, key, refs)
}

fn add_task_testing(
    rows: &mut Builder,
    task: &ScannedTask,
    source: &Value,
    key: &str,
    refs: &[Source],
) -> Result<(), Error> {
    let methods: Vec<_> = source
        .get("testingMethods")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|method| method.get("taskId").and_then(Value::as_str) == Some(task.id.as_str()))
        .cloned()
        .collect();
    let declarations: serde_json::Map<String, Value> =
        ["testingIntent", "testingMethod", "testingLimitations"]
            .into_iter()
            .filter_map(|key| {
                task.source_document
                    .get(key)
                    .map(|value| (key.into(), value.clone()))
            })
            .collect();
    let missing = !declarations.contains_key("testingIntent")
        && !declarations.contains_key("testingMethod")
        && methods.is_empty();
    let mut payload = json!({"preparationMethods":methods});
    if !declarations.is_empty() {
        payload["taskDeclarations"] = Value::Object(declarations);
    }
    rows.add(
        Kind::TestingIntent,
        format!("{key}/testing"),
        payload,
        refs,
        missing,
    )
}

fn add_strategy(rows: &mut Builder, source: &Value, refs: &[Source]) -> Result<(), Error> {
    let strategy = source.get("strategy");
    rows.field(Kind::Strategy, "strategy", strategy, refs)?;
    rows.field(
        Kind::Granularity,
        "strategy/granularity",
        strategy.and_then(|value| value.get("granularity")),
        refs,
    )?;
    rows.field(
        Kind::Strategy,
        "strategy/kind",
        strategy.and_then(|value| value.get("kind")),
        refs,
    )?;
    for field in ["risk", "migration", "outcomes"] {
        if let Some(value) = strategy.and_then(|value| value.get(field)) {
            rows.add(
                Kind::StrategyPrerequisite,
                format!("strategy/{field}"),
                value.clone(),
                refs,
                false,
            )?;
        }
    }
    if let Some(prerequisites) = strategy
        .and_then(|value| value.pointer("/migration/prerequisites"))
        .and_then(Value::as_array)
    {
        for (index, prerequisite) in prerequisites.iter().enumerate() {
            rows.add(
                Kind::StrategyPrerequisite,
                format!("strategy/migration/prerequisites/{index}"),
                prerequisite.clone(),
                refs,
                false,
            )?;
        }
    }
    for (kind, section, fields) in [
        (
            "risk-first",
            "risk",
            &[
                "uncertainty",
                "probeTaskId",
                "dependentTaskIds",
                "probeExitCriterion",
            ][..],
        ),
        (
            "expand-contract",
            "migration",
            &[
                "compatibility",
                "transition",
                "retirementTaskIds",
                "prerequisites",
            ][..],
        ),
    ] {
        if strategy
            .and_then(|value| value.get("kind"))
            .and_then(Value::as_str)
            == Some(kind)
            || strategy.and_then(|value| value.get(section)).is_some()
        {
            for field in fields {
                rows.field(
                    Kind::StrategyPrerequisite,
                    &format!("strategy/{section}/{field}"),
                    strategy
                        .and_then(|value| value.get(section))
                        .and_then(|value| value.get(field)),
                    refs,
                )?;
            }
        }
    }
    Ok(())
}

fn add_methods(rows: &mut Builder, source: &Value, refs: &[Source]) -> Result<(), Error> {
    for field in ["testingMethods", "acceptanceMappings"] {
        match source.get(field).and_then(Value::as_array) {
            Some(methods) if !methods.is_empty() => {
                for (index, method) in methods.iter().enumerate() {
                    rows.add(
                        Kind::AcceptanceMethod,
                        format!("{field}/{index}"),
                        method.clone(),
                        refs,
                        false,
                    )?;
                }
            }
            _ => rows.field(Kind::AcceptanceMethod, field, source.get(field), refs)?,
        }
    }
    rows.field(
        Kind::Applicability,
        "assessment/stageDecisions",
        source.pointer("/assessment/stageDecisions"),
        refs,
    )?;
    for field in ["acceptanceMethods", "assurance", "applicability"] {
        if let Some(value) = source.get(field) {
            rows.add(
                Kind::AcceptanceMethod,
                field.into(),
                value.clone(),
                refs,
                false,
            )?;
        }
    }
    Ok(())
}

fn add_artifacts(
    rows: &mut Builder,
    review: &Review,
    proposal: &Proposal,
    refs: &[Source],
) -> Result<(), Error> {
    let Some(artifacts) = review
        .source_document
        .get("planArtifacts")
        .and_then(Value::as_array)
    else {
        return rows.field(
            Kind::Artifact,
            "planArtifacts",
            review.source_document.get("planArtifacts"),
            refs,
        );
    };
    if artifacts.is_empty() {
        rows.field(Kind::Artifact, "planArtifacts", None, refs)?;
    }
    for (index, artifact) in artifacts.iter().enumerate() {
        let proposed: Vec<_> = proposal
            .plan_preparation_artifacts
            .iter()
            .filter(|proposed| {
                artifact.get("path").and_then(Value::as_str) == Some(proposed.path.as_str())
            })
            .collect();
        rows.add(
            Kind::Artifact,
            format!("planArtifacts/{index}"),
            json!({"source":artifact,"nativeProposals":proposed}),
            refs,
            false,
        )?;
        for field in ["version", "inputs"] {
            rows.field(
                Kind::ArtifactInput,
                &format!("planArtifacts/{index}/{field}"),
                artifact.get(field),
                refs,
            )?;
        }
        if let Some(inputs) = artifact.get("inputs").and_then(Value::as_array) {
            for (input_index, input) in inputs.iter().enumerate() {
                rows.add(
                    Kind::ArtifactInput,
                    format!("planArtifacts/{index}/inputs/{input_index}"),
                    input.clone(),
                    refs,
                    false,
                )?;
            }
        }
    }
    Ok(())
}

fn unavailable(row: &Obligation) -> bool {
    row.payload.is_none()
        || row
            .blockers
            .iter()
            .any(|blocker| blocker.code == "source_field_absent")
}
fn add_extensions(rows: &mut Builder, source: &Value, refs: &[Source]) -> Result<(), Error> {
    if let Some(fields) = source.as_object() {
        for (key, value) in fields.iter().filter(|(key, _)| {
            !matches!(
                key.as_str(),
                "schemaVersion"
                    | "assessment"
                    | "specArtifacts"
                    | "planArtifacts"
                    | "knowledge"
                    | "strategy"
                    | "testingMethods"
                    | "acceptanceMappings"
                    | "acceptanceMethods"
                    | "assurance"
                    | "applicability"
            )
        }) {
            rows.add(
                Kind::SourceExtension,
                format!("preparation/{key}"),
                value.clone(),
                refs,
                false,
            )?;
            if let Some(row) = rows
                .rows
                .last_mut()
                .filter(|row| row.key == format!("preparation/{key}"))
            {
                row.blockers.push(blocker(
                    &row.key,
                    "unsupported_source_extension",
                    "Source extension has no established native Plan mapping",
                ));
            }
        }
    }
    Ok(())
}
fn bound(manifest: &mut Manifest, mut omitted: Vec<String>) -> Result<(), Error> {
    while manifest.obligations.len() > 255 || encode(manifest)?.len() > 192 * 1024 {
        if let Some(row) = manifest.obligations.pop() {
            omitted.push(row.digest);
        } else {
            break;
        }
    }
    manifest.unavailable_count = manifest
        .obligations
        .iter()
        .filter(|row| unavailable(row))
        .count()
        + omitted.len();
    if !omitted.is_empty() {
        let payload = json!({"omittedObligationCount":omitted.len(),"omittedDigest":hash(&encode(&omitted)?)});
        manifest.obligations.push(Obligation {
            kind: Kind::SourceExtension,
            key: "manifest/unavailable".into(),
            digest: hash(&encode(&payload)?),
            source_refs: manifest.selected_spec.clone().into_iter().collect(),
            payload: Some(payload),
            blockers: vec![blocker(
                "manifest",
                "source_obligations_unavailable",
                "Bounded manifest omitted exact source obligations; mapping remains blocked",
            )],
        });
    }
    if encode(manifest)?.len() > 256 * 1024 {
        return Err(crate::workflow_board_cli_adoption::conflict(
            "Plan source obligations exceed bounded provenance budget",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "workflow_board_cli_plan_obligations_tests.rs"]
mod tests;
