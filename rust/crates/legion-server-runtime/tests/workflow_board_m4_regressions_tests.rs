#![forbid(unsafe_code)]
//! Regression tests for M4.1 Iteration 2 fixes:
//! - `startStage(Execute)` OCC & precondition ordering + immediate disk deliverable sync
//! - Case A / Case B / Case C re-import policy preservation and result parity
//! - Hydrating `"accepted"` CLI decisions as `Resolved`
//! - Scanner & renderer edge cases (`mcpHttpToolAllowlist` maps, multi-checks, quoted commands, `prd.md`/`plans/<id>.md`, `config.yaml` ref)

#[path = "workflow_board_m4_support/mod.rs"]
mod cli_fixture_support;

#[path = "workflow_board_m2_support/mod.rs"]
mod support;

use std::fs;
use std::path::{Path, PathBuf};

use legion_contracts::ids::{ProjectId, WorkflowCardId};
use legion_contracts::workflow_board::{
    WorkflowBoardApplyCliImportInput, WorkflowBoardApproveSpecInput,
    WorkflowBoardCliImportPolicyStatus, WorkflowBoardExplorationDecisionStatus,
    WorkflowBoardGetCardInput, WorkflowBoardPauseCardInput, WorkflowBoardPreviewCliImportInput,
    WorkflowBoardRequestErrorCode, WorkflowBoardResumeCardInput, WorkflowBoardShipBlockerKind,
    WorkflowBoardStage, WorkflowBoardStageRunStage, WorkflowBoardStartStageInput,
    WorkflowBoardUpdateSpecInput,
};
use legion_server_runtime::ProjectWorkflowBoardService;
use legion_workflows::sha256_prefixed;
use serde_json::Value;
use support::{TestResult, replay_model, setup_m2_board};

