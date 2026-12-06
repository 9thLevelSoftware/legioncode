#[path = "brownfield_card.rs"]
mod card;

use super::{
    ACTOR, Artifact, NativeRelease, PROJECT, build_artifact, design, git, install,
    installed_identity,
};
use legion_server_runtime::ProjectWorkflowBoardService;
use legion_workflows::sha256_prefixed;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const BASE: &str = "if (process.argv[2] === '--status') process.stdout.write('ready\\n'); else process.stdout.write('LOCAL_RELEASE_READY\\n');\n";
const WRONG: &str = "if (process.argv[2] === '--label') process.stdout.write(process.argv[3] + '\\n'); else if (process.argv[2] === '--status') process.stdout.write('ready\\n'); else process.stdout.write('LOCAL_RELEASE_READY\\n');\n";
const FIXED: &str = "if (process.argv[2] === '--label') process.stdout.write(process.argv[3].toUpperCase() + '\\n'); else if (process.argv[2] === '--status') process.stdout.write('ready\\n'); else process.stdout.write('LOCAL_RELEASE_READY\\n');\n";
const CHECK_ALL: &str = "Run node app.cjs with no arguments, --status, and --label Ada; require exit zero, empty stderr, and exact readiness, ready, and ADA output respectively.";
const LIVE: &str = "At the authorized isolated installed destination, run the exact package in all three approved modes and measure its payload digest.";
const LIMITS: &str = "Actual isolated local Node execution and source/artifact/destination identities. Task edits and independent stage-bound Review are human-authored fixture actions, not model semantics. ASCII Ada case only; Unicode and locale behavior remain explicitly unverified. No external deployment.";

