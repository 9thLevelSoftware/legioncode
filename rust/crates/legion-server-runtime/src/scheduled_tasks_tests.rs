//! Scheduler occurrence recovery and committed run settlement regressions.

use super::*;
use legion_contracts::ids::RunId;
use legion_contracts::orchestration::RunInterruptCommand;
use legion_persistence::project_store::{CreateProjectInput, create_project};
use legion_persistence::sqlite::SqliteStore;
use rusqlite::params;

fn fixture() -> (
    tempfile::TempDir,
    Arc<Orchestrator>,
    ScheduledTaskService,
    String,
) {
    let temporary = tempfile::tempdir().expect("fixture");
    let workspace = temporary.path().join("project");
    std::fs::create_dir_all(&workspace).expect("project");
    let orchestrator = Arc::new(Orchestrator::from_sqlite_store(
        SqliteStore::open_in_memory().expect("database"),
    ));
    let project = {
        let conn = orchestrator.sink().db().lock().expect("database");
        create_project(
            &*conn,
            &CreateProjectInput::new(workspace.to_string_lossy()),
        )
        .expect("create project")
    };
    let service = ScheduledTaskService::new(
        Arc::clone(&orchestrator),
        temporary.path().join("worktrees"),
        None,
    );
    (temporary, orchestrator, service, project.id)
}

#[tokio::test]
async fn due_occurrence_recovers_committed_launch_once_and_settles_interruption() {
    let (temporary, orchestrator, service, project) = fixture();
    service.upsert(json!({"taskId":"once","title":"Once","prompt":"Inspect","projectId":project,"schedule":{"type":"once","runAt":"2099-01-01T00:00:00Z"},"modelSelection":{"instanceId":"devReplay","model":"showcase"},"workspaceStrategy":{"type":"root","branch":null}})).expect("save");
    {
        let conn = orchestrator.sink().db().lock().expect("database");
        conn.execute("UPDATE scheduled_tasks SET next_run_at='2026-01-01T00:00:00.000Z',schedule_json=?1 WHERE task_id='once'",[json!({"type":"once","runAt":"2026-01-01T00:00:00.000Z"}).to_string()]).expect("due fixture");
    }
    service.run_due().await.expect("due execution");
    service.run_due().await.expect("no duplicate occurrence");
    let (execution, thread, run): (String, String, String) = {
        let conn = orchestrator.sink().db().lock().expect("database");
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM scheduled_task_executions", [], |r| {
                r.get::<_, i64>(0)
            })
            .expect("count"),
            1
        );
        let row = conn
            .query_row(
                "SELECT execution_id,thread_id,run_id FROM scheduled_task_executions",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("execution");
        conn.execute(
            "UPDATE scheduled_task_executions SET status='launching',run_id=NULL",
            [],
        )
        .expect("simulate lost launch receipt");
        conn.execute(
            "UPDATE scheduled_tasks SET run_count=0,last_run_status='never' WHERE task_id='once'",
            [],
        )
        .expect("simulate pending bookkeeping");
        row
    };
    let restarted = ScheduledTaskService::new(
        Arc::clone(&orchestrator),
        temporary.path().join("worktrees"),
        None,
    );
    restarted.recover().await.expect("recover exact launch");
    {
        let conn = orchestrator.sink().db().lock().expect("database");
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM orchestration_v2_projection_runs",
                [],
                |r| r.get::<_, i64>(0)
            )
            .expect("run count"),
            1
        );
        let recovered: String = conn
            .query_row(
                "SELECT run_id FROM scheduled_task_executions WHERE execution_id=?1",
                [&execution],
                |r| r.get(0),
            )
            .expect("recovered run");
        assert_eq!(recovered, run);
    }
    orchestrator
        .dispatch_now(&OrchestrationCommand::RunInterrupt(RunInterruptCommand {
            command_id: CommandId::new("stop-once").expect("command"),
            thread_id: ThreadId::new(thread).expect("thread"),
            run_id: RunId::new(run).expect("run"),
            reason: None,
            hold_queue: Some(false),
        }))
        .await
        .expect("interrupt");
    restarted.reconcile().expect("settlement");
    let task = restarted.task("once").expect("load").expect("task");
    assert_eq!(task["runCount"], 1);
    assert_eq!(task["lastRunStatus"], "failed");
    assert!(task["nextRunAt"].is_null());
}

#[tokio::test]
async fn accepted_webhook_dispatches_once_and_rejects_replaced_task_identity() {
    let (_temporary, orchestrator, restarted, project) = fixture();
    let saved=restarted.upsert(json!({"taskId":"webhook","title":"Webhook","prompt":"Template","projectId":project,"schedule":{"type":"webhook","signature":null},"modelSelection":{"instanceId":"devReplay","model":"showcase"},"workspaceStrategy":{"type":"root","branch":null}})).expect("webhook");
    {
        let conn = orchestrator.sink().db().lock().expect("database");
        conn.execute("INSERT INTO scheduled_task_webhook_pending(delivery_id,task_id,coalesce_key,due_at,state,task_json,request_json,delivery_ids_json) VALUES('received','webhook','received',0,'pending',?1,?2,'[]')",params![saved["task"].to_string(),json!({"prompt":"Rendered payload"}).to_string()]).expect("durably accepted webhook");
    }
    restarted
        .process_webhooks()
        .await
        .expect("launch received webhook");
    restarted.process_webhooks().await.expect("repeat drain");
    assert_eq!(
        restarted.task("webhook").expect("load").expect("task")["runCount"],
        1
    );
    {
        let conn = orchestrator.sink().db().lock().expect("database");
        let prompt:String=conn.query_row("SELECT json_extract(payload_json,'$.text') FROM orchestration_v2_projection_messages WHERE json_extract(payload_json,'$.scheduledTaskId')='webhook' AND role='user'",[],|r|r.get(0)).expect("webhook message");
        assert_eq!(prompt, "Rendered payload");
        conn.execute("INSERT INTO scheduled_task_webhook_pending(delivery_id,task_id,coalesce_key,due_at,state,task_json,request_json,delivery_ids_json) VALUES('old-delivery','webhook','old-delivery',0,'pending',?1,'{}','[]')",[saved["task"].to_string()]).expect("old accepted delivery");
        conn.execute(
        "UPDATE scheduled_tasks SET created_at='2099-01-01T00:00:00.000Z' WHERE task_id='webhook'",
        [],
    )
    .expect("replacement identity");
    }

    restarted
        .process_webhooks()
        .await
        .expect("reject stale delivery");
    assert_eq!(
        restarted.task("webhook").expect("load").expect("task")["runCount"],
        1
    );
}
