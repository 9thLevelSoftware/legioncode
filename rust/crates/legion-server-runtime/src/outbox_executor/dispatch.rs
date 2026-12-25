//! Provider effect settlement and queue advancement.

use super::{RuntimeOutboxExecutor, queue};
use crate::error::ServerRuntimeError;
use crate::outbox_state::utc_now_iso;
use crate::turn_events::{TurnEmitContext, commit_runtime_events};
use legion_contracts::ids::{
    ProviderDriverKind, ProviderSessionId, ProviderThreadId, RunId, ThreadId,
};
use legion_contracts::orchestration::RunStatus;
use legion_orchestrator::outbox::{OutboxEffect, OutboxEffectExecutor, OutboxEffectRequest};
use legion_providers::drivers::normalize_driver_slug;
use std::future::Future;
use std::pin::Pin;

impl RuntimeOutboxExecutor {
    fn record_turn_failure_if_active(
        &self,
        thread_id: &ThreadId,
        run_id: &RunId,
        err: &ServerRuntimeError,
        now_iso: &str,
    ) -> bool {
        let Ok(ctx) = self.load_thread_context_only(thread_id) else {
            return false;
        };
        let Ok(run) = ctx.find_run(run_id).cloned() else {
            return false;
        };
        if !matches!(
            run.status,
            RunStatus::Preparing | RunStatus::Queued | RunStatus::Starting | RunStatus::Running
        ) {
            return true;
        }
        let attempt = ctx.find_attempt(&run);
        let slug = normalize_driver_slug(run.provider_instance_id.as_str());
        let Ok(driver) = ProviderDriverKind::new(slug) else {
            return false;
        };
        let Ok(session_id) = ProviderSessionId::new(format!("psess-{}", run.id.as_str())) else {
            return false;
        };
        let Ok(p_thread_id) = ctx.thread.active_provider_thread_id.clone().map_or_else(
            || ProviderThreadId::new(format!("pthread-{}", run.thread_id.as_str())),
            Ok,
        ) else {
            return false;
        };
        let Ok(mut emit_ctx) = TurnEmitContext::new(
            &run,
            driver,
            session_id,
            p_thread_id,
            run.started_at.clone().unwrap_or_else(|| now_iso.to_owned()),
            ctx.next_item_ordinal,
        ) else {
            return false;
        };
        let msg = err.to_string();
        let Ok(events) = emit_ctx.build_finish_events_with_error(
            &run,
            attempt.as_ref(),
            RunStatus::Failed,
            Some(&msg),
            now_iso,
        ) else {
            return false;
        };
        commit_runtime_events(
            self.orchestrator.sink(),
            thread_id,
            "runtime.turn.failed",
            now_iso,
            events,
            Vec::new(),
        )
        .is_ok()
    }
}

impl OutboxEffectExecutor for RuntimeOutboxExecutor {
    fn execute<'a>(
        &'a self,
        effect: OutboxEffect,
        will_retry: bool,
    ) -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let thread_id = effect.thread_id.clone();
            let effect_id = effect.id.clone();
            let turn_target = match &effect.request {
                OutboxEffectRequest::ProviderTurnStart { run_id }
                | OutboxEffectRequest::ProviderTurnRestart { run_id, .. } => {
                    Some((effect.thread_id.clone(), run_id.clone()))
                }
                _ => None,
            };
            let result = match Box::pin(self.handle_effect(effect)).await {
                Ok(()) => Ok(()),
                Err(err) => {
                    if let Some((ref thread_id, ref run_id)) = turn_target {
                        let permanent =
                            matches!(err, ServerRuntimeError::NotFound(_)) || !will_retry;
                        let now_iso = utc_now_iso();
                        let already_or_recorded = if permanent {
                            self.record_turn_failure_if_active(thread_id, run_id, &err, &now_iso)
                        } else {
                            self.load_thread_context_only(thread_id)
                                .ok()
                                .and_then(|c| c.find_run(run_id).ok().map(|r| r.status))
                                .is_some_and(|st| st == RunStatus::Failed)
                        };
                        if already_or_recorded {
                            return queue::advance(&self.orchestrator, thread_id, &effect_id)
                                .await
                                .map_err(|error| error.to_string());
                        }
                    }
                    Err(err.to_string())
                }
            };
            result?;
            queue::advance(&self.orchestrator, &thread_id, &effect_id)
                .await
                .map_err(|error| error.to_string())
        })
    }
}