fn copy_fixture_cli(repo_path: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.legion-cli");
    let dst = repo_path.join(".legion-cli");
    copy_dir_recursive(&src, &dst)?;
    cli_fixture_support::prepare_native_supported_cli_task_fixture(&dst)?;
    Ok(dst)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn execute_input(
    card_id: &WorkflowCardId,
    expected_revision: u64,
    ack: Option<bool>,
    ack_keys: Option<Vec<String>>,
) -> WorkflowBoardStartStageInput {
    WorkflowBoardStartStageInput {
        card_id: card_id.clone(),
        expected_revision,
        stage: WorkflowBoardStageRunStage::Execute,
        task_id: None,
        stable_launch_key: None,
        model_selection: Some(replay_model()),
        runtime_mode: None,
        interaction_mode: None,
        workspace_strategy: None,
        acknowledge_unsupported_policies: ack,
        acknowledged_policies: ack_keys,
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "One source fixture verifies lossless contract admission and pre-write refusal across current, stale and omitted digests"
)]
fn cli_task_allowlist_refuses_lossy_scope_without_writes() -> TestResult {
    let (_tmp, orch, board, repo) = setup_m2_board()?;
    let cli = copy_fixture_cli(Path::new(&repo))?;
    let path = cli.join("tasks/TSK-0001.md");
    let raw_fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.legion-cli");
    copy_dir_recursive(&raw_fixture, &cli)?;
    let raw_input = serde_json::from_value(serde_json::json!({"projectId":"proj-board-1"}))?;
    let raw_preview = board.preview_cli_import(&raw_input)?;
    assert!(!raw_preview.can_apply);
    assert!(
        raw_preview
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("filesForbidden"))
    );
    cli_fixture_support::prepare_native_supported_cli_task_fixture(&cli)?;
    let original = fs::read_to_string(&path)?;
    let allowed = "  filesAllowed:\n    - apps/mobile/vite.config.ts\n";
    assert!(original.contains(allowed));
    let input = serde_json::from_value(serde_json::json!({"projectId":"proj-board-1"}))?;
    let valid = board.preview_cli_import(&input)?;
    assert!(valid.can_apply);
    let before = orch
        .sink()
        .db()
        .lock()
        .map_err(|_| "db lock")?
        .total_changes();
    let allowlist_cases = [
        "",
        "  filesAllowed: null\n",
        "  filesAllowed: []\n",
        "  filesAllowed: README.md\n",
        "  filesAllowed: [42]\n",
        "  filesAllowed: ['']\n",
        "  filesAllowed: [apps/mobile/vite.config.ts, ../outside]\n",
        "  filesAllowed: ['src/**']\n",
        "  filesAllowed: ['GIT~1/config']\n",
    ];
    let forbidden = &original[original.find("  filesForbidden:").ok_or("forbidden")?
        ..original.find("  expectedArtifacts:").ok_or("artifacts")?];
    let commands = &original[original.find("  verificationCommands:").ok_or("commands")?
        ..original.find("  maxFilesTouched:").ok_or("max files")?];
    let cases = allowlist_cases
        .into_iter()
        .map(|replacement| (allowed, replacement, "filesAllowed"))
        .chain([
            (forbidden, "  filesForbidden: null\n", "filesForbidden"),
            (
                forbidden,
                "  filesForbidden: ['.git/**']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: ['src/../private']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: ['src/file?.ts']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: ['src/**/private']\n",
                "filesForbidden",
            ),
            (
                forbidden,
                "  filesForbidden: [apps/mobile/vite.config.ts]\n",
                "filesForbidden",
            ),
            (
                commands,
                "  verificationCommands: null\n",
                "verificationCommands",
            ),
            (
                commands,
                "  verificationCommands: ['node first && node second']\n",
                "verificationCommands",
            ),
            (
                commands,
                "  verificationCommands: ['node first', 42]\n",
                "verificationCommands",
            ),
            (
                commands,
                "  verificationCommands: ['node \"unterminated']\n",
                "verificationCommands",
            ),
        ]);
    for (field, replacement, diagnostic) in cases {
        fs::write(&path, original.replace(field, replacement))?;
        let preview = board.preview_cli_import(&input)?;
        assert!(!preview.can_apply, "{replacement}");
        assert!(preview.refusal_reason.as_deref().is_some_and(|reason| {
            reason.contains(&format!("tasks/TSK-0001.md: contract.{diagnostic}"))
        }));
        assert_eq!(preview.historical_receipts, valid.historical_receipts);
        for digest in [
            None,
            Some(valid.source_digest.clone()),
            Some(preview.source_digest),
        ] {
            let mut request = serde_json::json!({"projectId":"proj-board-1"});
            if let Some(digest) = digest {
                request["expectedSourceDigest"] = digest.into();
            }
            let request = serde_json::from_value(request)?;
            let error = board
                .apply_cli_import(&request)
                .expect_err("invalid scope must not import");
            assert_eq!(error.code, WorkflowBoardRequestErrorCode::ContractConflict);
        }
        assert_eq!(
            fs::read_to_string(&path)?,
            original.replace(field, replacement)
        );
        assert_eq!(
            orch.sink()
                .db()
                .lock()
                .map_err(|_| "db lock")?
                .total_changes(),
            before
        );
    }
    let nested = Path::new(&repo).join("imports/nested-cli");
    copy_dir_recursive(&cli, &nested)?;
    let nested_input = serde_json::from_value(
        serde_json::json!({"projectId":"proj-board-1", "cliDir":"imports/nested-cli"}),
    )?;
    let nested_preview = board.preview_cli_import(&nested_input)?;
    assert!(!nested_preview.can_apply);
    assert!(
        nested_preview
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason
                .contains("imports/nested-cli/tasks/TSK-0001.md: contract.verificationCommands"))
    );
    let quoted = r#"node "test/check file.js" C:\work\check.js"#;
    fs::write(
        &path,
        original.replace(
            commands,
            &format!(
                "  verificationCommands: {}\n",
                serde_json::to_string(&[quoted])?
            ),
        ),
    )?;
    let second_path = cli.join("tasks/TSK-0002.md");
    let second = fs::read_to_string(&second_path)?;
    let forbidden_field = &second[second.find("  filesForbidden:").ok_or("second forbidden")?
        ..second
            .find("  expectedArtifacts:")
            .ok_or("second artifacts")?];
    let command_field = &second[second
        .find("  verificationCommands:")
        .ok_or("second commands")?
        ..second.find("  maxFilesTouched:").ok_or("second max")?];
    fs::write(
        second_path,
        second
            .replace(forbidden_field, "")
            .replace(command_field, ""),
    )?;
    let current = board.preview_cli_import(&input)?;
    assert!(current.can_apply);
    let request = serde_json::from_value(
        serde_json::json!({"projectId":"proj-board-1", "expectedSourceDigest":current.source_digest}),
    )?;
    let imported = board.apply_cli_import(&request)?;
    let task = imported
        .tasks
        .iter()
        .find(|task| task.task_id == "TSK-0001")
        .ok_or("imported task")?;
    assert_eq!(task.files_allowed, vec!["apps/mobile/vite.config.ts"]);
    assert_eq!(
        task.files_forbidden,
        Some(vec![
            ".legion-cli/config.yaml".into(),
            ".legion-cli/index/**".into(),
            ".env".into(),
            ".env.*".into(),
            ".repos/**".into(),
            ".t3/**".into()
        ])
    );
    assert_eq!(
        task.verification_commands,
        Some(vec![vec![
            "node".into(),
            "test/check file.js".into(),
            r"C:\work\check.js".into()
        ]])
    );
    let second = imported
        .tasks
        .iter()
        .find(|task| task.task_id == "TSK-0002")
        .ok_or("second task")?;
    assert_eq!(second.files_forbidden, None);
    assert_eq!(second.verification_commands, None);
    Ok(())
}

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

