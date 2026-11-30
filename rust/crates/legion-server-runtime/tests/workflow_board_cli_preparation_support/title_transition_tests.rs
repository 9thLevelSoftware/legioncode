use super::super::{plan_mapping, setup_m2_board, write_preparation};
use super::{TestResult, adopt_and_approve};
use legion_contracts::workflow_board::{
    WorkflowBoardAcceptCliTitleReconciliationInput as Accept,
    WorkflowBoardCliTitleReconciliationReceipt as Receipt,
    WorkflowBoardCliTitleTransitionAuthority as Authority,
    WorkflowBoardCliTitleTransitionPreflightInput as Input,
    WorkflowBoardCliTitleTransitionProofStatus as Status,
    WorkflowBoardPreviewCliTitleReconciliationInput as TitleQuery,
};
use legion_orchestrator::Orchestrator;
use legion_persistence::workflow_board_repo::{
    self as repo, decision_delegation::DecisionPrincipal,
};
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
#[derive(Debug, Clone, Copy)]
enum Case {
    Plain,
    Body,
    Task,
    EmptySpec,
    Omitted,
    Quoted,
    Derived,
}
struct Context {
    temp: tempfile::TempDir,
    orchestrator: Arc<Orchestrator>,
    board: ProjectWorkflowBoardService,
    root: PathBuf,
    receipt: Receipt,
    subject: String,
    session: String,
}
async fn context(case: Case) -> Result<Context, Box<dyn std::error::Error>> {
    let (temp, orchestrator, board, root) = setup_m2_board()?;
    let root = PathBuf::from(root);
    let mut preparation = plan_mapping::source_document(&root)?;
    if matches!(case, Case::Derived) {
        let digest = legion_workflows::sha256_prefixed(&fs::read(
            root.join(".legion-cli/specs/spec-integrity/SPEC.md"),
        )?);
        preparation["planArtifacts"][0]["inputs"] = json!([{"path":".legion-cli/specs/spec-integrity/SPEC.md","digest":digest.trim_start_matches("sha256:")}]);
    }
    write_preparation(&root, &preparation)?;
    let human = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("title-preflight-owner"),
        )?
    };
    let card = adopt_and_approve(&board, &human.subject, &human.session_id).await?;
    if matches!(case, Case::Omitted) {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
        let import =
            repo::get_cli_import_by_card(&conn, card.summary.card_id.as_str())?.ok_or("import")?;
        let mut provenance: serde_json::Value =
            serde_json::from_str(&import.import_provenance_json)?;
        provenance["sourceInputManifest"]["omittedFileCount"] = json!(1);
        let count = provenance["sourceInputManifest"]["fileCount"]
            .as_u64()
            .ok_or("count")?;
        provenance["sourceInputManifest"]["fileCount"] = json!(count + 1);
        conn.execute(
            "UPDATE workflow_board_cli_imports SET import_provenance_json=?2 WHERE card_id=?1",
            rusqlite::params![
                card.summary.card_id.as_str(),
                serde_json::to_string(&provenance)?
            ],
        )?;
    }
    change_source(&root, case)?;
    let query = TitleQuery {
        project_id: legion_contracts::ids::ProjectId::new("proj-board-1")?,
        card_id: card.summary.card_id,
    };
    let proposal = board.preview_cli_title_reconciliation(&query)?;
    let receipt = board
        .accept_cli_title_reconciliation(
            &Accept {
                command_id: "preflight-title".into(),
                subject: proposal,
            },
            DecisionPrincipal {
                subject: &human.subject,
                session: &human.session_id,
            },
        )
        .await?;
    Ok(Context {
        temp,
        orchestrator,
        board,
        root,
        receipt,
        subject: human.subject,
        session: human.session_id,
    })
}
fn change_source(root: &Path, case: Case) -> TestResult {
    let path = root.join(".legion-cli/specs/spec-integrity/SPEC.md");
    let source = fs::read_to_string(&path)?;
    let title = if matches!(case, Case::Quoted) {
        "title: \"Revised source title\""
    } else {
        "title: Revised source title"
    };
    let mut source = source.replace("title: Input integrity", title);
    if matches!(case, Case::Body) {
        source.push_str("\nUnrelated body amendment before title acceptance.\n");
    }
    fs::write(path, source)?;
    if matches!(case, Case::Task) {
        let task = root.join(".legion-cli/tasks/task.md");
        let mut source = fs::read(&task)?;
        source.extend_from_slice(b"\nUnmapped task source amendment\n");
        fs::write(task, source)?;
    }
    if matches!(case, Case::EmptySpec) {
        fs::create_dir_all(root.join(".legion-cli/specs/additional-empty"))?;
    }
    Ok(())
}
fn read_only_proof(
    context: &Context,
) -> Result<
    legion_contracts::workflow_board::WorkflowBoardCliTitleTransitionPreflight,
    Box<dyn std::error::Error>,
