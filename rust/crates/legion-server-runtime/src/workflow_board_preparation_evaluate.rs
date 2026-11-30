use legion_contracts::workflow_board::{
    WorkflowBoardPreparationApplicability as Applicability,
    WorkflowBoardPreparationArtifact as Artifact, WorkflowBoardPreparationDiagnostic as Diagnostic,
    WorkflowBoardPreparationGate as Gate, WorkflowBoardPreparationObligations as Model,
    WorkflowBoardPreparationReadiness as Readiness, WorkflowBoardPreparationStage as Stage,
    WorkflowBoardPreparationStageReadiness as StageReadiness,
    WorkflowBoardPreparationState as State,
};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
#[path = "workflow_board_preparation_evaluate_tests.rs"]
mod tests;

struct Assessment {
    diagnostics: Vec<Diagnostic>,
    states: BTreeMap<Stage, State>,
}
impl Assessment {
    fn add(
        &mut self,
        stage: Stage,
        code: &str,
        path: Option<&str>,
        message: impl Into<String>,
        outcome: State,
    ) {
        self.states.insert(stage, outcome);
        if self.diagnostics.len() < 128 {
            self.diagnostics.push(Diagnostic {
                stage,
                code: code.into(),
                path: path.map(str::to_owned),
                message: message.into(),
            });
        }
    }
}
pub(crate) fn evaluate(
    model: &Model,
    downstream: &[Artifact],
    gate: Gate,
    criteria: &[String],
    observed: &BTreeMap<String, Option<String>>,
    approval_bound: &BTreeSet<String>,
) -> Readiness {
    let mut a = Assessment {
        diagnostics: vec![],
        states: BTreeMap::new(),
    };
    let artifacts: Vec<&Artifact> = model
        .spec_artifacts
        .iter()
        .chain(downstream.iter().filter(|_| gate == Gate::Plan))
        .collect();
    let mut ids = BTreeSet::new();
    let mut paths = BTreeMap::new();
    let mut declared = BTreeMap::new();
    assess_knowledge(model, observed, &mut declared, &mut a);
    for artifact in &artifacts {
        if !ids.insert(&artifact.id)
            || paths
                .insert(artifact.path.to_ascii_lowercase(), *artifact)
                .is_some()
        {
            a.add(
                artifact.stage,
                "duplicate_artifact",
                Some(&artifact.path),
                "Artifact IDs and paths must be unique",
                State::Contradictory,
            );
        }
        if (model
            .spec_artifacts
            .iter()
            .any(|s| std::ptr::eq(s, *artifact)))
            != artifact.stage.is_spec()
        {
            a.add(
                artifact.stage,
                "wrong_scope",
                Some(&artifact.path),
                "Plan preparation cannot replace governing context/requirements",
                State::Contradictory,
            );
        }
        observe(
            artifact.stage,
            &artifact.path,
            &artifact.digest,
            observed,
            &mut declared,
            &mut a,
        );
        for input in &artifact.inputs {
            observe(
                artifact.stage,
                &input.path,
                &input.digest,
                observed,
                &mut declared,
                &mut a,
            );
        }
    }
    assess_stages(model, &artifacts, gate, &declared, approval_bound, &mut a);
    for id in &model.unresolved_decision_ids {
        a.add(
            Stage::Requirements,
            "unresolved_decision",
            None,
            format!("Resolve governing decision {id}"),
            State::Missing,
        );
    }
    validate_content(&artifacts, &model.spec_artifacts, criteria, &mut a);
    let mut seen = BTreeSet::new();
    let mut active = BTreeSet::new();
    for artifact in &artifacts {
        visit(artifact, &paths, &mut active, &mut seen, &mut a);
    }
    Readiness {
        gate,
        ready: a.diagnostics.is_empty(),
        stages: Stage::ALL
            .into_iter()
            .map(|stage| StageReadiness {
                stage,
                state: a.states.get(&stage).copied().unwrap_or(State::Unassessed),
            })
            .collect(),
        diagnostics: a.diagnostics,
    }
}
fn assess_knowledge(
    model: &Model,
    observed: &BTreeMap<String, Option<String>>,
    declared: &mut BTreeMap<String, String>,
    a: &mut Assessment,
) {
    for source in &model.knowledge_sources {
        if source
            .path
            .to_ascii_lowercase()
            .starts_with(".legion-cli/wiki/")
            && !super::knowledge::reviewed(observed, &source.path, &source.digest)
        {
            a.add(
                Stage::Requirements,
                "wiki_knowledge_review_required",
                Some(&source.path),
                "CLI wiki knowledge requires a separately supported reviewed-provenance binding",
                State::Missing,
            );
        }
        observe(
            Stage::Context,
            &source.path,
            &source.digest,
            observed,
            declared,
            a,
        );
    }
}