#[test]
fn cli_policy2_preparation_is_discovered_digest_bound_and_selection_is_explicit() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = copy_fixture_cli(repo_path)?;
    let prep_dir = cli_dir.join("workflow/spec-t3-code");
    fs::create_dir_all(&prep_dir)?;
    let prep_path = prep_dir.join("preparation.yaml");
    let preparation = policy2_preparation_fixture();
    fs::write(&prep_path, preparation)?;

    let project_id = ProjectId::new("proj-board-1")?;
    let preview_input: WorkflowBoardPreviewCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": project_id,
            "specId": "spec-t3-code",
        }))?;
    let preview = board.preview_cli_import(&preview_input)?;
    let preview_value = serde_json::to_value(preview)?;
    let source_digest = preview_value["sourceDigest"]
        .as_str()
        .ok_or("preview is missing sourceDigest")?;
    assert_policy2_preparation_preview(&preview_value, preparation)?;
    let proposal =
        &preview_value["specManifest"][0]["preparationReview"]["nativePreparationProposal"];
    assert_eq!(proposal["source"]["specId"], "spec-t3-code");
    assert_eq!(proposal["source"]["predecessorSpecId"], "spec-initial");
    assert_eq!(proposal["requiresNativeApproval"], true);
    assert_eq!(
        proposal["specPreparationObligations"]["stageDecisions"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        proposal["specPreparationObligations"]["specArtifacts"][0]["fields"]["goal"],
        "Preserve scheduling"
    );
    assert_eq!(
        proposal["planPreparationArtifacts"][0]["stage"],
        "architecture"
    );
    assert_eq!(proposal["specReadiness"]["ready"], false);
    assert_eq!(proposal["planReadiness"]["ready"], false);

    assert_policy2_preparation_revalidation(&board, &prep_path, preparation, source_digest)?;
    assert_policy2_invalid_preparation(
        &board,
        &preview_input,
        &prep_path,
        preparation,
        source_digest,
    )?;

    let second_spec = cli_dir.join("specs/spec-another");
    fs::create_dir_all(&second_spec)?;
    fs::write(
        second_spec.join("SPEC.md"),
        "---\ntitle: Another spec\n---\nSecond product change.\n",
    )?;
    for rel in [
        "workflow/execution.yaml",
        "workflow/spec-approval.yaml",
        "workflow/plan-approval.yaml",
    ] {
        let _ = fs::remove_file(cli_dir.join(rel));
    }
    let ambiguous_input: WorkflowBoardPreviewCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1",
        }))?;
    let ambiguous_err = board
        .preview_cli_import(&ambiguous_input)
        .expect_err("multi-spec sources require explicit selection");
    assert_eq!(
        ambiguous_err.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(ambiguous_err.message.contains("spec-t3-code"));
    assert!(ambiguous_err.message.contains("spec-another"));
    assert_eq!(
        ambiguous_err.available_spec_ids.as_deref(),
        Some(&["spec-another".to_owned(), "spec-t3-code".to_owned()][..])
    );

    let selected_input: WorkflowBoardPreviewCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1",
            "specId": "spec-another",
        }))?;
    let selected = board.preview_cli_import(&selected_input)?;
    let selected_value = serde_json::to_value(selected)?;
    assert_eq!(selected_value["specId"], "spec-another");
    assert_eq!(
        selected_value["specManifest"].as_array().map(Vec::len),
        Some(2)
    );
    assert!(
        selected_value["specManifest"]
            .as_array()
            .expect("manifest")
            .iter()
            .all(|entry| entry.get("preparationReview").is_none())
    );
    Ok(())
}

