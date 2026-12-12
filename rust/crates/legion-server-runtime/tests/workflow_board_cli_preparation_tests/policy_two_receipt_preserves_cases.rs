use super::*;

#[test]
fn policy_two_receipt_preserves_explicit_method_without_acceptance_authority() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    source["acceptanceMappings"] = json!([{ "criterionId":"AC-01","taskIds":[],"notApplicableWhen":"External service unavailable","methods":[
      {"id":"manual-inspection","kind":"manual","procedure":"Inspect the real feature","expectedObservation":"Feature visible"},
      {"id":"external-report","kind":"external","procedure":"Review partner report","expectedObservation":"Partner confirms expected output"}
    ] }]);
    write_preparation(root, &source)?;
    let receipt = json!({"schemaVersion":"legion-cli-acceptance-receipt/v1","specId":"spec-integrity","planFingerprint":"a".repeat(64),"approvalId":"source-approval","productFingerprint":"b".repeat(64),"recordedAt":"2026-11-28T00:00:00Z","recordedBy":"original-reviewer","entries":[{"id":"AC-01","status":"not_applicable","methodId":"external-report","note":"Partner is unavailable","evidenceRef":"external:partner-report"}]});
    let mut yaml = String::new();
    for (key, value) in receipt.as_object().ok_or("receipt")? {
        writeln!(yaml, "{key}: {}", serde_json::to_string(value)?)?;
    }
    fs::write(root.join(".legion-cli/workflow/acceptance.yaml"), yaml)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let wire = serde_json::to_value(&preview)?;
    let passive = &wire["specManifest"][0]["acceptanceReceipt"];
    assert_eq!(passive["entries"][0]["methodId"], "external-report");
    assert_eq!(passive["entries"][0]["selectedMethod"]["kind"], "external");
    assert_eq!(
        passive["entries"][0]["selectedMethod"]["expectedObservation"],
        "Partner confirms expected output"
    );
    assert_eq!(passive["entries"][0]["boundary"], "unrecorded");
    assert_eq!(
        passive["entries"][0]["notApplicableWhen"],
        "External service unavailable"
    );
    assert_eq!(passive["sourceDocument"], receipt);
    assert_eq!(
        preview.spec_manifest[0]
            .preparation_review
            .as_ref()
            .ok_or("review")?
            .native_check_translations
            .len(),
        0
    );
    let mut missing_selection = receipt.clone();
    missing_selection["entries"][0]
        .as_object_mut()
        .ok_or("entry")?
        .remove("methodId");
    let mut yaml = String::new();
    for (key, value) in missing_selection.as_object().ok_or("receipt")? {
        writeln!(yaml, "{key}: {}", serde_json::to_string(value)?)?;
    }
    fs::write(root.join(".legion-cli/workflow/acceptance.yaml"), yaml)?;
    let changed = board.preview_cli_import(&preview_input()?)?;
    let changed_wire = serde_json::to_value(&changed)?;
    assert!(
        changed_wire["specManifest"][0]["acceptanceReceipt"]["entries"][0]["selectedMethod"]
            .is_null()
    );
    assert!(
        changed_wire["specManifest"][0]["acceptanceReceipt"]["diagnostics"]
            .to_string()
            .contains("selection_unresolved")
    );
    assert_ne!(preview.source_digest, changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest}),
    )?;
    assert!(
        board
            .apply_cli_import(&stale)
            .expect_err("receipt changed")
            .message
            .contains("changed since preview")
    );
    assert!(!preview.can_apply);
    assert!(!changed.can_apply);
    assert_eq!(
        orch.sink().db().lock().map_err(|_| "db")?.query_row(
            "SELECT COUNT(*) FROM workflow_board_cards",
            [],
            |row| row.get::<_, i64>(0)
        )?,
        0
    );
    Ok(())
}

