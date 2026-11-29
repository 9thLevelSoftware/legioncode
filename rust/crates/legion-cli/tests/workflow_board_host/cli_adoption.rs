use super::{TestResult, WsTestClient, call_unary, start_product_host_fixture};
use legion_persistence::{
    auth_mutations::{IssueSessionInput, issue_scoped_session, revoke_session},
    sqlite::SqliteStore,
};
use serde_json::{Value, json};
#[path = "cli_assistance_history.rs"]
mod assistance;
#[path = "cli_comparison_portability.rs"]
mod comparison_portability;
#[path = "cli_comparison_adoption.rs"]
mod comparisons;
#[path = "cli_adoption_complete.rs"]
mod complete;
#[path = "cli_adoption_confirm.rs"]
mod confirm;
#[path = "cli_decision_adoption.rs"]
mod decisions;
#[path = "cli_adoption_source.rs"]
mod source;

#[tokio::test]
async fn assessed_cli_adoption_websocket_preserves_human_authority_and_exact_preview() -> TestResult
{
    let temp = tempfile::tempdir()?;
    let (server, mut human, mut agent) = start_product_host_fixture(temp.path()).await?;
    source::write(&temp.path().join("product-repo"))?;
    let preview = call_unary(
        &mut human,
        "adoption-preview",
        "workflowBoard.previewCliImport",
        json!({"projectId":"proj-product","specId":"spec-supported"}),
    )
    .await?;
    assert_eq!(
        preview["adoptionCompatibility"]["verdict"], "supportedDraft",
        "{preview}"
    );
    let request = json!({"draft":{"source":{"projectId":"proj-product","specId":"spec-supported","expectedSourceDigest":preview["sourceDigest"]},"preparationProposal":preview["specManifest"][0]["preparationReview"]["nativePreparationProposal"]},"expectedCompatibilityDigest":preview["adoptionCompatibility"]["compatibilityDigest"]});
    let denied = call_unary(
        &mut agent,
        "adoption-agent",
        "workflowBoard.adoptAssessedCliDraft",
        request.clone(),
    )
    .await
    .expect_err("Agent cannot adopt a draft");
    assert!(
        denied.to_string().contains("client:interactive"),
        "{denied}"
    );
    let store = SqliteStore::open(&server.paths().db_path)?;
    let read = issue_scoped_session(
        store.connection(),
        IssueSessionInput::default()
            .with_subject("client:adoption-read")
            .with_scopes(["orchestration:read"]),
    )?;
    let mut readonly = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", read.token),
    )
    .await?;
    let read_denied = call_unary(
        &mut readonly,
        "adoption-read",
        "workflowBoard.adoptAssessedCliDraft",
        request.clone(),
    )
    .await
    .expect_err("Read-only session cannot adopt a draft");
    assert!(
        read_denied.to_string().contains("orchestration:operate"),
        "{read_denied}"
    );
    let mut mismatch = request.clone();
    mismatch["expectedCompatibilityDigest"] = json!(format!("sha256:{}", "0".repeat(64)));
    let stale = call_unary(
        &mut human,
        "adoption-stale",
        "workflowBoard.adoptAssessedCliDraft",
        mismatch,
    )
    .await
    .expect_err("Exact assessed preview is required");
    assert!(stale.to_string().contains("compatibility"), "{stale}");
    assert_unowned(store.connection())?;
    reject_revoked(&server, &store, &request).await?;
    let adopted = call_unary(
        &mut human,
        "adoption-human",
        "workflowBoard.adoptAssessedCliDraft",
        request,
    )
    .await?;
    assert_draft(store.connection(), &adopted)?;
    confirm::prove(
        &mut human,
        &mut agent,
        &mut readonly,
        &adopted,
        &preview,
        store.connection(),
        &temp.path().join("product-repo"),
    )
    .await?;
    assert_no_dispatch(store.connection())?;
    drop(store);
    server.shutdown().await?;
    Ok(())
}

fn assert_draft(conn: &rusqlite::Connection, adopted: &Value) -> TestResult {
    assert_eq!(adopted["card"]["stage"], "spec");
    assert!(adopted["card"]["specApproval"].is_null());
    assert!(adopted["card"]["planApproval"].is_null());
    let provenance: String = conn.query_row(
        "SELECT import_provenance_json FROM workflow_board_cli_imports",
        [],
        |r| r.get(0),
    )?;
    let provenance: Value = serde_json::from_str(&provenance)?;
    assert_eq!(provenance["adoption"]["adoptedBy"], "product-reviewer");
    let approvals: i64 =
        conn.query_row("SELECT COUNT(*) FROM workflow_board_approvals", [], |r| {
            r.get(0)
        })?;
    assert_eq!(approvals, 0);
    assert_no_dispatch(conn)
}

fn assert_no_dispatch(conn: &rusqlite::Connection) -> TestResult {
    let runs: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_stage_runs", [], |r| {
        r.get(0)
    })?;
    assert_eq!(runs, 0);
    Ok(())
}

fn assert_unowned(conn: &rusqlite::Connection) -> TestResult {
    let count: i64 =
        conn.query_row("SELECT COUNT(*) FROM workflow_board_cli_imports", [], |r| {
            r.get(0)
        })?;
    assert_eq!(count, 0);
    let cards: i64 = conn.query_row("SELECT COUNT(*) FROM workflow_board_cards", [], |r| {
        r.get(0)
    })?;
    assert_eq!(cards, 0);
    Ok(())
}

async fn reject_revoked(
    server: &legion_cli::serve::RunningServer,
    store: &SqliteStore,
    request: &Value,
) -> TestResult {
    let session = issue_scoped_session(
        store.connection(),
        IssueSessionInput::default()
            .with_subject("client:adoption-revoked")
            .with_scopes(["orchestration:operate"]),
    )?;
    let mut socket = WsTestClient::connect(
        server.addr(),
        &format!("/ws?orchestrationProtocol=2&wsTicket={}", session.token),
    )
    .await?;
    assert!(revoke_session(store.connection(), &session.session_id)?);
    assert!(
        call_unary(
            &mut socket,
            "adoption-revoked",
            "workflowBoard.adoptAssessedCliDraft",
            request.clone()
        )
        .await
        .is_err()
    );
    assert_unowned(store.connection())
}
