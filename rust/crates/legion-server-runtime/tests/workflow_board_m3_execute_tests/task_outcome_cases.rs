use super::*;
use legion_contracts::ids::WorkflowCardId;
use legion_contracts::workflow_board::{WorkflowBoardTaskExecutionState, WorkflowCardDetail};
use legion_persistence::auth_mutations::{IssueSessionInput, issue_scoped_session};

struct Attempts<'a> {
    orch: &'a legion_orchestrator::Orchestrator,
    board: &'a legion_server_runtime::ProjectWorkflowBoardService,
    worker: &'a legion_orchestrator::outbox::EffectOutboxWorker,
    root: &'a Path,
    card: WorkflowCardId,
}

impl Attempts<'_> {
    fn detail(&self) -> Result<WorkflowCardDetail, Box<dyn std::error::Error>> {
        Ok(self.board.get_card_detail(&WorkflowBoardGetCardInput {
            card_id: self.card.clone(),
            project_id: None,
        })?)
    }

    fn start(&self, task: &str) -> Result<WorkflowBoardStartStageInput, serde_json::Error> {
        let revision = self.detail().map_or(1, |card| card.summary.revision);
        serde_json::from_value(serde_json::json!({
            "cardId": self.card, "expectedRevision": revision, "stage": "execute", "taskId": task,
        }))
    }

    fn retry(
        &self,
        task: &str,
        complete: bool,
    ) -> Result<WorkflowBoardRetryStepInput, Box<dyn std::error::Error>> {
        let mut input = serde_json::json!({
            "cardId": self.card, "expectedRevision": self.detail()?.summary.revision,
            "stepKind": "task", "targetId": task,
        });
        if complete {
            input["completeWithoutChanges"] = true.into();
        }
        Ok(serde_json::from_value(input)?)
    }

    async fn run(
        &self,
        task: &str,
        edit: Option<&str>,
        reply: &str,
    ) -> Result<WorkflowBoardTaskExecutionState, Box<dyn std::error::Error>> {
        let started = self.board.start_stage(&self.start(task)?).await?;
        if let Some(path) = edit {
            fs::create_dir_all(self.root.join("src"))?;
            fs::write(self.root.join(path), "edited\n")?;
        }
        let _ = self.worker.drain().await?;
        execute_remediation::inject_assistant_review_reply(
            self.orch,
            started.thread_id.as_str(),
            reply,
        )?;
        self.board.process_settled_turns().await;
        self.task(task)
    }

    fn task(
        &self,
        task: &str,
    ) -> Result<WorkflowBoardTaskExecutionState, Box<dyn std::error::Error>> {
        Ok(self
            .detail()?
            .task_executions
            .into_iter()
            .find(|state| state.task_id == task)
            .ok_or("missing task")?)
    }
}

