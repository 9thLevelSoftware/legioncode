#![forbid(unsafe_code)]
//! Unit tests for structured computational sensor diagnostic extraction and actionable brief rendering.

use std::fmt::Write as _;

use legion_contracts::workflow_board::{
    WorkflowBoardAcEvidenceMapping, WorkflowBoardAcceptanceCriterion, WorkflowBoardEvidenceMethod,
    WorkflowBoardPlannedCheck, WorkflowBoardTaskContract, WorkflowBoardTaskStatus,
    WorkflowBoardTaskTestingMethod,
};
use legion_workflows::{
    ExecuteBriefInput, MAX_DIAGNOSTICS_PER_SENSOR, ReviewBriefInput, SensorFailureLog,
    SensorToolKind, build_execute_brief_with_sensors, build_review_brief,
    extract_sensor_diagnostics, format_sensor_fix_prompt,
};

#[test]
fn extracts_tsc_oxlint_cargo_vitest_and_ah_guard_with_do_instead_guidance() {
    let tsc_raw = "apps/web/src/App.tsx(42,9): error TS2322: Type 'number' is not assignable to type 'string'.\n\
                   packages/contracts/src/foo.ts:11:5 - error TS6133: 'unusedVar' is declared but its value is never read.";
    let tsc_diags = extract_sensor_diagnostics("effect-tsgo", tsc_raw);
    assert_eq!(tsc_diags.len(), 2);
    assert_eq!(tsc_diags[0].tool, SensorToolKind::Tsc);
    assert_eq!(tsc_diags[0].location_label(), "apps/web/src/App.tsx:42");
    assert_eq!(tsc_diags[0].rule_id, "TS2322");
    assert!(tsc_diags[0].do_instead.contains("Effect Schema"));
    assert_eq!(tsc_diags[1].rule_id, "TS6133");
    assert!(tsc_diags[1].do_instead.contains("unused"));

    let oxlint_raw = "  × legioncode/no-direct-harness-mutation: Direct edits to .harness/ are forbidden. Do instead: Submit a LessonProposal via legion_workbench_propose_lesson.\n\
                         ╭─[apps/server/src/policy/guard.ts:19:7]\n\
                      apps/web/src/poll.test.ts:88:3 error [legioncode/no-polling-loop-in-tests] Avoid polling loops in tests.";
    let ox_diags = extract_sensor_diagnostics("oxlint", oxlint_raw);
    assert_eq!(ox_diags.len(), 2);
    assert_eq!(ox_diags[0].tool, SensorToolKind::Oxlint);
    assert_eq!(
        ox_diags[0].location_label(),
        "apps/server/src/policy/guard.ts:19"
    );
    assert_eq!(ox_diags[0].rule_id, "legioncode/no-direct-harness-mutation");
    assert!(
        ox_diags[0]
            .do_instead
            .contains("legion_workbench_propose_lesson")
    );
    assert_eq!(ox_diags[1].location_label(), "apps/web/src/poll.test.ts:88");
    assert!(ox_diags[1].do_instead.contains("TestClock.adjust"));

    let cargo_raw = "warning: used `unwrap()` on an `Option` value\n\
                       --> rust/crates/legion-workflows/src/demo.rs:27:13\n\
                        |\n\
                      = note: `#[warn(clippy::unwrap_used)]` on by default\n\
                     error[E0308]: mismatched types\n\
                       --> rust/crates/legion-workflows/src/demo.rs:34:20\n\
                      = help: try wrapping the expression in `Ok(...)`";
    let cargo_diags = extract_sensor_diagnostics("cargo", cargo_raw);
    assert_eq!(cargo_diags.len(), 2);
    assert_eq!(cargo_diags[0].tool, SensorToolKind::Cargo);
    assert_eq!(cargo_diags[0].rule_id, "clippy::unwrap_used");
    assert_eq!(
        cargo_diags[0].location_label(),
        "rust/crates/legion-workflows/src/demo.rs:27"
    );
    assert!(cargo_diags[0].do_instead.contains('?'));
    assert_eq!(cargo_diags[1].rule_id, "E0308");
    assert!(cargo_diags[1].do_instead.contains("Ok(...)"));

    let vitest_raw = " FAIL  apps/web/src/Workbench.test.tsx > Workbench > renders mode bar\n\
                      AssertionError: expected false to be true\n\
                       ❯ apps/web/src/Workbench.test.tsx:51:16";
    let vt_diags = extract_sensor_diagnostics("vitest", vitest_raw);
    assert_eq!(vt_diags.len(), 1);
    assert_eq!(vt_diags[0].tool, SensorToolKind::Vitest);
    assert_eq!(
        vt_diags[0].location_label(),
        "apps/web/src/Workbench.test.tsx:51"
    );
    assert!(vt_diags[0].do_instead.contains("vp test run"));

    let ah_raw = "[ah guard] PreToolUse deny ruleId=no-harness-write blocked `.harness/policy.json` — Do instead: Request human policy update in Harness panel.";
    let ah_diags = extract_sensor_diagnostics("ah", ah_raw);
    assert_eq!(ah_diags.len(), 1);
    assert_eq!(ah_diags[0].tool, SensorToolKind::AegisGuard);
    assert_eq!(ah_diags[0].rule_id, "no-harness-write");
    assert_eq!(ah_diags[0].file.as_deref(), Some(".harness/policy.json"));
    assert!(ah_diags[0].do_instead.contains("Harness panel"));
}

