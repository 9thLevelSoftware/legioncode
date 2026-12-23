//! VCS/git/review, scheduledTasks, mcpApps, agentSessions, preview, device, peerLinks,
//! secrets, guestShare, and operational server.* parity tests.

use serde_json::json;

use super::dispatch;
use super::tests_core::{assert_err_tag, assert_ok, build_test_state, init_git_repo};

#[tokio::test]
async fn vcs_git_and_review_operations_work_against_real_repo() {
    let (tmp, state) = build_test_state();
    let repo_dir = tmp.path().join("vcs-repo");
    std::fs::create_dir_all(&repo_dir).expect("mkdir");
    init_git_repo(&repo_dir);
    let repo_str = repo_dir.to_string_lossy().into_owned();

    let status = assert_ok(
        dispatch(&state, "vcs.refreshStatus", json!({ "cwd": repo_str })).await,
        "vcs.refreshStatus",
    );
    assert_eq!(status["isRepo"], true);

    let refs = assert_ok(
        dispatch(&state, "vcs.listRefs", json!({ "cwd": repo_str })).await,
        "vcs.listRefs",
    );
    assert_ne!(refs["branches"].as_array().map(Vec::len), Some(0));

    let wt = assert_ok(
        dispatch(
            &state,
            "vcs.createWorktree",
            json!({ "cwd": repo_str, "branch": "feature-test" }),
        )
        .await,
        "vcs.createWorktree",
    );
    let wt_path = wt["worktree"]["path"].as_str().expect("wt path").to_owned();
    assert!(
        wt["worktree"]["refName"]
            .as_str()
            .expect("refName")
            .starts_with("legion/")
    );
    let refs = assert_ok(
        dispatch(&state, "vcs.listRefs", json!({ "cwd": repo_str })).await,
        "vcs.listRefs",
    );
    let listed = refs["refs"]
        .as_array()
        .expect("refs")
        .iter()
        .find(|entry| entry["name"] == wt["worktree"]["refName"])
        .and_then(|entry| entry["worktreePath"].as_str())
        .expect("the worktree's branch names its folder");
    assert_eq!(
        std::fs::canonicalize(listed).expect("listed worktree"),
        std::fs::canonicalize(&wt_path).expect("created worktree")
    );

    let _ = assert_ok(
        dispatch(
            &state,
            "vcs.removeWorktree",
            json!({ "cwd": repo_str, "path": wt_path, "force": true }),
        )
        .await,
        "vcs.removeWorktree",
    );

    let commits = assert_ok(
        dispatch(
            &state,
            "review.getBranchCommits",
            json!({ "cwd": repo_str }),
        )
        .await,
        "review.getBranchCommits",
    );
    assert_eq!(commits["commits"].as_array().expect("commits").len(), 1);

    std::fs::write(repo_dir.join("README.md"), "# Updated\n").expect("modify readme");
    let preview = assert_ok(
        dispatch(&state, "review.getDiffPreview", json!({ "cwd": repo_str })).await,
        "review.getDiffPreview",
    );
    assert_ne!(preview["sources"].as_array().map(Vec::len), Some(0));

    let contents = assert_ok(
        dispatch(
            &state,
            "review.getDiffFileContents",
            json!({ "cwd": repo_str, "path": "README.md" }),
        )
        .await,
        "review.getDiffFileContents",
    );
    assert!(contents["oldContents"].is_string());
    assert_eq!(contents["newContents"], "# Updated\n");
}

#[tokio::test]
async fn scheduled_tasks_mcp_sessions_preview_and_misc_rpcs_work() {
    let (tmp, state) = build_test_state();
    let repo_dir = tmp.path().join("sched-repo");
    std::fs::create_dir_all(&repo_dir).expect("mkdir");
    init_git_repo(&repo_dir);
    let repo_str = repo_dir.to_string_lossy().into_owned();

    let _ = assert_ok(
        dispatch(
            &state,
            "projects.mutate",
            json!({ "type": "create", "projectId": "proj-s", "workspaceRoot": repo_str }),
        )
        .await,
        "create project",
    );

    let upserted = assert_ok(
        dispatch(
            &state,
            "scheduledTasks.upsert",
            json!({
                "taskId": "task-1",
                "title": "Hourly Check",
                "prompt": "Check build status",
                "projectId": "proj-s",
                "schedule": { "type": "interval", "everyMs": 3_600_000 },
                "modelSelection": { "instanceId": "dev-replay", "model": "dev-replay" }
            }),
        )
        .await,
        "scheduledTasks.upsert",
    );
    assert_eq!(upserted["task"]["id"], "task-1");

    let rotated = assert_ok(
        dispatch(
            &state,
            "scheduledTasks.rotateWebhookToken",
            json!({ "taskId": "task-1" }),
        )
        .await,
        "rotateWebhookToken",
    );
    assert_eq!(rotated["task"]["id"], "task-1");

    let disabled = assert_ok(
        dispatch(
            &state,
            "scheduledTasks.setEnabled",
            json!({ "taskId": "task-1", "enabled": false }),
        )
        .await,
        "setEnabled",
    );
    assert_eq!(disabled["task"]["enabled"], false);

    let ran = assert_ok(
        dispatch(
            &state,
            "scheduledTasks.runNow",
            json!({ "taskId": "task-1" }),
        )
        .await,
        "runNow",
    );
    assert_eq!(ran["task"]["id"], "task-1");
    assert_eq!(ran["task"]["runCount"], 1);
    {
        let conn = state.orchestrator.sink().db().lock().expect("db");
        let task_id: String = conn.query_row(
            "SELECT json_extract(payload_json,'$.scheduledTaskId') FROM orchestration_v2_projection_messages WHERE role='user' ORDER BY rowid DESC LIMIT 1",
            [], |r|r.get(0),
        ).expect("linked scheduled message");
        assert_eq!(task_id, "task-1");
    }
    check_task_binding(&state).await;
    check_task_cleanup(&state).await;
    let _ = assert_ok(
        dispatch(
            &state,
            "mcpApps.updateModelContext",
            json!({
                "threadId": "thread-1",
                "itemId": "item-1",
                "server": "local",
                "tool": "view",
                "text": "context"
            }),
        )
        .await,
        "mcpApps.updateModelContext",
    );
}