fn policy2_preparation_fixture() -> &'static str {
    concat!(
        "schemaVersion: legion-cli-workflow-preparation/v1\n",
        "assessment:\n",
        "  schemaVersion: legion-cli-workflow-assessment/v1\n",
        "  policyVersion: 2\n",
        "  specId: spec-t3-code\n",
        "  inputFingerprint: '0000000000000000000000000000000000000000000000000000000000000000'\n",
        "  predecessorSpecId: spec-initial\n",
        "  stageDecisions:\n",
        "    - stage: context\n",
        "      decision: required\n",
        "      rationale: Preserve the agreed purpose.\n",
        "      evidenceRefs: [assumption:initial scope]\n",
        "    - stage: infrastructure-design\n",
        "      decision: not_applicable\n",
        "      rationale: Runs locally.\n",
        "      evidenceRefs: [assumption:local installation]\n",
        "  unresolvedDecisions: [D-storage]\n",
        "specArtifacts:\n",
        "  - stage: context\n",
        "    path: .legion-cli/specs/spec-t3-code/preparation/context.md\n",
        "    digest: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        "    inputs:\n",
        "      - path: intent.md\n",
        "        digest: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n",
        "    fields: {goal: Preserve scheduling}\n",
        "planArtifacts:\n",
        "  - stage: architecture\n",
        "    path: .legion-cli/plans/spec-t3-code/architecture.md\n",
        "    digest: cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc\n",
        "    inputs: []\n",
        "    fields: {decision: Use SQLite}\n",
        "acceptanceMappings:\n",
        "  - criterionId: AC-P0-01\n",
        "    taskIds: [TSK-0001]\n",
        "    methods:\n",
        "      - id: inspect-manually\n",
        "        kind: manual\n",
        "        expectedObservation: Output is readable.\n",
        "        procedure: Inspect the report.\n",
        "  - criterionId: AC-CH-01\n",
        "    taskIds: [TSK-0001, TSK-0002]\n",
        "    notApplicableWhen: Module is disabled.\n",
        "    methods:\n",
        "      - id: task-verify\n",
        "        kind: task_check\n",
        "        expectedObservation: The unit check passes.\n",
        "        taskId: TSK-0002\n",
        "        command: node --test \"test/check file.js\"\n",
        "      - id: integration-verify\n",
        "        kind: integration_check\n",
        "        expectedObservation: The services interoperate.\n",
        "        command: pnpm test:integration\n",
        "      - id: assurance-verify\n",
        "        kind: assurance\n",
        "        expectedObservation: The validator finds no gaps.\n",
        "        validatorId: coverage-validator\n",
        "      - id: partner-verify\n",
        "        kind: external\n",
        "        expectedObservation: Partner confirms receipt.\n",
        "        procedure: Review their signed report.\n",
    )
}
fn assert_policy2_preparation_preview(preview_value: &Value, preparation: &str) -> TestResult {
    let manifest = preview_value["specManifest"]
        .as_array()
        .ok_or("preview is missing specManifest")?;
    let entry = manifest
        .iter()
        .find(|entry| entry["specId"] == "spec-t3-code")
        .ok_or("specManifest omitted selected specification")?;
    assert_eq!(
        entry["preparationPath"],
        ".legion-cli/workflow/spec-t3-code/preparation.yaml"
    );
    assert_eq!(
        entry["preparationDigest"],
        sha256_prefixed(preparation.as_bytes())
    );
    assert_eq!(entry["preparationPolicyVersion"], 2);
    let review = &entry["preparationReview"];
    assert!(review.is_object(), "{entry}");
    assert_eq!(review["assessment"]["specId"], "spec-t3-code");
    assert_eq!(review["assessment"]["predecessorSpecId"], "spec-initial");
    assert_eq!(
        review["assessment"]["unresolvedDecisions"],
        serde_json::json!(["D-storage"])
    );
    assert_eq!(
        review["assessment"]["stageDecisions"][1]["decision"],
        "not_applicable"
    );
    assert_eq!(review["specArtifacts"][0]["inputs"][0]["path"], "intent.md");
    assert_eq!(
        review["planArtifacts"][0]["fields"]["decision"],
        "Use SQLite"
    );
    assert_eq!(
        review["sourceDocument"]["acceptanceMappings"][1]["methods"][2]["validatorId"],
        "coverage-validator"
    );
    assert!(
        entry["preparationReviewError"]
            .as_str()
            .is_some_and(|diagnostic| diagnostic.contains("missing_applicability"))
    );
    assert_eq!(preview_value["canApply"], false);
    assert_eq!(
        entry["preparationAcceptanceMappings"],
        serde_json::json!([
            {
                "criterionId": "AC-P0-01",
                "taskIds": ["TSK-0001"],
                "methodSelection": "sole_method",
                "methods": [{
                    "id": "inspect-manually", "kind": "manual",
                    "expectedObservation": "Output is readable.",
                    "procedure": "Inspect the report.",
                }]
            },
            {
                "criterionId": "AC-CH-01",
                "taskIds": ["TSK-0001", "TSK-0002"],
                "notApplicableWhen": "Module is disabled.",
                "methodSelection": "explicit_method",
                "methods": [
                    {"id": "task-verify", "kind": "task_check", "taskId": "TSK-0002",
                     "expectedObservation": "The unit check passes.", "command": "node --test \"test/check file.js\""},
                    {"id": "integration-verify", "kind": "integration_check",
                     "expectedObservation": "The services interoperate.", "command": "pnpm test:integration"},
                    {"id": "assurance-verify", "kind": "assurance",
                     "expectedObservation": "The validator finds no gaps.", "validatorId": "coverage-validator"},
                    {"id": "partner-verify", "kind": "external",
                     "expectedObservation": "Partner confirms receipt.", "procedure": "Review their signed report."}
                ]
            }
        ])
    );

    Ok(())
}
fn assert_policy2_preparation_revalidation(
    board: &ProjectWorkflowBoardService,
    prep_path: &Path,
    preparation: &str,
    source_digest: &str,
) -> TestResult {
    let missing_digest_input: WorkflowBoardApplyCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1",
            "specId": "spec-t3-code",
        }))?;
    let missing_digest_err = board
        .apply_cli_import(&missing_digest_input)
        .expect_err("policy-2 preparation requires a preview source digest");
    assert_eq!(
        missing_digest_err.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(missing_digest_err.message.contains("expectedSourceDigest"));

    fs::write(prep_path, format!("{preparation}# changed after preview\n"))?;
    let apply_input: WorkflowBoardApplyCliImportInput =
        serde_json::from_value(serde_json::json!({
            "projectId": "proj-board-1",
            "specId": "spec-t3-code",
            "expectedSourceDigest": source_digest,
        }))?;
    let changed_err = board
        .apply_cli_import(&apply_input)
        .expect_err("changed policy-2 preparation must invalidate its preview digest");
    assert_eq!(
        changed_err.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(changed_err.message.contains("source changed"));

    Ok(())
}
fn assert_policy2_invalid_preparation(
    board: &ProjectWorkflowBoardService,
    preview_input: &WorkflowBoardPreviewCliImportInput,
    prep_path: &Path,
    preparation: &str,
    source_digest: &str,
) -> TestResult {
    fs::write(
        prep_path,
        preparation.replace("kind: manual", "kind: unknown"),
    )?;
    let malformed = serde_json::to_value(board.preview_cli_import(preview_input)?)?;
    assert_eq!(malformed["canApply"], false);
    assert_ne!(malformed["sourceDigest"], source_digest);
    let malformed_entry = malformed["specManifest"]
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["specId"] == "spec-t3-code")
        })
        .ok_or("malformed preparation hid its specification")?;
    assert_eq!(malformed_entry["preparationPolicyVersion"], 2);
    assert!(
        malformed_entry
            .get("preparationAcceptanceMappings")
            .is_none()
    );
    assert_eq!(
        malformed_entry["preparationReview"]["sourceDocument"]["acceptanceMappings"][0]["methods"]
            [0]["kind"],
        "unknown"
    );

    fs::write(
        prep_path,
        preparation.replace("specId: spec-t3-code", "specId: spec-other"),
    )?;
    let mismatched = board.preview_cli_import(preview_input)?;
    let mismatched = &mismatched.spec_manifest[0];
    assert!(mismatched.preparation_review.is_none());
    assert!(
        mismatched
            .preparation_review_error
            .as_deref()
            .is_some_and(|reason| reason.contains("spec-other") && reason.contains("spec-t3-code"))
    );

    fs::write(prep_path, "x".repeat(1024 * 1024 + 1))?;
    let oversized = board.preview_cli_import(preview_input).expect_err(
        "preparation preview must bound its input before parsing or returning source content",
    );
    assert_eq!(oversized.code, WorkflowBoardRequestErrorCode::InvalidInput);
    assert!(oversized.message.contains("1048576-byte inspection limit"));
    fs::write(prep_path, preparation)?;

    Ok(())
}

