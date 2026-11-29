use super::{
    ExecutionObjectiveStatus, IssueSessionInput, TestResult, m3_task,
    objective_integration::{baseline_with_finish_conditions, git},
    record_ship_acceptance, resume_ship_objective, settle_fixture, setup_approved_m3_card,
    setup_m2_board,
};
use legion_contracts::workflow_board::{
    objective::ObjectiveReleaseChecks, release::ProductReleaseNativeCheckPhase,
};
use serde_json::json;
use std::{fs, path::Path};
const ID: &str = "finish-in-ship";

struct Fixture {
    _tmp: tempfile::TempDir,
    orch: std::sync::Arc<legion_orchestrator::Orchestrator>,
    board: legion_server_runtime::ProjectWorkflowBoardService,
    root: String,
    human: legion_persistence::auth_mutations::IssuedSession,
}
async fn fixture(port: Option<u16>) -> Result<Fixture, Box<dyn std::error::Error>> {
    let (tmp, orch, board, root) = setup_m2_board()?;
    fs::write(Path::new(&root).join(".gitignore"), "/.legion/\n")?;
    fs::write(
        Path::new(&root).join("objective-release-check.mjs"),
        "import fs from 'node:fs';import net from 'node:net';fs.mkdirSync('.legion/workflows',{recursive:true});fs.appendFileSync('.legion/workflows/objective-check-log',process.argv[2]+'\\n');if(process.argv[3]){const socket=net.connect(Number(process.argv[3]),'127.0.0.1',()=>socket.write('ready'));socket.once('data',()=>{process.stdout.write('ready');socket.end();});}else{process.stdout.write('ready');}",
    )?;
    git(&root, &["add", ".gitignore", "objective-release-check.mjs"])?;
    git(&root, &["commit", "-m", "inert objective release check"])?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        baseline_with_finish_conditions(&conn, &["First ready", "Second ready"])?;
    }
    let (card, _) = Box::pin(setup_approved_m3_card(
        &board,
        None,
        vec![m3_task("included", vec!["work.txt"], vec![], &[])],
        vec![],
        vec![serde_json::from_value(
            json!({"criterionId":"AC-01","method":"manual","procedure":"Inspect work"}),
        )?],
    ))
    .await?;
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("release-check-owner"),
        )?
    };
    let authorized=board.apply_execution_objective_command(&human.subject,&human.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","action":{"type":"authorize","objectiveId":ID,"cardIds":[card],"maxDispatches":1,"waitForChangeAcceptance":true}}))?).await?;
    board.process_execution_objectives().await;
    settle_fixture(&orch, card.as_str())?;
    board.process_execution_objectives().await;
    let accepted = Box::pin(record_ship_acceptance(
        &board,
        &card,
        &human.subject,
        &human.session_id,
    ))
    .await?;
    Box::pin(resume_ship_objective(
        &board,
        &human.subject,
        &human.session_id,
    ))
    .await?;
    let complete = board.get_execution_objective(ID)?;
    let anchor = git(&root, &["rev-parse", "HEAD"])?;
    let mut first = vec![
        "node".to_owned(),
        "objective-release-check.mjs".into(),
        "first".into(),
    ];
    if let Some(port) = port {
        first.push(port.to_string());
    }
    let criteria=[("first",first),("second",vec!["node".into(),"objective-release-check.mjs".into(),"second".into()])].map(|(id,argv)|json!({"id":id,"subjectKind":"finishCondition","subjectId":if id=="first" {"1"}else{"2"},"phase":"preDelivery","procedure":"Run exact committed probe","expectedObservation":"Exact exit and stdout","accessReady":true,"nativeCheck":{"argv":argv,"expectedExitCode":0,"expectedStdout":"ready"}}));
    let release=board.apply_release_command(&human.subject,&human.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","commandId":"release-check-candidate","expectedRevision":0,"expectedBaselineId":authorized.baseline_id,"action":{"type":"createCandidate","content":{"title":"Release checks","acceptedChangeReceiptIds":[accepted],"capabilityIds":["service"],"artifactIdentity":"build:checks","sourceIdentity":format!("commit:{anchor}"),"destination":"fixture","criteria":criteria}}}))?)?;
    let candidate = release.current_candidate.ok_or("candidate")?;
    board.apply_execution_objective_command(&human.subject,&human.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","action":{"type":"bindReleaseIntegration","objectiveId":ID,"expectedRevision":complete.revision,"expectedReleaseRevision":release.revision,"candidateId":candidate.candidate_id,"candidateDigest":candidate.digest}}))?).await?;
    board.process_execution_objectives().await;
    assert_eq!(
        board.get_execution_objective(ID)?.status,
        ExecutionObjectiveStatus::ExecutionComplete
    );
    Ok(Fixture {
        _tmp: tmp,
        orch,
        board,
        root,
        human,
    })
}
impl Fixture {
    fn can_reauthorize(&self) -> Result<bool, Box<dyn std::error::Error>> {
        Ok(self
            .board
            .get_project_execution_objective(&legion_contracts::ids::ProjectId::new(
                "proj-board-1",
            )?)?
            .ok_or("objective")?
            .release_checks
            .ok_or("checks")?
            .can_reauthorize)
    }
    async fn bind(&self) -> Result<ObjectiveReleaseChecks, Box<dyn std::error::Error>> {
        self.bind_as(&self.human).await
    }
    async fn bind_as(
        &self,
        human: &legion_persistence::auth_mutations::IssuedSession,
    ) -> Result<ObjectiveReleaseChecks, Box<dyn std::error::Error>> {
        let objective = self.board.get_execution_objective(ID)?;
        let release = self
            .board
            .get_release(&legion_contracts::ids::ProjectId::new("proj-board-1")?)?;
        let candidate = release.current_candidate.ok_or("candidate")?;
        self.board.apply_execution_objective_command(&human.subject,&human.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","action":{"type":"bindReleaseChecks","objectiveId":ID,"expectedRevision":objective.revision,"expectedReleaseRevision":release.revision,"candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"criterionIds":["first","second"]}}))?).await?;
        Ok(self
            .board
            .get_execution_objective(ID)?
            .release_checks
            .ok_or("checks")?)
    }
    fn assert_cold(&self, gate: &ObjectiveReleaseChecks) -> TestResult {
        let conn = self.orch.sink().db().lock().map_err(|_| "db")?;
        let path: String = conn.query_row(
            "SELECT file FROM pragma_database_list WHERE name='main'",
            [],
            |row| row.get(0),
        )?;
        let reopened = legion_persistence::SqliteStore::open(path)?;
        assert_eq!(
            legion_persistence::execution_objective_repo::get_objective(reopened.connection(), ID)?
                .release_checks
                .as_ref(),
            Some(gate)
        );
        Ok(())
    }
}

