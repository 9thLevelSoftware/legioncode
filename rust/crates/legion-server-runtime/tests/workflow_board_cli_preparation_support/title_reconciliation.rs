use super::{TestResult, plan_mapping, preview_input, setup_m2_board};
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptCliTitleReconciliationInput as Accept, WorkflowBoardAdoptCliDraftInput,
    WorkflowBoardPreviewCliTitleReconciliationInput as Preview,
};
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
use serde_json::json;
use std::{fs, path::Path};
#[path = "title_reconciliation_archive.rs"]
mod archive;
#[path = "title_transition_tests.rs"]
mod transition_tests;

async fn adopt_and_approve(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    subject: &str,
    session: &str,
) -> Result<legion_contracts::workflow_board::WorkflowCardDetail, Box<dyn std::error::Error>> {
    let preview = board.preview_cli_import(&preview_input()?)?;
    let adopted = board.adopt_cli_draft_authenticated(&WorkflowBoardAdoptCliDraftInput {
        source: serde_json::from_value(json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}))?,
        preparation_proposal: preview.spec_manifest[0].preparation_review.as_ref().and_then(|review| review.native_preparation_proposal.clone()).ok_or("proposal")?,
    }, subject, session)?;
    let draft = adopted
        .card
        .cli_import
        .as_ref()
        .and_then(|import| import.adoption.as_ref())
        .ok_or("adoption")?;
    board
        .confirm_cli_spec_mapping(
            &repo::cli_adoption_spec_mapping::ConfirmSpecMappingInput {
                receipt_id: "title-source-spec".into(),
                card_id: adopted.card_id.to_string(),
                expected_revision: i64::try_from(adopted.revision)?,
                expected_spec_digest: adopted.card.spec.spec_digest.clone().ok_or("digest")?,
                expected_manifest_digest: draft
                    .spec_obligations
                    .as_ref()
                    .ok_or("manifest")?
                    .digest
                    .clone(),
                predecessor_receipt_id: None,
            },
            DecisionPrincipal { subject, session },
        )
        .await?;
    Ok(board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":adopted.card_id,"expectedRevision":adopted.revision,"expectedDigest":adopted.card.spec.spec_digest}))?, subject, session).await?.card)
}

#[tokio::test]
async fn changed_cli_title_requires_exact_explicit_human_reconciliation() -> TestResult {
    let (temp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    plan_mapping::source(root)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("title-reconciliation-owner"),
        )?
    };
    let card = adopt_and_approve(&board, &human.subject, &human.session_id).await?;
    let id = card.summary.card_id.clone();
    let before = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        (
            repo::get_card_detail(&conn, id.as_str())?.card,
            repo::get_cli_import_by_card(&conn, id.as_str())?.ok_or("import")?,
        )
    };
    let original = root.join(".legion-cli/specs/spec-integrity/SPEC.md");
    let original = if original.exists() {
        original
    } else {
        root.join(".legion-cli/specs/spec-integrity/prd.md")
    };
    let bytes = fs::read_to_string(&original)?;
    fs::write(
        &original,
        bytes.replace("title: Input integrity", "title: Revised source title"),
    )?;
    if let Some(manifest) = std::env::var_os("LEGIONCODE_TEST_CLI_TITLE_CLIENT_FIXTURE_MANIFEST") {
        return retain_client_seed(temp, &board, root, &id, Path::new(&manifest));
    }
    let query: Preview = serde_json::from_value(json!({"projectId":"proj-board-1","cardId":id}))?;
    let marker = root.join(".legion-cli/index/engine.lock");
    fs::write(
        &marker,
        json!({"pid":std::process::id(),"platform":"win32"}).to_string(),
    )?;
    assert!(board.preview_cli_title_reconciliation(&query).is_err());
    fs::remove_file(&marker)?;
    let subject = board.preview_cli_title_reconciliation(&query)?;
    assert_eq!(subject.original_title, "Input integrity");
    assert_eq!(subject.proposed_title, "Revised source title");
    assert_eq!(subject.current_native_title, before.0.title);
    assert_ne!(
        subject.imported_source_digest,
        subject.current_source_digest
    );
    let input = Accept {
        command_id: "accept-source-title".into(),
        subject: subject.clone(),
    };
    let actor = DecisionPrincipal {
        subject: &human.subject,
        session: &human.session_id,
    };
    assert_grant_refusals(&board, &orch, &input).await?;
    assert_refusals(&board, &input, actor, &original, &marker).await?;
    assert_atomic_receipt_failure(&board, &orch, &input, actor).await?;
    let receipt = board.accept_cli_title_reconciliation(&input, actor).await?;
    assert_eq!(receipt.revision, subject.expected_revision + 1);
    assert_eq!(
        board.accept_cli_title_reconciliation(&input, actor).await?,
        receipt
    );
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        assert_accepted(
            &conn,
            id.as_str(),
            &before.0,
            &before.1,
            &input,
            &receipt,
            &temp.path().join("title-cold.sqlite"),
        )?;
    }
    archive::prove(&orch, &receipt, actor)?;
    assert_replay_native_drift(&board, &input, actor, root).await?;
    assert_remaining_blockers(&board, &input, actor, &query, &receipt).await?;
    Ok(())
}

