use legion_contracts::ids::{ProviderDriverKind, ProviderSessionId, ProviderThreadId};
use legion_contracts::orchestration::{DomainEventPayload, Run, RunStatus};
use legion_providers::non_acp::NonAcpTurnUpdate;
use legion_server_runtime::TurnEmitContext;
use legion_server_runtime::non_acp_turn_sink::{NonAcpStreamSummary, apply_non_acp_update};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[tokio::test(start_paused = true)]
async fn streamed_output_keeps_final_text_with_bounded_snapshot_bytes() -> TestResult {
    let run: Run = serde_json::from_value(json!({
        "id":"run-budget", "threadId":"thread-budget", "ordinal":1,
        "providerInstanceId":"codex", "modelSelection":{"instanceId":"codex","model":"fixture"},
        "providerThreadId":null,"userMessageId":"user-budget","rootNodeId":"node-budget",
        "activeAttemptId":null,"status":"running","requestedAt":"2026-12-12T00:00:00.000Z"
    }))?;
    let now = "2026-12-12T00:00:00.000Z";
    let text = "x".repeat(32_000);
    for count in [10, 100, 1_000] {
        let mut ctx = TurnEmitContext::new(
            &run,
            ProviderDriverKind::new("codex")?,
            ProviderSessionId::new("session-budget")?,
            ProviderThreadId::new("native-budget")?,
            now.to_owned(),
            1,
        )?;
        let mut summary = NonAcpStreamSummary::default();
        let mut bytes = 0;
        for chunk in text.as_bytes().chunks(text.len() / count) {
            let events = apply_non_acp_update(
                &mut ctx,
                &mut summary,
                NonAcpTurnUpdate::AssistantTextDelta {
                    text: std::str::from_utf8(chunk)?.to_owned(),
                },
                now,
                "fixture",
            )?;
            bytes += serde_json::to_vec(&events)?.len();
        }
        let finish = ctx.build_finish_events(&run, None, RunStatus::Completed, now)?;
        bytes += serde_json::to_vec(&finish)?.len();
        eprintln!(
            "{count} chunks produced {bytes} serialized bytes for {} output bytes",
            text.len()
        );
        assert!(finish.iter().any(|event| matches!(&event.payload, DomainEventPayload::MessageUpdated(message) if message.text == text && !message.streaming)));
        assert!(
            bytes < text.len() * 32,
            "{count} chunks persisted {bytes} bytes for {} output bytes",
            text.len()
        );
    }
    Ok(())
}