fn observe(
    stage: Stage,
    path: &str,
    digest: &str,
    observed: &BTreeMap<String, Option<String>>,
    declared: &mut BTreeMap<String, String>,
    a: &mut Assessment,
) {
    if declared
        .insert(path.to_ascii_lowercase(), digest.into())
        .is_some_and(|prior| prior != digest)
    {
        a.add(
            stage,
            "conflicting_digest",
            Some(path),
            "Contradictory source content identities",
            State::Contradictory,
        );
    }
    match observed.get(path).and_then(Option::as_ref) {
        Some(actual) if actual == digest => {}
        Some(_) => a.add(
            stage,
            "stale_input",
            Some(path),
            "Observed content differs from the authored exact digest",
            State::Stale,
        ),
        None => a.add(
            stage,
            "missing_input",
            Some(path),
            "Required artifact or input is unavailable or unsafe to capture",
            State::Missing,
        ),
    }
}
fn validate_content(
    artifacts: &[&Artifact],
    spec_artifacts: &[Artifact],
    criteria: &[String],
    a: &mut Assessment,
) {
    let requirement_ids: BTreeSet<_> = artifacts
        .iter()
        .filter(|a| a.stage == Stage::Requirements)
        .filter_map(|a| a.fields.get("acceptanceIds"))
        .flat_map(|s| s.split(|c: char| c.is_whitespace() || c == ',' || c == ';'))
        .filter(|s| !s.is_empty())
        .collect();
    if criteria
        .iter()
        .any(|id| !requirement_ids.contains(id.as_str()))
        || requirement_ids
            .iter()
            .any(|id| !criteria.iter().any(|c| c == id))
    {
        a.add(
            Stage::Requirements,
            "criterion_coverage",
            None,
            "Requirements must reference exactly the current approved criterion set",
            State::Contradictory,
        );
    }
    for artifact in artifacts {
        let fields: &[&str] = match artifact.stage {
            Stage::Context => &["goal", "affectedPaths", "constraints", "assumptions"],
            Stage::Requirements => &[
                "outcomes",
                "invariants",
                "acceptanceIds",
                "qualityAttributes",
            ],
            Stage::DeliveryHandoff => &["installation", "recovery", "externalChecks", "operator"],
            _ => &[
                "decision",
                "interfaces",
                "failureCompatibility",
                "verification",
            ],
        };
        for field in fields {
            if artifact
                .fields
                .get(*field)
                .is_none_or(|v| v.trim().is_empty())
            {
                a.add(
                    artifact.stage,
                    "missing_field",
                    Some(&artifact.path),
                    format!("Required preparation field {field} is absent"),
                    State::Missing,
                );
            }
        }
        if !artifact.stage.is_spec() {
            for producer in spec_artifacts {
                if !artifact.inputs.iter().any(|i| {
                    i.path == producer.path
                        && i.digest == producer.digest
                        && i.producer.as_ref().is_some_and(|p| {
                            p.artifact_id == producer.id && p.version == producer.version
                        })
                }) {
                    a.add(
                        artifact.stage,
                        "missing_governing_input",
                        Some(&artifact.path),
                        format!(
                            "Must consume exact accepted Spec artifact {} version {}",
                            producer.id, producer.version
                        ),
                        State::Stale,
                    );
                }
            }
        }
    }
}
fn visit<'a>(
    artifact: &'a Artifact,
    paths: &BTreeMap<String, &'a Artifact>,
    active: &mut BTreeSet<&'a str>,
    seen: &mut BTreeSet<&'a str>,
    a: &mut Assessment,
) {
    if active.contains(artifact.id.as_str()) {
        a.add(
            artifact.stage,
            "cycle",
            Some(&artifact.path),
            "Preparation dependencies contain a cycle or self-dependency",
            State::Contradictory,
        );
        return;
    }
    if !seen.insert(&artifact.id) {
        return;
    }
    active.insert(&artifact.id);
    for input in &artifact.inputs {
        if let Some(producer) = paths.get(&input.path.to_ascii_lowercase()) {
            if input.digest != producer.digest
                || !input
                    .producer
                    .as_ref()
                    .is_some_and(|p| p.artifact_id == producer.id && p.version == producer.version)
            {
                a.add(
                    artifact.stage,
                    "stale_dependency",
                    Some(&input.path),
                    "Producer ID, version and digest must match the current exact artifact",
                    State::Stale,
                );
            }
            visit(producer, paths, active, seen, a);
        } else if input.producer.is_some() {
            a.add(
                artifact.stage,
                "missing_producer",
                Some(&input.path),
                "Referenced artifact producer is absent",
                State::Missing,
            );
        }
    }
    active.remove(artifact.id.as_str());
}

