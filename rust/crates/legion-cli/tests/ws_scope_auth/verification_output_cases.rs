use super::helpers::{TestResult, call_unary, connect_ws, issue_token, spawn_srv};
use legion_protocol::rpc_codec::{RpcCauseReason, RpcExit};
use serde_json::{Value, json};

#[tokio::test]
async fn ws_verification_output_requires_scoped_human_run_and_never_claims_invalid_subjects()
-> TestResult {
    let temp = tempfile::tempdir()?;
    let server = spawn_srv(&temp.path().join("verification-output-scope")).await?;
    let history = "workflowBoard.getCliVerificationOutputHistory";
    let preview = "workflowBoard.previewCliVerificationOutput";
    let run = "workflowBoard.runCliVerificationOutput";
    for (subject, scopes, allowed) in [
        ("output-no-scope", vec!["source-control:read"], vec![]),
        (
            "output-reader",
            vec!["orchestration:read"],
            vec![history, preview],
        ),
        (
            "output-human",
            vec!["orchestration:read", "orchestration:operate"],
            vec![history, preview, run],
        ),
        ("thread:output", vec!["*"], vec![history, preview]),
    ] {
        let token = issue_token(&server, subject, &scopes)?;
        let mut socket = connect_ws(&server, &token).await?;
        for route in [history, preview, run] {
            let mut input = json!({"projectId":"missing-project","cardId":"missing-card"});
            if route != history {
                input["checkId"] = json!("missing-check");
            }
            if route == run {
                input["commandId"] = json!("typed-but-no-such-card");
                input["expectedRevision"] = json!(1);
                input["expectedSourceSubjectDigest"] = json!(format!("sha256:{}", "4".repeat(64)));
            }
            let error = failure(call_unary(&mut socket, "output-scope", route, input).await?);
            if allowed.contains(&route) {
                assert_eq!(
                    error["_tag"], "WorkflowBoardRequestError",
                    "{subject} {route}: {error}"
                );
                assert_eq!(
                    error["code"], "card_not_found",
                    "{subject} {route}: {error}"
                );
            } else {
                assert_eq!(
                    error["_tag"], "EnvironmentAuthorizationError",
                    "{subject} {route}: {error}"
                );
            }
        }
    }
    let store = legion_persistence::sqlite::SqliteStore::open(&server.paths().db_path)?;
    for table in [
        "workflow_board_planned_check_claims",
        "workflow_board_verification_output_receipts",
    ] {
        let count: u64 =
            store
                .connection()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })?;
        assert_eq!(count, 0);
    }
    drop(store);
    server.shutdown().await?;
    Ok(())
}

fn failure(exit: RpcExit) -> Value {
    let RpcExit::Failure { cause } = exit else {
        panic!("unexpected output authority acceptance")
    };
    let Some(RpcCauseReason::Fail { error }) = cause.first() else {
        panic!("expected typed failure: {cause:?}")
    };
    error.clone()
}