#[tokio::test]
async fn objective_release_checks_recover_exact_receipt_and_observation_without_duplicate_process()
-> TestResult {
    let fixture = Box::pin(fixture(None)).await?;
    let gate = Box::pin(fixture.bind()).await?;
    let current = fixture.board.get_execution_objective(ID)?;
    let paused = fixture
        .board
        .set_execution_objective_status(
            &gate.actor,
            &gate.session_id,
            ID,
            current.revision,
            ExecutionObjectiveStatus::Paused,
        )
        .await?;
    fixture.board.process_execution_objectives().await;
    assert!(
        !Path::new(&fixture.root)
            .join(".legion/workflows/objective-check-log")
            .exists()
    );
    fixture
        .board
        .set_execution_objective_status(
            &gate.actor,
            &gate.session_id,
            ID,
            paused.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    let first = fixture
        .board
        .run_release_native_check(&gate.actor, &gate.session_id, &gate.targets[0].input)
        .await?;
    assert_eq!(first.phase, ProductReleaseNativeCheckPhase::Completed);
    fixture.assert_cold(&gate)?;
    let command = {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::execution_objective_repo::release_checks::observation(&conn, &gate)?
    };
    fixture
        .board
        .apply_release_command(&gate.actor, &gate.session_id, &command)?;
    fixture.board.process_execution_objectives().await;
    let advanced = fixture.board.get_execution_objective(ID)?;
    assert_eq!(
        advanced.release_checks.as_ref().ok_or("gate")?.cursor,
        1,
        "{:?}",
        advanced.blocker
    );
    fixture.assert_cold(advanced.release_checks.as_ref().ok_or("gate")?)?;
    fixture.board.process_execution_objectives().await;
    let done = fixture.board.get_execution_objective(ID)?;
    assert_eq!(
        done.status,
        ExecutionObjectiveStatus::ExecutionComplete,
        "{:?}",
        done.blocker
    );
    let gate = done.release_checks.ok_or("checks")?;
    assert_eq!(gate.cursor, 2);
    assert!(
        gate.targets
            .iter()
            .all(|target| target.receipt_id.is_some() && target.observation_id.is_some())
    );
    fixture.board.process_execution_objectives().await;
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/objective-check-log"))?,
        "first\nsecond\n"
    );
    Ok(())
}

