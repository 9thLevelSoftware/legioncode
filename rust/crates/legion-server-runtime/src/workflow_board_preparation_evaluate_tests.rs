use super::*;
use serde_json::json;
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
#[test]
fn declared_knowledge_is_fresh_at_both_gates_without_a_consumer() -> Result {
    let (mut model, plan, mut observed) = fixture()?;
    let source = legion_contracts::workflow_board::WorkflowBoardPreparationKnowledgeSource {
        path: "knowledge.md".into(),
        digest: format!("sha256:{}", "c".repeat(64)),
    };
    model.knowledge_sources.push(source.clone());
    model.stage_decisions[0].evidence_refs = vec!["knowledge.md#constraints".into()];
    observed.insert(source.path.clone(), Some(source.digest.clone()));
    for gate in [Gate::Spec, Gate::Plan] {
        assert!(
            evaluate(
                &model,
                &plan,
                gate,
                &["AC-1".into()],
                &observed,
                &BTreeSet::new()
            )
            .ready
        );
        for actual in [None, Some(format!("sha256:{}", "d".repeat(64)))] {
            let mut changed = observed.clone();
            changed.insert(source.path.clone(), actual);
            let result = evaluate(
                &model,
                &plan,
                gate,
                &["AC-1".into()],
                &changed,
                &BTreeSet::new(),
            );
            assert!(!result.ready);
            assert!(
                result
                    .diagnostics
                    .iter()
                    .any(|d| d.path.as_deref() == Some("knowledge.md")
                        && matches!(d.code.as_str(), "missing_input" | "stale_input"))
            );
        }
    }
    model.knowledge_sources.clear();
    assert!(
        serde_json::to_value(model)?
            .get("knowledgeSources")
            .is_none()
    );
    Ok(())
}
type PreparationFixture = (Model, Vec<Artifact>, BTreeMap<String, Option<String>>);
fn fixture() -> Result<PreparationFixture> {
    let mut artifacts = vec![];
    for stage in Stage::ALL {
        let name = serde_json::to_value(stage)?
            .as_str()
            .ok_or("stage")?
            .to_owned();
        let fields = match stage {
            Stage::Context => {
                json!({"goal":"Preserve behavior","affectedPaths":"src/","constraints":"Existing sessions remain","assumptions":"Local fixture"})
            }
            Stage::Requirements => {
                json!({"outcomes":"Behavior works","invariants":"Existing sessions remain","acceptanceIds":"AC-1","qualityAttributes":"Observable"})
            }
            Stage::DeliveryHandoff => {
                json!({"installation":"Local install","recovery":"Restore last artifact","externalChecks":"No external target","operator":"Owner"})
            }
            _ => {
                json!({"decision":"Small bounded change","interfaces":"Existing API","failureCompatibility":"Preserve sessions","verification":"Native acceptance"})
            }
        };
        artifacts.push(serde_json::from_value::<Artifact>(json!({"id":name,"version":1,"stage":stage,"path":format!("prep/{name}.md"),"digest":format!("sha256:{}","a".repeat(64)),"inputs":[],"fields":fields}))?);
    }
    let spec = artifacts[..2].to_vec();
    for artifact in &mut artifacts[2..] {
        artifact.inputs = spec
            .iter()
            .map(
                |p| legion_contracts::workflow_board::WorkflowBoardPreparationInput {
                    path: p.path.clone(),
                    digest: p.digest.clone(),
                    producer: Some(
                        legion_contracts::workflow_board::WorkflowBoardPreparationArtifactRef {
                            artifact_id: p.id.clone(),
                            version: p.version,
                        },
                    ),
                },
            )
            .collect();
    }
    let model = serde_json::from_value(
        json!({"schemaVersion":"legioncode-preparation/v1","stageDecisions":Stage::ALL.map(|stage|json!({"stage":stage,"decision":"required","rationale":"Explicit fixture scope","evidenceRefs":["assumption: controlled fixture"]})),"specArtifacts":spec,"unresolvedDecisionIds":[]}),
    )?;
    let observed = artifacts
        .iter()
        .map(|a| (a.path.clone(), Some(a.digest.clone())))
        .collect();
    Ok((model, artifacts[2..].to_vec(), observed))
}

