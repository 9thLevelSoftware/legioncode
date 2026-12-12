use super::*;
#[test]
fn exact_criterion_equivalence_refuses_extra_semantics_and_changed_applicability() -> Result<()> {
    let criteria = vec![Criterion {
        kind: None,
        priority: None,
        id: "AC-1".into(),
        text: "Persists".into(),
        not_applicable_when: Some("Feature disabled".into()),
    }];
    let exact = json!({"id":"AC-1","statement":"Persists","notApplicableWhen":"Feature disabled"});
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
