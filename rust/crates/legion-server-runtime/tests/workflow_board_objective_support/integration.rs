use super::{
    ExecutionObjectiveStatus, IssueSessionInput, TestResult, get_objective, m3_task,
    record_ship_acceptance, resume_ship_objective, settle_fixture, setup_approved_m3_card,
    setup_m2_board,
};
use serde_json::json;

pub(super) fn git(root: &str, args: &[&str]) -> Result<String, Box<dyn std::error::Error>> {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().into())
}
pub(super) fn baseline(conn: &rusqlite::Connection) -> TestResult {
    baseline_with_finish_conditions(conn, &["Available"])
}
pub(super) fn baseline_with_finish_conditions(
    conn: &rusqlite::Connection,
    finish: &[&str],
) -> TestResult {
    use legion_persistence::product_target_repo::{ProductTargetCommand, apply_product_command};
    let command = |revision, action| ProductTargetCommand {
        project_id: "proj-board-1".into(),
        command_id: format!("integration-baseline-{revision}"),
        actor_id: "human".into(),
        session_id: "session".into(),
        expected_revision: revision,
        expected_baseline_id: None,
        action,
    };
    let now = "2026-11-28T00:00:00Z";
    let draft=apply_product_command(conn,&command(0,serde_json::from_value(json!({"type":"saveDraft","target":{"title":"Service","purpose":"Deliver","users":["Owners"],"outcomes":["Available"],"constraints":[],"exclusions":[],"finishConditions":finish,"capabilities":[{"id":"service","title":"Service","outcome":"Available"}],"journeys":[],"requirements":[]}}))?),now)?.draft.ok_or("draft")?;
    apply_product_command(
        conn,
        &command(
            1,
            serde_json::from_value(json!({"type":"submitDraft","baselineId":draft.baseline_id}))?,
        ),
        now,
    )?;
    apply_product_command(
        conn,
        &command(
            2,
            serde_json::from_value(
                json!({"type":"acceptBaseline","baselineId":draft.baseline_id,"digest":draft.digest}),
            )?,
        ),
        now,
    )?;
    Ok(())
}
#[tokio::test]
async fn exact_release_integration_continuation_and_interrupted_replay() -> TestResult {
    for interrupted in [false, true] {
        Box::pin(prove_integration(interrupted)).await?;
    }
    Ok(())
}
async fn prove_integration(interrupted: bool) -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        baseline(&conn)?;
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
            IssueSessionInput::default().with_subject("integration-owner"),
        )?
    };
    let authorized=board.apply_execution_objective_command(&human.subject,&human.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","action":{"type":"authorize","objectiveId":"finish-in-ship","cardIds":[card],"maxDispatches":1,"waitForChangeAcceptance":true}}))?).await?;
    board.process_execution_objectives().await;
    settle_fixture(&orch, card.as_str())?;
    board.process_execution_objectives().await;
    let receipt = Box::pin(record_ship_acceptance(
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
    let complete = board.get_execution_objective("finish-in-ship")?;
    let anchor = git(&root, &["rev-parse", "HEAD"])?;
    let before = git(&root, &["status", "--porcelain=v1"])?;
    let release=board.apply_release_command(&human.subject,&human.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","commandId":"candidate","expectedRevision":0,"expectedBaselineId":authorized.baseline_id,"action":{"type":"createCandidate","content":{"title":"Release","acceptedChangeReceiptIds":[receipt],"capabilityIds":["service"],"artifactIdentity":"build:integration","sourceIdentity":format!("commit:{anchor}"),"destination":"fixture","criteria":[{"id":"ready","subjectKind":"finishCondition","subjectId":"1","phase":"preDelivery","procedure":"Observe ready","expectedObservation":"Ready","accessReady":true}]}}}))?)?;
    let release = earlier_identical_observation(&board, &human, &release)?;
    let candidate = release.current_candidate.ok_or("candidate")?;
    let gate = Box::pin(bind_and_control(
        &board,
        &orch,
        &human,
        &complete,
        &candidate,
        release.revision,
    ))
    .await?;
    if interrupted {
        board.apply_release_command(&gate.actor, &gate.session_id, &gate.command)?;
    }
    let gate = Box::pin(renew_authority(&board, &orch, &human, interrupted)).await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let path: String = conn.query_row(
            "SELECT file FROM pragma_database_list WHERE name='main'",
            [],
            |row| row.get(0),
        )?;
        let reopened = legion_persistence::SqliteStore::open(path)?;
        assert_eq!(
            get_objective(reopened.connection(), "finish-in-ship")?
                .release_integration
                .as_ref(),
            Some(&gate)
        );
    }
    Box::pin(assert_integrated(&board, &root, &anchor, &before)).await?;
    Ok(())
}
async fn bind_and_control(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    human: &legion_persistence::auth_mutations::IssuedSession,
    complete: &legion_contracts::workflow_board::objective::ExecutionObjective,
    candidate: &legion_contracts::workflow_board::release::ProductReleaseCandidate,
    release_revision: u64,
) -> Result<
    legion_contracts::workflow_board::objective::ObjectiveReleaseIntegration,
    Box<dyn std::error::Error>,
> {
    let bind = |revision, candidate_id: &str| {
        serde_json::from_value(
            json!({"projectId":"proj-board-1","action":{"type":"bindReleaseIntegration","objectiveId":"finish-in-ship","expectedRevision":revision,"expectedReleaseRevision":release_revision,"candidateId":candidate_id,"candidateDigest":candidate.digest}}),
        )
    };
    assert!(
        board
            .apply_execution_objective_command(
                &human.subject,
                &human.session_id,
                &bind(complete.revision, "foreign-candidate")?
            )
            .await
            .is_err()
    );
    let bound = board
        .apply_execution_objective_command(
            &human.subject,
            &human.session_id,
            &bind(complete.revision, &candidate.candidate_id)?,
        )
        .await?;
    assert_eq!(
        bound
            .release_integration
            .as_ref()
            .ok_or("projection")?
            .phase,
        "pending"
    );
    let raw = board.get_execution_objective("finish-in-ship")?;
    let gate = raw.release_integration.ok_or("gate")?;
    assert!(!serde_json::to_string(&bound)?.contains(&human.session_id));
    let paused = board
        .set_execution_objective_status(
            &human.subject,
            &human.session_id,
            "finish-in-ship",
            raw.revision,
            ExecutionObjectiveStatus::Paused,
        )
        .await?;
    {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let error =
            legion_persistence::product_release_repo::apply_release_command_collected_guarded(
                &conn,
                &gate.command,
                &gate.actor,
                &gate.session_id,
                "2026-11-28T00:00:00Z",
                Some(&gate.git_proof),
                &|conn| {
                    legion_persistence::execution_objective_repo::release_integration::validate(
                        conn,
                        "finish-in-ship",
                        &gate,
                        &complete.environment_id,
                        0,
                    )
                    .map(|_| ())
                },
            )
            .expect_err("paused objective cannot commit a collected observation");
        assert!(error.to_string().contains("paused"));
    }
    board.process_execution_objectives().await;
    assert_eq!(
        board
            .get_release(&legion_contracts::ids::ProjectId::new("proj-board-1")?)?
            .revision,
        release_revision
    );
    board
        .set_execution_objective_status(
            &human.subject,
            &human.session_id,
            "finish-in-ship",
            paused.revision,
            ExecutionObjectiveStatus::Running,
        )
        .await?;

    Ok(gate)
}
async fn assert_integrated(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    root: &str,
    anchor: &str,
    before: &str,
) -> TestResult {
    board.process_execution_objectives().await;
    let done = board.get_execution_objective("finish-in-ship")?;
    assert_eq!(
        done.status,
        ExecutionObjectiveStatus::ExecutionComplete,
        "{:?}",
        done.blocker
    );
    assert!(
        done.release_integration
            .ok_or("done")?
            .observation_id
            .is_some()
    );
    board.process_execution_objectives().await;
    let final_release =
        board.get_release(&legion_contracts::ids::ProjectId::new("proj-board-1")?)?;
    let observed = final_release
        .current_candidate
        .ok_or("final candidate")?
        .observations;
    assert_eq!(observed.len(), 2);
    let exact = board
        .get_execution_objective("finish-in-ship")?
        .release_integration
        .ok_or("gate")?
        .observation_id;
    assert_eq!(exact.as_deref(), Some(observed[1].observation_id.as_str()));
    assert_ne!(exact.as_deref(), Some(observed[0].observation_id.as_str()));
    assert!(observed[0].git_integration_proof.is_some());
    assert_eq!(git(root, &["rev-parse", "HEAD"])?, anchor);
    assert_eq!(git(root, &["status", "--porcelain=v1"])?, before);
    Ok(())
}

fn earlier_identical_observation(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    human: &legion_persistence::auth_mutations::IssuedSession,
    release: &legion_contracts::workflow_board::release::ProductReleaseSnapshot,
) -> Result<
    legion_contracts::workflow_board::release::ProductReleaseSnapshot,
    Box<dyn std::error::Error>,
> {
    let candidate = release.current_candidate.as_ref().ok_or("candidate")?;
    Ok(board.apply_release_command(&human.subject,&human.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","commandId":"preexisting-identical","expectedRevision":release.revision,"expectedBaselineId":release.current_baseline_id,"action":{"type":"recordObservation","candidateId":candidate.candidate_id,"candidateDigest":candidate.digest,"observation":{"gitIntegrationAnchor":candidate.content.source_identity.strip_prefix("commit:").ok_or("anchor")?,"integratedReceiptIds":candidate.content.accepted_change_receipt_ids,"kind":"integration","criterionId":null,"artifactIdentity":candidate.content.artifact_identity,"sourceIdentity":candidate.content.source_identity,"destination":candidate.content.destination,"result":"passed","boundary":"real","observationSummary":"Built-in read-only Git inclusion of the exact accepted commits.","procedure":"Bounded native Git commit ancestry inspection.","limitations":"Proves commit inclusion only; does not establish integrated test results or publish a release."}}}))?)?)
}

async fn renew_authority(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    orch: &legion_orchestrator::Orchestrator,
    human: &legion_persistence::auth_mutations::IssuedSession,
    interrupted: bool,
) -> Result<
    legion_contracts::workflow_board::objective::ObjectiveReleaseIntegration,
    Box<dyn std::error::Error>,
> {
    let fresh = {
        let conn = orch.sink().db().lock().map_err(|_| "db")?;
        let now = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis(),
        )?;
        legion_persistence::auth_mutations::revoke_session_at(&conn, &human.session_id, now)?;
        legion_persistence::auth_mutations::issue_scoped_session(
            &conn,
            IssueSessionInput::default().with_subject("renewed-integration-owner"),
        )?
    };
    if !interrupted {
        board.process_execution_objectives().await;
    }
    let objective = board.get_execution_objective("finish-in-ship")?;
    if interrupted {
        board
            .set_execution_objective_status(
                &fresh.subject,
                &fresh.session_id,
                &objective.objective_id,
                objective.revision,
                ExecutionObjectiveStatus::Running,
            )
            .await?;
    } else {
        assert_eq!(objective.status, ExecutionObjectiveStatus::Blocked);
        let snapshot =
            board.get_release(&legion_contracts::ids::ProjectId::new("proj-board-1")?)?;
        let candidate = snapshot.current_candidate.ok_or("candidate")?;
        assert_eq!(candidate.observations.len(), 1);
        board.apply_execution_objective_command(&fresh.subject,&fresh.session_id,&serde_json::from_value(json!({"projectId":"proj-board-1","action":{"type":"bindReleaseIntegration","objectiveId":objective.objective_id,"expectedRevision":objective.revision,"expectedReleaseRevision":snapshot.revision,"candidateId":candidate.candidate_id,"candidateDigest":candidate.digest}}))?).await?;
    }
    Ok(board
        .get_execution_objective("finish-in-ship")?
        .release_integration
        .ok_or("renewed gate")?)
}
