use super::*;
use legion_contracts::workflow_board::{
    WorkflowBoardCliPlanObligationsSchema, WorkflowBoardCliPlanSourceObligation,
    WorkflowBoardCliPlanSourceObligationKind,
};

fn fixture() -> (Value, Plan, Manifest) {
    let source = json!({"kind":"expand-contract","rationale":"Retain compatibility before retirement","granularity":"balanced","outcomes":[],"migration":{"compatibility":"Keep old protocol","transition":"Move consumers","retirementTaskIds":["retire"],"prerequisites":[{"path":"consumer.md","digest":"a".repeat(64)}]}});
    let proposal = crate::workflow_board_repo::cli_adoption_strategy::map_source_strategy(&source)
        .expect("source projection");
    assert!(proposal.strategy_metadata.compatibility_task_ids.is_none());
    assert!(proposal.strategy_metadata.transition_task_ids.is_none());
    assert!(proposal.strategy_metadata.retirement_prereq.is_none());
    assert_eq!(
        proposal
            .strategy_metadata
            .retirement_gate()
            .expect("source inputs")
            .task_checks,
        []
    );
    let mut metadata = json!(proposal.strategy_metadata);
    metadata["compatibilityTaskIds"] = json!(["compat"]);
    metadata["transitionTaskIds"] = json!(["transition"]);
    metadata["retirementPrereq"] = json!("Both consumers pass their exact Checks");
    metadata["retirementGate"]["taskChecks"] = json!([{"taskId":"compat","checkId":"compat-check","expectedExitCode":0},{"taskId":"transition","checkId":"transition-check","expectedExitCode":0}]);
    let plan: Plan = serde_json::from_value(json!({"lenses":[],"alternatives":[],"alternativesRevisionCount":0,"selectedAlternativeId":null,"selectionRationale":null,"strategy":"expand-contract","strategyRationale":proposal.strategy_rationale,"strategyMetadata":metadata,"granularity":"balanced","tasks":[{"taskId":"compat","title":"Keep protocol","filesAllowed":["compat.rs"],"testingMethod":"existing-checks","verificationCommands":[["check-compat"]]},{"taskId":"transition","title":"Move consumers","filesAllowed":["transition.rs"],"testingMethod":"existing-checks","verificationCommands":[["check-transition"]]},{"taskId":"retire","title":"Retire protocol","filesAllowed":["retire.rs"],"testingMethod":"existing-checks","blockedBy":["compat","transition"]}],"checks":[{"id":"compat-check","criterionId":"AC-01","ownerTaskId":"compat","argv":["check-compat"],"description":"exit code 0"},{"id":"transition-check","criterionId":"AC-01","ownerTaskId":"transition","argv":["check-transition"],"description":"exit code 0"}],"acMappings":[],"planDigest":null,"tasksDigest":null,"updatedAt":"now"})).expect("Plan");
    let mut rows = vec![
        ("strategy".into(), field(Some(&source))),
        ("strategy/kind".into(), field(source.get("kind"))),
        (
            "strategy/granularity".into(),
            field(source.get("granularity")),
        ),
        ("strategy/outcomes".into(), source["outcomes"].clone()),
        ("strategy/migration".into(), source["migration"].clone()),
    ];
    for key in [
        "compatibility",
        "transition",
        "retirementTaskIds",
        "prerequisites",
    ] {
        rows.push((
            format!("strategy/migration/{key}"),
            field(source["migration"].get(key)),
        ));
    }
    rows.push((
        "strategy/migration/prerequisites/0".into(),
        source["migration"]["prerequisites"][0].clone(),
    ));
    let manifest = Manifest {
        schema_version: WorkflowBoardCliPlanObligationsSchema::V1,
        source_digest: String::new(),
        proposal_digest: String::new(),
        spec_id: String::new(),
        selected_spec: None,
        unavailable_count: 0,
        digest: String::new(),
        obligations: rows
            .into_iter()
            .map(|(key, payload)| WorkflowBoardCliPlanSourceObligation {
                kind: WorkflowBoardCliPlanSourceObligationKind::StrategyPrerequisite,
                key,
                payload: Some(payload),
                digest: String::new(),
                source_refs: vec![],
                blockers: vec![],
            })
            .collect(),
    };
    (source, plan, manifest)
}

