use super::*;

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "One source fixture verifies singular compatibility and independent mixed-method refusal boundaries"
)]
fn policy2_native_check_translation_preserves_selection_and_refuses_ambiguous_commands()
-> TestResult {
    let (_tmp, orch, board, repo) = setup_m2_board()?;
    let cli = copy_fixture_cli(Path::new(&repo))?;
    let dir = cli.join("workflow/spec-t3-code");
    fs::create_dir_all(&dir)?;
    let mut source = serde_json::json!({
        "schemaVersion":"legion-cli-workflow-preparation/v1",
        "assessment":{"schemaVersion":"legion-cli-workflow-assessment/v1","policyVersion":2,"specId":"spec-t3-code","inputFingerprint":"0".repeat(64),"stageDecisions":[],"unresolvedDecisions":[]},
        "specArtifacts":[],"planArtifacts":[],
        "acceptanceMappings":[{"criterionId":"AC-P0-01","taskIds":["TSK-0001"],"methods":[{"id":"verify-task","kind":"task_check","taskId":"TSK-0001","command":"git diff --check -- apps/mobile/vite.config.ts","expectedObservation":"Only the approved file changes."}]}]
    });
    let input = serde_json::from_value(
        serde_json::json!({"projectId":"proj-board-1","specId":"spec-t3-code"}),
    )?;
    for (command, method_count, expected_count, diagnostic) in [
        ("git diff --check -- apps/mobile/vite.config.ts", 1, 1, None),
        ("git status", 1, 0, Some("unknown_check")),
        (
            "git diff --check -- $TARGET",
            1,
            0,
            Some("command_translation"),
        ),
        (
            "git diff --check -- apps/mobile/vite.config.ts",
            2,
            0,
            Some("selection_required"),
        ),
    ] {
        source["acceptanceMappings"][0]["methods"][0]["command"] = command.into();
        if method_count == 2 {
            let mut second = source["acceptanceMappings"][0]["methods"][0].clone();
            second["id"] = "alternative".into();
            source["acceptanceMappings"][0]["methods"]
                .as_array_mut()
                .ok_or("methods")?
                .push(second);
        }
        fs::write(dir.join("preparation.yaml"), serde_json::to_vec(&source)?)?;
        let typed = board.preview_cli_import(&input)?;
        let typed_review = typed.spec_manifest[0]
            .preparation_review
            .as_ref()
            .ok_or("typed preparation")?;
        if expected_count == 1 || method_count == 2 {
            let proposal = typed_review
                .native_acceptance_plan_proposals
                .first()
                .ok_or("typed criterion proposal")?;
            assert_eq!(proposal.criterion_id, "AC-P0-01");
            assert_eq!(proposal.methods.len(), method_count);
            assert!(
                proposal.requires_native_procedure_confirmation
                    && proposal.requires_route_confirmation
            );
            assert_eq!(proposal.authority_boundary, legion_contracts::workflow_board::WorkflowBoardCliAcceptanceProposalBoundary::ProposalOnly);
            assert_eq!(proposal.methods[0].expected_observation, legion_contracts::workflow_board::WorkflowBoardExpectedObservation::CheckObservation { text:"Only the approved file changes.".into() });
            assert_eq!(proposal.methods[0].id, "verify-task");
            assert_eq!(proposal.methods[0].task_id.as_deref(), Some("TSK-0001"));
            assert_eq!(proposal.methods[0].task_ids, ["TSK-0001"]);
        }
        let preview = serde_json::to_value(typed)?;
        assert_eq!(preview["canApply"], false);
        let review = &preview["specManifest"][0]["preparationReview"];
        assert_eq!(
            review["nativeCheckTranslations"]
                .as_array()
                .ok_or("missing typed translations")?
                .len(),
            expected_count
        );
        assert_eq!(
            review["nativeAcceptancePlanProposals"]
                .as_array()
                .ok_or("missing typed acceptance Plan proposals")?
                .len(),
            usize::from(expected_count == 1 || method_count == 2)
        );
        if method_count == 2 {
            assert_eq!(
                review["nativeCheckAlternatives"]
                    .as_array()
                    .ok_or("missing independent alternative proposals")?
                    .len(),
                2
            );
        }
        if expected_count == 1 {
            let proposal = &review["nativeCheckTranslations"][0];
            assert_eq!(proposal["methodId"], "verify-task");
            assert_eq!(
                proposal["plannedCheck"]["argv"],
                serde_json::json!(["git", "diff", "--check", "--", "apps/mobile/vite.config.ts"])
            );
            assert_eq!(
                proposal["expectedObservation"],
                "Only the approved file changes."
            );
            assert!(
                proposal["limitations"]
                    .as_array()
                    .is_some_and(|items| !items.is_empty())
            );
        }
        if let Some(code) = diagnostic {
            assert!(
                review["nativeCheckTranslationDiagnostics"]
                    .to_string()
                    .contains(code)
            );
        }
    }
    let plan_path = cli.join("workflow/plan-approval.yaml");
    let plan = fs::read_to_string(&plan_path)?;
    fs::write(
        &plan_path,
        plan.replace(
            "verificationCommands: []",
            "verificationCommands: [node test/integration.js]",
        ),
    )?;
    source["acceptanceMappings"][0]["methods"] = serde_json::json!([
        {"id":"task","kind":"task_check","taskId":"TSK-0001","command":"git diff --check -- apps/mobile/vite.config.ts","expectedObservation":"Exact task outcome."},
        {"id":"integration","kind":"integration_check","command":"node test/integration.js","expectedObservation":"Exact integration outcome."},
        {"id":"invalid","kind":"task_check","taskId":"TSK-0001","command":"git status","expectedObservation":"Unbound command."},
        {"id":"human","kind":"manual","procedure":"Inspect the result.","expectedObservation":"Human observation."}
    ]);
    fs::write(dir.join("preparation.yaml"), serde_json::to_vec(&source)?)?;
    let preview = serde_json::to_value(board.preview_cli_import(&input)?)?;
    assert_eq!(preview["canApply"], false);
    let review = &preview["specManifest"][0]["preparationReview"];
    let proposals = review["nativeCheckAlternatives"]
        .as_array()
        .ok_or("alternatives")?;
    assert_eq!(proposals.len(), 2);
    assert_eq!(proposals[0]["methodId"], "task");
    assert_eq!(proposals[0]["taskId"], "TSK-0001");
    assert_eq!(proposals[1]["methodId"], "integration");
    assert_eq!(
        proposals[1]["expectedObservation"],
        "Exact integration outcome."
    );
    assert_eq!(
        proposals[1]["plannedCheck"]["argv"],
        serde_json::json!(["node", "test/integration.js"])
    );
    let diagnostics = review["nativeCheckTranslationDiagnostics"].to_string();
    for code in [
        "selection_required",
        "methods[invalid]",
        "unknown_check",
        "methods[human]",
        "unsupported_method",
    ] {
        assert!(diagnostics.contains(code), "{diagnostics}");
    }
    let mixed = board.preview_cli_import(&input)?;
    let mixed_review = mixed.spec_manifest[0]
        .preparation_review
        .as_ref()
        .ok_or("mixed review")?;
    assert_eq!(mixed_review.native_acceptance_plan_proposals, []);
    let [manual] = mixed_review
        .native_manual_external_procedure_proposals
        .as_slice()
    else {
        return Err("source-backed manual procedure proposal".into());
    };
    assert_eq!(manual.method_id, "human");
    assert_eq!(manual.procedure, "Inspect the result.");
    assert_eq!(
        manual.source_path,
        mixed.spec_manifest[0]
            .preparation_path
            .clone()
            .ok_or("preparation path")?
    );
    assert_eq!(
        manual.source_digest,
        mixed.spec_manifest[0]
            .preparation_digest
            .clone()
            .ok_or("current preparation digest")?
    );
    assert!(
        manual.requires_native_phase_confirmation
            && manual.requires_native_route_confirmation
            && manual.requires_native_approval
    );
    let current_digest = manual.source_digest.clone();
    source["acceptanceMappings"][0]["methods"][3]["kind"] = "external".into();
    source["acceptanceMappings"][0]["methods"][3]["procedure"] =
        "Read the signed external validation report.".into();
    fs::write(dir.join("preparation.yaml"), serde_json::to_vec(&source)?)?;
    let external = board.preview_cli_import(&input)?;
    let [procedure] = external.spec_manifest[0]
        .preparation_review
        .as_ref()
        .ok_or("external review")?
        .native_manual_external_procedure_proposals
        .as_slice()
    else {
        return Err("one source external procedure proposal".into());
    };
    assert_eq!(
        procedure.kind,
        legion_contracts::workflow_board::WorkflowBoardCliImportPreparationMethodKind::External
    );
    assert_eq!(procedure.method_id, "human");
    assert_eq!(
        procedure.procedure,
        "Read the signed external validation report."
    );
    assert_ne!(procedure.source_digest, current_digest);
    assert_eq!(
        Some(&procedure.source_digest),
        external.spec_manifest[0].preparation_digest.as_ref()
    );
    assert!(!external.can_apply);
    source["acceptanceMappings"][0]["methods"]
        .as_array_mut()
        .ok_or("methods")?
        .truncate(2);
    source["acceptanceMappings"][0]["notApplicableWhen"] =
        serde_json::json!("Only for legacy deployments.");
    fs::write(dir.join("preparation.yaml"), serde_json::to_vec(&source)?)?;
    let mismatch = board.preview_cli_import(&input)?;
    let mismatch_review = mismatch.spec_manifest[0]
        .preparation_review
        .as_ref()
        .ok_or("mismatch")?;
    assert_eq!(mismatch_review.native_acceptance_plan_proposals, []);
    assert_eq!(mismatch_review.native_check_alternatives.len(), 2);
    assert!(
        mismatch_review
            .native_check_translation_diagnostics
            .iter()
            .any(|message| message.contains("applicability"))
    );
    let spec_path = cli.join("specs/spec-t3-code/SPEC.md");
    let spec = fs::read_to_string(&spec_path)?;
    fs::write(
        spec_path,
        spec.replacen(
            "  - id: AC-P0-01\n",
            "  - id: AC-P0-01\n    notApplicableWhen: Only for legacy deployments.\n",
            1,
        ),
    )?;
    let matched = board.preview_cli_import(&input)?;
    let matched_review = matched.spec_manifest[0]
        .preparation_review
        .as_ref()
        .ok_or("matched")?;
    let [proposal] = matched_review.native_acceptance_plan_proposals.as_slice() else {
        return Err("exact complete criterion proposal".into());
    };
    assert_eq!(
        proposal.not_applicable_when.as_deref(),
        Some("Only for legacy deployments.")
    );
    assert_eq!(
        proposal.methods[1].kind,
        legion_contracts::workflow_board::AcceptanceMethodKind::IntegrationCheck
    );
    assert_eq!(
        proposal.methods[1].planned_check.argv,
        ["node", "test/integration.js"]
    );
    assert_eq!(
        proposal.methods[1].expected_observation,
        legion_contracts::workflow_board::WorkflowBoardExpectedObservation::CheckObservation {
            text: "Exact integration outcome.".into()
        }
    );
    assert!(!matched.can_apply);
    let rejected = board.apply_cli_import(&serde_json::from_value(serde_json::json!({"projectId":"proj-board-1","specId":"spec-t3-code","expectedSourceDigest":matched.source_digest}))?).expect_err("proposal cannot authorize takeover");
    assert_eq!(
        rejected.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    let supported = source["acceptanceMappings"][0]["methods"].clone();
    for sibling in [
        serde_json::json!({"id":"human-only","kind":"manual","procedure":"Inspect the result.","expectedObservation":"Human result."}),
        serde_json::json!({"id":"external-only","kind":"external","procedure":"Inspect the external result.","expectedObservation":"External result."}),
        serde_json::json!({"id":"assurance-only","kind":"assurance","validatorId":"validator-1","expectedObservation":"Validator result."}),
    ] {
        source["acceptanceMappings"][0]["methods"] = supported.clone();
        source["acceptanceMappings"][0]["methods"]
            .as_array_mut()
            .ok_or("source alternatives")?
            .push(sibling);
        fs::write(dir.join("preparation.yaml"), serde_json::to_vec(&source)?)?;
        let unsupported = board.preview_cli_import(&input)?;
        let review = unsupported.spec_manifest[0]
            .preparation_review
            .as_ref()
            .ok_or("unsupported sibling")?;
        assert_eq!(review.native_acceptance_plan_proposals, []);
        assert_eq!(review.native_check_alternatives.len(), 2);
        assert!(
            review
                .native_check_translation_diagnostics
                .iter()
                .any(|message| message.contains("acceptance_plan_incomplete"))
        );
    }
    let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |row| {
        row.get(0)
    })?;
    assert_eq!(count, 0);
    Ok(())
}

