use super::{TestResult, plan_mapping, preview_input, setup_m2_board};
use legion_contracts::workflow_board::{
    WorkflowBoardAdoptAssessedCliDraftInput, WorkflowBoardAdoptCliDraftInput,
    WorkflowBoardCliAdoptionCompatibilityVerdict as Verdict,
};
use serde_json::json;
use std::{fs, path::Path};

pub(super) fn prove_assessment() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let root = Path::new(&root);
    plan_mapping::source(root)?;
    let preview = board.preview_cli_import(&preview_input()?)?;
    let assessment = preview
        .adoption_compatibility
        .as_ref()
        .ok_or("assessment")?;
    assert_supported(assessment)?;
    assert_no_ownership(&orch)?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("compatibility-owner"),
        )?
    };
    let mut request = claimed_input(&preview)?;
    request.expected_compatibility_digest = format!("sha256:{}", "0".repeat(64));
    assert!(
        board
            .adopt_assessed_cli_draft_authenticated(&request, &human.subject, &human.session_id)
            .is_err()
    );
    assert_no_ownership(&orch)?;
    request
        .expected_compatibility_digest
        .clone_from(&assessment.compatibility_digest);
    reject_native_authority(&board, &orch, &request)?;
    assert!(
        board
            .adopt_assessed_cli_draft_authenticated(&request, "forged", "forged")
            .is_err()
    );
    assert_no_ownership(&orch)?;
    let preparation_path = root.join(".legion-cli/workflow/spec-integrity/preparation.yaml");
    let original = fs::read_to_string(&preparation_path)?;
    fs::write(
        &preparation_path,
        original.replace("exit code 0", "Observed behavior"),
    )?;
    let changed = board.preview_cli_import(&preview_input()?)?;
    assert_eq!(
        changed
            .adoption_compatibility
            .as_ref()
            .ok_or("assessment")?
            .verdict,
        Verdict::Unsupported
    );
    assert!(
        board
            .adopt_assessed_cli_draft_authenticated(&request, &human.subject, &human.session_id)
            .is_err()
    );
    assert_no_ownership(&orch)?;
    let current_unsupported = claimed_input(&changed)?;
    assert!(
        board
            .adopt_assessed_cli_draft_authenticated(
                &current_unsupported,
                &human.subject,
                &human.session_id
            )
            .is_err()
    );
    assert_no_ownership(&orch)?;
    fs::write(&preparation_path, &original)?;
    reject_unsupported_variants(
        &board,
        &orch,
        root,
        &original,
        &human.subject,
        &human.session_id,
    )?;
    let adopted = board.adopt_assessed_cli_draft_authenticated(
        &request,
        &human.subject,
        &human.session_id,
    )?;
    assert!(
        adopted
            .card
            .cli_import
            .as_ref()
            .and_then(|p| p.adoption.as_ref())
            .is_some()
    );
    assert!(adopted.card.spec_approval.is_none());
    assert!(adopted.card.plan_approval.is_none());
    Ok(())
}

fn reject_native_authority(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    request: &WorkflowBoardAdoptAssessedCliDraftInput,
) -> TestResult {
    for (subject, scopes, revoked) in [
        (
            "client:compatibility-read",
            vec!["orchestration:read"],
            false,
        ),
        ("thread:compatibility-agent", vec!["*"], false),
        (
            "client:compatibility-revoked",
            vec!["orchestration:operate"],
            true,
        ),
    ] {
        let session = {
            let conn = orch.sink().db().lock().map_err(|_| "db")?;
            let session = legion_persistence::auth_mutations::issue_scoped_session(
                &conn,
                legion_persistence::auth_mutations::IssueSessionInput::default()
                    .with_subject(subject)
                    .with_scopes(scopes),
            )?;
            if revoked {
                assert!(legion_persistence::auth_mutations::revoke_session(
                    &conn,
                    &session.session_id
                )?);
            }
            session
        };
        assert!(
            board
                .adopt_assessed_cli_draft_authenticated(
                    request,
                    &session.subject,
                    &session.session_id
                )
                .is_err(),
            "{subject}"
        );
        assert_no_ownership(orch)?;
    }
    Ok(())
}