#[test]
fn caps_noisy_sensor_walls_and_embeds_actionable_prompts_in_execute_and_review_briefs() {
    let mut noisy = String::new();
    for line_no in 1..=30 {
        let _ = writeln!(
            noisy,
            "src/file.ts({line_no},2): error TS2345: Argument {line_no} mismatch."
        );
    }
    let capped = extract_sensor_diagnostics("tsgo", &noisy);
    assert_eq!(capped.len(), MAX_DIAGNOSTICS_PER_SENSOR);

    let formatted = format_sensor_fix_prompt("tsgo", &noisy);
    assert!(formatted.contains("`src/file.ts:1` (`TS2345`)"));
    assert!(formatted.contains("**Do instead:**"));
    assert!(!formatted.contains("`src/file.ts:25`"));

    let exec_brief = build_execute_brief_with_sensors(
        &ExecuteBriefInput {
            card_id: "card-9".to_owned(),
            card_title: "Fix sensor loop".to_owned(),
            project_id: "proj-1".to_owned(),
            workspace_root: "/ws".to_owned(),
            worktree_path: Some("/wt".to_owned()),
            branch: Some("feat/loop".to_owned()),
            card_revision: 2,
            spec_digest: "sha256:s".to_owned(),
            plan_digest: "sha256:p".to_owned(),
            product_snapshot_digest: Some("sha256:snap".to_owned()),
            task: WorkflowBoardTaskContract {
                parent_id: None,
                required_outputs: None,
                testing_intent: None,
                id: None,
                task_id: "TSK-1".to_owned(),
                title: "Repair lint".to_owned(),
                status: Some(WorkflowBoardTaskStatus::InProgress),
                depends_on: None,
                blocked_by: None,
                blocks: None,
                files_allowed: vec!["src/**".to_owned()],
                files_forbidden: None,
                expected_artifacts: None,
                verification_commands: None,
                testing_method: WorkflowBoardTaskTestingMethod::RegressionFirst,
                testing_limitations: None,
            },
            completed_task_ids: Vec::new(),
            planned_checks: vec![WorkflowBoardPlannedCheck {
                owner_task_id: None,
                id: "chk-ts".to_owned(),
                argv: vec!["vp".to_owned(), "run".to_owned(), "typecheck".to_owned()],
                criterion_id: Some("AC-1".to_owned()),
                description: Some("Typecheck".to_owned()),
            }],
            acceptance_criteria: vec![WorkflowBoardAcceptanceCriterion {
                kind: None,
                not_applicable_when: None,
                priority: None,
                id: "AC-1".to_owned(),
                text: "Zero type errors".to_owned(),
            }],
            constraints: Vec::new(),
            source_refs: Vec::new(),
            expected_output_contract: String::new(),
        },
        &[SensorFailureLog {
            sensor_id: "chk-ts".to_owned(),
            tool_hint: Some("tsc".to_owned()),
            raw_output: "src/index.ts(9,4): error TS2322: Wrong return type.".to_owned(),
        }],
    );
    assert!(
        exec_brief
            .markdown
            .contains("## Actionable Sensor Fix Prompts")
    );
    assert!(exec_brief.markdown.contains("`src/index.ts:9` (`TS2322`)"));
    assert!(exec_brief.markdown.contains("**Do instead:**"));

    let rev_brief = build_review_brief(&ReviewBriefInput {
        card_id: "card-9".to_owned(),
        card_title: "Fix sensor loop".to_owned(),
        project_id: "proj-1".to_owned(),
        workspace_root: "/ws".to_owned(),
        worktree_path: None,
        branch: None,
        card_revision: 2,
        spec_digest: "sha256:s".to_owned(),
        plan_digest: "sha256:p".to_owned(),
        product_snapshot_digest: "sha256:snap".to_owned(),
        spec_summary: "Summary".to_owned(),
        acceptance_criteria: vec![WorkflowBoardAcceptanceCriterion {
            kind: None,
            not_applicable_when: None,
            priority: None,
            id: "AC-1".to_owned(),
            text: "Zero type errors".to_owned(),
        }],
        ac_mappings: vec![WorkflowBoardAcEvidenceMapping {
            acceptance_procedure: None,
            criterion_id: "AC-1".to_owned(),
            method: WorkflowBoardEvidenceMethod::Automated,
            check_ids: Some(vec!["chk-ts".to_owned()]),
            command: None,
            procedure: None,
            external_ref: None,
            external_source: None,
            limitations: None,
        }],
        task_summaries: vec!["TSK-1: completed".to_owned()],
        check_receipt_summaries: vec![
            "chk-clean: passed (exit 0)".to_owned(),
            "[ah guard] PreToolUse deny ruleId=no-rm-rf blocked `rm -rf /`".to_owned(),
        ],
        changed_files_summary: vec!["src/index.ts".to_owned()],
        diff_excerpt: "+const ok = true;".to_owned(),
        diff_notes: String::new(),
        expected_output_contract: String::new(),
    });
    assert!(rev_brief.markdown.contains("- chk-clean: passed (exit 0)"));
    assert!(rev_brief.markdown.contains("`no-rm-rf`"));
    assert!(rev_brief.markdown.contains("**Do instead:**"));
}
