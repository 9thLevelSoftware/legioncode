use super::{
    ACTOR, LIMITATIONS, NativeRelease, OUTPUT, PRE, PROJECT, STATUS_OUTPUT, TestResult,
    accept_target, approve_greenfield_changes, git, native_pre, setup_m2_board,
};
use legion_contracts::ids::ProjectId;
use legion_contracts::workflow_board::release::{
    ProductReleaseNativeCheckPhase, ProductReleaseObservationResult, RunReleaseNativeCheckInput,
};
use serde_json::{Value, json};
use std::{fs, path::Path};

const PROCEDURE: &str = "Execute node integrated-journey.cjs from the exact committed candidate source. Start the app, request status through the committed route configuration, and require both exact outputs with exit zero.";
const JOURNEY: &str = r"const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const route = require('./integration-route.json');
for (const [args, expected] of [[[], 'LOCAL_RELEASE_READY\n'], [route.statusArgs, 'LOCAL_STATUS_READY\n']]) {
  const observed = spawnSync(process.execPath, ['app.cjs', ...args], { encoding: 'utf8' });
  assert.equal(observed.status, 0);
  assert.equal(observed.stderr, '');
  assert.equal(observed.stdout, expected);
}
process.stdout.write('LOCAL_COMBINED_READY\n');
";

#[tokio::test]
async fn real_failed_integrated_journey_blocks_green_native_components() -> TestResult {
    Box::pin(prove()).await
}