#[path = "tests_server_ops.rs"]
mod tests_server_ops;

async fn check_task_binding(state: &std::sync::Arc<super::AppState>) {
    let binding = json!({
        "taskId":"bound-task","commandId":"save-bound","title":"Bound", "prompt":"Inspect", "projectId":"proj-s",
        "schedule":{"type":"interval","everyMs":3_600_000},"threadMode":"continue",
        "runtimeMode":"auto-accept-edits","interactionMode":"plan",
        "modelSelection":{"instanceId":"dev-replay","model":"dev-replay"},"workspaceStrategy":{"type":"root","branch":null}
    });
    let saved = assert_ok(
        dispatch(state, "scheduledTasks.upsert", binding.clone()).await,
        "bound task",
    );
    assert_eq!(
        assert_ok(
            dispatch(state, "scheduledTasks.upsert", binding.clone()).await,
            "idempotent edit"
        ),
        saved
    );
    let started = assert_ok(
        dispatch(
            state,
            "scheduledTasks.runNow",
            json!({"taskId":"bound-task"}),
        )
        .await,
        "first bound run",
    );
    let bound = started["task"]["threadId"]
        .as_str()
        .expect("bound thread")
        .to_owned();
    let mut edit = binding.clone();
    edit["commandId"] = json!("save-bound-again");
    edit["requireExisting"] = json!(true);
    edit.as_object_mut().expect("object").remove("threadMode");
    let edited = assert_ok(
        dispatch(state, "scheduledTasks.upsert", edit.clone()).await,
        "retain concurrently bound thread",
    );
    assert_eq!(edited["task"]["threadId"], bound);
    let continued = assert_ok(
        dispatch(
            state,
            "scheduledTasks.runNow",
            json!({"taskId":"bound-task"}),
        )
        .await,
        "continue bound run",
    );
    assert_eq!(continued["task"]["threadId"], bound);
    assert_eq!(continued["task"]["runCount"], 2);
    {
        let conn = state.orchestrator.sink().db().lock().expect("db");
        let modes:(String,String)=conn.query_row("SELECT runtime_mode,interaction_mode FROM orchestration_v2_projection_threads WHERE thread_id=?1",[&bound],|r|Ok((r.get(0)?,r.get(1)?))).expect("thread settings");
        assert_eq!(modes, ("auto-accept-edits".to_owned(), "plan".to_owned()));
    }
    assert_ok(
        dispatch(
            state,
            "scheduledTasks.delete",
            json!({"taskId":"bound-task"}),
        )
        .await,
        "delete bound",
    );
    edit["commandId"] = json!("save-after-delete");
    assert_err_tag(
        dispatch(state, "scheduledTasks.upsert", edit).await,
        "ScheduledTaskError",
        "reject resurrecting deleted task",
    );
    let mut invalid = binding;
    invalid["taskId"] = json!("invalid-project");
    invalid["commandId"] = json!("save-invalid-project");
    invalid["projectId"] = json!("missing-project");
    assert_ok(
        dispatch(state, "scheduledTasks.upsert", invalid).await,
        "save unavailable project",
    );
    assert_err_tag(
        dispatch(
            state,
            "scheduledTasks.runNow",
            json!({"taskId":"invalid-project"}),
        )
        .await,
        "ScheduledTaskError",
        "propagate launch failure",
    );
    let failed = super::tasks_sessions_mcp::task_service(state)
        .task("invalid-project")
        .expect("load task")
        .expect("task");
    assert_eq!(failed["runCount"], 0);
    assert_eq!(failed["lastRunStatus"], "failed");
}

async fn check_task_cleanup(state: &std::sync::Arc<super::AppState>) {
    let deliveries = assert_ok(
        dispatch(
            state,
            "scheduledTasks.listWebhookDeliveries",
            json!({ "taskId": "task-1" }),
        )
        .await,
        "listWebhookDeliveries",
    );
    assert!(deliveries["deliveries"].is_array());

    let deleted = assert_ok(
        dispatch(
            state,
            "scheduledTasks.delete",
            json!({ "taskId": "task-1" }),
        )
        .await,
        "scheduledTasks.delete",
    );
    assert_eq!(deleted["id"], "task-1");
}
