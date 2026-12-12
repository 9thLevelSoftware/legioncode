use super::{Arc, Fx, Method, Orchestrator, Res, StatusCode, json};

pub(super) async fn verify_scheduled_webhooks(fx: &Fx) -> Res {
    let unavailable = fx
        .client
        .post(format!("{}/api/hooks/hook-99/tok-99", fx.base))
        .send()
        .await?;
    assert_eq!(unavailable.status(), StatusCode::SERVICE_UNAVAILABLE);
    let scheduler = legion_server_runtime::scheduled_tasks::ScheduledTaskService::new(
        Arc::new(Orchestrator::new(Arc::clone(fx.state.db()))),
        fx.tmp.path().join("worktrees"),
        None,
    );
    scheduler.upsert(json!({"taskId":"hook-99","title":"Hook","prompt":"Review event","projectId":"fixture","schedule":{"type":"webhook","signature":null},"modelSelection":{"instanceId":"devReplay","model":"showcase"}}))?;
    fx.state.db().lock().map_err(|_| "db")?.execute(
        "UPDATE scheduled_tasks SET webhook_token='tok-99' WHERE task_id='hook-99'",
        [],
    )?;
    fx.state
        .scheduled_tasks
        .set(Arc::new(scheduler))
        .map_err(|_| "scheduler already set")?;
    for m in [Method::GET, Method::POST, Method::PUT, Method::PATCH] {
        let wh = fx
            .client
            .request(m, format!("{}/api/hooks/hook-99/tok-99", fx.base))
            .body("{\"ok\":true}")
            .send()
            .await?;
        assert_eq!(wh.status(), StatusCode::ACCEPTED);
        assert!(
            wh.json::<serde_json::Value>().await?["deliveryId"]
                .as_str()
                .is_some()
        );
    }

    let pending:i64 = fx.state.db().lock().map_err(|_| "db")?.query_row(
        "SELECT count(*) FROM scheduled_task_webhook_pending WHERE task_id='hook-99' AND state='pending'",[],|row|row.get(0))?;
    assert_eq!(pending, 4);
    Ok(())
}