fn apply_input(
    project_id: &ProjectId,
    cli_dir: Option<&str>,
    ack: Option<bool>,
) -> WorkflowBoardApplyCliImportInput {
    WorkflowBoardApplyCliImportInput {
        project_id: project_id.clone(),
        cli_dir: cli_dir.map(str::to_owned),
        spec_id: None,
        expected_source_digest: None,
        acknowledge_unsupported_policies: ack,
        acknowledged_policies: None,
        model_selection: Some(replay_model()),
        runtime_mode: None,
        interaction_mode: None,
        workspace_strategy: None,
    }
}

async fn assert_failed_start_preserves_state(
    board: &ProjectWorkflowBoardService,
    card_id: &WorkflowCardId,
    expected_rev: u64,
    ack_keys: Option<Vec<String>>,
    expected_code: WorkflowBoardRequestErrorCode,
    actual_rev: u64,
) -> TestResult {
    let err = board
        .start_stage(&execute_input(card_id, expected_rev, Some(true), ack_keys))
        .await
        .expect_err("startStage(Execute) should fail precondition");
    assert_eq!(err.code, expected_code);
    let detail = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: card_id.clone(),
        project_id: None,
    })?;
    assert_eq!(detail.summary.revision, actual_rev);
    assert_eq!(
        detail
            .cli_import
            .as_ref()
            .expect("cli_import")
            .acknowledged_policies,
        Vec::<String>::new()
    );
    Ok(())
}

#[tokio::test]
async fn start_stage_execute_enforces_occ_preconditions_before_policy_ack_and_syncs_disk()
-> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli = copy_fixture_cli(repo_path)?;
    let config = cli.join("config.yaml");
    fs::write(
        &config,
        fs::read_to_string(&config)?.replace("requireHardened: true", "requireHardened: false"),
    )?;
    let project_id = ProjectId::new("proj-board-1")?;
    let applied = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    let card_id = applied.card_id.clone();

    let paused = board
        .pause_card(&WorkflowBoardPauseCardInput {
            card_id: card_id.clone(),
            expected_revision: 1,
            reason: Some("Paused before execute".to_owned()),
        })
        .await?;
    assert_eq!(paused.revision, 2);
    assert_failed_start_preserves_state(
        &board,
        &card_id,
        2,
        None,
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        2,
    )
    .await?;

    let resumed = board
        .resume_card(&WorkflowBoardResumeCardInput {
            card_id: card_id.clone(),
            expected_revision: 2,
            reconcile_interrupted: None,
            note: None,
        })
        .await?;
    assert_eq!(resumed.revision, 3);
    assert_failed_start_preserves_state(
        &board,
        &card_id,
        1,
        None,
        WorkflowBoardRequestErrorCode::RevisionConflict,
        3,
    )
    .await?;
    assert_failed_start_preserves_state(
        &board,
        &card_id,
        3,
        Some(vec!["sandbox.requireHardened".to_owned()]),
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        3,
    )
    .await?;

    let tsk2_err = board
        .start_stage(&execute_input(&card_id, 3, Some(true), None))
        .await
        .expect_err("TSK-0002 blocked must surface");
    assert_eq!(
        tsk2_err.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(tsk2_err.message.contains("TSK-0002"));

    let card_dir = repo_path.join(".legion/workflows").join(card_id.as_str());
    let disk_card: Value = serde_json::from_str(&fs::read_to_string(card_dir.join("card.json"))?)?;
    assert_eq!(disk_card["revision"], 4);
    assert!(
        disk_card["unsupportedPolicies"]
            .as_array()
            .expect("array")
            .iter()
            .all(|p| p["status"] == "acknowledged")
    );
    let disk_prov: Value = serde_json::from_str(&fs::read_to_string(
        card_dir.join("import-provenance.json"),
    )?)?;
    assert!(
        disk_prov["unsupportedPolicies"]
            .as_array()
            .expect("array")
            .iter()
            .all(|p| p["status"] == "acknowledged")
    );
    Ok(())
}

