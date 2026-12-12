#![forbid(unsafe_code)]
//! Regression tests for M4.1 Iteration 2 fixes:
//! - `startStage(Execute)` OCC & precondition ordering + immediate disk deliverable sync
//! - Case A / Case B / Case C re-import policy preservation and result parity
//! - Hydrating `"accepted"` CLI decisions as `Resolved`
//! - Scanner & renderer edge cases (`mcpHttpToolAllowlist` maps, multi-checks, quoted commands, `prd.md`/`plans/<id>.md`, `config.yaml` ref)

#[path = "workflow_board_m4_regressions_tests/cli_import_case_b_cases.rs"]
mod cli_import_case_b_cases;
#[path = "workflow_board_m4_regressions_tests/cli_policy2_preparation_is_cases.rs"]
mod cli_policy2_preparation_is_cases;
#[path = "workflow_board_m4_regressions_tests/cli_task_allowlist_refuses_cases.rs"]
mod cli_task_allowlist_refuses_cases;
#[path = "workflow_board_m4_regressions_tests/policy2_native_check_translation_cases.rs"]
mod policy2_native_check_translation_cases;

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