> {
    let id = context.receipt.subject.card_id.as_str();
    let (before, changes) = {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("PRAGMA query_only=ON;")?;
        (
            repo::get_card_detail(&conn, id)?,
            conn.query_row("SELECT total_changes()", [], |row| row.get::<_, u64>(0))?,
        )
    };
    let source = context
        .root
        .join(".legion-cli/specs/spec-integrity/SPEC.md");
    let original = fs::read(&source)?;
    let native = context
        .root
        .join(".legion/workflows")
        .join(id)
        .join("spec.md");
    let original_native = fs::read(&native)?;
    let result = context.board.preflight_cli_title_transition(&Input {
        project_id: context.receipt.subject.project_id.clone(),
        card_id: context.receipt.subject.card_id.clone(),
        reconciliation_command_id: context.receipt.command_id.clone(),
    });
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("PRAGMA query_only=OFF;")?;
        assert_eq!(
            conn.query_row("SELECT total_changes()", [], |row| row.get::<_, u64>(0))?,
            changes
        );
        assert_eq!(repo::get_card_detail(&conn, id)?, before);
    }
    assert_eq!(fs::read(source)?, original);
    assert_eq!(fs::read(native)?, original_native);
    assert!(!context.root.join(".legion-cli/index/engine.lock").exists());
    let proof = result?;
    let value = serde_json::to_value(&proof)?;
    assert_eq!(proof.authority, Authority::None);
    assert!(value["originalCapture"].get("files").is_none());
    assert!(value["currentCapture"].get("files").is_none());
    assert!(!serde_json::to_string(&proof)?.contains(&context.session));
    let mut unsigned = proof.clone();
    unsigned.proof_digest.clear();
    assert_eq!(
        proof.proof_digest,
        legion_workflows::sha256_prefixed(&serde_json::to_vec(&unsigned)?)
    );
    Ok(proof)
}
#[tokio::test]
async fn title_only_preflight_reconstructs_exact_raw_and_synthetic_capture_without_authority_or_writes()
-> TestResult {
    for case in [
        Case::Plain,
        Case::Body,
        Case::Task,
        Case::EmptySpec,
        Case::Omitted,
        Case::Quoted,
        Case::Derived,
    ] {
        let context = context(case).await?;
        let proof = read_only_proof(&context)?;
        let expected = match case {
            Case::Plain => None,
            Case::Body => Some("otherSpecBytesChanged"),
            Case::Task => Some("otherSourceFilesChanged"),
            Case::EmptySpec => Some("aggregateCaptureMismatch"),
            Case::Omitted => Some("captureIncomplete"),
            Case::Quoted => Some("titleScalarEncodingUnsupported"),
            Case::Derived => Some("derivedObservationChanged"),
        };
        if let Some(code) = expected {
            assert_eq!(proof.status, Status::Blocked, "{case:?}");
            assert!(
                proof.blockers.iter().any(|blocker| blocker.code == code),
                "{case:?}: {:?}",
                proof.blockers
            );
        } else {
            assert_eq!(proof.status, Status::Proven);
            assert_eq!(
                proof.reconstructed_spec_digest.as_deref(),
                Some(proof.original_spec_digest.as_str())
            );
            assert_eq!(
                proof.reconstructed_source_digest.as_deref(),
                Some(proof.original_capture.source_digest.as_str())
            );
            assert_eq!(proof.blockers, []);
        }
        assert!(proof.captured_synthetic_part_count >= 1);
        if matches!(case, Case::EmptySpec | Case::Derived) {
            assert_eq!(
                proof.original_capture.file_count,
                proof.current_capture.file_count
            );
            assert_eq!(
                proof.reconstructed_spec_digest.as_deref(),
                Some(proof.original_spec_digest.as_str())
            );
            assert_ne!(
                proof.reconstructed_source_digest.as_deref(),
                Some(proof.original_capture.source_digest.as_str())
            );
        }
        let denied=context.board.approve_spec_authenticated(&serde_json::from_value(json!({"cardId":context.receipt.subject.card_id,"expectedRevision":context.receipt.revision,"expectedDigest":context.receipt.spec_digest}))?,&context.subject,&context.session).await.err().ok_or("read-only preflight granted approval")?;
        assert!(
            denied
                .message
                .contains("CLI mapping draft card revision, phase or native subject is stale"),
            "{}",
            denied.message
        );
        println!(
            "CLI_TITLE_PREFLIGHT case={case:?} status={:?} authority=none nativeWrites=0 syntheticParts={}",
            proof.status, proof.captured_synthetic_part_count
        );
    }
    Ok(())
}

#[path = "source_revision_tests.rs"]
mod source_revision_tests;
