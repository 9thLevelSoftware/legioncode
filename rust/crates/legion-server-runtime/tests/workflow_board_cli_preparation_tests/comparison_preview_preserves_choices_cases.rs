use super::*;

#[test]
fn comparison_preview_preserves_choices_history_and_refuses_missing_meaning() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    let mut comparison = comparison_source();
    source["comparisons"] = json!([comparison]);
    let discuss_dir = root.join(".legion-cli/discuss");
    fs::create_dir_all(&discuss_dir)?;
    fs::write(
        discuss_dir.join("DISCUSS.md"),
        "---\nschemaVersion: legion-cli-discuss/v1\ndecisions: [{\"id\":\"D-store\",\"statement\":\"Where do records live?\",\"status\":\"proposed\"}]\n---\nCanonical decisions\n",
    )?;
    let history_dir = root.join(".legion-cli/workflow/spec-integrity/comparison-history");
    fs::create_dir_all(&history_dir)?;
    let history_path = history_dir.join(format!("{}.yaml", "a".repeat(64)));
    fs::write(&history_path, serde_json::to_string(&comparison)?)?;
    write_preparation(root, &source)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    let wire = serde_json::to_value(&before)?;
    let preview = &wire["specManifest"][0]["preparationReview"]["comparisonPreview"];
    assert_original_comparison_preview(preview, &source, &comparison, &history_path)?;
    assert!(!before.can_apply);

    comparison["selectedOptionId"] = json!(" local ");
    comparison["rationale"] = json!("Offline availability is required");
    comparison["revisionCount"] = json!(1);
    source["comparisons"] = json!([comparison]);
    write_preparation(root, &source)?;
    let selected = board.preview_cli_import(&preview_input()?)?;
    let selected_wire = serde_json::to_value(&selected)?;
    assert_eq!(
        selected_wire["specManifest"][0]["preparationReview"]["comparisonPreview"]["comparisons"],
        source["comparisons"]
    );
    assert_ne!(before.source_digest, selected.source_digest);
    fs::write(&history_path, "{\"invalid\":true}")?;
    let history_changed = board.preview_cli_import(&preview_input()?)?;
    assert_ne!(selected.source_digest, history_changed.source_digest);
    let stale: WorkflowBoardApplyCliImportInput = serde_json::from_value(
        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":selected.source_digest}),
    )?;
    assert!(
        board
            .apply_cli_import(&stale)
            .expect_err("history changed")
            .message
            .contains("changed since preview")
    );

    source["comparisons"][0]["decisionId"] = json!("unknown-decision");
    source["comparisons"][0]["stageId"] = json!("unknown-stage");
    source["comparisons"][0]["selectedOptionId"] = json!("unknown-option");
    source["comparisons"][0]["rationale"] = Value::Null;
    source["comparisons"][0]["alternatives"][1]["behavior"] =
        source["comparisons"][0]["alternatives"][0]["behavior"].clone();
    let repeated = source["comparisons"][0].clone();
    source["comparisons"] = json!([repeated.clone(), repeated]);
    write_preparation(root, &source)?;
    let invalid = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    assert_invalid_comparison_preview(&invalid, &source);
    source
        .as_object_mut()
        .ok_or("source")?
        .remove("comparisons");
    write_preparation(root, &source)?;
    fs::write(&history_path, "alternatives: [unterminated")?;
    let history_only = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let preview = &history_only["specManifest"][0]["preparationReview"]["comparisonPreview"];
    assert_eq!(preview["comparisons"], json!([]));
    assert_eq!(
        preview["history"][0]["sourceText"],
        "alternatives: [unterminated"
    );
    for index in 0..33 {
        fs::write(history_dir.join(format!("revision-{index}.yaml")), "{}")?;
    }
    let bounded = serde_json::to_value(board.preview_cli_import(&preview_input()?)?)?;
    let preview = &bounded["specManifest"][0]["preparationReview"]["comparisonPreview"];
    assert_eq!(preview["historyTruncated"], true);
    assert!(preview["diagnostics"].to_string().contains("32 entries"));
    Ok(())
}