fn assert_accepted(
    conn: &rusqlite::Connection,
    id: &str,
    before: &repo::types::CardRow,
    import: &repo::CliImportRow,
    input: &Accept,
    receipt: &legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationReceipt,
    cold: &Path,
) -> TestResult {
    let current = repo::get_card_detail(conn, id)?.card;
    assert_eq!(current.title, "Revised source title");
    assert_eq!(current.brief, before.brief);
    assert_eq!(current.spec_json, before.spec_json);
    assert_eq!(
        repo::get_cli_import_by_card(conn, id)?.ok_or("import")?,
        *import
    );
    let status: String = conn.query_row("SELECT status FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' ORDER BY approved_at DESC LIMIT 1", [id], |row| row.get(0))?;
    assert_eq!(status, "stale");
    let stored: String = conn.query_row(
        "SELECT receipt_json FROM workflow_board_cli_title_reconciliations WHERE command_id=?1",
        [&input.command_id],
        |row| row.get(0),
    )?;
    assert_eq!(
        serde_json::from_str::<
            legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationReceipt,
        >(&stored)?,
        *receipt
    );
    assert!(conn.execute("UPDATE workflow_board_cli_title_reconciliations SET receipt_json='{}' WHERE command_id=?1", [&input.command_id]).is_err());

    let history = repo::cli_source_reconciliation::history(conn, id)?;
    assert_eq!(history.receipts, vec![receipt.clone()]);
    assert!(!serde_json::to_string(&history)?.contains("acceptedBySession"));
    conn.execute("VACUUM main INTO ?1", [cold.to_str().ok_or("cold path")?])?;
    let reopened = rusqlite::Connection::open(cold)?;
    assert_eq!(
        repo::cli_source_reconciliation::history(&reopened, id)?,
        history
    );
    println!(
        "CLI_TITLE_RECONCILIATION subject={} revision={} nativeSpec={} coldHistoryExact=true originalCapturePreserved=true",
        receipt.subject.subject_digest, receipt.revision, receipt.spec_digest
    );
    Ok(())
}

async fn assert_atomic_receipt_failure(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    input: &Accept,
    actor: DecisionPrincipal<'_>,
) -> TestResult {
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("CREATE TEMP TRIGGER refuse_title_receipt BEFORE INSERT ON workflow_board_cli_title_reconciliations BEGIN SELECT RAISE(ABORT,'injected receipt failure'); END;")?;
    }
    let failure = board
        .accept_cli_title_reconciliation(input, actor)
        .await
        .err()
        .ok_or("injected receipt failure committed")?;
    assert!(
        failure.message.contains("injected receipt failure"),
        "{}",
        failure.message
    );
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    conn.execute_batch("DROP TRIGGER refuse_title_receipt;")?;
    let card = repo::get_card_detail(&conn, input.subject.card_id.as_str())?.card;
    assert_eq!(card.title, input.subject.current_native_title);
    assert_eq!(
        u64::try_from(card.revision)?,
        input.subject.expected_revision
    );
    let valid: u64 = conn.query_row("SELECT count(*) FROM workflow_board_approvals WHERE card_id=?1 AND gate='spec' AND status='valid'", [input.subject.card_id.as_str()], |row| row.get(0))?;
    assert_eq!(valid, 1);
    Ok(())
}

async fn assert_refusals(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Accept,
    actor: DecisionPrincipal<'_>,
    original: &Path,
    marker: &Path,
) -> TestResult {
    let saved = fs::read(original)?;
    assert!(
        board
            .accept_cli_title_reconciliation(
                input,
                DecisionPrincipal {
                    subject: "agent:fake",
                    session: actor.session
                }
            )
            .await
            .is_err()
    );
    let mut forged = input.clone();
    forged.subject.proposed_title = "Unseen choice".into();
    forged.subject.subject_digest =
        repo::cli_source_reconciliation::subject_digest(&forged.subject)?;
    assert!(
        board
            .accept_cli_title_reconciliation(&forged, actor)
            .await
            .is_err()
    );
    fs::write(
        original,
        format!(
            "{}\nSource changed after preview\n",
            fs::read_to_string(original)?
        ),
    )?;
    assert!(
        board
            .accept_cli_title_reconciliation(input, actor)
            .await
            .is_err()
    );
    fs::write(
        original,
        String::from_utf8(saved.clone())?.replace(
            "schemaVersion: legion-cli-spec/v1",
            "schemaVersion: legion-cli-spec/v99",
        ),
    )?;
    let query = Preview {
        project_id: input.subject.project_id.clone(),
        card_id: input.subject.card_id.clone(),
    };
    assert!(board.preview_cli_title_reconciliation(&query).is_err());
    fs::write(original, saved)?;
    let mut foreign = input.clone();
    foreign.subject.project_id = legion_contracts::ids::ProjectId::new("foreign-project")?;
    foreign.subject.subject_digest =
        repo::cli_source_reconciliation::subject_digest(&foreign.subject)?;
    assert!(
        board
            .accept_cli_title_reconciliation(&foreign, actor)
            .await
            .is_err()
    );
    assert!(!marker.exists());
    fs::write(
        marker,
        json!({"pid":std::process::id(),"platform":"win32"}).to_string(),
    )?;
    assert!(
        board
            .accept_cli_title_reconciliation(input, actor)
            .await
            .is_err()
    );
    fs::remove_file(marker)?;
    Ok(())
}