#[test]
fn testing_method_preview_preserves_intent_and_diagnoses_task_mapping() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    strategy_tasks(root, true)?;
    fs::write(
        root.join(".legion-cli/tasks/TSK-foreign.md"),
        "---\nid: TSK-foreign\nspecId: another-spec\ntitle: Foreign task\nstatus: pending\ncontract: {filesAllowed: [src/foreign.ts]}\n---\n",
    )?;
    source["testingMethods"] = json!([
        {"taskId":" TSK-probe ","method":"regression-first","behavior":"Restart retains committed records","testInterface":"Existing restart integration test","limitations":["No external service exercised"]},
        {"taskId":"TSK-dependent","method":"existing-checks","behavior":"Old callers keep working","testInterface":"Compatibility suite","limitations":[]}
    ]);
    write_preparation(root, &source)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    let wire = serde_json::to_value(&before)?;
    let review = &wire["specManifest"][0]["preparationReview"];
    let methods = &review["testingMethodPreview"];
    assert_eq!(methods["methods"], source["testingMethods"]);
    assert_eq!(methods["evidenceBoundary"], "declared_methodology");
    assert_eq!(methods["diagnostics"], json!([]));
    assert_eq!(
        review["sourceDocument"]["testingMethods"],
        source["testingMethods"]
    );
    assert!(!before.can_apply);

    source["testingMethods"][0]["method"] = json!("test-first");
    write_preparation(root, &source)?;
    let changed = board.preview_cli_import(&preview_input()?)?;
    assert_ne!(before.source_digest, changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(json!({
        "projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":before.source_digest
    }))?;
    let stale_error = board.apply_cli_import(&stale).expect_err("method changed");
    assert!(
        stale_error.message.contains("changed since preview"),
        "{stale_error}"
    );

    source["testingMethods"] = json!([
        {"taskId":"TSK-probe","method":"test-first","behavior":"Records survive","testInterface":"Restart test","limitations":[]},
        {"taskId":" TSK-probe ","method":"existing-checks","behavior":"Compatibility holds","testInterface":"Compatibility suite","limitations":[]},
        {"taskId":"TSK-foreign","method":"regression-first","behavior":"Unknown owner","testInterface":"Unknown test","limitations":[]},
        {"taskId":"TSK-dependent","method":"automatic-success","behavior":"Unsupported method","testInterface":"Unknown test","limitations":[]},
        {"taskId":"TSK-dependent","method":"existing-checks","behavior":" ","testInterface":"Existing suite","limitations":[]}
    ]);
    write_preparation(root, &source)?;
    let invalid = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let review = &invalid["specManifest"][0]["preparationReview"];
    let methods = &review["testingMethodPreview"];
    for code in [
        "duplicate_task",
        "unknown_task",
        "method_structure",
        "blank_text",
    ] {
        assert!(
            methods["diagnostics"].to_string().contains(code),
            "{methods}"
        );
    }
    assert_eq!(methods["methods"].as_array().ok_or("methods")?.len(), 4);
    assert_eq!(
        review["sourceDocument"]["testingMethods"],
        source["testingMethods"]
    );
    assert_eq!(methods["evidenceBoundary"], "declared_methodology");

    source["testingMethods"] = Value::Null;
    write_preparation(root, &source)?;
    let malformed = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    assert!(
        malformed["specManifest"][0]["preparationReview"]["testingMethodPreview"]["diagnostics"]
            .to_string()
            .contains("method_structure")
    );
    source
        .as_object_mut()
        .ok_or("source")?
        .remove("testingMethods");
    write_preparation(root, &source)?;
    let absent = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    assert!(
        absent["specManifest"][0]["preparationReview"]
            .get("testingMethodPreview")
            .is_none()
    );
    Ok(())
}

