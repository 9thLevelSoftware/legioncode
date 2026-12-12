#![forbid(unsafe_code)]
//! Integration tests for M4 `.legion-cli/` preview, active lock refusal, idempotent import, policy gates, and historical Ship blocks.

#[path = "workflow_board_m4_cli_import_tests/preview_cli_import_reads_cases.rs"]
mod preview_cli_import_reads_cases;

#[path = "workflow_board_m4_support/mod.rs"]
mod cli_fixture_support;

#[path = "workflow_board_m2_support/mod.rs"]
mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;

use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::{
    WorkflowBoardApplyCliImportInput, WorkflowBoardApproveDeliveryInput,
    WorkflowBoardCliImportHistoricalStatus, WorkflowBoardCliImportLockStatus,
    WorkflowBoardCliImportOwner, WorkflowBoardCliImportSourceSystem, WorkflowBoardGetCardInput,
    WorkflowBoardPreviewCliImportInput, WorkflowBoardRequestErrorCode,
    WorkflowBoardShipBlockerKind, WorkflowBoardStage, WorkflowBoardStageRunStage,
    WorkflowBoardStartStageInput, WorkflowBoardTaskStatus, WorkflowBoardUpdateSpecInput,
};
use rusqlite::params;
use support::{TestResult, replay_model, setup_m2_board};

fn git_commit_count(dir: &Path) -> String {
    let out = StdCommand::new("git")
        .current_dir(dir)
        .args(["rev-list", "--count", "HEAD"])
        .output()
        .expect("git rev-list");
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn repo_legion_cli_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(".legion-cli")
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else if entry.file_type()?.is_file() {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

fn copy_fixture_cli(repo_path: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let dst = repo_path.join(".legion-cli");
    copy_dir_recursive(&repo_legion_cli_dir(), &dst)?;
    cli_fixture_support::prepare_native_supported_cli_task_fixture(&dst)?;
    Ok(dst)
}

fn assert_preview_fields(
    preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult,
) {
    assert_eq!(preview.spec_id, "spec-t3-code");
    assert!(!preview.already_imported);
    assert!(!preview.can_apply);
    assert!(
        preview
            .refusal_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("stale CLI engine lock"))
    );
    assert_eq!(preview.active_locks.len(), 0);
    assert_eq!(preview.stale_locks.len(), 1);
    assert_eq!(
        preview.stale_locks[0].status,
        WorkflowBoardCliImportLockStatus::Stale
    );
    assert_eq!(preview.tasks.len(), 8);
    let tsk2 = preview
        .tasks
        .iter()
        .find(|t| t.task_id == "TSK-0002")
        .expect("TSK-0002");
    assert_eq!(tsk2.id, "TSK-0002");
    assert_eq!(tsk2.status, WorkflowBoardTaskStatus::Blocked);
    assert!(preview.decision_ids.iter().any(|d| d == "D-001"));
    assert!(preview.decision_ids.iter().any(|d| d == "D-008"));
    assert!(preview.assumption_ids.iter().any(|a| a == "ASM-0001"));
    assert!(
        preview
            .acceptance_criterion_ids
            .iter()
            .any(|ac| ac == "AC-P0-01")
    );
    assert!(
        preview
            .acceptance_criterion_ids
            .iter()
            .any(|ac| ac == "AC-CH-01")
    );
    assert!(
        preview
            .missing_log_notes
            .iter()
            .any(|n| n.relative_path.contains("verify-1.log")
                && n.command.as_deref()
                    == Some("node --test packages/provider-mimo/qualification/cli.test.mjs"))
    );
    assert!(
        preview
            .unsupported_policies
            .iter()
            .any(|p| p.key == "sandbox.requireHardened" && p.blocks_execution)
    );
    assert!(
        preview
            .unsupported_policies
            .iter()
            .any(|p| p.key == "qa.passScore" && p.blocks_execution)
    );
    assert!(
        preview
            .unsupported_policies
            .iter()
            .any(|p| p.key == "workflow.assurance" && p.blocks_execution)
    );
}

fn assert_active_lock_refusals(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    project_id: &ProjectId,
    cli_dir: &Path,
) -> TestResult {
    let current_pid = std::process::id();
    fs::write(
        cli_dir.join("index/engine.lock"),
        format!(
            "{{\"pid\": {current_pid}, \"runId\": \"live-run\", \"startedAt\": \"2026-11-26T00:00:00Z\"}}\n"
        ),
    )?;
    let blocked_preview = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
    })?;
    assert!(!blocked_preview.can_apply);
    assert_eq!(blocked_preview.active_locks.len(), 1);
    assert_eq!(
        blocked_preview.active_locks[0].status,
        WorkflowBoardCliImportLockStatus::Active
    );
    assert!(blocked_preview.refusal_reason.is_some());
    let apply_refused = board
        .apply_cli_import(&WorkflowBoardApplyCliImportInput {
            project_id: project_id.clone(),
            cli_dir: None,
            spec_id: None,
            expected_source_digest: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
            model_selection: Some(replay_model()),
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .expect_err("live lock must fail closed");
    assert_eq!(
        apply_refused.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    let card_count_after: i64 = {
        let conn = orch.sink().db().lock().expect("db lock");
        conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |r| {
            r.get(0)
        })?
    };
    assert_eq!(card_count_after, 0);

    fs::remove_file(cli_dir.join("index/engine.lock"))?;
    fs::create_dir_all(cli_dir.join("cache/live-spawn"))?;
    fs::write(
        cli_dir.join("cache/live-spawn/agent.json"),
        format!("{{\"pid\": {current_pid}, \"runId\": \"spawn-1\"}}\n"),
    )?;
    let spawn_preview = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
    })?;
    assert!(!spawn_preview.can_apply);
    assert!(
        spawn_preview
            .active_locks
            .iter()
            .any(|l| l.relative_path.contains("live-spawn"))
    );
    assert_cli_import_lock_refusal(board, project_id, "live-spawn");
    assert!(!cli_dir.join("index/engine.lock").exists());
    fs::remove_dir_all(cli_dir.join("cache/live-spawn"))?;

    fs::create_dir_all(cli_dir.join("cache/runs/run-1"))?;
    fs::write(
        cli_dir.join("cache/runs/run-1/resume.json"),
        "{\"status\": \"running\"}\n",
    )?;
    let resume_preview = board.preview_cli_import(&WorkflowBoardPreviewCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
    })?;
    assert!(!resume_preview.can_apply);
    assert!(
        resume_preview
            .active_locks
            .iter()
            .any(|l| l.relative_path.contains("resume.json"))
    );
    assert_cli_import_lock_refusal(board, project_id, "resume.json");
    assert!(!cli_dir.join("index/engine.lock").exists());
    fs::remove_dir_all(cli_dir.join("cache"))?;
    Ok(())
}