async fn prove() -> TestResult {
    let (temp, orch, board, workspace) = setup_m2_board()?;
    let workspace = Path::new(&workspace);
    seed_miswired_route(workspace)?;
    let session = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput {
                subject: Some(ACTOR.into()),
                scopes: vec!["orchestration:operate".into()],
                ..Default::default()
            },
        )?
        .session_id
    };
    super::contextual_decision::require_grant(&orch, &session)?;
    let baseline = accept_target(&board, &session)?;
    let (artifact, receipts) = Box::pin(approve_greenfield_changes(
        &board,
        &session,
        &baseline,
        workspace,
        Some(&orch),
    ))
    .await?;
    let source_identity = native_pre::integrate_source(workspace, &artifact)?;
    native_pre::assert_accepted_commit_proofs(&orch, &receipts)?;
    let accepted_bytes = fs::read(workspace.join("app.cjs"))?;
    let accepted_head = git(workspace, &["rev-parse", "HEAD"])?;
    let release = NativeRelease {
        board: &board,
        session: &session,
        baseline,
        artifact: &artifact,
        destination: temp.path().join("must-not-install"),
        receipts,
        source_identity,
        native_precheck: true,
    };
    let candidate = create_candidate(&release)?;
    Box::pin(native_pre::collect(&release, &candidate)).await?;
    collect(
        &release,
        &candidate,
        "status-check",
        PRE,
        ProductReleaseObservationResult::Passed,
        Some(0),
    )
    .await?;
    let failed = collect(
        &release,
        &candidate,
        "combined-check",
        PROCEDURE,
        ProductReleaseObservationResult::Failed,
        Some(1),
    )
    .await?;
    assert_eq!(failed["currentCandidate"]["integrationVerified"], true);
    assert_eq!(failed["currentCandidate"]["preDeliveryReady"], false);
    assert_eq!(failed["currentCandidate"]["scopeVerified"], false);
    assert_eq!(failed["targetCompletion"]["status"], "incomplete");
    for id in ["payload-check", "status-check"] {
        let observation = failed["currentCandidate"]["observations"]
            .as_array()
            .ok_or("observations")?
            .iter()
            .find(|row| row["input"]["criterionId"] == id)
            .ok_or("component observation")?;
        assert_eq!(observation["input"]["result"], "passed");
        assert!(
            observation["input"]["nativeCheckReceiptId"]
                .as_str()
                .is_some()
        );
    }
    let denied = release.apply("deny-failed-journey-delivery",json!({"type":"authorizeDelivery","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"operation":"Install exact local package","procedure":super::LIVE}));
    assert!(denied.is_err());
    let current = board.get_release(&ProjectId::new(PROJECT)?)?;
    assert_eq!(current.delivery_operations.len(), 0);
    assert!(!release.destination.exists());
    assert_eq!(fs::read(workspace.join("app.cjs"))?, accepted_bytes);
    assert_eq!(git(workspace, &["rev-parse", "HEAD"])?, accepted_head);
    assert_eq!(super::execute_app(workspace, &[])?, OUTPUT);
    assert_eq!(super::execute_app(workspace, &["--status"])?, STATUS_OUTPUT);
    eprintln!(
        "T22_NATIVE_JOURNEY componentsPassed=2 configuredStatusRoute=--health combinedExit=1 deliveryOperations=0 target=incomplete acceptedSourceUnchanged=true"
    );
    Ok(())
}

async fn collect(
    release: &NativeRelease<'_>,
    candidate: &Value,
    criterion: &str,
    procedure: &str,
    result: ProductReleaseObservationResult,
    exit: Option<i64>,
) -> Result<Value, Box<dyn std::error::Error>> {
    let snapshot = release.board.get_release(&ProjectId::new(PROJECT)?)?;
    let input: RunReleaseNativeCheckInput = serde_json::from_value(
        json!({"projectId":PROJECT,"commandId":format!("t22-native-{criterion}"),"expectedRevision":snapshot.revision,"expectedBaselineId":release.baseline,"candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"criterionId":criterion}),
    )?;
    let receipt = release
        .board
        .run_release_native_check(ACTOR, release.session, &input)
        .await?;
    assert_eq!(receipt.phase, ProductReleaseNativeCheckPhase::Completed);
    assert_eq!(receipt.result, Some(result));
    assert_eq!(receipt.exit_code, exit);
    assert_eq!(
        receipt.source_digest_after.as_ref(),
        Some(&receipt.source_digest)
    );
    assert_eq!(
        receipt.runner_digest_after.as_ref(),
        Some(&receipt.runner_digest)
    );
    release.apply(&format!("t22-observe-{criterion}"),json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":"verification","criterionId":criterion,"nativeCheckReceiptId":receipt.receipt_id,"artifactIdentity":release.artifact.identity,"sourceIdentity":release.source_identity,"destination":release.destination.to_string_lossy(),"result":result,"boundary":"real","procedure":procedure,"observationSummary":"Measured the exact native child against the approved output and exit predicate","limitations":LIMITATIONS}}))
}

fn seed_miswired_route(workspace: &Path) -> TestResult {
    fs::write(workspace.join("integrated-journey.cjs"), JOURNEY)?;
    fs::write(
        workspace.join("integration-route.json"),
        b"{\"statusArgs\":[\"--health\"]}\n",
    )?;
    git(
        workspace,
        &["add", "integrated-journey.cjs", "integration-route.json"],
    )?;
    git(
        workspace,
        &[
            "-c",
            "core.hooksPath=.git/no-fixture-hooks",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Freeze intentionally miswired local integration route",
        ],
    )?;
    Ok(())
}

fn create_candidate(release: &NativeRelease<'_>) -> Result<Value, Box<dyn std::error::Error>> {
    let initial = release.create_candidate()?["currentCandidate"].clone();
    let mut content = initial["content"].clone();
    let criteria = content["criteria"].as_array_mut().ok_or("criteria")?;
    let status = criteria
        .iter_mut()
        .find(|row| row["id"] == "status-check")
        .ok_or("status criterion")?;
    status["nativeCheck"] = json!({"argv":["node","app.cjs","--status"],"expectedExitCode":0,"expectedStdout":std::str::from_utf8(STATUS_OUTPUT)?});
    let combined = criteria
        .iter_mut()
        .find(|row| row["id"] == "combined-check")
        .ok_or("combined criterion")?;
    combined["procedure"] = PROCEDURE.into();
    combined["nativeCheck"] = json!({"argv":["node","integrated-journey.cjs"],"expectedExitCode":0,"expectedStdout":"LOCAL_COMBINED_READY\n"});
    let candidate = release.apply(
        "configured-local-journey",
        json!({"type":"createCandidate","content":content}),
    )?["currentCandidate"]
        .clone();
    Ok(candidate)
}
