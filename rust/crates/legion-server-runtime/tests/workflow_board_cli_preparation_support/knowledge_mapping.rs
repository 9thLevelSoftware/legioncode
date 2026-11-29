use super::*;
use legion_persistence::workflow_board_repo::{
    cli_adoption_spec_mapping as mapping, decision_delegation::DecisionPrincipal,
};

pub(super) fn issue_human(
    orch: &legion_orchestrator::Orchestrator,
) -> Result<legion_persistence::auth_mutations::IssuedSession, Box<dyn std::error::Error>> {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    Ok(legion_persistence::auth_mutations::issue_scoped_session(
        &conn,
        legion_persistence::auth_mutations::IssueSessionInput::default()
            .with_subject("mapping-owner"),
    )?)
}

pub(super) fn prepare(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &Path,
) -> TestResult {
    let preview = board.preview_cli_import(&preview_input()?)?;
    let mut source = preview.spec_manifest[0]
        .preparation_review
        .as_ref()
        .ok_or("review")?
        .source_document
        .clone();
    fs::write(root.join("knowledge.md"), "Unreviewed local constraints")?;
    fs::write(root.join("input.md"), "Unreviewed consuming input")?;
    let reference = json!({"path":"input.md","digest":digest(b"Unreviewed consuming input")});
    source["knowledge"] =
        json!([{"path":"knowledge.md","digest":digest(b"Unreviewed local constraints")},reference]);
    source["assessment"]["stageDecisions"][0]["evidenceRefs"] = json!(["knowledge.md#constraints"]);
    source["specArtifacts"][0]["inputs"] = json!([reference]);
    source["planArtifacts"][0]["inputs"]
        .as_array_mut()
        .ok_or("inputs")?
        .push(reference);
    write_preparation(root, &source)
}

pub(super) fn prepare_reviewed_wiki(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &Path,
) -> TestResult {
    prepare(board, root)?;
    let path = ".legion-cli/wiki/rules.md";
    let bytes=b"\xef\xbb\xbf--- \t\r\nschemaVersion: legion-cli-wiki-page/v1\r\ntitle: Reviewed constraints\r\ntrust: reviewed\r\nupdated: original-time\r\n---\t\r\n[[unfollowed-source]]\r\n";
    fs::create_dir_all(root.join(".legion-cli/wiki"))?;
    fs::write(root.join(path), bytes)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let mut source = preview.spec_manifest[0]
        .preparation_review
        .as_ref()
        .ok_or("review")?
        .source_document
        .clone();
    source["knowledge"]
        .as_array_mut()
        .ok_or("knowledge")?
        .push(json!({"path":path,"digest":digest(bytes)}));
    source["assessment"]["stageDecisions"][1]["evidenceRefs"] = json!([format!("{path}#rules")]);
    write_preparation(root, &source)
}

pub(super) fn assert_foreign_consumers(
    card: &legion_persistence::workflow_board_repo::types::CardRow,
    draft: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionDraft,
) -> TestResult {
    let spec: Value = serde_json::from_str(&card.spec_json)?;
    assert_eq!(
        spec["preparationObligations"]["knowledgeSources"]
            .as_array()
            .ok_or("knowledge")?
            .len(),
        2
    );
    assert!(
        spec["preparationObligations"]["specArtifacts"][0]["inputs"][0]
            .get("producer")
            .is_none()
    );
    mapping::assess_proposal(&card.title, &card.brief, &spec, draft)?;
    for field in ["path", "digest"] {
        let mut foreign = spec.clone();
        foreign["preparationObligations"]["specArtifacts"][0]["inputs"][0][field] =
            if field == "path" {
                json!("foreign.md")
            } else {
                json!(format!("sha256:{}", "f".repeat(64)))
            };
        assert!(mapping::assess_proposal(&card.title, &card.brief, &foreign, draft).is_err());
    }
    Ok(())
}

pub(super) async fn assert_source_refusals(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &Path,
    input: &mapping::ConfirmSpecMappingInput,
    principal: DecisionPrincipal<'_>,
) -> TestResult {
    let path = root.join("knowledge.md");
    fs::write(&path, "Changed unreviewed constraints")?;
    assert!(
        board
            .confirm_cli_spec_mapping(input, principal)
            .await
            .is_err()
    );
    fs::remove_file(&path)?;
    assert!(
        board
            .confirm_cli_spec_mapping(input, principal)
            .await
            .is_err()
    );
    fs::write(path, "Unreviewed local constraints")?;
    Ok(())
}

pub(super) async fn assert_wiki_refusals(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &Path,
    input: &mapping::ConfirmSpecMappingInput,
    principal: DecisionPrincipal<'_>,
) -> TestResult {
    let path = root.join(".legion-cli/wiki/rules.md");
    let original = fs::read(&path)?;
    let text = std::str::from_utf8(&original)?;
    for changed in [
        text.replace("trust: reviewed", "trust: untrusted"),
        text.replace("trust: reviewed\r\n", ""),
        text.replace("Reviewed constraints", "Changed reviewed constraints"),
    ] {
        fs::write(&path, changed)?;
        assert!(
            board
                .confirm_cli_spec_mapping(input, principal)
                .await
                .is_err()
        );
    }
    fs::write(path, original)?;
    Ok(())
}
