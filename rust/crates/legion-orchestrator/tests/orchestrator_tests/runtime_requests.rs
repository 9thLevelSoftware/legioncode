use legion_contracts::ids::{CommandId, EventId, NodeId, RuntimeRequestId, ThreadId};
use legion_contracts::orchestration::{
    DomainEvent, DomainEventPayload, OrchestrationCommand, ProviderApprovalDecision,
    RuntimeRequest, RuntimeRequestRespondCommand,
};
use legion_orchestrator::sink::CommitCommandInput;
use serde_json::json;

use super::helpers::{TestResult, create_thread_cmd, new_test_orchestrator};

#[tokio::test]
async fn approval_response_is_durable_idempotent_and_bound_to_its_thread() -> TestResult {
    let orch = new_test_orchestrator()?;
    orch.dispatch_now(&create_thread_cmd("create", "one", "project", "First")?)
        .await?;
    orch.dispatch_now(&create_thread_cmd("other", "two", "project", "Second")?)
        .await?;
    let now = "2026-11-20T00:00:00.000Z";
    let request_id = RuntimeRequestId::new("request-one")?;
    let request = RuntimeRequest {
        id: request_id.clone(),
        node_id: NodeId::new("node-one")?,
        provider_turn_id: None,
        native_request_ref: None,
        kind: "command".to_owned(),
        status: "pending".to_owned(),
        response_capability: json!({"type":"live","providerSessionId":"session-one"}),
        created_at: now.to_owned(),
        resolved_at: None,
        decision: None,
        feedback: None,
        answers: None,
    };
    orch.sink().commit_command(&CommitCommandInput {
        command_id: CommandId::new("pending")?,
        command_type: "runtime.pending".to_owned(),
        thread_id: ThreadId::new("one")?,
        actor_kind: "provider".to_owned(),
        causation_event_id: None,
        correlation_id: None,
        now_iso: now.to_owned(),
        outbox_effects: Vec::new(),
        events: vec![DomainEvent {
            id: EventId::new("event-pending")?,
            thread_id: ThreadId::new("one")?,
            run_id: None,
            node_id: Some(NodeId::new("node-one")?),
            driver: None,
            provider_instance_id: None,
            raw_event_id: None,
            occurred_at: now.to_owned(),
            payload: DomainEventPayload::RuntimeRequestUpdated(request),
        }],
    })?;
    let response =
        |command: &str, thread: &str| -> Result<OrchestrationCommand, Box<dyn std::error::Error>> {
            Ok(OrchestrationCommand::RuntimeRequestRespond(
                RuntimeRequestRespondCommand {
                    command_id: CommandId::new(command)?,
                    thread_id: ThreadId::new(thread)?,
                    request_id: request_id.clone(),
                    decision: Some(ProviderApprovalDecision::Accept),
                    feedback: Some("Proceed".to_owned()),
                    answers: None,
                    attachments_by_question_id: None,
                },
            ))
        };
    assert!(
        orch.dispatch_now(&response("wrong-thread", "two")?)
            .await
            .is_err()
    );
    let cmd = response("approve", "one")?;
    let result = orch.dispatch_now(&cmd).await?;
    let resolved = result
        .outcome
        .events
        .iter()
        .find_map(|event| match &event.event.payload {
            DomainEventPayload::RuntimeRequestUpdated(request) => Some(request),
            _ => None,
        })
        .ok_or("missing resolved request")?;
    assert_eq!(resolved.status, "resolved");
    assert_eq!(resolved.decision, Some(ProviderApprovalDecision::Accept));
    assert_eq!(resolved.feedback.as_deref(), Some("Proceed"));
    assert!(resolved.resolved_at.is_some());
    assert!(orch.dispatch_now(&cmd).await?.outcome.replayed);
    assert!(
        orch.dispatch_now(&response("duplicate", "one")?)
            .await
            .is_err()
    );
    Ok(())
}
