#![forbid(unsafe_code)]
//! Integration tests for Wave 2 `legion-server-runtime` Harness & Loop Workbench deliverables.

#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod workflow_board_m2_support;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use legion_contracts::ids::{ProjectId, ProviderInstanceId, WorkbenchLessonId};
use legion_contracts::orchestration::WorkspaceStrategy;
use legion_contracts::permissions::RpcCallerKind;
use legion_contracts::workbench::*;
use legion_contracts::workflow_board::{
    WorkflowBoardAcEvidenceMapping, WorkflowBoardCheckStatus, WorkflowBoardEvidenceMethod,
    WorkflowBoardPlannedCheck, WorkflowBoardRequestErrorCode,
};
use legion_server_runtime::WorkbenchService;
use legion_server_runtime::workbench_sensors::ReportSensorInput;
use m3_support::{m3_task, setup_approved_m3_card};
use workflow_board_m2_support::{TestResult, setup_m2_board};

#[tokio::test]
async fn context_pack_and_aegis_policy_governance_work_honestly() -> TestResult {
    let (_tmp, orch, _board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let svc = WorkbenchService::new(Arc::clone(orch.sink().db()), None);
    let pid = ProjectId::new("proj-board-1")?;

    verify_context_pack_scan(&svc, repo_dir, &pid)?;
    verify_aegis_policy_and_mode_guards(&svc, repo_dir, &pid)
}

fn verify_context_pack_scan(
    svc: &WorkbenchService,
    repo_dir: &Path,
    pid: &ProjectId,
) -> TestResult {
    fs::create_dir_all(repo_dir.join("docs"))?;
    fs::write(repo_dir.join("docs/guide.md"), "# Guide\n")?;
    fs::write(
        repo_dir.join("AGENTS.md"),
        "# Repo Map\nSee [Guide](docs/guide.md) and [Missing](docs/missing.md).\n",
    )?;
    for dir in [".agents/skills/alpha-skill", ".claude/skills/beta-skill"] {
        fs::create_dir_all(repo_dir.join(dir))?;
        fs::write(repo_dir.join(dir).join("SKILL.md"), "# Skill\n")?;
    }
    let pack = svc.get_context_pack(
        &WorkbenchGetContextPackInput {
            project_id: pid.clone(),
            card_id: None,
            run_id: None,
        },
        false,
    )?;
    assert_eq!(pack.repo_map_path.as_deref(), Some("AGENTS.md"));
    assert_eq!(pack.repo_map_lines, 2);
    assert!(pack.repo_map_within_budget);
    assert_eq!(pack.skills_loaded, vec!["alpha-skill", "beta-skill"]);
    assert_eq!(pack.stale_sources, vec!["docs/missing.md"]);
    assert!(
        pack.baseline_digest
            .as_deref()
            .is_some_and(|d| d.starts_with("sha256:"))
    );

    let tight = svc.refresh_context_pack(
        &WorkbenchRefreshContextPackInput {
            project_id: pid.clone(),
            card_id: None,
            run_id: None,
            repo_map_budget_lines: Some(1),
        },
        false,
    )?;
    assert!(!tight.repo_map_within_budget);
    assert!(
        tight
            .poisoning_warnings
            .iter()
            .any(|w| w.contains("exceeds 1-line"))
    );
    Ok(())
}

fn verify_aegis_policy_and_mode_guards(
    svc: &WorkbenchService,
    repo_dir: &Path,
    pid: &ProjectId,
) -> TestResult {
    let agent_mode_err = svc
        .set_autonomy_mode(
            RpcCallerKind::AgentToken,
            &WorkbenchSetAutonomyModeInput {
                project_id: pid.clone(),
                autonomy_mode: AutonomyMode::Automate,
            },
        )
        .expect_err("agent must not set autonomy mode");
    assert_eq!(
        agent_mode_err.code,
        WorkbenchRequestErrorCode::HumanGateRequired
    );

    let agent_policy_err = svc
        .update_harness_policy(
            RpcCallerKind::AgentToken,
            &WorkbenchUpdateHarnessPolicyInput {
                project_id: pid.clone(),
                overrides: vec![],
            },
        )
        .expect_err("agent must not update .harness/policy.json");
    assert_eq!(
        agent_policy_err.code,
        WorkbenchRequestErrorCode::HumanGateRequired
    );

    let overrides = vec![HarnessRuleOverride {
        rule_id: "no-force-push".to_owned(),
        verdict: HarnessRuleVerdict::Deny,
        pattern: Some("git push --force".to_owned()),
        reason: Some("Protect shared branches".to_owned()),
    }];
    let pol_res = svc.update_harness_policy(
        RpcCallerKind::Client,
        &WorkbenchUpdateHarnessPolicyInput {
            project_id: pid.clone(),
            overrides: overrides.clone(),
        },
    )?;
    assert_eq!(pol_res.overrides, overrides);
    assert!(repo_dir.join(".harness/policy.json").is_file());

    let _ = svc.set_autonomy_mode(
        RpcCallerKind::Client,
        &WorkbenchSetAutonomyModeInput {
            project_id: pid.clone(),
            autonomy_mode: AutonomyMode::Manual,
        },
    )?;
    let manual_pack = svc.refresh_context_pack(
        &WorkbenchRefreshContextPackInput {
            project_id: pid.clone(),
            card_id: None,
            run_id: None,
            repo_map_budget_lines: None,
        },
        false,
    )?;
    assert_eq!(manual_pack.exposed_mcp_tools_count, 0);
    Ok(())
}

#[tokio::test]
async fn runtime_qualification_and_dual_health_sensors_work_honestly() -> TestResult {
    let (_tmp, orch, _board, _repo_str) = setup_m2_board()?;
    let svc = WorkbenchService::new(Arc::clone(orch.sink().db()), None);
    let pid = ProjectId::new("proj-board-1")?;

    for (prov, expected) in [
        ("devReplay", QualificationStatus::Qualified),
        ("missing-cli-runtime-xyz", QualificationStatus::Failed),
    ] {
        let q = svc
            .qualify_runtime(&WorkbenchQualifyRuntimeInput {
                project_id: pid.clone(),
                provider_instance_id: ProviderInstanceId::new(prov)?,
                sandbox_backend: Some(SandboxBackend::Copy),
            })
            .await?;
        assert_eq!(q.status, expected);
    }

    let _ = svc.report_sensor(&ReportSensorInput {
        project_id: "proj-board-1".to_owned(),
        sensor_id: "eval-gate-refusal".to_owned(),
        label: "Gate Refusal Eval".to_owned(),
        kind: SensorKind::Inferential,
        status: SensorStatus::Passed,
        detail: Some("4/4 cases passed".to_owned()),
    })?;

    let health = svc
        .get_harness_health(&WorkbenchGetHarnessHealthInput {
            project_id: pid,
            card_id: None,
        })
        .await?;
    // No mode was chosen, and agents already work under Delegate then.
    assert_eq!(health.autonomy_mode, AutonomyMode::Delegate);
    assert_eq!(health.qualifications.len(), 2);
    assert!(
        health
            .computational_sensors
            .iter()
            .any(|s| s.sensor_id == "protected-inputs")
    );
    assert!(
        health
            .inferential_sensors
            .iter()
            .any(|s| s.sensor_id == "eval-gate-refusal" && s.status == SensorStatus::Passed)
    );
    Ok(())
}

fn ac_mapping(check_id: Option<&str>) -> Vec<WorkflowBoardAcEvidenceMapping> {
    vec![WorkflowBoardAcEvidenceMapping {
        acceptance_procedure: None,
        criterion_id: "AC-01".to_owned(),
        method: if check_id.is_some() {
            WorkflowBoardEvidenceMethod::Automated
        } else {
            WorkflowBoardEvidenceMethod::Manual
        },
        check_ids: check_id.map(|c| vec![c.to_owned()]),
        command: None,
        procedure: check_id.is_none().then(|| "Verify archive".to_owned()),
        external_ref: None,
        external_source: None,
        limitations: None,
    }]
}

#[tokio::test]
async fn protected_verification_inputs_fail_closed_on_candidate_tampering() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    fs::write(repo_dir.join("verify_guard.mjs"), "process.exit(0);\n")?;
    fs::write(
        repo_dir.join("oxlint.json"),
        "{\"rules\":{\"no-debugger\":\"error\"}}\n",
    )?;

    let checks = vec![WorkflowBoardPlannedCheck {
        owner_task_id: None,
        id: "chk-guard".to_owned(),
        argv: vec!["node".to_owned(), "verify_guard.mjs".to_owned()],
        criterion_id: Some("AC-01".to_owned()),
        description: Some("Protected verification script".to_owned()),
    }];
    let (cid, rev) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/**"], vec!["oxlint.json"], &[])],
        checks,
        ac_mapping(Some("chk-guard")),
    ))
    .await?;

    // Clean run passes before tampering.
    let clean = board
        .run_planned_check(cid.as_str(), "chk-guard", Some(rev))
        .await?;
    assert_eq!(
        clean.check_receipts[0].status,
        WorkflowBoardCheckStatus::Passed
    );

    // Candidate tampers with oxlint.json (protected verification input) -> check fails closed!
    fs::write(repo_dir.join("oxlint.json"), "{\"rules\":{}}\n")?;
    let tamper_err = board
        .run_planned_check(cid.as_str(), "chk-guard", None)
        .await
        .expect_err("tampering with oxlint.json must fail verification closed");
    assert_eq!(
        tamper_err.code,
        WorkflowBoardRequestErrorCode::ContractConflict
    );
    assert!(tamper_err.message.contains("oxlint.json"));
    assert!(tamper_err.message.contains("Do instead:"));
    Ok(())
}

#[tokio::test]
async fn sibling_task_edits_are_not_tampering_but_unassigned_files_stay_protected() -> TestResult {
    let (_tmp, _orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    fs::create_dir_all(repo_dir.join("src"))?;
    fs::write(repo_dir.join("verify_guard.mjs"), "process.exit(0);\n")?;
    for file in ["src/a.js", "src/b.js", "LICENSE.txt", "oxlint.json"] {
        fs::write(repo_dir.join(file), "original\n")?;
    }
    let checks = vec![WorkflowBoardPlannedCheck {
        owner_task_id: None,
        id: "chk-guard".to_owned(),
        argv: vec!["node".to_owned(), "verify_guard.mjs".to_owned()],
        criterion_id: Some("AC-01".to_owned()),
        description: None,
    }];
    let (cid, _) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![
            m3_task(
                "TSK-1",
                vec!["src/a.js"],
                vec!["src/b.js", "LICENSE.txt"],
                &[],
            ),
            m3_task("TSK-2", vec!["src/b.js"], vec!["src/a.js"], &["TSK-1"]),
        ],
        checks,
        ac_mapping(Some("chk-guard")),
    ))
    .await?;

    fs::write(repo_dir.join("src/a.js"), "task one\n")?;
    fs::write(repo_dir.join("src/b.js"), "task two\n")?;
    let passed = board
        .run_planned_check(cid.as_str(), "chk-guard", None)
        .await?;
    assert_eq!(
        passed.check_receipts[0].status,
        WorkflowBoardCheckStatus::Passed
    );

    for file in ["LICENSE.txt", "oxlint.json"] {
        fs::write(repo_dir.join(file), "changed\n")?;
        let refused = board
            .run_planned_check(cid.as_str(), "chk-guard", None)
            .await
            .expect_err("files no task may change stay protected");
        assert!(refused.message.contains(file), "{}", refused.message);
        assert!(!refused.message.contains("src/"), "{}", refused.message);
        fs::write(repo_dir.join(file), "original\n")?;
    }
    Ok(())
}

#[tokio::test]
async fn codify_synthesis_human_gated_promotion_and_archive_vault_seal_bundle() -> TestResult {
    let (_tmp, orch, board, repo_str) = setup_m2_board()?;
    let repo_dir = Path::new(&repo_str);
    let svc = WorkbenchService::new(Arc::clone(orch.sink().db()), None);
    let pid = ProjectId::new("proj-board-1")?;

    // Seed .harness/metrics.jsonl with rule firing >= 2 times and BUG-001.yaml.
    fs::create_dir_all(repo_dir.join(".harness/memory/bugs"))?;
    fs::write(
        repo_dir.join(".harness/metrics.jsonl"),
        "{\"ruleId\":\"no-git-no-verify\",\"verdict\":\"deny\",\"command\":\"git commit --no-verify\",\"reason\":\"Never bypass git hooks\"}\n\
         {\"ruleId\":\"no-git-no-verify\",\"verdict\":\"deny\",\"command\":\"git push --no-verify\",\"reason\":\"Never bypass git hooks\"}\n",
    )?;
    fs::write(
        repo_dir.join(".harness/memory/bugs/BUG-001.yaml"),
        "id: BUG-001\ntitle: Inline Schema decode in loop\nsummary: Hoist decoders\nrule_id: hoist-schema-decoder\ndo_instead: Hoist Schema.decodeUnknownExit to module scope\noccurrences: 3\n",
    )?;

    let listed = svc.list_lessons(&WorkbenchListLessonsInput {
        project_id: pid.clone(),
        status: Some(LessonProposalStatus::Proposed),
    })?;
    assert!(listed.lessons.len() >= 2);
    assert!(
        listed
            .lessons
            .iter()
            .any(|l| l.proposed_diff.contains("Do instead:"))
    );

    // Agent proposes an explicit oxlint_rule lesson.
    let proposed = svc.propose_lesson(&WorkbenchProposeLessonInput {
        project_id: pid.clone(),
        lesson_id: Some(WorkbenchLessonId::new("lesson-agent-1")?),
        title: "Ban raw sleep in tests".to_owned(),
        summary: "Use deterministic TestClock".to_owned(),
        target_kind: LessonTargetKind::OxlintRule,
        target_path: "oxlint-plugin-legioncode/rules/no-raw-sleep.ts".to_owned(),
        proposed_diff: String::new(),
        source_refs: Some(vec!["checks/lint.json".to_owned()]),
        incident_ids: None,
        recurrence_count: Some(2),
    })?;
    assert_eq!(proposed.status, LessonProposalStatus::Proposed);
    assert!(!repo_dir.join(&proposed.target_path).exists());

    let resolve = |action, note: Option<&str>| {
        svc.resolve_lesson(
            RpcCallerKind::Client,
            "client",
            &WorkbenchResolveLessonInput {
                project_id: pid.clone(),
                lesson_id: proposed.lesson_id.clone(),
                action,
                note: note.map(str::to_owned),
            },
        )
    };
    let premature_apply =
        resolve(LessonResolutionAction::Apply, None).expect_err("unapproved lesson must not apply");
    assert_eq!(
        premature_apply.code,
        WorkbenchRequestErrorCode::InvalidStateTransition
    );

    let approved = resolve(LessonResolutionAction::Approve, Some("Approved"))?;
    assert_eq!(approved.lesson.status, LessonProposalStatus::Approved);

    let applied = resolve(LessonResolutionAction::Apply, Some("Promoted"))?;
    assert_eq!(applied.lesson.status, LessonProposalStatus::Applied);
    assert!(fs::read_to_string(repo_dir.join(&proposed.target_path))?.contains("Do instead:"));

    let (cid, _) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![m3_task("TSK-1", vec!["src/**"], vec![], &[])],
        vec![],
        ac_mapping(None),
    ))
    .await?;
    let archive = svc.archive_run(
        &WorkbenchArchiveRunInput {
            project_id: pid.clone(),
            card_id: Some(cid.clone()),
            run_id: None,
        },
        false,
    )?;
    assert!(archive.manifest_digest.starts_with("sha256:"));
    assert!(archive.artifact_count >= 8);
    let bundle_dir = repo_dir.join(&archive.bundle_path);
    for f in [
        "manifest.json",
        "contract.json",
        "context-pack.json",
        "baseline.json",
        "review.md",
        "eval.json",
        "candidate.patch",
        "delivery-receipt.json",
    ] {
        assert!(
            bundle_dir.join(f).is_file(),
            "missing sealed archive artifact {f}"
        );
    }

    let archives = svc.list_archives(&WorkbenchListArchivesInput {
        project_id: pid,
        card_id: Some(cid),
        run_id: None,
    })?;
    assert_eq!(archives.archives.len(), 1);
    Ok(())
}