#[test]
fn selected_spec_tasks_exclude_foreign_and_refuse_ambiguous_ownership() -> TestResult {
    let (_tmp, _orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    preparation(root)?;
    fs::create_dir_all(root.join(".legion-cli/specs/foreign-spec"))?;
    fs::write(
        root.join(".legion-cli/specs/foreign-spec/SPEC.md"),
        "# Foreign spec\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/tasks"))?;
    let selected = "---\nid: selected-task\nspecId: spec-integrity\ntitle: Selected\ncontract: {filesAllowed: [src/selected.rs]}\n---\nSelected task\n";
    let foreign = "---\nid: foreign-task\nspecId: foreign-spec\ntitle: Foreign\ncontract: {filesAllowed: [src/foreign.rs]}\n---\nForeign task\n";
    let selected_path = root.join(".legion-cli/tasks/selected-file.md");
    fs::write(&selected_path, selected)?;
    fs::write(root.join(".legion-cli/tasks/foreign-file.md"), foreign)?;
    let before = board.preview_cli_import(&preview_input()?)?;
    assert_eq!(
        before
            .tasks
            .iter()
            .map(|task| task.id.as_str())
            .collect::<Vec<_>>(),
        ["selected-task"]
    );
    fs::write(
        &selected_path,
        selected.replace("specId: spec-integrity\n", ""),
    )?;
    let ambiguous = board.preview_cli_import(&preview_input()?)?;
    assert!(!ambiguous.can_apply);
    assert!(
        ambiguous
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("selected-file.md: specId"))
    );
    let apply = |digest: &str| -> Result<WorkflowBoardApplyCliImportInput, serde_json::Error> {
        serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":digest,"modelSelection":support::replay_model()}),
        )
    };
    assert!(
        board
            .apply_cli_import(&apply(&ambiguous.source_digest)?)
            .is_err()
    );
    fs::write(
        &selected_path,
        selected.replace(
            "title: Selected",
            "blockedBy: [foreign-task]\ntitle: Selected",
        ),
    )?;
    let wrong_ref = board.preview_cli_import(&preview_input()?)?;
    assert!(
        wrong_ref
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("selected-file.md: blockedBy"))
    );
    fs::write(&selected_path, selected)?;
    fs::write(
        root.join(".legion-cli/tasks/foreign-file.md"),
        format!("{foreign}Changed foreign content\n"),
    )?;
    let current = board.preview_cli_import(&preview_input()?)?;
    assert_ne!(before.source_digest, current.source_digest);
    assert!(
        board
            .apply_cli_import(&apply(&before.source_digest)?)
            .is_err()
    );
    let applied = board.apply_cli_import(&apply(&current.source_digest)?)?;
    assert_eq!(applied.card.plan.as_ref().ok_or("plan")?.tasks.len(), 1);
    assert_eq!(
        applied.card.plan.as_ref().ok_or("plan")?.tasks[0]
            .id
            .as_deref(),
        Some("selected-task")
    );
    Ok(())
}