fn assess_stages(
    model: &Model,
    artifacts: &[&Artifact],
    gate: Gate,
    declared: &BTreeMap<String, String>,
    approval_bound: &BTreeSet<String>,
    a: &mut Assessment,
) {
    let mut decisions = BTreeMap::new();
    for decision in &model.stage_decisions {
        if decisions.insert(decision.stage, decision).is_some() {
            a.add(
                decision.stage,
                "duplicate_stage",
                None,
                "Stage applicability is contradictory or duplicated",
                State::Contradictory,
            );
        }
    }
    for stage in Stage::ALL {
        let Some(decision) = decisions.get(&stage) else {
            a.add(
                stage,
                "unassessed",
                None,
                "Explicit applicability is missing",
                State::Unassessed,
            );
            continue;
        };
        if decision.rationale.trim().is_empty() || decision.evidence_refs.is_empty() {
            a.add(
                stage,
                "ungrounded",
                None,
                "Applicability needs rationale and bound evidence or a labeled assumption",
                State::Unassessed,
            );
        }
        assess_evidence(stage, decision, declared, approval_bound, a);
        let producers: Vec<_> = artifacts.iter().filter(|a| a.stage == stage).collect();
        if decision.decision == Applicability::NotApplicable {
            if stage.is_spec() || !producers.is_empty() {
                a.add(
                    stage,
                    "contradictory_applicability",
                    None,
                    "Mandatory or artifact-producing stage cannot be not applicable",
                    State::Contradictory,
                );
            } else {
                a.states.entry(stage).or_insert(State::NotApplicable);
            }
        } else if gate == Gate::Spec && !stage.is_spec() {
            a.states.entry(stage).or_insert(State::NotDue);
        } else if producers.is_empty() {
            a.add(
                stage,
                "missing_artifact",
                None,
                "Required stage has no current artifact",
                State::Missing,
            );
        } else {
            a.states.entry(stage).or_insert(State::Current);
        }
    }
}

fn assess_evidence(
    stage: Stage,
    decision: &legion_contracts::workflow_board::WorkflowBoardPreparationStageDecision,
    declared: &BTreeMap<String, String>,
    approval_bound: &BTreeSet<String>,
    a: &mut Assessment,
) {
    for reference in &decision.evidence_refs {
        let trimmed = reference.trim();
        let assumption = trimmed
            .get(..11)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("assumption:"))
            && !trimmed[11..].trim().is_empty();
        let path = reference
            .split('#')
            .next()
            .unwrap_or(reference)
            .to_ascii_lowercase();
        if !assumption && !declared.contains_key(&path) && !approval_bound.contains(&path) {
            a.add(
                stage,
                "unbound_evidence",
                Some(reference),
                "Applicability evidence is not an exact bound input",
                State::Contradictory,
            );
        }
    }
}
