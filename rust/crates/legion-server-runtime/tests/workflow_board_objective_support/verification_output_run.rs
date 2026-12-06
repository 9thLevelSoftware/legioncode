use super::{Context, TestResult};
use legion_contracts::workflow_board::{
    VerificationOutputReceipt as Receipt, WorkflowBoardRunCliVerificationOutputInput as Input,
};
use legion_persistence::workflow_board_repo::decision_delegation::DecisionPrincipal;
use legion_server_runtime::ProjectWorkflowBoardService;
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) fn retain_client_seed(
    board: &ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    context: Context<'_>,
    manifest: &Path,
) -> TestResult {
    use std::io::Write as _;

    if !manifest.is_absolute() || manifest.exists() {
        return Err("Expected a fresh absolute disposable output client manifest path".into());
    }
    fs::write(
        context.root.join("data/output-mode.json"),
        r#"{"mode":"good"}"#,
    )?;
    assert!(fs::symlink_metadata(context.root.join("data/result.json")).is_err());
    let approval = request(board, card, "client-seed-only")?;
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(manifest)?;
    serde_json::to_writer_pretty(
        &mut output,
        &json!({
            "home": context.root.parent().ok_or("Disposable client home unavailable")?,
            "workspace": context.root,
            "catalog": context.catalog,
            "projectId": approval.project_id,
            "cardId": card,
            "checkId": approval.check_id,
            "cardRevision": approval.expected_revision,
            "expectedOutput": "data/result.json",
        }),
    )?;
    output.write_all(b"\n")?;
    eprintln!(
        "NATIVE_OUTPUT_CLIENT_SEED approved disposable card retained; output Check reserved for real client"
    );
    Ok(())
}