#[tokio::test]
async fn adopted_draft_keeps_exact_task_scope_and_refuses_foreign_governing_references()
-> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    let mut source = preparation(root)?;
    fs::create_dir_all(root.join(".legion-cli/specs/foreign-spec"))?;
    fs::write(
        root.join(".legion-cli/specs/foreign-spec/SPEC.md"),
        "# Foreign spec\n",
    )?;
    strategy_tasks(root, true)?;
    fs::write(
        root.join(".legion-cli/tasks/foreign-file.md"),
        "---\nid: foreign-task\nspecId: foreign-spec\ncontract: {filesAllowed: [src/foreign.rs]}\n---\nForeign task\n",
    )?;
    source["testingMethods"] = json!([{"taskId":"foreign-task","method":"existing-checks","behavior":"Foreign behavior","testInterface":"Foreign suite","limitations":[]}]);
    write_preparation(root, &source)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("scope-owner"),
        )?
    };
    let bad = board.preview_cli_import(&preview_input()?)?;
    assert!(
        bad.refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("preparation.yaml: testingMethods[0].taskId"))
    );
    let proposal =
        |preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult| {
            preview
                .spec_manifest
                .iter()
                .find(|entry| entry.spec_id == "spec-integrity")
                .and_then(|entry| entry.preparation_review.as_ref())
                .and_then(|review| review.native_preparation_proposal.clone())
                .ok_or("proposal")
        };
    let input =
        |preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult| -> Result<
            legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput,
            Box<dyn std::error::Error>,
        > {
            Ok(
                legion_contracts::workflow_board::WorkflowBoardAdoptCliDraftInput {
                    source: serde_json::from_value(
                        json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
                    )?,
                    preparation_proposal: proposal(preview)?,
                },
            )
        };
    assert!(
        board
            .adopt_cli_draft_authenticated(&input(&bad)?, &human.subject, &human.session_id)
            .expect_err("foreign governing task")
            .message
            .contains("testingMethods[0].taskId")
    );
    source["testingMethods"][0]["taskId"] = json!("TSK-probe");
    write_preparation(root, &source)?;
    let good = board.preview_cli_import(&preview_input()?)?;
    let draft =
        board.adopt_cli_draft_authenticated(&input(&good)?, &human.subject, &human.session_id)?;
    let tasks = &draft.card.plan.as_ref().ok_or("plan")?.tasks;
    assert_eq!(tasks.len(), 2);
    assert!(
        tasks
            .iter()
            .all(|task| task.id.as_deref() != Some("foreign-task"))
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let foreign_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_tasks WHERE task_id = 'foreign-task'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(foreign_count, 0);
    Ok(())
}

#[test]
fn historical_approval_unknown_provenance_stays_unavailable() -> TestResult {
    for (fields, observed) in [
        ("", false),
        (
            "specFingerprint: malformed\napprovedAt: 2026-02-30T00:00:00Z\napprovedBy: []\n",
            false,
        ),
        (
            "specFingerprint: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\napprovedAt: 2026-11-28T00:00:00Z\napprovedBy: recorded-owner\n",
            true,
        ),
    ] {
        let (_tmp, orch, board, root) = setup_m2_board()?;
        let root = Path::new(&root);
        preparation(root)?;
        fs::create_dir_all(root.join(".legion-cli/workflow"))?;
        let bytes =
            format!("schemaVersion: legion-cli-spec-approval/v1\nspecId: spec-integrity\n{fields}");
        let path = root.join(".legion-cli/workflow/spec-approval.yaml");
        fs::write(&path, &bytes)?;
        fs::write(
            root.join(".legion-cli/workflow/plan-approval.yaml"),
            bytes
                .replace("legion-cli-spec-approval/v1", "legion-cli-plan-approval/v1")
                .replace("specFingerprint:", "planFingerprint:"),
        )?;
        fs::write(
            root.join(".legion-cli/plans/spec-integrity/review.md"),
            "Historical review text without attribution",
        )?;
        let preview = board.preview_cli_import(&preview_input()?)?;
        let review = preview
            .historical_receipts
            .iter()
            .find(|receipt| receipt.id == "hist-review-1")
            .ok_or("review receipt")?;
        assert_eq!(review.recorded_at, None);
        assert_eq!(review.recorded_by, None);
        assert_eq!(
            review.source_path,
            ".legion-cli/plans/spec-integrity/review.md"
        );
        let receipt = preview
            .historical_receipts
            .iter()
            .find(|receipt| receipt.id == "hist-apr-spec")
            .ok_or("receipt")?;
        assert_eq!(
            receipt.recorded_at.as_deref(),
            observed.then_some("2026-11-28T00:00:00Z")
        );
        assert_eq!(
            receipt.recorded_by.as_deref(),
            observed.then_some("recorded-owner")
        );
        assert!(receipt.requires_native_revalidation);
        let plan_receipt = preview
            .historical_receipts
            .iter()
            .find(|receipt| receipt.id == "hist-apr-plan")
            .ok_or("plan receipt")?;
        assert_eq!(plan_receipt.recorded_at, receipt.recorded_at);
        assert_eq!(plan_receipt.recorded_by, receipt.recorded_by);
        if !observed {
            assert!(receipt.summary.contains("missing or invalid"));
        }
        let input: WorkflowBoardApplyCliImportInput = serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?;
        let imported = board.apply_cli_import(&input)?;
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let (historical, current): (i64,i64) = conn.query_row("SELECT COUNT(*) FILTER (WHERE status='historical'), COUNT(*) FILTER (WHERE status='approved') FROM workflow_board_approvals WHERE card_id=?1", [imported.card.summary.card_id.as_str()], |row| Ok((row.get(0)?,row.get(1)?)))?;
        assert_eq!(historical, 2 * i64::from(observed));
        assert_eq!(current, 0);
        let completed: Option<String> = conn.query_row("SELECT completed_at FROM workflow_board_review_runs WHERE card_id=?1 AND status='historical'", [imported.card.summary.card_id.as_str()], |row|row.get(0))?;
        assert_eq!(completed, None);
        assert!(
            imported
                .card
                .review_report
                .as_ref()
                .is_some_and(|review| review.completed_at.is_none())
        );
        assert_eq!(fs::read_to_string(path)?, bytes);
    }
    Ok(())
}

