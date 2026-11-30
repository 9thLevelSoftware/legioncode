#![forbid(unsafe_code)]
#[path = "workflow_board_m3_support/mod.rs"]
mod m3_support;
#[path = "workflow_board_m2_support/mod.rs"]
mod support;
use legion_contracts::workflow_board::release::{
    ProductReleaseCommandInput, ProductReleaseNativeCheckPhase, ProductReleaseObservationResult,
    RunReleaseNativeCheckInput,
};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support as workflow_board_m2_support;
use support::{TestResult, setup_m2_board};
const PROJECT: &str = "proj-board-1";
const NOW: &str = "2026-11-28T00:00:00Z";
fn git(root: &str, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().into())
}
fn baseline(conn: &rusqlite::Connection) -> Result<String, Box<dyn std::error::Error>> {
    use legion_persistence::product_target_repo::{ProductTargetCommand, apply_product_command};
    let command = |revision, action| ProductTargetCommand {
        project_id: PROJECT.into(),
        command_id: format!("native-baseline-{revision}"),
        actor_id: "human".into(),
        session_id: "session".into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let draft=apply_product_command(conn,&command(0,serde_json::from_value(json!({"type":"saveDraft","target":{"title":"Service","purpose":"Deliver","users":["Owners"],"outcomes":["Available"],"constraints":[],"exclusions":[],"finishConditions":["Available"],"capabilities":[{"id":"service","title":"Service","outcome":"Available"}],"journeys":[],"requirements":[]}}))?),NOW)?.draft.ok_or("draft")?;
    apply_product_command(
        conn,
        &command(
            1,
            serde_json::from_value(json!({"type":"submitDraft","baselineId":draft.baseline_id}))?,
        ),
        NOW,
    )?;
    apply_product_command(
        conn,
        &command(
            2,
            serde_json::from_value(
                json!({"type":"acceptBaseline","baselineId":draft.baseline_id,"digest":draft.digest}),
            )?,
        ),
        NOW,
    )?;
    Ok(draft.baseline_id)
}
struct Fixture {
    tmp: tempfile::TempDir,
    orch: std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: legion_server_runtime::ProjectWorkflowBoardService,
    root: String,
    human: legion_persistence::auth_mutations::IssuedSession,
    baseline: String,
    anchor: String,
}
fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let (tmp, orch, board, root) = setup_m2_board()?;
    fs::write(Path::new(&root).join(".gitignore"), "/.legion/\n")?;
    fs::write(
        Path::new(&root).join("release-probe.mjs"),
        "import fs from 'node:fs';\nimport net from 'node:net';\nfs.mkdirSync('.legion/workflows',{recursive:true});\nconst counter='.legion/workflows/release-probe-count';\nfs.writeFileSync(counter,String(Number(fs.existsSync(counter)?fs.readFileSync(counter,'utf8'):0)+1));\nif(process.argv.includes('--mutate'))fs.writeFileSync('README.md','Changed during check');\nif(process.argv.includes('--fail')||fs.existsSync('.legion/workflows/probe-fail'))process.exitCode=3;\nif(process.argv.includes('--handshake')){const socket=net.connect(Number(process.argv[3]),'127.0.0.1',()=>socket.write('ready'));socket.once('data',()=>{process.stdout.write('release check ok\\n');socket.end();});}else{process.stdout.write('release check ok\\n');}\n",
    )?;
    git(&root, &["add", ".gitignore", "release-probe.mjs"])?;
    git(&root, &["commit", "-m", "inert native release probe"])?;
    let anchor = git(&root, &["rev-parse", "HEAD"])?;
    let (baseline, human) = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let baseline = baseline(&conn)?;
        conn.execute("INSERT INTO workflow_board_cards(card_id,project_id,title,stage,status,created_at,updated_at) VALUES('accepted-card',?1,'Accepted','ship','shipped',?2,?2)",rusqlite::params![PROJECT,NOW])?;
        conn.execute("INSERT INTO workflow_board_delivery_receipts(id,card_id,status,card_revision,product_snapshot_digest,commit_sha,approved_by,approved_at,created_at,updated_at) VALUES('accepted','accepted-card','shipped',1,?3,?1,'human',?2,?2,?2)",rusqlite::params![anchor,NOW,legion_workflows::sha256_prefixed(format!("HEAD\0{anchor}\0").as_bytes())])?;
        let human = legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("native-check-owner"),
        )?;
        (baseline, human)
    };
    Ok(Fixture {
        tmp,
        orch,
        board,
        root,
        human,
        baseline,
        anchor,
    })
}
impl Fixture {
    fn command(
        &self,
        id: &str,
        revision: u64,
        action: Value,
    ) -> Result<ProductReleaseCommandInput, serde_json::Error> {
        let mut input = json!({"projectId":PROJECT,"commandId":id,"expectedRevision":revision,"expectedBaselineId":self.baseline});
        input["action"] = action;
        serde_json::from_value(input)
    }
    fn candidate(
        &self,
        argv: Vec<String>,
        stdout: Option<&str>,
    ) -> Result<RunReleaseNativeCheckInput, Box<dyn std::error::Error>> {
        self.candidate_with_access(argv, stdout, None)
    }
    fn candidate_with_access(
        &self,
        argv: Vec<String>,
        stdout: Option<&str>,
        setup: Option<Value>,
    ) -> Result<RunReleaseNativeCheckInput, Box<dyn std::error::Error>> {
        let argv = serde_json::to_value(argv)?;
        let access_ready = setup.is_none();
        let setup = setup.unwrap_or(Value::Null);
        let prior = self
            .board
            .get_release(&legion_contracts::ids::ProjectId::new(PROJECT)?)?;
        let created=self.board.apply_release_command(&self.human.subject,&self.human.session_id,&self.command(&format!("candidate-{}",prior.revision),prior.revision,json!({"type":"createCandidate","content":{"title":"Native verified release","acceptedChangeReceiptIds":["accepted"],"capabilityIds":["service"],"artifactIdentity":"build:native","sourceIdentity":format!("commit:{}",self.anchor),"destination":"fixture","criteria":[{"id":"ready","subjectKind":"finishCondition","subjectId":"1","phase":"preDelivery","procedure":"Run the exact committed probe","expectedObservation":"Exact exit and declared stdout","accessReady":access_ready,"accessSetup":setup,"nativeCheck":{"argv":argv,"expectedExitCode":0,"expectedStdout":stdout}}]}}))?)?;
        let candidate = created.current_candidate.ok_or("candidate")?;
        Ok(serde_json::from_value(
            json!({"projectId":PROJECT,"commandId":format!("check-{}",created.revision),"expectedRevision":created.revision,"expectedBaselineId":self.baseline,"candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"criterionId":"ready"}),
        )?)
    }
    fn observation(
        &self,
        input: &RunReleaseNativeCheckInput,
        receipt: Option<&str>,
        result: &str,
    ) -> Result<ProductReleaseCommandInput, serde_json::Error> {
        self.command(&format!("observe-{}-{}",input.command_id,receipt.unwrap_or("untrusted")),input.expected_revision,json!({"type":"recordObservation","candidateId":input.candidate_id,"candidateDigest":input.candidate_digest,"observation":{"kind":"verification","criterionId":"ready","nativeCheckReceiptId":receipt,"artifactIdentity":"build:native","sourceIdentity":format!("commit:{}",self.anchor),"destination":"fixture","result":result,"boundary":"real","procedure":"Run the exact committed probe","observationSummary":"Reviewed exact native receipt","limitations":"Mutable source/runner endpoint evidence"}}))
    }
}
#[tokio::test]
async fn native_release_check_requires_human_predicate_and_exact_receipt_observation() -> TestResult
{
    let fixture = fixture()?;
    let input = fixture.candidate(
        vec!["node".into(), "release-probe.mjs".into()],
        Some("release check ok\n"),
    )?;
    assert!(
        fixture
            .board
            .run_release_native_check("local", "local", &input)
            .await
            .is_err()
    );
    let receipt = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
        .await?;
    assert_eq!(receipt.phase, ProductReleaseNativeCheckPhase::Completed);
    assert_eq!(
        receipt.result,
        Some(ProductReleaseObservationResult::Passed)
    );
    assert_eq!(
        receipt.source_digest_after.as_ref(),
        Some(&receipt.source_digest)
    );
    assert_eq!(
        receipt.runner_digest_after.as_ref(),
        Some(&receipt.runner_digest)
    );
    let replay = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
        .await?;
    assert_eq!(receipt, replay);
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/release-probe-count"))?,
        "1"
    );
    let snapshot = fixture.board.get_release(&input.project_id)?;
    assert_eq!(
        snapshot.current_candidate.ok_or("candidate")?.observations,
        []
    );
    for (id, result) in [
        (None, "passed"),
        (Some("invented"), "passed"),
        (Some(receipt.receipt_id.as_str()), "failed"),
    ] {
        assert!(
            fixture
                .board
                .apply_release_command(
                    &fixture.human.subject,
                    &fixture.human.session_id,
                    &fixture.observation(&input, id, result)?
                )
                .is_err()
        );
    }
    let observed = fixture.board.apply_release_command(
        &fixture.human.subject,
        &fixture.human.session_id,
        &fixture.observation(&input, Some(&receipt.receipt_id), "passed")?,
    )?;
    assert_eq!(
        observed
            .current_candidate
            .ok_or("candidate")?
            .observations
            .len(),
        1
    );
    latest_failed_receipt_suppresses_prior_pass(&fixture, &input, &receipt, observed.revision)
        .await?;
    reject_mismatched_stdout_and_hidden_dirty_source(&fixture).await?;
    Ok(())
}

async fn latest_failed_receipt_suppresses_prior_pass(
    fixture: &Fixture,
    input: &RunReleaseNativeCheckInput,
    receipt: &legion_contracts::workflow_board::release::ProductReleaseNativeCheckReceipt,
    revision: u64,
) -> TestResult {
    let flag = Path::new(&fixture.root).join(".legion/workflows/probe-fail");
    fs::write(&flag, "fail")?;
    let mut fresh = input.clone();
    fresh.command_id = "fresh-failing-check".into();
    fresh.expected_revision = revision;
    let failed = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &fresh)
        .await?;
    assert_eq!(failed.result, Some(ProductReleaseObservationResult::Failed));
    let current = fixture
        .board
        .get_release(&input.project_id)?
        .current_candidate
        .ok_or("candidate")?;
    assert!(
        current
            .blockers
            .iter()
            .any(|reason| reason.contains("Criterion ready lacks"))
    );
    assert!(
        fixture
            .board
            .apply_release_command(
                &fixture.human.subject,
                &fixture.human.session_id,
                &fixture.observation(&fresh, Some(&receipt.receipt_id), "passed")?
            )
            .is_err()
    );
    fs::remove_file(flag)?;
    Ok(())
}
#[tokio::test]
async fn native_check_preserves_typed_access_validation_before_execution() -> TestResult {
    let fixture = fixture()?;
    let setup = json!({"capability":"Local fixture","environment":"Fixture","owner":"Reviewer","setupAction":"Prepare fixture","validationProcedure":"Observe fixture access","expectedObservation":"Fixture reachable"});
    let mut input = fixture.candidate_with_access(
        vec!["node".into(), "release-probe.mjs".into()],
        Some("release check ok\n"),
        Some(setup),
    )?;
    assert!(
        fixture
            .board
            .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
            .await
            .is_err()
    );
    let mut action = fixture.observation(&input, None, "passed")?;
    if let legion_contracts::workflow_board::release::ProductReleaseAction::RecordObservation {
        observation,
        ..
    } = &mut action.action
    {
        observation.kind=legion_contracts::workflow_board::release::ProductReleaseObservationKind::AccessValidation;
        observation.procedure = "Observe fixture access".into();
    }
    let validated = fixture.board.apply_release_command(
        &fixture.human.subject,
        &fixture.human.session_id,
        &action,
    )?;
    input.expected_revision = validated.revision;
    let receipt = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &input)
        .await?;
    assert_eq!(
        receipt.result,
        Some(ProductReleaseObservationResult::Passed)
    );
    Ok(())
}
async fn ordinary_check_card(
    fixture: &Fixture,
    strategy: Option<legion_contracts::orchestration::WorkspaceStrategy>,
) -> Result<legion_contracts::ids::WorkflowCardId, Box<dyn std::error::Error>> {
    let (card, _) = Box::pin(m3_support::setup_approved_m3_card(
        &fixture.board,
        strategy,
        vec![m3_support::m3_task("other", vec!["README.md"], vec![], &[])],
        vec![serde_json::from_value(
            json!({"id":"CHK-OTHER","argv":["node","--version"]}),
        )?],
        vec![serde_json::from_value(
            json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}),
        )?],
    ))
    .await?;
    Ok(card)
}
#[tokio::test]
async fn settled_revoked_run_can_retry_but_unobserved_claim_keeps_checkout_fence() -> TestResult {
    let fixture = fixture()?;
    let card = Box::pin(ordinary_check_card(&fixture, None)).await?;
    let other = fixture.tmp.path().join("other-checkout");
    git(
        &fixture.root,
        &[
            "worktree",
            "add",
            "--detach",
            other.to_str().ok_or("other path")?,
        ],
    )?;
    let separate = Box::pin(ordinary_check_card(
        &fixture,
        Some(
            legion_contracts::orchestration::WorkspaceStrategy::ExistingWorktree {
                worktree_path: other.to_string_lossy().into_owned(),
                branch: None,
            },
        ),
    ))
    .await?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let input = fixture.candidate(
        vec![
            "node".into(),
            "release-probe.mjs".into(),
            "--handshake".into(),
            listener.local_addr()?.port().to_string(),
        ],
        Some("release check ok\n"),
    )?;
    let settled = revoke_during_check(&fixture, &input, &listener).await?;

    assert_eq!(settled.phase, ProductReleaseNativeCheckPhase::Settled);
    assert_eq!(settled.result, None);
    assert_reopened_phase(&fixture, &input, ProductReleaseNativeCheckPhase::Settled)?;
    fixture
        .board
        .run_planned_check(card.as_str(), "CHK-OTHER", None)
        .await?;
    let fresh = {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            legion_persistence::auth_mutations::IssueSessionInput::default()
                .with_subject("reconciled-owner"),
        )?
    };
    let mut retry = input.clone();
    retry.command_id = "explicit-new-signed-run".into();
    let verified = explicitly_retry(&fixture, &fresh, &retry, &listener).await?;
    let (unknown_input, unknown) = commit_unobserved_claim(&fixture, &fresh, &retry, verified)?;
    assert_reopened_phase(&fixture, &input, ProductReleaseNativeCheckPhase::Claimed)?;
    let replay = fixture
        .board
        .run_release_native_check(&fresh.subject, &fresh.session_id, &unknown_input)
        .await?;
    assert_eq!(replay, unknown);
    let mut unsafe_retry = retry;
    unsafe_retry.command_id = "unsupported-blind-retry".into();
    assert!(
        fixture
            .board
            .run_release_native_check(&fresh.subject, &fresh.session_id, &unsafe_retry)
            .await
            .is_err()
    );
    assert_old_claim_survives_supersession(&fixture, &fresh, &unknown_input).await?;
    let blocked = fixture
        .board
        .run_planned_check(card.as_str(), "CHK-OTHER", None)
        .await
        .expect_err("unresolved physical checkout remains owned");
    assert!(blocked.message.contains("checkout"));
    fixture
        .board
        .run_planned_check(separate.as_str(), "CHK-OTHER", None)
        .await?;
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/release-probe-count"))?,
        "2"
    );
    Ok(())
}