#[tokio::test]
async fn blocked_and_unchanged_turns_stay_open_until_retried_or_confirmed() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(orch.clone()),
        OutboxWorkerOptions {
            worker_id: "task-outcomes".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let (card, _) = Box::pin(setup_approved_m3_card(
        &board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![
            m3_task("TSK-1", vec!["src/a.txt"], vec![], &[]),
            m3_task("TSK-2", vec!["src/b.txt"], vec![], &["TSK-1"]),
        ],
        Vec::new(),
        vec![serde_json::from_value(serde_json::json!({
            "criterionId": "AC-01", "method": "manual", "procedure": "Inspect"
        }))?],
    ))
    .await?;
    let attempts = Attempts {
        orch: &orch,
        board: &board,
        worker: &worker,
        root: Path::new(&root),
        card,
    };

    let unchanged = attempts
        .run(
            "TSK-1",
            None,
            "Blocked before editing: the board tool is unavailable.",
        )
        .await?;
    assert_eq!(unchanged.status, WorkflowBoardTaskStatus::Blocked);
    assert_eq!(unchanged.no_changes, Some(true));
    assert!(
        unchanged
            .last_error
            .as_deref()
            .is_some_and(|reason| reason.contains("the board tool is unavailable")),
        "{unchanged:?}"
    );
    assert!(board.start_stage(&attempts.start("TSK-2")?).await.is_err());

    board.retry_step(&attempts.retry("TSK-1", false)?).await?;
    let blocked = attempts
        .run(
            "TSK-1",
            Some("src/a.txt"),
            "Stopped.\n```json\n{\"taskId\":\"TSK-1\",\"outcomeStatus\":\"blocked\",\"summary\":\"The schema is missing\"}\n```",
        )
        .await?;
    assert_eq!(blocked.status, WorkflowBoardTaskStatus::Blocked);
    assert_eq!(blocked.no_changes, None);
    assert_eq!(blocked.last_error.as_deref(), Some("The schema is missing"));
    assert!(board.start_stage(&attempts.start("TSK-2")?).await.is_err());

    // The earlier attempt already made the edit, so a retry that adds nothing can still finish.
    board.retry_step(&attempts.retry("TSK-1", false)?).await?;
    let finished = attempts
        .run(
            "TSK-1",
            None,
            "{\"taskId\":\"TSK-1\",\"outcomeStatus\":\"completed\",\"summary\":\"Done\"}",
        )
        .await?;
    assert_eq!(finished.status, WorkflowBoardTaskStatus::Completed);

    let claimed = attempts
        .run(
            "TSK-2",
            None,
            "{\"taskId\":\"TSK-2\",\"outcomeStatus\":\"completed\",\"summary\":\"Already satisfied\"}",
        )
        .await?;
    assert_eq!(claimed.status, WorkflowBoardTaskStatus::Blocked);
    let confirm = attempts.retry("TSK-2", true)?;
    assert!(board.retry_step(&confirm).await.is_err());
    let human = {
        let conn = orch.sink().db().lock().map_err(|_| "db lock")?;
        issue_scoped_session(
            &conn,
            IssueSessionInput::default()
                .with_subject("owner")
                .with_scopes(["orchestration:operate"]),
        )?
    };
    assert!(
        board
            .retry_step_authenticated(&confirm, "thread:agent", &human.session_id)
            .await
            .is_err()
    );
    board
        .retry_step_authenticated(&confirm, &human.subject, &human.session_id)
        .await?;
    assert_eq!(
        attempts.task("TSK-2")?.status,
        WorkflowBoardTaskStatus::Completed
    );
    Ok(())
}

const REPORTED_DONE: &str =
    "{\"taskId\":\"TSK-1\",\"outcomeStatus\":\"completed\",\"summary\":\"Done\"}";

