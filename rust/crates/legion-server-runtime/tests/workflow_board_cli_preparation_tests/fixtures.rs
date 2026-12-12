use super::*;

pub(super) async fn confirm_after_native_spec_edit(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    prior:&legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput,
    principal: legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal<'_>,
) -> Result<
    legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput,
    Box<dyn std::error::Error>,
> {
    let edited=board.update_spec(&serde_json::from_value(json!({"cardId":prior.card_id,"expectedRevision":prior.expected_revision,"brief":"Changed native meaning"}))?).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        assert!(
            legion_persistence::workflow_board_repo::cli_adoption_spec_mapping::require_current(
                &conn,
                &prior.card_id
            )
            .is_err()
        );
    }
    let restored=board.update_spec(&serde_json::from_value(json!({"cardId":prior.card_id,"expectedRevision":edited.revision,"brief":"Preserve exact preparation inputs"}))?).await?;
    let mut current = prior.clone();
    current.receipt_id = "confirmed-after-edit".into();
    current.expected_revision = i64::try_from(restored.revision)?;
    current.expected_spec_digest = restored.spec_digest.ok_or("restored digest")?;
    current.predecessor_receipt_id = Some(prior.receipt_id.clone());
    assert!(
        board
            .confirm_cli_spec_mapping(prior, principal)
            .await
            .is_err()
    );
    board.confirm_cli_spec_mapping(&current, principal).await?;
    Ok(current)
}

pub(super) fn write_equivalent_spec_source(root: &Path) -> TestResult {
    let mut source = preparation(root)?;
    source["strategy"] = json!({"kind":"outcomes","granularity":"standard","outcomes":[]});
    source["testingMethods"] = json!([]);
    source["specArtifacts"][0]["inputs"] = json!([]);
    source["specArtifacts"][0]["fields"] = json!({"goal":"Retain behavior","affectedPaths":"src","constraints":"Local only","assumptions":"Single process"});
    source["specArtifacts"][1]["fields"] = json!({"outcomes":"Retain output","invariants":"Existing output retained","acceptanceIds":"AC-01","qualityAttributes":"Bounded resource use"});
    fs::write(
        root.join(".legion-cli/specs/spec-integrity/SPEC.md"),
        "---\nschemaVersion: legion-cli-spec/v1\nworkflowPolicyVersion: 2\nid: spec-integrity\ntitle: Input integrity\nproblem: Preserve exact preparation inputs\ndecisions: []\nacceptance:\n  - id: AC-01\n    statement: Preserve input identity\n---\nContext.\n",
    )?;
    fs::create_dir_all(root.join(".legion-cli/discuss"))?;
    fs::write(
        root.join(".legion-cli/discuss/DISCUSS.md"),
        "---\nschemaVersion: legion-cli-discuss/v1\ndecisions: []\n---\n",
    )?;
    write_preparation(root, &source)?;
    Ok(())
}

pub(super) fn assert_unapproved_historical_spec(
    card: &legion_contracts::workflow_board::WorkflowCardDetail,
) -> TestResult {
    let provenance = card.cli_import.as_ref().ok_or("import provenance")?;
    assert!(card.spec_approval.is_none());
    assert!(provenance.historical_receipts.iter().any(|receipt|
        receipt.kind == legion_contracts::workflow_board::WorkflowBoardCliImportHistoricalReceiptKind::SpecApproval
        && receipt.requires_native_revalidation));
    Ok(())
}

pub(super) fn assert_spec_mapping_approval_ancestry(
    conn: &rusqlite::Connection,
    card: &str,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    use legion_persistence::workflow_board_repo::cli_adoption_spec_mapping as mapping;
    assert!(
        legion_persistence::workflow_board_repo::cli_adoption::require_mapped(conn, card).is_err()
    );
    let bound:String=conn.query_row("SELECT json_extract(metadata_json,'$.cliSpecMapping.receiptId') FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid'",[card],|r|r.get(0))?;
    assert_eq!(bound, "confirmed-after-edit");
    let pending:String=conn.query_row("SELECT json_extract(metadata_json,'$.cliSpecMapping.pendingPlanManifestDigest') FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid'",[card],|r|r.get(0))?;
    assert_eq!(
        pending,
        draft
            .plan_obligations
            .as_ref()
            .ok_or("pending Plan source")?
            .digest
    );
    assert_eq!(
        mapping::require_approved(conn, card)?
            .ok_or("approved mapping")?
            .input
            .receipt_id,
        "confirmed-after-edit"
    );
    Ok(())
}
