use super::*;

#[test]
fn plan_artifact_inputs_and_source_version_absence_remain_distinct_from_native_proposal()
-> Result<(), Box<dyn std::error::Error>> {
    let artifact = json!({"stage":"architecture","path":"architecture.md","digest":"source","inputs":[{"path":"requirements.md","digest":"exact","producer":{"artifactId":"requirements","version":4}}],"fields":{"rationale":"Keep exact producer"}});
    let mut review: Review = serde_json::from_value(
        json!({"schemaVersion":"legion-cli-workflow-preparation/v1","assessment":{"schemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"spec","inputFingerprint":"source","stageDecisions":[],"unresolvedDecisions":[]},"specArtifacts":[],"planArtifacts":[]}),
    )?;
    review.source_document = json!({"planArtifacts":[artifact]});
    let proposal: Proposal = serde_json::from_value(
        json!({"source":{"path":"preparation.yaml","digest":hash(b"preparation"),"schemaVersion":"legion-cli-workflow-preparation/v1","assessmentSchemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"spec","inputFingerprint":"source"},"artifactIdentityRule":"initial-native-version-1","specPreparationObligations":null,"planPreparationArtifacts":[{"id":"architecture","version":1,"stage":"architecture","path":"architecture.md","digest":hash(b"architecture"),"inputs":[],"fields":{}}],"specReadiness":null,"planReadiness":null,"knowledgeSources":[],"diagnostics":[],"requiresNativeApproval":true}),
    )?;
    let mut rows = Builder::default();
    add_artifacts(&mut rows, &review, &proposal, &[])?;
    let version = rows
        .rows
        .iter()
        .find(|row| row.key == "planArtifacts/0/version")
        .ok_or("version row")?;
    assert_eq!(version.payload, Some(json!({"present":false})));
    assert!(unavailable(version));
    let artifact_row = rows
        .rows
        .iter()
        .find(|row| row.key == "planArtifacts/0")
        .and_then(|row| row.payload.as_ref())
        .ok_or("artifact row")?;
    assert_eq!(
        artifact_row.pointer("/nativeProposals/0/version"),
        Some(&json!(1))
    );
    assert_eq!(artifact_row.get("source"), Some(&artifact));
    assert_eq!(
        rows.rows
            .iter()
            .find(|row| row.key == "planArtifacts/0/inputs/0")
            .and_then(|row| row.payload.as_ref()),
        artifact.pointer("/inputs/0")
    );
    Ok(())
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "Keeps source contract fields and their native obligation assertions together"
)]
fn scanned_task_obligations_keep_owner_hierarchy_scope_commands_and_missing_method()
-> Result<(), Box<dyn std::error::Error>> {
    let temp = tempfile::tempdir()?;
    std::fs::create_dir(temp.path().join("tasks"))?;
    let text = "---\nid: task\nspecId: selected\nparentId: parent\nblockedBy: [dependency]\nblocks: [dependent]\ncontract:\n  filesAllowed: [src/a.rs]\n  filesForbidden: [secret.txt]\n  verificationCommands: [\"cargo test exact\"]\n---\nTask body\n";
    std::fs::write(temp.path().join("tasks/task.md"), text)?;
    let (execution, _, _) = crate::workflow_board_cli_scan_meta::parse_execution_state(
        temp.path(),
        ".legion-cli",
        None,
    );
    let mut captured = vec![];
    let (tasks, _) = crate::workflow_board_cli_scan_tasks::scan_tasks(
        temp.path(),
        ".legion-cli",
        &execution,
        None,
        &mut captured,
    )?;
    let task = tasks.first().ok_or("scanned task")?;
    assert_eq!(
        task.testing_method,
        legion_contracts::workflow_board::WorkflowBoardTaskTestingMethod::TestFirst
    );
    let mut rows = Builder::default();
    let refs = vec![Source {
        path: captured[0].0.clone(),
        digest: hash(&captured[0].1),
    }];
    add_task_fields(&mut rows, task, &json!({}), "task", &refs)?;
    let payload = |key: &str| {
        rows.rows
            .iter()
            .find(|row| row.key == key)
            .and_then(|row| row.payload.as_ref())
    };
    assert_eq!(
        payload("task/specId"),
        Some(&json!({"present":true,"value":"selected"}))
    );
    assert_eq!(
        payload("task/parentId"),
        Some(&json!({"present":true,"value":"parent"}))
    );
    assert_eq!(
        payload("task/blockedBy"),
        Some(&json!({"present":true,"value":["dependency"]}))
    );
    assert_eq!(
        payload("task/blocks"),
        Some(&json!({"present":true,"value":["dependent"]}))
    );
    assert_eq!(
        payload("task/contract/filesAllowed"),
        Some(&json!({"present":true,"value":["src/a.rs"]}))
    );
    assert_eq!(
        payload("task/contract/filesForbidden"),
        Some(&json!({"present":true,"value":["secret.txt"]}))
    );
    assert_eq!(
        payload("task/contract/verificationCommands"),
        Some(&json!({"present":true,"value":["cargo test exact"]}))
    );
    let testing = rows
        .rows
        .iter()
        .find(|row| row.key == "task/testing")
        .ok_or("testing row")?;
    assert!(
        testing
            .blockers
            .iter()
            .any(|blocker| blocker.code == "source_field_absent")
    );
    assert!(
        testing
            .payload
            .as_ref()
            .is_some_and(|value| value.get("taskDeclarations").is_none())
    );
    assert!(rows.rows.iter().all(|row| row.source_refs == refs));
    let mut declared = task.clone();
    declared.source_document["testingMethod"] = json!("existing-checks");
    declared.source_document["testingIntent"] =
        json!({"behavior":"Declared behavior","testInterface":"Exact suite"});
    let mut explicit = Builder::default();
    add_task_fields(&mut explicit, &declared, &json!({}), "task", &refs)?;
    let intent = explicit
        .rows
        .iter()
        .find(|row| row.key == "task/testing")
        .and_then(|row| row.payload.as_ref())
        .ok_or("explicit intent")?;
    assert_eq!(
        intent.pointer("/taskDeclarations/testingMethod"),
        Some(&json!("existing-checks"))
    );
    assert_eq!(
        intent.pointer("/taskDeclarations/testingIntent"),
        declared.source_document.get("testingIntent")
    );
    Ok(())
}

#[test]
fn strategy_preserves_absent_granularity_and_exact_probe_retirement_prerequisites()
-> Result<(), Box<dyn std::error::Error>> {
    let source = json!({"strategy":{"kind":"risk-first","risk":{"uncertainty":"Restart retention","probeTaskId":"probe","dependentTaskIds":["dependent"]},"migration":{"retirementTaskIds":["retire"],"prerequisites":[{"path":"consumer.md","digest":"exact","inputIds":["consumer-ready"]}]}}});
    let mut rows = Builder::default();
    add_strategy(&mut rows, &source, &[])?;
    let granularity = rows
        .rows
        .iter()
        .find(|row| row.key == "strategy/granularity")
        .ok_or("granularity row")?;
    assert_eq!(granularity.payload, Some(json!({"present":false})));
    assert!(
        granularity
            .blockers
            .iter()
            .any(|blocker| blocker.code == "source_field_absent")
    );
    let probe = rows
        .rows
        .iter()
        .find(|row| row.key == "strategy/risk/probeTaskId")
        .ok_or("probe row")?;
    assert_eq!(probe.payload, Some(json!({"present":true,"value":"probe"})));
    assert!(
        rows.rows
            .iter()
            .any(|row| row.key == "strategy/risk/probeExitCriterion" && unavailable(row))
    );
    let prerequisite = rows
        .rows
        .iter()
        .find(|row| row.key == "strategy/migration/prerequisites/0")
        .ok_or("prerequisite row")?;
    assert_eq!(
        prerequisite.payload,
        source
            .pointer("/strategy/migration/prerequisites/0")
            .cloned()
    );
    assert!(rows.rows.iter().all(|row| !row.blockers.is_empty()));
    Ok(())
}

#[test]
fn methods_keep_alternatives_procedures_assurance_and_applicability_without_activation()
-> Result<(), Box<dyn std::error::Error>> {
    let method = json!({"criterionId":"AC-1","methods":[{"id":"manual","kind":"manual","procedure":{"kind":"manual","steps":["Observe actual behavior"]},"assurance":"declared","notApplicableWhen":"Feature disabled"},{"id":"external","externalSource":"human","procedure":"Obtain signed result"}],"selectedMethodId":"external"});
    let source = json!({"acceptanceMappings":[method],"testingMethods":[{"taskId":"task","method":"existing-checks","limitations":["Legacy suite only"]}],"assessment":{"stageDecisions":[{"stage":"testing","applicable":false,"reason":"No behavior change"}]}});
    let mut rows = Builder::default();
    add_methods(&mut rows, &source, &[])?;
    assert_eq!(
        rows.rows
            .iter()
            .find(|row| row.key == "acceptanceMappings/0")
            .and_then(|row| row.payload.as_ref()),
        source.pointer("/acceptanceMappings/0")
    );
    assert_eq!(
        rows.rows
            .iter()
            .find(|row| row.key == "testingMethods/0")
            .and_then(|row| row.payload.as_ref()),
        source.pointer("/testingMethods/0")
    );
    assert!(rows.rows.iter().all(|row| {
        row.blockers
            .iter()
            .any(|blocker| blocker.code == "native_plan_mapping_required")
    }));
    Ok(())
}

#[test]
fn bounded_manifest_keeps_exact_overflow_digest_and_absence_blockers()
-> Result<(), Box<dyn std::error::Error>> {
    let mut rows = Builder::default();
    let oversized = json!({"raw":"x".repeat(17*1024)});
    rows.add(
        Kind::Task,
        "large-task".into(),
        oversized.clone(),
        &[],
        false,
    )?;
    assert_eq!(rows.rows[0].digest, hash(&encode(&oversized)?));
    assert!(rows.rows[0].payload.is_none());
    rows.field(Kind::TaskContract, "task/filesForbidden", None, &[])?;
    for index in 0..300 {
        rows.add(
            Kind::Task,
            format!("task/{index}"),
            json!({"index":index}),
            &[],
            false,
        )?;
    }
    let mut manifest = Manifest {
        schema_version: Schema::V1,
        source_digest: hash(b"source"),
        proposal_digest: hash(b"proposal"),
        spec_id: "spec".into(),
        selected_spec: None,
        obligations: rows.rows,
        unavailable_count: 0,
        digest: String::new(),
    };
    let omitted = rows.omitted;
    let expected = hash(&encode(&omitted)?);
    bound(&mut manifest, omitted)?;
    assert!(manifest.obligations.len() <= 256);
    assert!(encode(&manifest)?.len() <= 256 * 1024);
    let overflow = manifest
        .obligations
        .iter()
        .find(|row| row.key == "manifest/unavailable")
        .ok_or("overflow row")?;
    assert_eq!(
        overflow
            .payload
            .as_ref()
            .and_then(|value| value.get("omittedDigest")),
        Some(&json!(expected))
    );
    assert!(manifest.unavailable_count > 1);
    Ok(())
}