fn assert_cli_import_lock_refusal(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    project_id: &ProjectId,
    message: &str,
) {
    let refused = board
        .apply_cli_import(&WorkflowBoardApplyCliImportInput {
            project_id: project_id.clone(),
            cli_dir: None,
            spec_id: None,
            expected_source_digest: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
            model_selection: Some(replay_model()),
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
        })
        .expect_err("CLI lock must block ownership");
    assert_eq!(
        refused.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(refused.message.contains(message), "{refused:?}");
}

async fn assert_execute_and_ship_gates(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card_id: &legion_contracts::ids::WorkflowCardId,
    detail: &legion_contracts::workflow_board::WorkflowCardDetail,
) -> Result<u64, Box<dyn std::error::Error>> {
    let policy_err = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: card_id.clone(),
            expected_revision: 1,
            stage: WorkflowBoardStageRunStage::Execute,
            task_id: None,
            stable_launch_key: None,
            model_selection: Some(replay_model()),
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: None,
            acknowledged_policies: None,
        })
        .await
        .expect_err("Execute must block on unacknowledged unsupported policies");
    assert_eq!(
        policy_err.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    assert!(policy_err.message.contains("sandbox.requireHardened"));

    assert_ship_blocked(board, card_id, detail).await?;

    let acknowledged_launch = board
        .start_stage(&WorkflowBoardStartStageInput {
            card_id: card_id.clone(),
            expected_revision: 1,
            stage: WorkflowBoardStageRunStage::Execute,
            task_id: None,
            stable_launch_key: None,
            model_selection: Some(replay_model()),
            runtime_mode: None,
            interaction_mode: None,
            workspace_strategy: None,
            acknowledge_unsupported_policies: Some(true),
            acknowledged_policies: Some(vec![
                "sandbox.requireHardened".to_owned(),
                "qa.passScore".to_owned(),
                "skills.trustKeys".to_owned(),
            ]),
        })
        .await
        .expect_err("Execute requires the adopted hardened boundary even with acknowledgement");
    assert_eq!(
        acknowledged_launch.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    assert!(
        acknowledged_launch
            .message
            .contains("requires a verified hardened execution boundary")
    );

    let after_ack = board.get_card_detail(&WorkflowBoardGetCardInput {
        card_id: card_id.clone(),
        project_id: None,
    })?;
    assert_eq!(after_ack.summary.revision, detail.summary.revision);
    assert_eq!(after_ack.cli_import, detail.cli_import);
    Ok(after_ack.summary.revision)
}

async fn assert_ship_blocked(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    card_id: &legion_contracts::ids::WorkflowCardId,
    detail: &legion_contracts::workflow_board::WorkflowCardDetail,
) -> TestResult {
    let ship_readiness = detail
        .ship_readiness
        .as_ref()
        .expect("ship_readiness populated");
    assert!(!ship_readiness.ready);
    assert!(
        ship_readiness
            .blockers
            .iter()
            .any(|b| b.kind == WorkflowBoardShipBlockerKind::PolicyUnacknowledged)
    );
    assert!(
        ship_readiness
            .blockers
            .iter()
            .any(|b| b.kind == WorkflowBoardShipBlockerKind::SpecStale)
    );
    assert!(
        ship_readiness
            .blockers
            .iter()
            .any(|b| b.kind == WorkflowBoardShipBlockerKind::PlanStale)
    );
    let ship_err = board
        .approve_delivery(
            &WorkflowBoardApproveDeliveryInput {
                card_id: card_id.clone(),
                expected_revision: 1,
                expected_product_snapshot_digest: None,
                note: None,
            },
            "client",
        )
        .await
        .expect_err("Ship must remain blocked on historical evidence");
    assert_eq!(
        ship_err.code,
        WorkflowBoardRequestErrorCode::InvalidStageTransition
    );
    Ok(())
}

async fn assert_native_edit_preservation(
    orch: &legion_orchestrator::Orchestrator,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    project_id: &ProjectId,
    cli_dir: &Path,
    card_id: &legion_contracts::ids::WorkflowCardId,
    expected_revision: u64,
) -> TestResult {
    let updated = board
        .update_spec(&WorkflowBoardUpdateSpecInput {
            preparation_obligations: None,
            brownfield_context: None,
            card_id: card_id.clone(),
            expected_revision,
            title: Some("Native Edited Title".to_owned()),
            brief: Some("Native brief preserved".to_owned()),
            intake_goal: None,
            input_paths: None,
            acceptance_criteria: None,
            constraints: None,
            source_refs: None,
            wireframes_index: legion_contracts::orchestration::PatchValue::Absent,
        })
        .await?;
    assert_eq!(updated.card.summary.title, "Native Edited Title");
    fs::write(
        cli_dir.join("assumptions/ASM-0019.md"),
        "---\nid: ASM-0019\n---\nNew note\n",
    )?;
    let preview = serde_json::to_value(board.preview_cli_import(
        &WorkflowBoardPreviewCliImportInput {
            project_id: project_id.clone(),
            cli_dir: None,
            spec_id: None,
        },
    )?)?;
    assert_eq!(
        preview["sourceInputManifest"]["sourceDigest"],
        preview["sourceDigest"]
    );
    let comparison = &preview["reconciliation"]["sourceFileComparison"];
    assert_eq!(comparison["complete"], true);
    assert_eq!(comparison["omittedChangeCount"], 0);
    assert_eq!(
        comparison["changes"],
        serde_json::json!([{
            "path": ".legion-cli/assumptions/ASM-0019.md",
            "importedDigest": null,
            "currentDigest": legion_workflows::sha256_prefixed(b"---\nid: ASM-0019\n---\nNew note\n")
        }])
    );
    let sync_after_edit = board.apply_cli_import(&WorkflowBoardApplyCliImportInput {
        project_id: project_id.clone(),
        cli_dir: None,
        spec_id: None,
        expected_source_digest: None,
        acknowledge_unsupported_policies: None,
        acknowledged_policies: None,
        model_selection: None,
        runtime_mode: None,
        interaction_mode: None,
        workspace_strategy: None,
    })?;
    assert!(!sync_after_edit.created);
    assert_eq!(sync_after_edit.card.summary.title, "Native Edited Title");
    assert_eq!(sync_after_edit.card.summary.stage, WorkflowBoardStage::Spec);
    let conn = orch.sink().db().lock().expect("db lock");
    let last_rev: i64 = conn.query_row(
        "SELECT last_imported_revision FROM workflow_board_cli_imports WHERE card_id = ?1",
        params![card_id.as_str()],
        |r| r.get(0),
    )?;
    assert_eq!(last_rev, 1);
    Ok(())
}