#[tokio::test]
async fn ws_cli_title_reconciliation_requires_exact_human_operate_grant() -> TestResult {
    let temp = tempfile::tempdir()?;
    let server = spawn_srv(&temp.path().join("title-reconciliation-scope")).await?;
    let preview = "workflowBoard.previewCliTitleReconciliation";
    let history = "workflowBoard.getCliTitleReconciliationHistory";
    let accept = "workflowBoard.acceptCliTitleReconciliation";
    let source_history = "workflowBoard.getCliTitleSourceReviewHistory";
    let source_proposal = "workflowBoard.proposeCliTitleSourceRevision";
    let source_review = "workflowBoard.reviewCliTitleSourceRevision";
    let digest = format!("sha256:{}", "a".repeat(64));
    let scope = json!({"projectId":"missing-project","cardId":"missing-card"});
    let title = json!({
        "schemaVersion":1,"projectId":"missing-project","cardId":"missing-card",
        "expectedRevision":1,"expectedSpecDigest":digest,"importedSourceDigest":digest,
        "currentSourceDigest":digest,"sourceSpecId":"source-spec",
        "sourceSpecPath":".legion-cli/specs/source-spec.md","sourceSpecDigest":digest,
        "originalTitle":"Original title","currentNativeTitle":"Original title",
        "proposedTitle":"New source title","subjectDigest":digest
    });
    let capture = json!({"captureVersion":1,"sourceDigest":digest,"fileCount":1,"omittedFileCount":0,"manifestDigest":digest});
    let proposal = json!({"schemaVersion":"selectedSpecTitle/v1","proposalId":"missing-proposal",
    "expectedSourceEpoch":null,"proposalDigest":digest,"proof":{
        "schemaVersion":1,"authority":"none","observationBoundary":"capturedSourceScan",
        "receipt":{"commandId":"missing-title","subject":title,"revision":2,"specDigest":digest,
            "acceptedBy":"title-human","acceptedAt":"2026-11-29T12:00:00Z"},
        "cardRevision":2,"specDigest":digest,"originalCapture":capture,"currentCapture":capture,
        "originalSpecDigest":digest,"reconstructedSpecDigest":digest,"reconstructedSourceDigest":digest,
        "capturedPartCount":1,"capturedSyntheticPartCount":0,"status":"proven","blockers":[],
        "proofDigest":digest
    }});
    for (subject, scopes, allowed) in [
        ("title-no-scope", vec!["source-control:read"], vec![]),
        (
            "title-reader",
            vec!["orchestration:read"],
            vec![preview, history, source_history],
        ),
        (
            "title-human",
            vec!["orchestration:read", "orchestration:operate"],
            vec![
                preview,
                history,
                accept,
                source_history,
                source_proposal,
                source_review,
            ],
        ),
        (
            "thread:title",
            vec!["*"],
            vec![preview, history, source_history],
        ),
    ] {
        let token = issue_token(&server, subject, &scopes)?;
        let mut socket = connect_ws(&server, &token).await?;
        for (route, input) in [
            (preview, scope.clone()),
            (history, scope.clone()),
            (
                accept,
                json!({"commandId":"title-no-such-card","subject":title}),
            ),
            (source_history, scope.clone()),
            (
                source_proposal,
                json!({"proposalId":"missing-proposal","subject":{
                    "projectId":"missing-project","cardId":"missing-card","reconciliationCommandId":"missing-title"
                }}),
            ),
            (
                source_review,
                json!({"commandId":"missing-review","proposal":proposal,"decision":"accept","reason":"Reviewed the exact requested source transition"}),
            ),
        ] {
            let error = failure(call_unary(&mut socket, "title-scope", route, input).await?);
            let expected = if allowed.contains(&route) {
                "WorkflowBoardRequestError"
            } else {
                "EnvironmentAuthorizationError"
            };
            assert_eq!(error["_tag"], expected, "{subject} {route}: {error}");
        }
    }
    server.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn ws_cli_source_return_requires_scoped_human_and_leaves_no_custody() -> TestResult {
    let temp = tempfile::tempdir()?;
    let server = spawn_srv(&temp.path().join("source-return-scope")).await?;
    let preview = "workflowBoard.previewCliSourceReturn";
    let history = "workflowBoard.getCliSourceReturnHistory";
    let reopen = "workflowBoard.returnCliSourceForRevision";
    let restoration_preview = "workflowBoard.previewCliOriginalSourceRestoration";
    let restoration_history = "workflowBoard.getCliOriginalSourceRestorationHistory";
    let restore = "workflowBoard.acceptCliOriginalSourceRestoration";
    let digest = format!("sha256:{}", "a".repeat(64));
    let scope = json!({"projectId":"missing-project","cardId":"missing-card"});
    let input = json!({"commandId":"return-no-such-card","reason":"Reopen the reviewed source",
        "subject":{"schemaVersion":1,"projectId":"missing-project","cardId":"missing-card",
            "expectedRevision":1,"expectedSpecDigest":digest,"genesisReviewCommandId":"original-review",
            "expectedSourceEpoch":{"epochId":"source-epoch","subjectDigest":digest,"sourceDigest":digest},
            "sourceCapture":{"captureVersion":1,"sourceDigest":digest,"fileCount":1,
                "omittedFileCount":0,"manifestDigest":digest},
            "nativeTitle":"Original title","subjectDigest":digest}});
    let restoration = json!({"commandId":"restore-no-such-card","reason":"Accept the restored original source",
        "subject":{"schemaVersion":1,"projectId":"missing-project","cardId":"missing-card",
            "expectedRevision":1,"expectedSpecDigest":digest,"genesisReviewCommandId":"original-review",
            "expectedSourceEpoch":{"epochId":"source-epoch","subjectDigest":digest,"sourceDigest":digest},
            "originalNativeSpecDigest":digest,"originalCapture":{"captureVersion":1,"sourceDigest":digest,
                "fileCount":1,"omittedFileCount":0,"manifestDigest":digest},
            "originalSourceSpec":{"path":".legion-cli/workflow/spec.yaml","digest":digest},
            "originalTitle":"Original title","currentNativeTitle":"Reviewed title","subjectDigest":digest}});
    let protected_reads = vec![preview, history, restoration_preview, restoration_history];
    let protected_human = [protected_reads.as_slice(), &[reopen, restore]].concat();
    for (subject, scopes, allowed) in [
        ("return-unscoped", vec!["source-control:read"], vec![]),
        (
            "return-reader",
            vec!["orchestration:read"],
            protected_reads.clone(),
        ),
        (
            "return-human",
            vec!["orchestration:read", "orchestration:operate"],
            protected_human,
        ),
        ("thread:source-return", vec!["*"], protected_reads),
    ] {
        let token = issue_token(&server, subject, &scopes)?;
        let mut socket = connect_ws(&server, &token).await?;
        for (route, payload) in [
            (preview, scope.clone()),
            (history, scope.clone()),
            (reopen, input.clone()),
            (restoration_preview, scope.clone()),
            (restoration_history, scope.clone()),
            (restore, restoration.clone()),
        ] {
            let error =
                failure(call_unary(&mut socket, "source-return-scope", route, payload).await?);
            let expected = if allowed.contains(&route) {
                "WorkflowBoardRequestError"
            } else {
                "EnvironmentAuthorizationError"
            };
            assert_eq!(error["_tag"], expected, "{subject} {route}: {error}");
        }
    }
    let store = legion_persistence::sqlite::SqliteStore::open(&server.paths().db_path)?;
    let counts: (u64, u64) = store.connection().query_row(
        "SELECT (SELECT COUNT(*) FROM workflow_board_cli_source_returns),
                (SELECT COUNT(*) FROM workflow_board_cli_origin_restorations)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    assert_eq!(counts, (0, 0));
    drop(store);
    server.shutdown().await?;
    Ok(())
}
