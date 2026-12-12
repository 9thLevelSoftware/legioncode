use super::NonAcpStreamSummary;
use crate::error::ServerRuntimeError;
use crate::turn_events::TurnEmitContext;
use legion_contracts::orchestration::{DomainEvent, DomainEventPayload};
use serde_json::json;

pub(super) fn report(
    ctx: &mut TurnEmitContext,
    summary: &mut NonAcpStreamSummary,
    input_tokens: u64,
    output_tokens: u64,
    now_iso: &str,
) -> Result<DomainEvent, ServerRuntimeError> {
    summary.usage = Some((input_tokens, output_tokens));
    ctx.turn_token_usage = Some(json!({
        "usageScope": "main_agent",
        "hasSubagents": false,
        "usageStatus": "complete",
        "inputTokens": input_tokens,
        "outputTokens": output_tokens,
    }));
    let turn = ctx.build_provider_turn(
        "running",
        summary.run_ordinal.max(1),
        Some(&ctx.started_at),
        None,
    );
    ctx.wrap_event(now_iso, DomainEventPayload::ProviderTurnUpdated(turn))
}