#[test]
fn historical_execution_refuses_invented_results_and_unrelated_check_times() -> TestResult {
    type HistoricalExecutionEvidence = (
        Option<i64>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    for (blocker, exact, exit_code) in [
        ("Blocked pending external decision", false, None),
        (
            "verification command failed with exit 7: node --test src/other.test.ts",
            false,
            None,
        ),
        (
            "verification command failed with exit 7: node --test src/probe.test.ts",
            true,
            Some(7),
        ),
        (
            "verification command failed: node --test src/probe.test.ts",
            true,
            None,
        ),
    ] {
        let (_tmp, orch, board, root) = setup_m2_board()?;
        let root = Path::new(&root);
        preparation(root)?;
        fs::create_dir_all(root.join(".legion-cli/tasks"))?;
        fs::write(
            root.join(".legion-cli/tasks/probe-file.md"),
            "---\nid: probe\nspecId: spec-integrity\nstatus: blocked\ncontract:\n  filesAllowed: [src/probe.test.ts]\n  verificationCommands: [node --test src/probe.test.ts]\n---\nAC-01\n",
        )?;
        fs::create_dir_all(root.join(".legion-cli/workflow"))?;
        let known_inputs = exact && exit_code.is_none();
        let observed = if known_inputs {
            "specFingerprint: 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\nplanFingerprint: abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789\nexecutedAt: 2026-11-27T01:02:03Z\n"
        } else {
            ""
        };
        fs::write(
            root.join(".legion-cli/workflow/execution.yaml"),
            format!(
                "specId: spec-integrity\nstatus: blocked\nblocker: {blocker}\nupdatedAt: 2026-11-28T01:02:03Z\n{observed}"
            ),
        )?;
        let preview = board.preview_cli_import(&preview_input()?)?;
        let input: WorkflowBoardApplyCliImportInput = serde_json::from_value(
            json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":support::replay_model()}),
        )?;
        let imported = board.apply_cli_import(&input)?;
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let card_id = imported.card.summary.card_id.as_str();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE card_id=?1",
            [card_id],
            |row| row.get(0),
        )?;
        assert_eq!(count, i64::from(exact));
        let runs: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_planned_checks WHERE card_id=?1 AND (last_run_at IS NOT NULL OR last_exit_code IS NOT NULL)", [card_id], |row|row.get(0))?;
        assert_eq!(runs, 0);
        if exact {
            let evidence: HistoricalExecutionEvidence = conn.query_row("SELECT exit_code, criterion_id, executed_at, spec_digest, plan_digest FROM workflow_board_check_receipts WHERE card_id=?1", [card_id], |row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?)))?;
            assert_eq!(evidence.0, exit_code);
            assert_eq!(evidence.1, None);
            assert_eq!(
                evidence.2.as_deref(),
                known_inputs.then_some("2026-11-27T01:02:03Z")
            );
            assert_eq!(
                evidence.3.as_deref(),
                known_inputs
                    .then_some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
            );
            assert_eq!(
                evidence.4.as_deref(),
                known_inputs
                    .then_some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
            );
        }
    }
    Ok(())
}
