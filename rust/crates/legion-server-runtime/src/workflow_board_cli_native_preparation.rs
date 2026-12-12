use std::collections::BTreeMap;

use legion_contracts::workflow_board::{
    WorkflowBoardAcceptanceCriterion, WorkflowBoardCliImportPreparationArtifact as SourceArtifact,
    WorkflowBoardCliImportPreparationInput, WorkflowBoardCliImportPreparationReview as Review,
    WorkflowBoardCliNativePreparationProposal as Proposal,
    WorkflowBoardCliPreparationMappingDiagnostic as Diagnostic,
    WorkflowBoardCliPreparationProposalSource as Source,
    WorkflowBoardPreparationApplicability as Applicability,
    WorkflowBoardPreparationArtifact as Artifact, WorkflowBoardPreparationArtifactRef,
    WorkflowBoardPreparationGate as Gate, WorkflowBoardPreparationInput,
    WorkflowBoardPreparationObligations as Model, WorkflowBoardPreparationSchemaVersion,
    WorkflowBoardPreparationStage as Stage, WorkflowBoardPreparationStageDecision,
};
use legion_workflows::sha256_prefixed;

pub(super) fn propose(
    review: &Review,
    criteria: &[WorkflowBoardAcceptanceCriterion],
    source: (&str, &str),
    captured: &[(String, Vec<u8>)],
) -> Proposal {
    let mut proposal = Proposal {
        source: Source {
            path: source.0.into(),
            digest: source.1.into(),
            schema_version: review.schema_version.clone(),
            assessment_schema_version: review.assessment.schema_version.clone(),
            policy_version: review.assessment.policy_version,
            spec_id: review.assessment.spec_id.clone(),
            input_fingerprint: review.assessment.input_fingerprint.clone(),
            predecessor_spec_id: review.assessment.predecessor_spec_id.clone(),
        },
        artifact_identity_rule: "sha256(scope,stage,path);initial-native-version-1".into(),
        spec_preparation_obligations: None,
        plan_preparation_artifacts: vec![],
        spec_readiness: None,
        plan_readiness: None,
        knowledge_sources: vec![],
        diagnostics: vec![],
        requires_native_approval: true,
    };
    add(
        &mut proposal,
        "assessment",
        "native_authority_required",
        "Source assessment and historical approvals require current native confirmation and approval",
    );
    let converted = convert(review).and_then(|(model, plan)| {
        crate::workflow_board_preparation::validate_model(&model).map_err(|e| e.message)?;
        crate::workflow_board_preparation::validate_artifacts(&plan).map_err(|e| e.message)?;
        Ok((model, plan))
    });
    let (model, plan) = match converted {
        Ok(converted) => converted,
        Err(message) => {
            add(
                &mut proposal,
                "preparation",
                "unmapped_preparation",
                &message,
            );
            return proposal;
        }
    };
    let observations = captured_observations(captured);
    let spec_documents =
        crate::workflow_board_preparation::cli_spec_documents(&review.assessment.spec_id);
    let criterion_ids: Vec<_> = criteria
        .iter()
        .map(|criterion| criterion.id.clone())
        .collect();
    proposal.spec_readiness = Some(crate::workflow_board_preparation::evaluate(
        &model,
        &plan,
        Gate::Spec,
        &criterion_ids,
        &observations,
        &spec_documents,
    ));
    proposal.plan_readiness = Some(crate::workflow_board_preparation::evaluate(
        &model,
        &plan,
        Gate::Plan,
        &criterion_ids,
        &observations,
        &spec_documents,
    ));
    proposal.spec_preparation_obligations = Some(model);
    proposal.plan_preparation_artifacts = plan;
    preserve_knowledge(review, &observations, &mut proposal);
    if let Some(source) = review.source_document.as_object() {
        for field in source.keys().filter(|field| {
            !matches!(
                field.as_str(),
                "schemaVersion" | "assessment" | "specArtifacts" | "planArtifacts" | "knowledge"
            )
        }) {
            add(
                &mut proposal,
                field,
                "separate_semantic_mapping",
                "This source field requires its own native mapping and current approval before takeover",
            );
        }
    }
    proposal
}