#[test]
fn outcomes_strategy_proposes_complete_native_groups_without_approval() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    fs::write(
        root.join(".legion-cli/specs/spec-integrity/SPEC.md"),
        "---\nacceptance: [{id: AC-01, statement: Preserve records}, {id: AC-02, statement: Read records}]\n---\nExact outcomes\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/tasks"))?;
    for id in ["store", "read"] {
        fs::write(
            root.join(format!(".legion-cli/tasks/{id}.md")),
            format!(
                "---\nid: {id}\nspecId: spec-integrity\ncontract: {{filesAllowed: [src/{id}.ts]}}\n---\nExact task\n"
            ),
        )?;
    }
    source["strategy"] = json!({"kind":"outcomes","rationale":"Keep storage and reading separately inspectable.","outcomes":[
        {"id":"store-result","statement":"Records survive restart.","acceptanceIds":["AC-01"],"taskIds":["store"]},
        {"id":"read-result","statement":"Stored records can be read.","acceptanceIds":["AC-02"],"taskIds":["read"]}
    ]});
    let complete_strategy = source["strategy"].clone();
    write_preparation(root, &source)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let strategy = preview.spec_manifest[0]
        .preparation_review
        .as_ref()
        .and_then(|review| review.strategy_preview.as_ref())
        .ok_or("typed strategy")?;
    let proposal = strategy
        .native_plan_strategy_proposal
        .as_ref()
        .ok_or("native outcome proposal")?;
    assert_eq!(
        proposal.strategy,
        legion_contracts::workflow_board::WorkflowBoardPlanningStrategy::Outcomes
    );
    assert_eq!(proposal.granularity, None);
    assert_eq!(
        proposal.strategy_rationale,
        "Keep storage and reading separately inspectable."
    );
    assert_eq!(
        proposal.authority_boundary,
        legion_contracts::workflow_board::WorkflowBoardCliStrategyProposalBoundary::ProposalOnly
    );
    let groups = proposal
        .strategy_metadata
        .outcomes()
        .ok_or("typed groups")?;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].id, "store-result");
    assert_eq!(groups[0].statement, "Records survive restart.");
    assert_eq!(groups[0].criterion_ids, ["AC-01"]);
    assert_eq!(groups[0].task_ids, ["store"]);
    assert_eq!(groups[1].id, "read-result");
    assert_eq!(groups[1].statement, "Stored records can be read.");
    assert_eq!(groups[1].criterion_ids, ["AC-02"]);
    assert_eq!(groups[1].task_ids, ["read"]);
    assert!(!preview.can_apply);
    let refused = board.apply_cli_import(&serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest}))?).expect_err("proposal has no takeover authority");
    assert!(refused.message.contains("no native semantic mapping"));
    for invalid in [json!(["unknown"]), json!([]), json!(["store", "store"])] {
        source["strategy"]["outcomes"][0]["taskIds"] = invalid;
        write_preparation(root, &source)?;
        let invalid = board.preview_cli_import(&preview_input()?)?;
        let strategy = invalid.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|review| review.strategy_preview.as_ref())
            .ok_or("invalid typed strategy")?;
        assert_eq!(strategy.native_plan_strategy_proposal, None);
        assert!(
            strategy
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.contains("native_outcome_scope"))
        );
    }

    source["strategy"] = complete_strategy;
    let path = root.join(".legion-cli/tasks/store.md");
    fs::write(
        &path,
        fs::read_to_string(&path)?.replace("specId: spec-integrity", "specId: foreign-spec"),
    )?;
    write_preparation(root, &source)?;
    let foreign = board.preview_cli_import(&preview_input()?)?;
    let strategy = foreign.spec_manifest[0]
        .preparation_review
        .as_ref()
        .and_then(|review| review.strategy_preview.as_ref())
        .ok_or("foreign scope")?;
    assert_eq!(strategy.native_plan_strategy_proposal, None);
    assert!(
        strategy
            .diagnostics
            .iter()
            .any(|message| message.contains("unknown current task store"))
    );
    Ok(())
}