#[tokio::test]
async fn cli_import_case_a_b_c_and_accepted_decisions() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = copy_fixture_cli(repo_path)?;
    let project_id = ProjectId::new("proj-board-1")?;

    let applied = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    let card_id = applied.card_id.clone();

    let exploration = applied.card.exploration.as_ref().expect("exploration");
    assert_eq!(exploration.unresolved_ids, Vec::<String>::new());
    assert_eq!(exploration.decisions.len(), 8);
    assert!(
        exploration
            .decisions
            .iter()
            .all(|d| d.status == WorkflowBoardExplorationDecisionStatus::Resolved)
    );
    assert_eq!(
        applied
            .card
            .checks
            .iter()
            .filter(|c| c.id.starts_with("chk-tsk-0008"))
            .count(),
        3
    );

    let card_dir = repo_path.join(".legion/workflows").join(card_id.as_str());
    let spec_t1 = fs::read(card_dir.join("spec.md"))?;
    let design_t1 = fs::read(card_dir.join("design.md"))?;
    let plan_t1 = fs::read(card_dir.join("plan.md"))?;
    std::thread::sleep(std::time::Duration::from_millis(5));

    let case_a_ack = board.apply_cli_import(&apply_input(&project_id, None, Some(true)))?;
    assert!(!case_a_ack.created);
    assert_eq!(case_a_ack.revision, 2);
    assert_eq!(fs::read(card_dir.join("spec.md"))?, spec_t1);
    assert_eq!(fs::read(card_dir.join("design.md"))?, design_t1);
    assert_eq!(fs::read(card_dir.join("plan.md"))?, plan_t1);
    let disk_card_a: Value =
        serde_json::from_str(&fs::read_to_string(card_dir.join("card.json"))?)?;
    assert_eq!(
        Some(sha256_prefixed(&spec_t1).as_str()),
        case_a_ack.card.spec.spec_digest.as_deref()
    );
    assert_eq!(
        sha256_prefixed(&design_t1),
        disk_card_a["designDigest"].as_str().unwrap_or("")
    );
    assert_eq!(
        sha256_prefixed(&plan_t1),
        disk_card_a["planDigest"].as_str().unwrap_or("")
    );
    let disk_prov: Value = serde_json::from_str(&fs::read_to_string(
        card_dir.join("import-provenance.json"),
    )?)?;
    assert!(
        disk_prov["unsupportedPolicies"]
            .as_array()
            .expect("array")
            .iter()
            .filter(|p| p["blocksExecution"] == true)
            .all(|p| p["status"] == "acknowledged")
    );

    fs::write(
        cli_dir.join("assumptions/ASM-0019.md"),
        "---\nid: ASM-0019\n---\nExtra assumption\n",
    )?;
    let refresh = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
    })?;
    assert!(refresh.can_apply);
    let refreshing = refresh.reconciliation.ok_or("refresh reconciliation")?;
    assert!(!refreshing.native_owned && refreshing.source_changed);
    let case_b = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    assert_eq!(case_b.revision, 3);
    assert!(
        case_b
            .unsupported_policies
            .iter()
            .filter(|p| p.blocks_execution)
            .all(|p| p.status == WorkflowBoardCliImportPolicyStatus::Acknowledged)
    );

    assert_native_import_refusal(&orch, &board, &project_id, &cli_dir, &case_b).await?;
    Ok(())
}

#[tokio::test]
async fn cli_import_scanner_fallbacks_and_edge_cases() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let project_id = ProjectId::new("proj-board-1")?;
    let alt_dir = repo_path.join(".legion-cli-alt");
    fs::create_dir_all(alt_dir.join("specs/spec-alt"))?;
    fs::create_dir_all(alt_dir.join("plans"))?;
    fs::create_dir_all(alt_dir.join("tasks"))?;
    fs::write(
        alt_dir.join("specs/spec-alt/prd.md"),
        "---\ntitle: Alt Spec\n---\nFallback PRD brief\n",
    )?;
    fs::write(alt_dir.join("plans/spec-alt.md"), "Fallback plan design\n")?;
    fs::write(
        alt_dir.join("tasks/TSK-0001.md"),
        "---\nid: TSK-0001\ntitle: Alt Task\nstatus: todo\ncontract:\n  filesAllowed:\n    - .git/config\n    - ../escape\n    - src/lib.rs\n  verificationCommands:\n    - node -e \"console.log('a b')\"\n---\nBody\n",
    )?;
    let alt_preview = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: Some(".legion-cli-alt".to_owned()),
        spec_id: None,
    })?;
    assert_eq!(alt_preview.spec_id, "spec-alt");
    assert_eq!(
        alt_preview.tasks[0].verification_commands,
        vec![vec![
            "node".to_owned(),
            "-e".to_owned(),
            "console.log('a b')".to_owned()
        ]]
    );
    assert!(!alt_preview.can_apply);
    let refusal = board
        .apply_cli_import(&apply_input(&project_id, Some(".legion-cli-alt"), None))
        .expect_err("invalid paths must not be silently filtered");
    assert_eq!(
        refusal.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    let task_path = alt_dir.join("tasks/TSK-0001.md");
    let raw = fs::read_to_string(&task_path)?;
    fs::write(
        task_path,
        raw.replace("    - .git/config\n    - ../escape\n", ""),
    )?;
    let alt_apply =
        board.apply_cli_import(&apply_input(&project_id, Some(".legion-cli-alt"), None))?;
    assert!(
        !alt_apply
            .card
            .spec
            .source_refs
            .iter()
            .any(|r| r.ends_with("config.yaml"))
    );
    assert_eq!(
        alt_apply.tasks[0].files_allowed,
        vec!["src/lib.rs".to_owned()]
    );

    fs::write(
        alt_dir.join("config.yaml"),
        "mcpHttpToolAllowlist: { serverA: [tool_a] }\n",
    )?;
    let map_preview = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id,
        cli_dir: Some(".legion-cli-alt".to_owned()),
        spec_id: None,
    })?;
    assert!(
        map_preview
            .unsupported_policies
            .iter()
            .any(|p| p.key == "mcpHttpToolAllowlist" && p.blocks_execution)
    );
    Ok(())
}