fn argv(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// Two tasks, where the first requires every given check and the second waits for the first.
async fn checked_card(
    board: &legion_server_runtime::ProjectWorkflowBoardService,
    checks: &[(&str, Vec<String>)],
) -> Result<WorkflowCardId, Box<dyn std::error::Error>> {
    let mut first = m3_task("TSK-1", vec!["src/a.txt"], vec![], &[]);
    first.verification_commands = Some(checks.iter().map(|(_, argv)| argv.clone()).collect());
    first.expected_artifacts = Some(vec!["src/a.txt".into()]);
    let planned = checks
        .iter()
        .map(|(id, argv)| {
            serde_json::from_value(serde_json::json!({
                "id": id, "ownerTaskId": "TSK-1", "argv": argv,
            }))
        })
        .collect::<Result<_, _>>()?;
    let (card, _) = Box::pin(setup_approved_m3_card(
        board,
        Some(WorkspaceStrategy::Root { branch: None }),
        vec![
            first,
            m3_task("TSK-2", vec!["src/b.txt"], vec![], &["TSK-1"]),
        ],
        planned,
        vec![serde_json::from_value(serde_json::json!({
            "criterionId": "AC-01", "method": "manual", "procedure": "Inspect"
        }))?],
    ))
    .await?;
    Ok(card)
}

#[tokio::test]
async fn task_held_by_its_checks_finishes_once_they_pass_without_another_attempt() -> TestResult {
    let (_tmp, orch, board, root) = setup_m2_board()?;
    let worker = orch.manual_outbox_worker(
        RuntimeOutboxExecutor::new(orch.clone()),
        OutboxWorkerOptions {
            worker_id: "held-task".into(),
            max_attempts: 1,
            retry_delay_ms: 0,
        },
    );
    let ready = argv(&[
        "git",
        "grep",
        "--untracked",
        "-q",
        "ready",
        "--",
        "src/a.txt",
    ]);
    let status = argv(&["git", "status", "--short"]);
    let card = checked_card(&board, &[("C1", ready), ("C2", status)]).await?;
    let attempts = Attempts {
        orch: &orch,
        board: &board,
        worker: &worker,
        root: Path::new(&root),
        card: card.clone(),
    };
    let reason =
        |task: &WorkflowBoardTaskExecutionState| task.last_error.clone().unwrap_or_default();

    let held = attempts
        .run("TSK-1", Some("src/a.txt"), REPORTED_DONE)
        .await?;
    assert_eq!(held.status, WorkflowBoardTaskStatus::Blocked);
    assert!(reason(&held).contains("`C1`"), "{held:?}");

    board.run_planned_check(card.as_str(), "C1", None).await?;
    assert_eq!(
        attempts.task("TSK-1")?.status,
        WorkflowBoardTaskStatus::Blocked,
        "a failing check keeps the task open"
    );

    fs::write(attempts.root.join("src/a.txt"), "ready\n")?;
    board.run_planned_check(card.as_str(), "C1", None).await?;
    let waiting = attempts.task("TSK-1")?;
    assert_eq!(waiting.status, WorkflowBoardTaskStatus::Blocked);
    assert!(reason(&waiting).contains("`C2`"), "{waiting:?}");

    let finished = board.run_planned_check(card.as_str(), "C2", None).await?;
    let task = attempts.task("TSK-1")?;
    assert_eq!(task.status, WorkflowBoardTaskStatus::Completed, "{task:?}");
    let runs: Vec<_> = finished
        .stage_runs
        .iter()
        .filter(|run| run.task_id.as_deref() == Some("TSK-1"))
        .collect();
    assert_eq!(runs.len(), 1, "no new agent attempt was started");
    assert_eq!(runs[0].status, WorkflowBoardStageRunStatus::Completed);
    board.start_stage(&attempts.start("TSK-2")?).await?;
    Ok(())
}

#[tokio::test]
async fn passing_check_keeps_a_task_open_for_every_other_reason() -> TestResult {
    let blocked = "{\"taskId\":\"TSK-1\",\"outcomeStatus\":\"blocked\",\"summary\":\"The schema is missing\"}";
    for (case, edit, reply, expected) in [
        ("reported blocked", Some("src/a.txt"), blocked, "schema"),
        ("unchanged", None, REPORTED_DONE, "changed no allowed file"),
        (
            "outside",
            Some("src/other.txt"),
            REPORTED_DONE,
            "unexpected",
        ),
        (
            "drifted outside",
            Some("src/a.txt"),
            REPORTED_DONE,
            "outside",
        ),
        ("lost output", Some("src/a.txt"), REPORTED_DONE, "src/a.txt"),
    ] {
        let (_tmp, orch, board, root) = setup_m2_board()?;
        let root = Path::new(&root);
        if case == "unchanged" {
            fs::create_dir_all(root.join("src"))?;
            fs::write(root.join("src/a.txt"), "already there\n")?;
        }
        let worker = orch.manual_outbox_worker(
            RuntimeOutboxExecutor::new(orch.clone()),
            OutboxWorkerOptions {
                worker_id: "still-open".into(),
                max_attempts: 1,
                retry_delay_ms: 0,
            },
        );
        let status = argv(&["git", "status", "--short"]);
        let card = checked_card(&board, &[("C1", status)]).await?;
        let attempts = Attempts {
            orch: &orch,
            board: &board,
            worker: &worker,
            root,
            card: card.clone(),
        };
        attempts.run("TSK-1", edit, reply).await?;
        match case {
            "drifted outside" => fs::write(root.join("src/other.txt"), "later\n")?,
            "lost output" => fs::remove_file(root.join("src/a.txt"))?,
            _ => {}
        }
        let checked = board.run_planned_check(card.as_str(), "C1", None).await?;
        assert_eq!(checked.check_receipts[0].exit_code, Some(0), "{case}");
        let task = attempts.task("TSK-1")?;
        assert_eq!(task.status, WorkflowBoardTaskStatus::Blocked, "{case}");
        let reason = task.last_error.unwrap_or_default();
        assert!(reason.contains(expected), "{case}: {reason}");
        assert!(board.start_stage(&attempts.start("TSK-2")?).await.is_err());
    }
    Ok(())
}