#[test]
fn strategy_preview_preserves_outcomes_probe_order_and_retirement_identity() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    source["strategy"] = json!({"kind":"risk-first","outcomes":[{"id":"outcome-restart","statement":"Retain records across restart","acceptanceIds":["AC-01"],"taskIds":["TSK-probe","TSK-dependent"]}],"risk":{"uncertainty":"Does restart lose records?","probeTaskId":"TSK-probe","dependentTaskIds":["TSK-dependent"]}});
    strategy_tasks(root, false)?;
    write_preparation(root, &source)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    assert_eq!(
        before.spec_manifest[0]
            .preparation_review
            .as_ref()
            .and_then(|review| review.strategy_preview.as_ref())
            .and_then(|strategy| strategy.native_plan_strategy_proposal.as_ref()),
        None
    );
    let wire = serde_json::to_value(&before)?;
    let strategy = &wire["specManifest"][0]["preparationReview"]["strategyPreview"];
    assert_eq!(strategy["strategy"]["risk"]["probeTaskId"], "TSK-probe");
    assert!(strategy["strategy"]["rationale"].is_null());
    assert!(strategy["strategy"]["granularity"].is_null());
    assert!(strategy["diagnostics"].to_string().contains("risk_order"));
    strategy_tasks(root, true)?;
    let ordered = board.preview_cli_import(&preview_input()?)?;
    let ordered_wire = serde_json::to_value(&ordered)?;
    assert!(
        !ordered_wire["specManifest"][0]["preparationReview"]["strategyPreview"]["diagnostics"]
            .to_string()
            .contains("risk_order")
    );
    fs::write(root.join("consumer-transition.md"), "Consumer migrated")?;
    source["strategy"]["kind"] = json!("expand-contract");
    source["strategy"]["rationale"] = json!("Maintain compatibility");
    source["strategy"]["migration"] = json!({"compatibility":"Retain old entry point","transition":"Observe upgraded consumer","retirementTaskIds":["TSK-dependent"],"prerequisites":[{"path":"consumer-transition.md","digest":digest(b"Consumer migrated")}]});
    write_preparation(root, &source)?;
    let migration = board.preview_cli_import(&preview_input()?)?;
    let migration_wire = serde_json::to_value(&migration)?;
    let strategy = &migration_wire["specManifest"][0]["preparationReview"]["strategyPreview"];
    assert_eq!(
        strategy["strategy"]["migration"]["retirementTaskIds"][0],
        "TSK-dependent"
    );
    assert_eq!(
        strategy["strategy"]["migration"]["transition"],
        "Observe upgraded consumer"
    );
    assert_eq!(strategy["prerequisites"][0]["status"], "matches");
    fs::write(root.join("consumer-transition.md"), "Consumer not migrated")?;
    let changed = board.preview_cli_import(&preview_input()?)?;
    let changed_wire = serde_json::to_value(&changed)?;
    assert_eq!(
        changed_wire["specManifest"][0]["preparationReview"]["strategyPreview"]["prerequisites"][0]
            ["status"],
        "mismatch"
    );
    assert_ne!(migration.source_digest, changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":migration.source_digest}),
    )?;
    assert!(
        board
            .apply_cli_import(&stale)
            .expect_err("prerequisite changed")
            .message
            .contains("changed since preview")
    );
    source["strategy"]["outcomes"][0]["acceptanceIds"] = json!(["unknown-criterion"]);
    source["strategy"]["outcomes"][0]["taskIds"] = json!(["unknown-task"]);
    source["strategy"]["migration"]["retirementTaskIds"] = json!(["unknown-retirement"]);
    source["strategy"]["migration"]["prerequisites"] = json!([{"path":"missing-transition.md","digest":digest(b"missing")},{"path":"../outside.md","digest":digest(b"outside")}]);
    write_preparation(root, &source)?;
    let invalid = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let invalid_strategy = &invalid["specManifest"][0]["preparationReview"]["strategyPreview"];
    for code in ["unknown_criterion", "unknown_task", "unknown_retirement"] {
        assert!(invalid_strategy["diagnostics"].to_string().contains(code));
    }
    assert_eq!(
        invalid_strategy["prerequisites"][0]["status"],
        "unavailable"
    );
    assert_eq!(invalid_strategy["prerequisites"][1]["status"], "invalid");
    assert_eq!(
        invalid["specManifest"][0]["preparationReview"]["sourceDocument"]["strategy"],
        source["strategy"]
    );
    assert!(!changed.can_apply);
    Ok(())
}