#[tokio::test]
async fn existing_behavior_is_observed_preserved_corrected_and_locally_delivered() -> Result {
    let (temp, orchestrator, board, workspace) = super::support::setup_m2_board()?;
    let root = Path::new(&workspace);
    let original = establish_existing_app(root)?;
    let session = {
        let conn = orchestrator.sink().db().lock().map_err(|_| "db")?;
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
    let baseline = accept_target(&board, &session)?;
    design::accept_design(&board, &session, &baseline)?;
    let prepared = Box::pin(card::prepare(&board, &session, &baseline, &original)).await?;
    let (artifact, receipt) = Box::pin(card::correct_and_accept(
        &board, &session, root, prepared, &original,
    ))
    .await?;
    let release = NativeRelease {
        board: &board,
        session: &session,
        baseline,
        artifact: &artifact,
        destination: temp.path().join("brownfield-installed"),
        receipts: vec![receipt],
        source_identity: artifact.source.clone(),
        native_precheck: false,
    };
    let candidate = create_candidate(&release)?["currentCandidate"].clone();
    let validation = temp.path().join("brownfield-validation");
    install(&artifact, &validation)?;
    assert_all_modes(&validation)?;
    assert_eq!(installed_identity(&validation)?, artifact.identity);
    observe(
        &release,
        "brownfield-integration",
        &candidate,
        "integration",
        None,
    )?;
    observe(
        &release,
        "brownfield-pre",
        &candidate,
        "verification",
        Some("payload-check"),
    )?;
    let authorized = release.apply("brownfield-authorize",json!({"type":"authorizeDelivery","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"operation":"Install corrected existing local app","procedure":LIVE}))?;
    let operation = authorized["deliveryOperations"]
        .as_array()
        .and_then(|operations| operations.last())
        .ok_or("delivery operation")?;
    release.apply("brownfield-start",json!({"type":"startDelivery","operationId":operation["operationId"],"operationDigest":operation["digest"]}))?;
    install(&artifact, &release.destination)?;
    assert_ne!(validation, release.destination);
    assert_all_modes(&release.destination)?;
    let actual = installed_identity(&release.destination)?;
    assert_eq!(actual, artifact.identity);
    let delivered = release.apply("brownfield-delivered",json!({"type":"recordDeliveryOutcome","operationId":operation["operationId"],"operationDigest":operation["digest"],"outcome":"delivered","artifactIdentity":actual,"sourceIdentity":artifact.source,"destination":release.destination.to_string_lossy(),"procedure":LIVE,"observationSummary":"Measured exact installed package digest and executed default readiness, preserved status, corrected ASCII uppercase label","limitations":LIMITS,"remoteIdentity":null}))?;
    assert_eq!(delivered["targetCompletion"]["status"], "incomplete");
    let complete = observe(
        &release,
        "brownfield-live",
        &candidate,
        "verification",
        Some("live-check"),
    )?;
    assert_eq!(complete["targetCompletion"]["status"], "complete");
    eprintln!(
        "BROWNFIELD_LOCAL_PROOF baselineSource={} acceptedChangeReceipt={} finalSource={} artifact={} deliveryOperation={} target=complete; default/status preserved, ASCII label correction real, Unicode/locale unverified",
        original, release.receipts[0], artifact.source, artifact.identity, operation["operationId"]
    );
    Ok(())
}

fn establish_existing_app(root: &Path) -> Result<String> {
    fs::write(root.join("app.cjs"), BASE)?;
    fs::write(
        root.join("verify.cjs"),
        r"const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const run = args => { const value=spawnSync(process.execPath,['app.cjs',...args],{encoding:'utf8'}); assert.equal(value.status,0); assert.equal(value.stderr,''); return value.stdout; };
if(process.argv[2]==='preserve'){ assert.equal(run([]),'LOCAL_RELEASE_READY\n'); assert.equal(run(['--status']),'ready\n'); }
else { assert.equal(run(['--label','Ada']),'ADA\n'); }
",
    )?;
    git(root, &["add", "app.cjs", "verify.cjs"])?;
    git(
        root,
        &[
            "-c",
            "core.hooksPath=.git/no-fixture-hooks",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "Existing brownfield behavior fixture",
        ],
    )?;
    assert_modes(root, false)?;
    let baseline = Command::new("node")
        .args(["verify.cjs", "preserve"])
        .current_dir(root)
        .output()?;
    assert!(
        baseline.status.success(),
        "{}",
        String::from_utf8_lossy(&baseline.stderr)
    );
    Ok(sha256_prefixed(&fs::read(root.join("app.cjs"))?))
}
fn assert_all_modes(root: &Path) -> Result {
    assert_modes(root, true)
}
fn assert_modes(root: &Path, changed: bool) -> Result {
    let mut cases = vec![
        (vec![], super::OUTPUT),
        (vec!["--status"], b"ready\n".as_slice()),
    ];
    if changed {
        cases.push((vec!["--label", "Ada"], b"ADA\n"));
    }
    for (args, expected) in cases {
        let result = Command::new("node")
            .arg("app.cjs")
            .args(args)
            .current_dir(root)
            .output()?;
        assert!(result.status.success());
        assert_eq!(result.stderr, b"");
        assert_eq!(result.stdout, expected);
    }
    Ok(())
}
fn accept_target(board: &ProjectWorkflowBoardService, session: &str) -> Result<String> {
    let apply = |id: &str, revision, action| {
        board.apply_product_target_command(ACTOR,session,serde_json::from_value(json!({"projectId":PROJECT,"commandId":id,"expectedRevision":revision,"expectedBaselineId":null,"action":action})).expect("typed target fixture"))
    };
    let saved = apply("brownfield-target-save",0,json!({"type":"saveDraft","target":{"title":"Preserved local app","purpose":"Add an uppercase ASCII label while preserving existing CLI behavior","users":["Local operator"],"outcomes":["Default readiness and status remain stable; ASCII label is uppercase"],"constraints":[],"exclusions":["Unicode or locale equivalence","External deployment"],"finishConditions":["Exact installed app preserves readiness/status and prints ADA for --label Ada"],"capabilities":[{"id":"local-app","title":"Existing CLI app","outcome":"Preserved existing modes with corrected ASCII label"}],"journeys":[],"requirements":[{"id":"payload","capabilityId":"local-app","statement":"Preserve default readiness and --status ready; add --label Ada yielding ADA","expectedObservation":"Exact default LOCAL_RELEASE_READY newline, --status ready newline, --label Ada ADA newline"}]}}))?.draft.ok_or("target")?;
    apply(
        "brownfield-target-submit",
        1,
        json!({"type":"submitDraft","baselineId":saved.baseline_id}),
    )?;
    apply(
        "brownfield-target-accept",
        2,
        json!({"type":"acceptBaseline","baselineId":saved.baseline_id,"digest":saved.digest}),
    )?;
    Ok(saved.baseline_id)
}
fn create_candidate(release: &NativeRelease<'_>) -> Result<Value> {
    release.apply("brownfield-candidate",json!({"type":"createCandidate","content":{"title":"Corrected existing app","acceptedChangeReceiptIds":release.receipts,"capabilityIds":["local-app"],"artifactIdentity":release.artifact.identity,"sourceIdentity":release.artifact.source,"destination":release.destination.to_string_lossy(),"criteria":[{"id":"payload-check","subjectKind":"requirement","subjectId":"payload","phase":"preDelivery","procedure":CHECK_ALL,"expectedObservation":"All three exact approved CLI outputs and zero exits","accessReady":true},{"id":"live-check","subjectKind":"finishCondition","subjectId":"1","phase":"postDelivery","procedure":LIVE,"expectedObservation":"Same three exact outputs from the identified installed artifact","accessReady":true}]}}))
}
fn observe(
    release: &NativeRelease<'_>,
    id: &str,
    candidate: &Value,
    kind: &str,
    criterion: Option<&str>,
) -> Result<Value> {
    release.apply(id,json!({"type":"recordObservation","candidateId":candidate["candidateId"],"candidateDigest":candidate["digest"],"observation":{"kind":kind,"criterionId":criterion,"integratedReceiptIds":if kind=="integration" {release.receipts.as_slice()} else {&[]},"artifactIdentity":release.artifact.identity,"sourceIdentity":release.artifact.source,"destination":release.destination.to_string_lossy(),"result":"passed","boundary":"real","observationSummary":"Executed exact default readiness, preserved --status and corrected --label Ada outputs with zero exits and empty stderr; checked package/payload identity","procedure":if criterion==Some("live-check") {LIVE} else {CHECK_ALL},"limitations":LIMITS}}))
}