#[tokio::test]
async fn spec_stage_cli_card_rejects_start_execute_preserves_digests_and_approves_spec()
-> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = copy_fixture_cli(repo_path)?;
    for rel in ["workflow/plan-approval.yaml", "workflow/execution.yaml"] {
        let p = cli_dir.join(rel);
        if p.exists() {
            fs::remove_file(p)?;
        }
    }
    for dir in ["tasks", "plans"] {
        let p = cli_dir.join(dir);
        if p.exists() {
            fs::remove_dir_all(p)?;
        }
    }
    let project_id = ProjectId::new("proj-board-1")?;
    let applied = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    assert_eq!(applied.card.summary.stage, WorkflowBoardStage::Spec);
    let card_id = applied.card_id.clone();

    assert_failed_start_preserves_state(
        &board,
        &card_id,
        1,
        None,
        WorkflowBoardRequestErrorCode::InvalidStageTransition,
        1,
    )
    .await?;

    let card_dir = repo_path.join(".legion/workflows").join(card_id.as_str());
    let spec_t1 = fs::read(card_dir.join("spec.md"))?;
    let design_t1 = fs::read(card_dir.join("design.md"))?;
    let plan_t1 = fs::read(card_dir.join("plan.md"))?;
    std::thread::sleep(std::time::Duration::from_millis(5));

    let acked = board.apply_cli_import(&apply_input(&project_id, None, Some(true)))?;
    assert_eq!(acked.revision, 2);
    assert_eq!(fs::read(card_dir.join("spec.md"))?, spec_t1);
    assert_eq!(fs::read(card_dir.join("design.md"))?, design_t1);
    assert_eq!(fs::read(card_dir.join("plan.md"))?, plan_t1);

    let approved = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id,
                expected_revision: 2,
                expected_digest: acked.card.spec.spec_digest.clone(),
            },
            "client",
        )
        .await?;
    assert_eq!(approved.revision, 3);
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Plan);
    Ok(())
}

#[tokio::test]
async fn cli_import_case_b_requires_reack_when_policy_escalates_to_blocking() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = repo_path.join(".legion-cli-esc");
    fs::create_dir_all(cli_dir.join("specs/spec-esc"))?;
    fs::write(
        cli_dir.join("specs/spec-esc/SPEC.md"),
        "---\ntitle: Escalation Test\n---\nBody\n",
    )?;
    fs::write(
        cli_dir.join("config.yaml"),
        "sandbox:\n  requireHardened: true\nmcpHttpToolAllowlist: []\n",
    )?;
    let project_id = ProjectId::new("proj-board-1")?;
    let first = board.apply_cli_import(&apply_input(
        &project_id,
        Some(".legion-cli-esc"),
        Some(true),
    ))?;
    assert_eq!(first.revision, 1);
    assert!(
        first
            .unsupported_policies
            .iter()
            .all(|p| p.status == WorkflowBoardCliImportPolicyStatus::Acknowledged)
    );

    fs::write(
        cli_dir.join("config.yaml"),
        "sandbox:\n  requireHardened: true\nmcpHttpToolAllowlist:\n  serverA: [read]\n",
    )?;
    let escalated =
        board.apply_cli_import(&apply_input(&project_id, Some(".legion-cli-esc"), None))?;
    assert_eq!(escalated.revision, 2);
    let mcp = escalated
        .unsupported_policies
        .iter()
        .find(|p| p.key == "mcpHttpToolAllowlist")
        .ok_or("missing mcpHttpToolAllowlist")?;
    assert!(mcp.blocks_execution);
    assert_eq!(mcp.status, WorkflowBoardCliImportPolicyStatus::Unsupported);
    assert!(escalated.card.ship_readiness.as_ref().is_some_and(|sr| {
        sr.blockers
            .iter()
            .any(|b| b.kind == WorkflowBoardShipBlockerKind::PolicyUnacknowledged)
    }));
    let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
    let acked_at: Option<String> = conn.query_row(
        "SELECT policies_acknowledged_at FROM workflow_board_cli_imports WHERE card_id = ?1",
        [escalated.card_id.as_str()],
        |r| r.get(0),
    )?;
    assert!(acked_at.is_none());
    Ok(())
}