#[test]
fn exact_source_requires_explicit_roles_and_independent_checks() {
    let (_, plan, manifest) = fixture();
    let mut covered = BTreeSet::new();
    validate(None, &plan, &manifest, &mut covered, false).expect("exact augmented migration");
    assert_eq!(covered.len(), manifest.obligations.len());
    let original = json!(plan);
    for (pointer, value) in [
        ("/strategyMetadata/compatibilityTaskIds", json!(null)),
        ("/strategyMetadata/retirementPrereq", json!(null)),
        ("/strategyMetadata/retirementGate", json!(null)),
        (
            "/strategyMetadata/retirementGate/taskChecks/1/checkId",
            json!("compat-check"),
        ),
        (
            "/strategyMetadata/retirementGate/taskChecks/1/expectedExitCode",
            json!(1),
        ),
        ("/checks/1/ownerTaskId", json!("compat")),
        ("/checks/1/argv", json!(["different-source"])),
        ("/tasks/2/blockedBy", json!(["compat"])),
        (
            "/strategyMetadata/retirementGate/prerequisiteInputs/0/digest",
            json!(format!("sha256:{}", "b".repeat(64))),
        ),
        (
            "/strategyMetadata/compatibilityWindow",
            json!("Changed compatibility"),
        ),
        (
            "/strategyMetadata/transitionStep",
            json!("Changed transition"),
        ),
    ] {
        let mut changed = original.clone();
        *changed.pointer_mut(pointer).expect("fixture pointer") = value;
        let changed: Plan = serde_json::from_value(changed).expect("typed changed Plan");
        assert!(
            validate(None, &changed, &manifest, &mut BTreeSet::new(), false).is_err(),
            "{pointer}"
        );
    }
    let mut altered = manifest;
    altered
        .obligations
        .iter_mut()
        .find(|r| r.key.ends_with("prerequisites/0"))
        .expect("input")
        .payload = Some(json!({"path":"consumer.md","digest":"different"}));
    assert!(validate(None, &plan, &altered, &mut BTreeSet::new(), false).is_err());
}

#[test]
fn pending_source_is_only_prospective_and_never_invents_augmentation() {
    let (mut source, mut plan, manifest) = fixture();
    let proposal = crate::workflow_board_repo::cli_adoption_strategy::map_source_strategy(&source)
        .expect("source");
    plan.strategy_metadata = Some(proposal.strategy_metadata);
    validate(None, &plan, &manifest, &mut BTreeSet::new(), true).expect("source only prospective");
    assert!(validate(None, &plan, &manifest, &mut BTreeSet::new(), false).is_err());
    plan.strategy_metadata
        .as_mut()
        .expect("metadata")
        .compatibility_task_ids = Some(vec!["compat".into()]);
    assert!(
        validate(None, &plan, &manifest, &mut BTreeSet::new(), true).is_err(),
        "partial native facts cannot qualify as untouched source"
    );
    for invalid in ["../consumer.md", "consumer\\contract.md", "/consumer.md"] {
        source["migration"]["prerequisites"][0]["path"] = json!(invalid);
        assert!(
            crate::workflow_board_repo::cli_adoption_strategy::map_source_strategy(&source)
                .is_err()
        );
    }
    source["migration"]["prerequisites"][0]["path"] = json!("consumer.md");
    source["migration"]["prerequisites"][0]["digest"] = json!("unknown");
    assert!(
        crate::workflow_board_repo::cli_adoption_strategy::map_source_strategy(&source).is_err()
    );
}