#[tokio::test]
async fn objective_release_check_pause_or_revoke_after_launch_never_grants_result() -> TestResult {
    for revoke in [false, true] {
        Box::pin(interrupt(revoke)).await?;
    }
    Ok(())
}

#[tokio::test]
async fn objective_release_check_unobserved_second_claim_stays_fenced_after_reopen() -> TestResult {
    let fixture = Box::pin(fixture(None)).await?;
    let gate = Box::pin(fixture.bind()).await?;
    let first = fixture
        .board
        .run_release_native_check(&gate.actor, &gate.session_id, &gate.targets[0].input)
        .await?;
    fixture.board.process_execution_objectives().await;
    let gate = fixture
        .board
        .get_execution_objective(ID)?
        .release_checks
        .ok_or("gate")?;
    assert_eq!(gate.cursor, 1);
    let mut unknown = first;
    unknown.receipt_id = "objective-unobserved-second".into();
    unknown
        .command_id
        .clone_from(&gate.targets[1].input.command_id);
    unknown
        .criterion_id
        .clone_from(&gate.targets[1].input.criterion_id);
    unknown.phase = ProductReleaseNativeCheckPhase::Claimed;
    unknown.result = None;
    unknown.completed_at = None;
    unknown.exit_code = None;
    unknown.stdout_digest = None;
    unknown.stdout_excerpt = None;
    unknown.stderr_excerpt = None;
    unknown.source_digest_after = None;
    unknown.runner_digest_after = None;
    {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        let (check, _) = legion_persistence::product_release_repo::native_check::prepare(
            &conn,
            &gate.targets[1].input,
        )?;
        unknown.check_digest =
            legion_persistence::product_release_repo::native_check::check_digest(&check)?;
        legion_persistence::product_release_repo::native_check::claim(
            &conn,
            &gate.targets[1].input,
            &gate.actor,
            &gate.session_id,
            &unknown,
            0,
        )?;
    }
    fixture.assert_cold(&gate)?;
    fixture.board.process_execution_objectives().await;
    let stopped = fixture.board.get_execution_objective(ID)?;
    assert_eq!(stopped.status, ExecutionObjectiveStatus::Blocked);
    assert!(!fixture.can_reauthorize()?);
    assert!(
        stopped
            .blocker
            .as_deref()
            .is_some_and(|message| message.contains("interrupted"))
    );
    assert!(
        Box::pin(fixture.bind()).await.is_err(),
        "Human reauthorization cannot assert an unobserved process stopped"
    );
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/objective-check-log"))?,
        "first\n"
    );
    let release = fixture
        .board
        .get_release(&legion_contracts::ids::ProjectId::new("proj-board-1")?)?;
    assert_eq!(release.unresolved_native_check_claims.len(), 1);
    Ok(())
}

#[tokio::test]
async fn newer_exact_criterion_check_receipt_blocks_objective_prior_observation() -> TestResult {
    let fixture = Box::pin(fixture(None)).await?;
    let gate = Box::pin(fixture.bind()).await?;
    fixture.board.process_execution_objectives().await;
    let objective = fixture.board.get_execution_objective(ID)?;
    let advanced = objective.release_checks.ok_or("gate")?;
    assert_eq!(advanced.cursor, 1, "{:?}", objective.blocker);
    let mut external = gate.targets[0].input.clone();
    external.command_id = "external-exact-check".into();
    external.expected_revision = advanced.targets[1].input.expected_revision;
    fixture
        .board
        .run_release_native_check(&gate.actor, &gate.session_id, &external)
        .await?;
    fixture.board.process_execution_objectives().await;
    let stopped = fixture.board.get_execution_objective(ID)?;
    assert_eq!(stopped.status, ExecutionObjectiveStatus::Blocked);
    assert_eq!(stopped.release_checks.ok_or("gate")?.cursor, 1);
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/objective-check-log"))?,
        "first\nfirst\n"
    );
    Ok(())
}