fn assert_supported(
    assessment: &legion_contracts::workflow_board::WorkflowBoardCliAdoptionCompatibility,
) -> TestResult {
    assert_eq!(
        assessment.verdict,
        Verdict::SupportedDraft,
        "{:?}",
        assessment.blockers
    );
    assert_eq!(assessment.blockers, []);
    assert!(
        assessment.proposal_digest.is_some()
            && assessment.spec_manifest_digest.is_some()
            && assessment.plan_manifest_digest.is_some()
    );
    let mut unsigned = assessment.clone();
    unsigned.compatibility_digest.clear();
    assert_eq!(
        assessment.compatibility_digest,
        legion_workflows::sha256_prefixed(&serde_json::to_vec(&unsigned)?)
    );
    Ok(())
}

fn reject_unsupported_variants(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &std::sync::Arc<legion_orchestrator::Orchestrator>,
    root: &Path,
    original: &str,
    actor: &str,
    session: &str,
) -> TestResult {
    let fields = original
        .lines()
        .map(|line| {
            let (key, value) = line.split_once(':').ok_or("fixture YAML field")?;
            Ok((key.to_owned(), serde_json::from_str(value)?))
        })
        .collect::<Result<serde_json::Map<String, serde_json::Value>, Box<dyn std::error::Error>>>(
        )?;
    let source = serde_json::Value::Object(fields);
    for variant in 0..6 {
        let mut changed = source.clone();
        match variant {
            0 => changed["strategy"]["kind"] = json!("risk-first"),
            1 => changed["testingMethods"][0]["limitations"] = json!(["Historical-only proof"]),
            2 => changed["acceptanceMappings"][0]["methods"][0]["kind"] = json!("manual"),
            3 => changed["unrecognizedSourceMeaning"] = json!({"required":true}),
            4 => {
                changed["strategy"]
                    .as_object_mut()
                    .ok_or("strategy")?
                    .remove("granularity");
            }
            _ => changed["assurance"] = json!({"required":"unsupported"}),
        }
        super::write_preparation(root, &changed)?;
        let preview = board.preview_cli_import(&preview_input()?)?;
        let assessment = preview
            .adoption_compatibility
            .as_ref()
            .ok_or("assessment")?;
        assert_eq!(
            assessment.verdict,
            Verdict::Unsupported,
            "variant {variant}"
        );
        assert_ne!(assessment.blockers, []);
        assert!(
            board
                .adopt_assessed_cli_draft_authenticated(&claimed_input(&preview)?, actor, session)
                .is_err(),
            "variant {variant}"
        );
        assert_no_ownership(orch)?;
    }
    fs::write(
        root.join(".legion-cli/workflow/spec-integrity/preparation.yaml"),
        original,
    )?;
    Ok(())
}

fn claimed_input(
    preview: &legion_contracts::workflow_board::WorkflowBoardPreviewCliImportResult,
) -> Result<WorkflowBoardAdoptAssessedCliDraftInput, Box<dyn std::error::Error>> {
    Ok(WorkflowBoardAdoptAssessedCliDraftInput {
        draft: WorkflowBoardAdoptCliDraftInput {
            source: serde_json::from_value(
                json!({"projectId":"proj-board-1","specId":"spec-integrity","expectedSourceDigest":preview.source_digest,"modelSelection":super::support::replay_model()}),
            )?,
            preparation_proposal: preview.spec_manifest[0]
                .preparation_review
                .as_ref()
                .and_then(|r| r.native_preparation_proposal.clone())
                .ok_or("proposal")?,
        },
        expected_compatibility_digest: preview
            .adoption_compatibility
            .as_ref()
            .ok_or("assessment")?
            .compatibility_digest
            .clone(),
    })
}

fn assert_no_ownership(orch: &std::sync::Arc<legion_orchestrator::Orchestrator>) -> TestResult {
    let conn = orch.sink().db().lock().map_err(|_| "db")?;
    let imports: i64 =
        conn.query_row("SELECT COUNT(*) FROM workflow_board_cli_imports", [], |r| {
            r.get(0)
        })?;
    let cards: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |r| {
        r.get(0)
    })?;
    assert_eq!((imports, cards), (0, 0));
    Ok(())
}