#[test]
fn unsupported_or_unreadable_cli_preparation_never_falls_through_to_legacy_import() -> TestResult {
    let (_tmp, orch, board, repo) = setup_m2_board()?;
    let cli = copy_fixture_cli(Path::new(&repo))?;
    let prep_dir = cli.join("workflow/spec-t3-code");
    fs::create_dir_all(&prep_dir)?;
    let prep = prep_dir.join("preparation.yaml");
    let project_id = ProjectId::new("proj-board-1")?;
    let preview_input = WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
    };
    assert!(board.preview_cli_import(&preview_input)?.can_apply);

    for (body, version, diagnostic) in [
        (
            "assessment: {policyVersion: 3}\n",
            Some(3),
            "policy version 3",
        ),
        (
            "assessment: {}\n",
            None,
            "missing or invalid policy version",
        ),
        (
            "assessment: {policyVersion: 0}\n",
            None,
            "missing or invalid policy version",
        ),
        (
            "assessment: [unclosed\n",
            None,
            "missing or invalid policy version",
        ),
    ] {
        fs::write(&prep, body)?;
        let preview = board.preview_cli_import(&preview_input)?;
        assert!(!preview.can_apply, "{body}");
        assert!(
            preview
                .refusal_reason
                .as_deref()
                .is_some_and(|reason| reason.contains(diagnostic))
        );
        let entry = preview
            .spec_manifest
            .iter()
            .find(|entry| entry.spec_id == "spec-t3-code")
            .ok_or("selected specification missing from manifest")?;
        assert_eq!(entry.preparation_policy_version, version);
        assert!(entry.preparation_review.is_none());
        assert!(entry.preparation_review_error.is_some());
        assert_eq!(
            entry.preparation_digest.as_deref(),
            Some(sha256_prefixed(body.as_bytes()).as_str())
        );
        let request = serde_json::from_value(serde_json::json!({
            "projectId": project_id,
            "expectedSourceDigest": preview.source_digest,
        }))?;
        let refusal = board
            .apply_cli_import(&request)
            .expect_err("unmapped preparation must block import");
        assert_eq!(
            refusal.code,
            WorkflowBoardRequestErrorCode::ContractConflict
        );
        assert!(refusal.message.contains(diagnostic));
    }
    fs::rename(
        cli.join("specs/spec-t3-code"),
        cli.join("missing-spec-fixture"),
    )?;
    let preview = board.preview_cli_import(&preview_input)?;
    assert!(!preview.can_apply);
    assert!(preview.spec_manifest.iter().any(|entry| {
        entry.spec_id == "spec-t3-code"
            && entry.spec_path.is_none()
            && entry.preparation_path.is_some()
    }));
    let conn = orch.sink().db().lock().expect("db lock");
    let cards: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |row| {
        row.get(0)
    })?;
    assert_eq!(cards, 0);
    Ok(())
}