#[tokio::test]
async fn committed_release_check_observation_reconciles_after_fresh_human_resume() -> TestResult {
    let fixture = Box::pin(fixture(None)).await?;
    let gate = Box::pin(fixture.bind()).await?;
    fixture
        .board
        .run_release_native_check(&gate.actor, &gate.session_id, &gate.targets[0].input)
        .await?;
    let command = {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::execution_objective_repo::release_checks::observation(&conn, &gate)?
    };
    fixture
        .board
        .apply_release_command(&gate.actor, &gate.session_id, &command)?;
    let fresh = {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::revoke_session_at(&conn, &fixture.human.session_id, 0)?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("reconcile-release-check"),
        )?
    };
    let current = fixture.board.get_execution_objective(ID)?;
    fixture
        .board
        .set_execution_objective_status(
            &fresh.subject,
            &fresh.session_id,
            ID,
            current.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;
    fixture.board.process_execution_objectives().await;
    let advanced = fixture.board.get_execution_objective(ID)?;
    assert_eq!(
        advanced.release_checks.ok_or("gate")?.cursor,
        1,
        "{:?}",
        advanced.blocker
    );
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/objective-check-log"))?,
        "first\n"
    );
    fixture.board.process_execution_objectives().await;
    assert_eq!(
        fixture.board.get_execution_objective(ID)?.status,
        ExecutionObjectiveStatus::Blocked,
        "Revoked authority cannot launch the next Check"
    );
    Ok(())
}
async fn interrupt(revoke: bool) -> TestResult {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let fixture = Box::pin(fixture(Some(listener.local_addr()?.port()))).await?;
    let gate = Box::pin(fixture.bind()).await?;
    let board = fixture.board.clone();
    let mut collector = tokio::spawn(async move {
        board.process_execution_objectives().await;
    });
    let (mut socket, _) = tokio::select! {result=listener.accept()=>result?,result=&mut collector=>{result?;return Err("Collector stopped before handshake".into());}};
    let mut ready = [0; 5];
    socket.read_exact(&mut ready).await?;
    assert_eq!(&ready, b"ready");
    if revoke {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::revoke_session_at(&conn, &fixture.human.session_id, 0)?;
    } else {
        let objective = fixture.board.get_execution_objective(ID)?;
        fixture
            .board
            .set_execution_objective_status(
                &gate.actor,
                &gate.session_id,
                ID,
                objective.revision,
                ExecutionObjectiveStatus::Paused,
            )
            .await?;
    }
    socket.write_all(b"finish").await?;
    drop(socket);
    collector.await?;
    let receipt = {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::product_release_repo::native_check::replay(
            &conn,
            &gate.targets[0].input,
            &gate.actor,
            &gate.session_id,
        )?
        .ok_or("receipt")?
    };
    assert_eq!(receipt.phase, ProductReleaseNativeCheckPhase::Settled);
    assert!(receipt.result.is_none());
    fixture.board.process_execution_objectives().await;
    assert_eq!(
        fs::read_to_string(Path::new(&fixture.root).join(".legion/workflows/objective-check-log"))?,
        "first\n"
    );
    let objective = fixture.board.get_execution_objective(ID)?;
    assert_eq!(
        objective.status,
        if revoke {
            ExecutionObjectiveStatus::Blocked
        } else {
            ExecutionObjectiveStatus::Paused
        }
    );
    assert_eq!(objective.release_checks.ok_or("gate")?.cursor, 0);
    assert!(fixture.can_reauthorize()?);
    let fresh = {
        let conn = fixture.orch.sink().db().lock().map_err(|_| "db")?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("fresh-release-check-owner"),
        )?
    };
    let rebound = Box::pin(fixture.bind_as(&fresh)).await?;
    assert_eq!(rebound.actor, fresh.subject);
    assert_ne!(rebound.fingerprint, gate.fingerprint);
    assert_eq!(rebound.cursor, 0);
    Ok(())
}