fn add(proposal: &mut Proposal, field: &str, code: &str, message: &str) {
    if proposal.diagnostics.len() < 64 {
        proposal.diagnostics.push(Diagnostic {
            field: field.into(),
            code: code.into(),
            message: message.into(),
        });
    }
}

fn convert(review: &Review) -> Result<(Model, Vec<Artifact>), String> {
    if review.schema_version != "legion-cli-workflow-preparation/v1"
        || review.assessment.schema_version != "legion-cli-workflow-assessment/v1"
        || review.assessment.policy_version != 2
    {
        return Err("Preparation requires the exact supported policy-2 schema versions".into());
    }
    if review.spec_artifacts.len() + review.plan_artifacts.len() > 64 {
        return Err("Preparation exceeds 64 native artifact subjects".into());
    }
    let decisions = review
        .assessment
        .stage_decisions
        .iter()
        .map(|decision| {
            let disposition = match decision.decision.as_str() {
                "required" => Applicability::Required,
                "not_applicable" => Applicability::NotApplicable,
                other => {
                    return Err(format!(
                        "assessment.stageDecisions[{}]: unsupported disposition {other}",
                        decision.stage
                    ));
                }
            };
            Ok(WorkflowBoardPreparationStageDecision {
                stage: stage(&decision.stage)?,
                decision: disposition,
                rationale: decision.rationale.clone(),
                evidence_refs: decision.evidence_refs.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let mut spec = review
        .spec_artifacts
        .iter()
        .map(|artifact| convert_artifact("spec", artifact))
        .collect::<Result<Vec<_>, _>>()?;
    let mut plan = review
        .plan_artifacts
        .iter()
        .map(|artifact| convert_artifact("plan", artifact))
        .collect::<Result<Vec<_>, _>>()?;
    let producers: Vec<_> = spec
        .iter()
        .chain(&plan)
        .map(|artifact| {
            (
                artifact.path.clone(),
                artifact.digest.clone(),
                artifact.id.clone(),
                artifact.version,
            )
        })
        .collect();
    for artifact in spec.iter_mut().chain(&mut plan) {
        for input in &mut artifact.inputs {
            let mut matching = producers
                .iter()
                .filter(|producer| producer.0 == input.path && producer.1 == input.digest);
            if let Some(producer) = matching.next()
                && matching.next().is_none()
            {
                input.producer = Some(WorkflowBoardPreparationArtifactRef {
                    artifact_id: producer.2.clone(),
                    version: producer.3,
                });
            }
        }
    }
    Ok((
        Model {
            schema_version: WorkflowBoardPreparationSchemaVersion::V1,
            stage_decisions: decisions,
            spec_artifacts: spec,
            knowledge_sources: knowledge_sources(review)?,
            unresolved_decision_ids: review.assessment.unresolved_decisions.clone(),
        },
        plan,
    ))
}

fn stage(value: &str) -> Result<Stage, String> {
    serde_json::from_value(serde_json::Value::String(value.into()))
        .map_err(|_| format!("Unknown preparation stage {value}"))
}

fn digest(value: &str) -> Result<String, String> {
    if value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Ok(format!("sha256:{value}"))
    } else {
        Err(format!("Invalid CLI preparation digest {value}"))
    }
}

fn convert_artifact(scope: &str, source: &SourceArtifact) -> Result<Artifact, String> {
    let identity = serde_json::to_vec(&(scope, &source.stage, &source.path))
        .map_err(|error| error.to_string())?;
    Ok(Artifact {
        id: format!(
            "cli-{}",
            sha256_prefixed(&identity).trim_start_matches("sha256:")
        ),
        version: 1,
        stage: stage(&source.stage)?,
        path: source.path.clone(),
        digest: digest(&source.digest)?,
        fields: source.fields.clone(),
        inputs: source
            .inputs
            .iter()
            .map(|input| {
                Ok(WorkflowBoardPreparationInput {
                    path: input.path.clone(),
                    digest: digest(&input.digest)?,
                    producer: None,
                })
            })
            .collect::<Result<Vec<_>, String>>()?,
    })
}

fn captured_observations(captured: &[(String, Vec<u8>)]) -> BTreeMap<String, Option<String>> {
    crate::workflow_board_preparation::knowledge::observations(captured)
}

fn preserve_knowledge(
    review: &Review,
    observations: &BTreeMap<String, Option<String>>,
    proposal: &mut Proposal,
) {
    let Some(knowledge) = review.source_document.get("knowledge") else {
        return;
    };
    match serde_json::from_value::<Vec<WorkflowBoardCliImportPreparationInput>>(knowledge.clone()) {
        Ok(sources) if sources.len() <= 128 => {
            proposal.knowledge_sources = sources;
            if proposal.knowledge_sources.iter().any(|source| {
                source
                    .path
                    .to_ascii_lowercase()
                    .starts_with(".legion-cli/wiki/")
                    && !crate::workflow_board_preparation::knowledge::reviewed(
                        observations,
                        &source.path,
                        &format!("sha256:{}", source.digest),
                    )
            }) {
                add(
                    proposal,
                    "knowledge",
                    "wiki_knowledge_review_required",
                    "CLI wiki knowledge lacks valid reviewed provenance on its exact captured bytes",
                );
            }
        }
        _ => add(
            proposal,
            "knowledge",
            "invalid_knowledge",
            "Knowledge references are malformed or exceed 128 entries",
        ),
    }
}

fn knowledge_sources(
    review: &Review,
) -> Result<Vec<legion_contracts::workflow_board::WorkflowBoardPreparationKnowledgeSource>, String>
{
    let sources: Vec<WorkflowBoardCliImportPreparationInput> = review
        .source_document
        .get("knowledge")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(|_| "Malformed preparation knowledge sources".to_owned())?
        .unwrap_or_default();
    Ok(sources
        .into_iter()
        .map(
            |source| legion_contracts::workflow_board::WorkflowBoardPreparationKnowledgeSource {
                path: source.path,
                digest: format!("sha256:{}", source.digest),
            },
        )
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    type PreparationFixture = (Review, Vec<(String, Vec<u8>)>);
    fn fixture() -> Result<PreparationFixture, Box<dyn std::error::Error>> {
        let context = b"Context source".to_vec();
        let requirements = b"Requirements source".to_vec();
        let architecture = b"Architecture source".to_vec();
        let context_hash = sha256_prefixed(&context)
            .trim_start_matches("sha256:")
            .to_owned();
        let requirements_hash = sha256_prefixed(&requirements)
            .trim_start_matches("sha256:")
            .to_owned();
        let architecture_hash = sha256_prefixed(&architecture)
            .trim_start_matches("sha256:")
            .to_owned();
        let decisions: Vec<_> = Stage::ALL.into_iter().map(|area| {
            json!({"stage": area,"decision": if area.is_spec() || area == Stage::Architecture {"required"} else {"not_applicable"},"rationale":"Local retained contract","evidenceRefs":["assumption:single local process"]})
        }).collect();
        let review = serde_json::from_value(json!({
            "schemaVersion":"legion-cli-workflow-preparation/v1",
            "assessment":{"schemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"spec-1","predecessorSpecId":"spec-0","inputFingerprint":"0".repeat(64),"stageDecisions":decisions,"unresolvedDecisions":[]},
            "specArtifacts":[
                {"stage":"context","path":"context.md","digest":context_hash,"inputs":[],"fields":{"goal":"Retain behavior","affectedPaths":"src","constraints":"Local only","assumptions":"Single process"}},
                {"stage":"requirements","path":"requirements.md","digest":requirements_hash,"inputs":[{"path":"context.md","digest":context_hash}],"fields":{"outcomes":"Retain output","invariants":"Existing output retained","acceptanceIds":"AC-1","qualityAttributes":"Bounded resource use"}}
            ],
            "planArtifacts":[{"stage":"architecture","path":"architecture.md","digest":architecture_hash,"inputs":[{"path":"context.md","digest":context_hash},{"path":"requirements.md","digest":requirements_hash}],"fields":{"decision":"Single process","interfaces":"Native services","failureCompatibility":"Retain old data","verification":"Run approved check"}}]
        }))?;
        Ok((
            review,
            vec![
                ("context.md".into(), context),
                ("requirements.md".into(), requirements),
                ("architecture.md".into(), architecture),
            ],
        ))
    }

    #[test]
    fn reviewed_wiki_uses_the_same_raw_capture_as_its_digest()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut review, mut captured) = fixture()?;
        let path = ".legion-cli/wiki/rules.md";
        let bytes=b"\xef\xbb\xbf--- \t\r\nschemaVersion: legion-cli-wiki-page/v1\r\ntitle: Reviewed constraints\r\ntrust: reviewed\r\nupdated: original-time\r\naliases: [constraints]\r\ntags: []\r\nsource: unavailable-origin\r\n---\t\r\n\r\n[[not-dereferenced]]\r\n".to_vec();
        let digest = sha256_prefixed(&bytes);
        review.source_document["knowledge"] =
            json!([{"path":path,"digest":digest.trim_start_matches("sha256:")}]);
        review.assessment.stage_decisions[0].evidence_refs = vec![format!("{path}#constraints")];
        captured.push((path.into(), bytes));
        let mapped = propose(
            &review,
            &[WorkflowBoardAcceptanceCriterion {
                kind: None,
                priority: None,
                id: "AC-1".into(),
                text: "Retain output".into(),
                not_applicable_when: None,
            }],
            ("preparation.yaml", "sha256:source"),
            &captured,
        );
        for readiness in [mapped.spec_readiness, mapped.plan_readiness] {
            let readiness = readiness.ok_or("readiness")?;
            assert!(readiness.ready, "{:?}", readiness.diagnostics);
        }
        assert_eq!(
            mapped
                .spec_preparation_obligations
                .ok_or("model")?
                .knowledge_sources[0]
                .digest,
            digest
        );
        Ok(())
    }

    #[test]
    fn captured_wiki_knowledge_cannot_bypass_reviewed_provenance()
    -> Result<(), Box<dyn std::error::Error>> {
        for path in [".legion-cli/wiki/rules.md", ".LEGION-CLI/WIKI/rules.md"] {
            let (mut review, mut captured) = fixture()?;
            let bytes = b"---\ntrust: untrusted\n---\nExisting constraints".to_vec();
            let digest = sha256_prefixed(&bytes);
            review.source_document["knowledge"] =
                json!([{"path":path,"digest":digest.trim_start_matches("sha256:")}]);
            captured.push((path.into(), bytes));
            let mapped = propose(
                &review,
                &[WorkflowBoardAcceptanceCriterion {
                    kind: None,
                    priority: None,
                    id: "AC-1".into(),
                    text: "Retain output".into(),
                    not_applicable_when: None,
                }],
                ("preparation.yaml", "sha256:source"),
                &captured,
            );
            assert!(
                mapped
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code == "wiki_knowledge_review_required")
            );
            for readiness in [mapped.spec_readiness, mapped.plan_readiness] {
                let readiness = readiness.ok_or("readiness")?;
                assert!(!readiness.ready);
                assert!(
                    readiness
                        .diagnostics
                        .iter()
                        .any(
                            |diagnostic| diagnostic.code == "wiki_knowledge_review_required"
                                && diagnostic.path.as_deref() == Some(path)
                        )
                );
            }
        }
        Ok(())
    }

    #[test]
    fn preparation_knowledge_is_bound_without_invented_consumers()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut review, mut captured) = fixture()?;
        let bytes = b"Unreviewed local constraints".to_vec();
        let digest = sha256_prefixed(&bytes);
        review.source_document["knowledge"] =
            json!([{"path":"knowledge.md","digest":digest.trim_start_matches("sha256:")}]);
        review.assessment.stage_decisions[0].evidence_refs =
            vec!["knowledge.md#constraints".into()];
        captured.push(("knowledge.md".into(), bytes));
        let mapped = propose(
            &review,
            &[WorkflowBoardAcceptanceCriterion {
                kind: None,
                priority: None,
                id: "AC-1".into(),
                text: "Retain output".into(),
                not_applicable_when: None,
            }],
            ("preparation.yaml", "sha256:source"),
            &captured,
        );
        let model = mapped
            .spec_preparation_obligations
            .as_ref()
            .ok_or("model")?;
        assert_eq!(
            serde_json::to_value(model)?["knowledgeSources"],
            json!([{"path":"knowledge.md","digest":digest}])
        );
        assert_eq!(
            model.spec_artifacts[0].inputs,
            [] as [legion_contracts::workflow_board::WorkflowBoardPreparationInput; 0]
        );
        assert!(mapped.spec_readiness.as_ref().ok_or("readiness")?.ready);
        assert!(
            !mapped
                .diagnostics
                .iter()
                .any(|d| d.code == "knowledge_consumers_unmapped")
        );
        Ok(())
    }

    #[test]
    fn proposal_maps_all_areas_and_exact_native_producer_subjects()
    -> Result<(), Box<dyn std::error::Error>> {
        let (review, captured) = fixture()?;
        let criteria = [WorkflowBoardAcceptanceCriterion {
            kind: None,
            priority: None,
            id: "AC-1".into(),
            text: "Retain output".into(),
            not_applicable_when: None,
        }];
        let mapped = propose(
            &review,
            &criteria,
            (
                ".legion-cli/workflow/spec-1/preparation.yaml",
                "sha256:source",
            ),
            &captured,
        );
        let model = mapped
            .spec_preparation_obligations
            .as_ref()
            .ok_or("native model")?;
        assert_eq!(model.stage_decisions.len(), 8);
        assert_eq!(mapped.source.predecessor_spec_id.as_deref(), Some("spec-0"));
        assert_eq!(
            model.spec_artifacts[0].fields,
            review.spec_artifacts[0].fields
        );
        assert!(
            mapped
                .spec_readiness
                .as_ref()
                .is_some_and(|readiness| readiness.ready)
        );
        assert!(
            mapped
                .plan_readiness
                .as_ref()
                .is_some_and(|readiness| readiness.ready)
        );
        assert!(mapped.requires_native_approval);
        let producer = mapped.plan_preparation_artifacts[0].inputs[0]
            .producer
            .as_ref()
            .ok_or("exact producer")?;
        assert_eq!(producer.artifact_id, model.spec_artifacts[0].id);
        assert_eq!(producer.version, 1);
        let mut stale = review.clone();
        stale.plan_artifacts[0].inputs[0].digest = "f".repeat(64);
        let mapped = propose(&stale, &criteria, ("source", "sha256:changed"), &captured);
        assert!(
            mapped.plan_preparation_artifacts[0].inputs[0]
                .producer
                .is_none()
        );
        assert!(mapped.plan_readiness.as_ref().is_some_and(|readiness| {
            !readiness.ready
                && readiness
                    .diagnostics
                    .iter()
                    .any(|d| d.code == "stale_input")
        }));
        let mut unknown = review;
        unknown.schema_version = "legion-cli-workflow-preparation/v2".into();
        let mapped = propose(&unknown, &criteria, ("source", "sha256:unknown"), &captured);
        assert!(mapped.spec_preparation_obligations.is_none());
        assert!(mapped.spec_readiness.is_none());
        assert!(
            mapped
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "unmapped_preparation")
        );
        Ok(())
    }
}