fn assert_reopened_phase(
    fixture: &Fixture,
    input: &RunReleaseNativeCheckInput,
    phase: ProductReleaseNativeCheckPhase,
) -> TestResult {
    let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
    let path: String = conn.query_row(
        "SELECT file FROM pragma_database_list WHERE name='main'",
        [],
        |row| row.get(0),
    )?;
    let reopened = legion_persistence::SqliteStore::open(path)?;
    let receipts = legion_persistence::product_release_repo::native_check::list(
        reopened.connection(),
        PROJECT,
        &input.candidate_id,
    )?;
    assert_eq!(receipts[0].phase, phase);
    if phase == ProductReleaseNativeCheckPhase::Settled {
        assert!(reopened.connection().execute("UPDATE product_release_native_checks SET phase='claimed' WHERE project_id=?1 AND command_id=?2",rusqlite::params![PROJECT,receipts[0].command_id]).is_err());
    }
    Ok(())
}

async fn assert_old_claim_survives_supersession(
    fixture: &Fixture,
    human: &legion_persistence::auth_mutations::IssuedSession,
    prior: &RunReleaseNativeCheckInput,
) -> TestResult {
    let snapshot = fixture.board.get_release(&prior.project_id)?;
    let mut content = snapshot.current_candidate.ok_or("candidate")?.content;
    content.title = "Explicitly superseding candidate".into();
    let created = fixture.board.apply_release_command(
        &human.subject,
        &human.session_id,
        &fixture.command(
            "supersede-unresolved",
            snapshot.revision,
            serde_json::to_value(
                legion_contracts::workflow_board::release::ProductReleaseAction::CreateCandidate {
                    content,
                },
            )?,
        )?,
    )?;
    assert_eq!(created.unresolved_native_check_claims.len(), 1);
    assert!(!created.unresolved_native_check_claims_truncated);
    assert_eq!(
        created.unresolved_native_check_claims[0].candidate_id,
        prior.candidate_id
    );
    let candidate = created.current_candidate.ok_or("new candidate")?;
    assert_eq!(candidate.native_check_receipts, []);
    let mut next = prior.clone();
    next.command_id = "new-candidate-blocked-by-old-claim".into();
    next.expected_revision = created.revision;
    next.candidate_id = candidate.candidate_id;
    next.candidate_digest = candidate.digest;
    let denied = fixture
        .board
        .run_release_native_check(&human.subject, &human.session_id, &next)
        .await
        .expect_err("older unknown process still owns checkout");
    assert!(denied.message.contains("writer"));
    Ok(())
}
async fn revoke_during_check(
    fixture: &Fixture,
    input: &RunReleaseNativeCheckInput,
    listener: &tokio::net::TcpListener,
) -> Result<
    legion_contracts::workflow_board::release::ProductReleaseNativeCheckReceipt,
    Box<dyn std::error::Error>,
> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let checking = fixture.board.run_release_native_check(
        &fixture.human.subject,
        &fixture.human.session_id,
        input,
    );
    let revoke = async {
        let (mut socket, _) = listener.accept().await?;
        let mut ready = [0; 5];
        socket.read_exact(&mut ready).await?;
        assert_eq!(&ready, b"ready");
        {
            let conn = fixture
                .orch
                .sink()
                .db()
                .lock()
                .map_err(|_| std::io::Error::other("db"))?;
            let now = i64::try_from(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(std::io::Error::other)?
                    .as_millis(),
            )
            .map_err(std::io::Error::other)?;
            legion_persistence::auth_mutations::revoke_session_at(
                &conn,
                &fixture.human.session_id,
                now,
            )
            .map_err(std::io::Error::other)?;
        }
        socket.write_all(b"go").await?;
        Ok::<(), std::io::Error>(())
    };
    tokio::pin!(checking);
    tokio::select! {
        early = &mut checking => return Err(format!("Check ended before handshake: {early:?}").into()),
        revoked = revoke => revoked?,
    }
    let settled = checking.await?;
    Ok(settled)
}
async fn explicitly_retry(
    fixture: &Fixture,
    fresh: &legion_persistence::auth_mutations::IssuedSession,
    input: &RunReleaseNativeCheckInput,
    listener: &tokio::net::TcpListener,
) -> Result<
    legion_contracts::workflow_board::release::ProductReleaseNativeCheckReceipt,
    Box<dyn std::error::Error>,
> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let checking = fixture
        .board
        .run_release_native_check(&fresh.subject, &fresh.session_id, input);
    let resume = async {
        let (mut socket, _) = listener.accept().await?;
        let mut ready = [0; 5];
        socket.read_exact(&mut ready).await?;
        assert_eq!(&ready, b"ready");
        socket.write_all(b"go").await?;
        Ok::<(), std::io::Error>(())
    };
    tokio::pin!(checking);
    tokio::select! {early=&mut checking=>return Err(format!("Retry ended before handshake: {early:?}").into()), resumed=resume=>resumed?,}
    let verified = checking.await?;
    assert_eq!(
        verified.result,
        Some(ProductReleaseObservationResult::Passed)
    );
    Ok(verified)
}
fn commit_unobserved_claim(
    fixture: &Fixture,
    fresh: &legion_persistence::auth_mutations::IssuedSession,
    input: &RunReleaseNativeCheckInput,
    verified: legion_contracts::workflow_board::release::ProductReleaseNativeCheckReceipt,
) -> Result<
    (
        RunReleaseNativeCheckInput,
        legion_contracts::workflow_board::release::ProductReleaseNativeCheckReceipt,
    ),
    Box<dyn std::error::Error>,
> {
    let mut unknown = verified;
    unknown.receipt_id = "stopped-before-spawn".into();
    unknown.command_id = "interrupted-run".into();
    unknown.phase = ProductReleaseNativeCheckPhase::Claimed;
    unknown.result = None;
    unknown.completed_at = None;
    unknown.exit_code = None;
    unknown.stdout_digest = None;
    unknown.stdout_excerpt = None;
    unknown.stderr_excerpt = None;
    unknown.source_digest_after = None;
    unknown.runner_digest_after = None;
    let mut unknown_input = input.clone();
    unknown_input.command_id.clone_from(&unknown.command_id);
    {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        let now = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis(),
        )?;
        legion_persistence::product_release_repo::native_check::claim(
            &conn,
            &unknown_input,
            &fresh.subject,
            &fresh.session_id,
            &unknown,
            now,
        )?;
    }
    Ok((unknown_input, unknown))
}
async fn reject_mismatched_stdout_and_hidden_dirty_source(fixture: &Fixture) -> TestResult {
    let mismatch = fixture.candidate(
        vec!["node".into(), "release-probe.mjs".into()],
        Some("different stdout"),
    )?;
    let failed = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &mismatch)
        .await?;
    assert_eq!(failed.result, Some(ProductReleaseObservationResult::Failed));
    let mutation = fixture.candidate(
        vec!["node".into(), "release-probe.mjs".into(), "--mutate".into()],
        None,
    )?;
    let inconclusive = fixture
        .board
        .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &mutation)
        .await?;
    assert_eq!(
        inconclusive.result,
        Some(ProductReleaseObservationResult::Inconclusive)
    );
    let mut dirty = mutation;
    dirty.command_id = "dirty-before-start".into();
    assert!(
        fixture
            .board
            .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &dirty)
            .await
            .is_err()
    );
    git(
        &fixture.root,
        &["update-index", "--assume-unchanged", "README.md"],
    )?;
    assert_eq!(git(&fixture.root, &["status", "--porcelain=v1"])?, "");
    dirty.command_id = "hidden-dirty-before-start".into();
    assert!(
        fixture
            .board
            .run_release_native_check(&fixture.human.subject, &fixture.human.session_id, &dirty)
            .await
            .is_err()
    );
    Ok(())
}