pub(super) fn source(root: &Path, preparation: &mut Value) -> TestResult {
    preparation["testingMethods"][0]["testInterface"] = json!("node tests/output-fixture.cjs");
    let path = root.join(".legion-cli/tasks/task.md");
    let task = fs::read_to_string(&path)?
        .replace(
            "filesAllowed: [src/input.rs]",
            "filesAllowed: [src/input.rs, data/result.json]",
        )
        .replace(
            "expectedArtifacts: []",
            "expectedArtifacts: [data/result.json]",
        )
        .replace("git diff --exit-code", "node tests/output-fixture.cjs");
    fs::write(path, task)?;
    fs::create_dir_all(root.join("tests"))?;
    fs::create_dir_all(root.join("src"))?;
    fs::write(root.join("src/input.rs"), b"controlled original source\n")?;
    fs::create_dir_all(root.join("data"))?;
    fs::write(root.join("data/output-mode.json"), r#"{"mode":"bad"}"#)?;
    fs::write(
        root.join("tests/output-fixture.cjs"),
        r"const fs=require('node:fs');
const mode=JSON.parse(fs.readFileSync('data/output-mode.json','utf8')).mode;
if(mode==='unchanged') { console.log('no output change'); process.exit(0); }
if(mode==='missing') { fs.rmSync('data/result.json',{force:true}); process.exit(0); }
let n=0;try {n=JSON.parse(fs.readFileSync('data/result.json','utf8')).n;}catch(e){if(e.code!=='ENOENT')throw e;}
fs.writeFileSync('data/result.json',JSON.stringify({n:n+1,mode}));
if(mode==='bad')fs.writeFileSync('src/input.rs','undeclared output fixture mutation');
console.log('owned output command completed');
",
    )?;
    Ok(())
}
fn request(
    board: &ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    command: &str,
) -> Result<Input, Box<dyn std::error::Error>> {
    let preview = board.preview_cli_verification_output(&serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card,"checkId":"task-command-0"}),
    )?)?;
    Ok(serde_json::from_value(
        json!({"projectId":"proj-board-1","cardId":card,"checkId":"task-command-0","commandId":command,"expectedRevision":preview.source.card_revision,"expectedSourceSubjectDigest":preview.source_subject_digest}),
    )?)
}
fn count(root: &Path) -> Result<i64, Box<dyn std::error::Error>> {
    Ok(
        serde_json::from_slice::<Value>(&fs::read(root.join("data/result.json"))?)?["n"]
            .as_i64()
            .ok_or("counter")?,
    )
}
pub(super) async fn prove(
    board: &ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: DecisionPrincipal<'_>,
    context: Context<'_>,
) -> TestResult {
    preclaim_revision_refusal(board, card, actor, context).await?;
    let original = fs::read(context.root.join("src/input.rs"))?;
    let bad = request(board, card, "explicit-bad")?;
    let refused = board
        .run_cli_verification_output(&bad, actor)
        .await
        .expect_err("undeclared mutation");
    assert!(
        refused.message.contains("outside exact expectedArtifacts"),
        "{}",
        refused.message
    );
    assert_eq!(count(context.root)?, 1);
    assert!(
        board
            .run_cli_verification_output(&bad, actor)
            .await
            .is_err()
    );
    assert_eq!(count(context.root)?, 1);
    fs::write(context.root.join("src/input.rs"), original)?;
    fs::write(
        context.root.join("data/output-mode.json"),
        r#"{"mode":"good"}"#,
    )?;
    let good = request(board, card, "explicit-good")?;
    let mut stale = good.clone();
    stale.command_id = "stale-command".into();
    stale.expected_revision += 1;
    assert!(
        board
            .run_cli_verification_output(&stale, actor)
            .await
            .is_err()
    );
    assert!(
        board
            .run_cli_verification_output(
                &good,
                DecisionPrincipal {
                    subject: actor.subject,
                    session: "not-authenticated"
                }
            )
            .await
            .is_err()
    );
    assert_eq!(count(context.root)?, 1);
    let recorded = board.run_cli_verification_output(&good, actor).await?;
    assert_eq!(recorded.input.exit_code, 0);
    assert_eq!(count(context.root)?, 2);
    assert_eq!(
        recorded.input.after.sha256,
        legion_workflows::sha256_prefixed(&fs::read(context.root.join("data/result.json"))?)
    );
    assert_eq!(
        board.run_cli_verification_output(&good, actor).await?,
        recorded
    );
    assert_eq!(count(context.root)?, 2);
    let mut changed = good.clone();
    changed.expected_revision += 1;
    assert!(
        board
            .run_cli_verification_output(&changed, actor)
            .await
            .is_err()
    );
    assert_eq!(count(context.root)?, 2);
    Box::pin(prove_endpoints(board, card, actor, context, &recorded)).await?;
    assert_audit(board, card, context, &recorded)?;
    super::archive::assert_generated_output(context.orchestrator, card, &recorded)?;
    eprintln!(
        "NATIVE_OUTPUT_PROOF real explicit owned child, undeclared-write refusal, safe fresh run, replay without duplicate, drift and independent audit"
    );
    Ok(())
}
async fn prove_endpoints(
    board: &ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: DecisionPrincipal<'_>,
    context: Context<'_>,
    recorded: &Receipt,
) -> TestResult {
    fs::write(
        context.root.join("data/output-mode.json"),
        r#"{"mode":"unchanged"}"#,
    )?;
    assert!(
        board
            .run_cli_verification_output(&request(board, card, "unchanged")?, actor)
            .await
            .is_err()
    );
    fs::write(
        context.root.join("data/output-mode.json"),
        r#"{"mode":"missing"}"#,
    )?;
    assert!(
        board
            .run_cli_verification_output(&request(board, card, "missing")?, actor)
            .await
            .is_err()
    );
    fs::write(
        context.root.join("data/result.json"),
        r#"{"n":999,"mode":"external"}"#,
    )?;
    assert_ne!(
        legion_workflows::sha256_prefixed(&fs::read(context.root.join("data/result.json"))?),
        recorded.input.after.sha256
    );
    fs::write(
        context.root.join("data/output-mode.json"),
        r#"{"mode":"good"}"#,
    )?;
    let fresh = board
        .run_cli_verification_output(&request(board, card, "fresh-after-drift")?, actor)
        .await?;
    assert_ne!(fresh.input.after.sha256, recorded.input.after.sha256);
    assert_eq!(count(context.root)?, 1000);
    Ok(())
}
fn assert_audit(
    board: &ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    context: Context<'_>,
    recorded: &Receipt,
) -> TestResult {
    let query = serde_json::from_value(json!({"projectId":"proj-board-1","cardId":card}))?;
    let history = board.get_cli_verification_output_history(&query)?;
    assert_eq!(history.receipts.len(), 2);
    assert!(history.receipts.iter().any(|row| row == recorded));
    assert!(
        board
            .get_cli_verification_output_history(&serde_json::from_value(
                json!({"projectId":"foreign","cardId":card})
            )?)
            .is_err()
    );
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    let ordinary: i64 = conn.query_row(
        "SELECT COUNT(*) FROM workflow_board_check_receipts WHERE card_id=?1",
        [card.as_str()],
        |row| row.get(0),
    )?;
    assert_eq!(ordinary, 0);
    conn.execute(
        "DELETE FROM workflow_board_planned_checks WHERE card_id=?1 AND check_id='task-command-0'",
        [card.as_str()],
    )?;
    drop(conn);
    assert_eq!(
        board.get_cli_verification_output_history(&query)?.receipts,
        history.receipts
    );
    Ok(())
}

async fn preclaim_revision_refusal(
    board: &ProjectWorkflowBoardService,
    card: &legion_contracts::ids::WorkflowCardId,
    actor: DecisionPrincipal<'_>,
    context: Context<'_>,
) -> TestResult {
    let input = request(board, card, "preclaim-revision-drift")?;
    {
        let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
        conn.execute_batch("CREATE TEMP TRIGGER output_test_preclaim_revision AFTER INSERT ON workflow_board_planned_check_claims BEGIN UPDATE workflow_board_cards SET revision=revision+1 WHERE card_id=NEW.card_id; END;")?;
    }
    let result = board.run_cli_verification_output(&input, actor).await;
    let conn = context.orchestrator.sink().db().lock().map_err(|_| "db")?;
    conn.execute_batch("DROP TRIGGER output_test_preclaim_revision")?;
    assert!(result.is_err());
    assert!(
        std::fs::symlink_metadata(context.root.join("data/result.json")).is_err(),
        "pre-claim authority drift must refuse before any child output"
    );
    let phase:String=conn.query_row("SELECT json_extract(record_json,'$.settlement.state') FROM workflow_board_planned_check_claims WHERE card_id=?1 ORDER BY rowid DESC LIMIT 1",[card.as_str()],|row|row.get(0))?;
    assert_eq!(phase, "neverStarted");
    Ok(())
}
