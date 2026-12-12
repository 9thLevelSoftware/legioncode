use super::*;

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
