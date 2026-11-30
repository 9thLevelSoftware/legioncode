use super::{TestResult, plan_mapping, preview_input, setup_m2_board};
use legion_contracts::workflow_board::WorkflowBoardCliHistoricalLogPresence as Presence;
use std::{fs, path::Path};
#[tokio::test]
async fn structured_historical_integration_preserves_known_facts_without_current_evidence()
-> TestResult {
    let (temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    plan_mapping::source(root)?;
    fs::create_dir_all(root.join(".legion-cli/workflow"))?;
    fs::create_dir_all(root.join(".legion-cli/cache/runs/old"))?;
    fs::write(
        root.join(".legion-cli/cache/runs/old/present.log"),
        "PRIVATE RAW LOG MUST NOT BECOME EVIDENCE",
    )?;
    fs::create_dir(root.join(".legion-cli/cache/runs/old/not-a-file.log"))?;
    let bytes = format!("schemaVersion: legion-cli-workflow-evidence/v1\nspecId: spec-integrity\nplanFingerprint: {}\napprovalId: prior-cli-approval\nproductFingerprint: {}\nenvironmentFingerprint: {}\nstatus: blocked\ncompletedTaskIds:\n  - task\nupdatedAt: 2026-11-28T01:02:03Z\nreview: null\nblocker: Prior integration not complete\nintegration:\n  - command: git diff --exit-code\n    ok: true\n    started: true\n    status: 0\n    logPath: .legion-cli/cache/runs/old/present.log\n    trustTier: untrusted\n    trustTierNote: prior host claim\n  - command: node --test missing.test.js\n    ok: false\n    started: false\n    status: null\n    error: prior command could not start\n    logPath: .legion-cli/cache/runs/old/missing.log\n    trustTier: untrusted\n    trustTierNote: prior host claim\n  - command: node --test hung.test.js\n    ok: false\n    started: true\n    status: null\n    timedOut: true\n    logPath: .legion-cli/cache/runs/old/not-a-file.log\n    trustTier: untrusted\n    trustTierNote: prior host claim\n", "1".repeat(64), "2".repeat(64), "3".repeat(64)).into_bytes();
    fs::write(root.join(".legion-cli/workflow/execution.yaml"), &bytes)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let receipt = preview
        .historical_receipts
        .iter()
        .find(|r| r.id == "hist-exec-1")
        .ok_or("execution receipt")?;
    let evidence = receipt
        .execution_evidence
        .as_ref()
        .ok_or("Structured source integration facts were discarded")?;
    assert_eq!(evidence.commands.len(), 3);
    assert_eq!(
        evidence
            .commands
            .iter()
            .map(|row| row.log.as_ref().map(|log| log.presence))
            .collect::<Vec<_>>(),
        vec![
            Some(Presence::Present),
            Some(Presence::Missing),
            Some(Presence::Unavailable)
        ]
    );
    assert_eq!(evidence.commands[0].status, Some(0));
    assert_eq!(evidence.commands[1].started, Some(false));
    assert_eq!(evidence.commands[2].timed_out, Some(true));
    assert_eq!(
        evidence.source.as_ref().ok_or("source")?.digest,
        legion_workflows::sha256_prefixed(&bytes)
    );
    assert!(!serde_json::to_string(evidence)?.contains("PRIVATE RAW LOG"));
    assert_eq!(evidence.executed_at, None);
    assert_eq!(receipt.recorded_by, None);
    assert!(receipt.requires_native_revalidation);
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let approvals: u64 =
        conn.query_row("SELECT count(*) FROM workflow_board_approvals", [], |r| {
            r.get(0)
        })?;
    assert_eq!(approvals, 0);
    drop(conn);
    let card_id = archive::prove(&orch, &board, &preview)?;
    assert_eq!(
        fs::read(root.join(".legion-cli/workflow/execution.yaml"))?,
        bytes
    );
    if let Some(manifest) = std::env::var_os("LEGIONCODE_TEST_CLI_HISTORICAL_EVIDENCE_MANIFEST") {
        retain_seed(&temp, root, &card_id, evidence, Path::new(&manifest))?;
        let _ = temp.keep();
    }
    Ok(())
}

fn retain_seed(
    temp: &tempfile::TempDir,
    root: &Path,
    card: &str,
    evidence: &legion_contracts::workflow_board::WorkflowBoardCliHistoricalExecutionEvidence,
    manifest: &Path,
) -> TestResult {
    use std::io::Write as _;
    if !manifest.is_absolute() {
        return Err("manifest must be absolute".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(manifest)?;
    serde_json::to_writer_pretty(
        &mut file,
        &serde_json::json!({"home":temp.path(),"workspace":root,"projectId":"proj-board-1","cardId":card,"expectedEvidence":evidence}),
    )?;
    file.write_all(b"\n")?;
    Ok(())
}

#[path = "historical_integration_archive.rs"]
mod archive;