async fn assert_grant_refusals(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    input: &Accept,
) -> TestResult {
    let (reader, revoked) = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let reader = legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("title-reader")
                .with_scopes(["orchestration:read"]),
        )?;
        let revoked = legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("title-revoked"),
        )?;
        assert!(legion_persistence::auth_mutations::revoke_session(
            &conn,
            &revoked.session_id
        )?);
        (reader, revoked)
    };
    for session in [reader, revoked] {
        assert!(
            board
                .accept_cli_title_reconciliation(
                    input,
                    DecisionPrincipal {
                        subject: &session.subject,
                        session: &session.session_id
                    }
                )
                .await
                .is_err()
        );
    }
    Ok(())
}

async fn assert_remaining_blockers(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Accept,
    actor: DecisionPrincipal<'_>,
    query: &Preview,
    receipt: &legion_contracts::workflow_board::WorkflowBoardCliTitleReconciliationReceipt,
) -> TestResult {
    let denied = board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":input.subject.card_id,"expectedRevision":receipt.revision,"expectedDigest":receipt.spec_digest}))?, actor.subject, actor.session).await.err().ok_or("remaining drift acquired approval")?;
    assert!(
        denied
            .message
            .contains("CLI mapping draft card revision, phase or native subject is stale"),
        "{}",
        denied.message
    );
    let still_blocked = board.preview_cli_import(&preview_input()?)?;
    assert!(!still_blocked.can_apply);
    assert_eq!(
        still_blocked
            .reconciliation
            .as_ref()
            .map(|state| state.source_changed),
        Some(true)
    );
    board.update_spec(&serde_json::from_value(json!({"cardId":input.subject.card_id,"expectedRevision":receipt.revision,"title":"Independent native title"}))?).await?;
    assert!(board.preview_cli_title_reconciliation(query).is_err());
    assert!(
        board
            .accept_cli_title_reconciliation(input, actor)
            .await
            .is_err()
    );
    Ok(())
}

fn retain_client_seed(
    temp: tempfile::TempDir,
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &Path,
    card: &legion_contracts::ids::WorkflowCardId,
    manifest: &Path,
) -> TestResult {
    use std::io::Write as _;
    if !manifest.is_absolute() || manifest.exists() {
        return Err("Expected a fresh absolute disposable title-client manifest path".into());
    }
    let preview: Preview =
        serde_json::from_value(json!({"projectId":"proj-board-1","cardId":card}))?;
    let subject = board.preview_cli_title_reconciliation(&preview)?;
    assert_eq!(subject.current_native_title, "Input integrity");
    assert_eq!(subject.proposed_title, "Revised source title");
    assert_eq!(
        board.cli_title_reconciliation_history(&preview)?.receipts,
        []
    );
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(manifest)?;
    serde_json::to_writer_pretty(
        &mut file,
        &json!({"home":temp.path(),"workspace":root,"projectId":preview.project_id,
        "cardId":card,"cardRevision":subject.expected_revision,"sourceSpecPath":subject.source_spec_path,
        "originalTitle":subject.original_title,"newSourceTitle":subject.proposed_title,
        "importedSourceDigest":subject.imported_source_digest,"currentSourceDigest":subject.current_source_digest}),
    )?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    let _ = temp.keep();
    eprintln!(
        "CLI_TITLE_CLIENT_SEED untouched native title and exact source-title drift retained; no reconciliation accepted"
    );
    Ok(())
}

async fn assert_replay_native_drift(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    input: &Accept,
    actor: DecisionPrincipal<'_>,
    root: &Path,
) -> TestResult {
    let path = root
        .join(".legion/workflows")
        .join(input.subject.card_id.as_str())
        .join("spec.md");
    let original = fs::read(&path)?;
    let mut changed = original.clone();
    changed.extend_from_slice(b"\nIndependent native file edit\n");
    fs::write(&path, changed)?;
    let denied = board
        .accept_cli_title_reconciliation(input, actor)
        .await
        .err()
        .ok_or("native-file drift revived replay")?;
    assert!(
        denied.message.contains("Native Spec file changed"),
        "{}",
        denied.message
    );
    fs::write(path, original)?;
    assert_eq!(
        board
            .accept_cli_title_reconciliation(input, actor)
            .await?
            .subject,
        input.subject
    );
    Ok(())
}