#[tokio::test]
async fn missing_deliverables_restored_on_policy_ack_match_sqlite_digests() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_path = Path::new(&repo_str);
    let cli_dir = copy_fixture_cli(repo_path)?;
    for rel in ["workflow/plan-approval.yaml", "workflow/execution.yaml"] {
        let p = cli_dir.join(rel);
        if p.exists() {
            fs::remove_file(p)?;
        }
    }
    for dir in ["tasks", "plans"] {
        let p = cli_dir.join(dir);
        if p.exists() {
            fs::remove_dir_all(p)?;
        }
    }
    let project_id = ProjectId::new("proj-board-1")?;
    let applied = board.apply_cli_import(&apply_input(&project_id, None, None))?;
    assert_eq!(applied.card.summary.stage, WorkflowBoardStage::Spec);
    let card_id = applied.card_id.clone();

    let (db_spec, db_design, db_plan): (Option<String>, Option<String>, Option<String>) = {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.query_row(
            "SELECT spec_digest, design_digest, plan_digest FROM workflow_board_cards WHERE card_id = ?1",
            [card_id.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
    };
    let card_dir = repo_path.join(".legion/workflows").join(card_id.as_str());
    fs::remove_file(card_dir.join("spec.md"))?;
    fs::remove_file(card_dir.join("design.md"))?;
    fs::remove_file(card_dir.join("plan.md"))?;
    std::thread::sleep(std::time::Duration::from_millis(20));

    let acked = board.apply_cli_import(&apply_input(&project_id, None, Some(true)))?;
    assert_eq!(acked.revision, 2);
    assert_eq!(
        Some(sha256_prefixed(&fs::read(card_dir.join("spec.md"))?)),
        db_spec
    );
    assert_eq!(
        Some(sha256_prefixed(&fs::read(card_dir.join("design.md"))?)),
        db_design
    );
    assert_eq!(
        Some(sha256_prefixed(&fs::read(card_dir.join("plan.md"))?)),
        db_plan
    );

    let approved = board
        .approve_spec(
            &WorkflowBoardApproveSpecInput {
                card_id,
                expected_revision: 2,
                expected_digest: acked.card.spec.spec_digest.clone(),
            },
            "client",
        )
        .await?;
    assert_eq!(approved.revision, 3);
    assert_eq!(approved.card.summary.stage, WorkflowBoardStage::Plan);
    Ok(())
}

async fn assert_native_import_refusal(
    orch: &legion_orchestrator::Orchestrator,
    board: &ProjectWorkflowBoardService,
    project_id: &ProjectId,
    cli_dir: &Path,
    case_b: &legion_contracts::workflow_board::WorkflowBoardApplyCliImportResult,
) -> TestResult {
    board
        .update_spec(&WorkflowBoardUpdateSpecInput {
            preparation_obligations: None,
            brownfield_context: None,
            card_id: case_b.card_id.clone(),
            expected_revision: case_b.revision,
            title: Some("Owned By LegionCode".to_owned()),
            brief: None,
            intake_goal: None,
            input_paths: None,
            acceptance_criteria: None,
            constraints: None,
            source_refs: None,
            wireframes_index: legion_contracts::orchestration::PatchValue::Absent,
        })
        .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        conn.execute("UPDATE workflow_board_cli_imports SET last_synced_at='2000-01-01T00:00:00Z' WHERE card_id=?1",[case_b.card_id.as_str()])?;
        conn.execute("UPDATE workflow_board_decisions SET last_action='edit',round_index=1,answer='Native selected answer',updated_at='2001-01-01T00:00:00Z' WHERE card_id=?1",[case_b.card_id.as_str()])?;
    }
    let before = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: case_b.card_id.clone(),
        project_id: Some(project_id.clone()),
    })?;
    let before_json = serde_json::to_value(&before)?;
    let root = cli_dir
        .parent()
        .ok_or("workspace")?
        .join(".legion/workflows")
        .join(case_b.card_id.as_str());
    let files = card_file_snapshot(&root)?;
    let input = WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
    };
    let unchanged = board.preview_cli_import(&input)?;
    assert!(unchanged.can_apply);
    let prior = unchanged.reconciliation.ok_or("unchanged reconciliation")?;
    assert!(prior.native_owned);
    assert!(!prior.source_changed);
    let no_op = board.apply_cli_import(&apply_input(project_id, None, None))?;
    assert_eq!(no_op.revision, 4);
    fs::write(cli_dir.join("workflow/assurance.yaml"), "mode: strict\n")?;
    let preview = board.preview_cli_import(&input)?;
    assert!(!preview.can_apply);
    assert!(
        preview
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("native edits"))
    );
    let reconcile = preview.reconciliation.ok_or("changed reconciliation")?;
    assert_eq!(reconcile.card_id, case_b.card_id);
    assert_eq!(reconcile.last_imported_revision, 3);
    assert_eq!(reconcile.card_revision, 4);
    assert_eq!(
        reconcile.imported_source_digest,
        prior.imported_source_digest
    );
    assert_eq!(reconcile.current_source_digest, preview.source_digest);
    assert!(reconcile.native_owned && reconcile.source_changed);
    let case_c = board.apply_cli_import(&apply_input(project_id, None, None))?;
    assert_eq!(case_c.revision, 4);
    {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        let sync: String = conn.query_row(
            "SELECT last_synced_at FROM workflow_board_cli_imports WHERE card_id=?1",
            [case_c.card_id.as_str()],
            |row| row.get(0),
        )?;
        assert_eq!(sync, "2000-01-01T00:00:00Z");
    }
    let after_json = serde_json::to_value(&case_c.card)?;
    for key in [
        "spec",
        "exploration",
        "tasks",
        "plan",
        "specApproval",
        "planApproval",
        "revisions",
        "history",
        "cliImport",
    ] {
        assert_eq!(after_json[key], before_json[key], "preserve {key}");
    }
    assert_eq!(card_file_snapshot(&root)?, files);
    let c_prov = case_c.card.cli_import.as_ref().expect("cli_import");
    assert_eq!(case_c.unsupported_policies, c_prov.unsupported_policies);
    assert_eq!(case_c.historical_receipts, c_prov.historical_receipts);
    assert_eq!(case_c.missing_log_notes, c_prov.missing_log_notes);
    Ok(())
}

fn card_file_snapshot(
    root: &Path,
) -> Result<std::collections::BTreeMap<PathBuf, Vec<u8>>, Box<dyn std::error::Error>> {
    let mut files = std::collections::BTreeMap::new();
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path.is_dir() {
            files.extend(card_file_snapshot(&path)?);
        } else {
            files.insert(path.clone(), fs::read(path)?);
        }
    }
    Ok(files)
}