#[test]
fn complete_eight_area_model_is_gate_scoped_and_preserves_exact_bindings() -> Result {
    let (model, plan, observed) = fixture()?;
    let spec = evaluate(
        &model,
        &[],
        Gate::Spec,
        &["AC-1".into()],
        &observed,
        &BTreeSet::new(),
    );
    assert!(spec.ready, "{:?}", spec.diagnostics);
    assert_eq!(spec.stages[2].state, State::NotDue);
    assert!(
        evaluate(
            &model,
            &plan,
            Gate::Plan,
            &["AC-1".into()],
            &observed,
            &BTreeSet::new()
        )
        .ready
    );
    let mut referenced = model.clone();
    referenced.stage_decisions[0].evidence_refs = vec![
        "Assumption: Controlled fixture".into(),
        ".legion-cli/specs/spec-a/SPEC.md#problem".into(),
    ];
    let unbound = evaluate(
        &referenced,
        &[],
        Gate::Spec,
        &["AC-1".into()],
        &observed,
        &BTreeSet::new(),
    );
    assert_eq!(
        unbound
            .diagnostics
            .iter()
            .map(|d| d.path.as_deref())
            .collect::<Vec<_>>(),
        [Some(".legion-cli/specs/spec-a/SPEC.md#problem")]
    );
    let adopted = BTreeSet::from([".legion-cli/specs/spec-a/spec.md".to_owned()]);
    assert!(
        evaluate(
            &referenced,
            &[],
            Gate::Spec,
            &["AC-1".into()],
            &observed,
            &adopted
        )
        .ready
    );
    let mut split = model.clone();
    let mut additional = split.spec_artifacts[1].clone();
    additional.id = "additional-requirements".into();
    additional.path = "prep/additional.md".into();
    additional
        .fields
        .insert("acceptanceIds".into(), "AC-2".into());
    let mut observed = observed;
    observed.insert(additional.path.clone(), Some(additional.digest.clone()));
    split.spec_artifacts.push(additional);
    assert!(
        evaluate(
            &split,
            &[],
            Gate::Spec,
            &["AC-1".into(), "AC-2".into()],
            &observed,
            &BTreeSet::new()
        )
        .ready
    );
    Ok(())
}

#[test]
fn invalid_preparation_states_produce_precise_blockers_without_invented_readiness() -> Result {
    for (kind, code) in [
        ("missing", "missing_input"),
        ("stale", "stale_input"),
        ("cycle", "cycle"),
        ("duplicate", "duplicate_stage"),
        ("mandatory", "contradictory_applicability"),
        ("skipped", "contradictory_applicability"),
        ("version", "stale_dependency"),
        ("conflict", "conflicting_digest"),
        ("criterion", "criterion_coverage"),
        ("field", "missing_field"),
        ("unresolved", "unresolved_decision"),
        ("unassessed", "unassessed"),
    ] {
        let (mut model, mut plan, mut observed) = fixture()?;
        match kind {
            "missing" => {
                observed.remove(&model.spec_artifacts[0].path);
            }
            "stale" => {
                observed.insert(
                    model.spec_artifacts[0].path.clone(),
                    Some(format!("sha256:{}", "b".repeat(64))),
                );
            }
            "cycle" => {
                for (from, to) in [(0, 1), (1, 0)] {
                    let p = model.spec_artifacts[to].clone();
                    model.spec_artifacts[from].inputs.push(serde_json::from_value(json!({"path":p.path,"digest":p.digest,"producer":{"artifactId":p.id,"version":p.version}}))?);
                }
            }
            "duplicate" => model.stage_decisions.push(model.stage_decisions[0].clone()),
            "mandatory" => model.stage_decisions[0].decision = Applicability::NotApplicable,
            "skipped" => model.stage_decisions[2].decision = Applicability::NotApplicable,
            "version" => {
                plan[0].inputs[0]
                    .producer
                    .as_mut()
                    .ok_or("producer")?
                    .version = 2;
            }
            "conflict" => plan[0].inputs[0].digest = format!("sha256:{}", "b".repeat(64)),
            "criterion" => {
                model.spec_artifacts[1]
                    .fields
                    .insert("acceptanceIds".into(), "AC-OTHER".into());
            }
            "field" => {
                model.spec_artifacts[0].fields.remove("goal");
            }
            "unresolved" => model.unresolved_decision_ids.push("DEC-OPEN".into()),
            "unassessed" => {
                model.stage_decisions.remove(2);
            }
            _ => {}
        }
        let result = evaluate(
            &model,
            &plan,
            Gate::Plan,
            &["AC-1".into()],
            &observed,
            &BTreeSet::new(),
        );
        assert!(!result.ready, "{kind}");
        assert!(
            result.diagnostics.iter().any(|d| d.code == code),
            "{kind}: {:?}",
            result.diagnostics
        );
    }
    Ok(())
}
