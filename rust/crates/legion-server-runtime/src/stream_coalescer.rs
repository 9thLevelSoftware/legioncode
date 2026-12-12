use legion_contracts::orchestration::DomainEvent;
use legion_orchestrator::sink::EventSink;
use tokio::time::Instant;

use crate::error::ServerRuntimeError;
use crate::turn_events::{TurnEmitContext, commit_runtime_events};

const FLUSH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);
const MIN_FLUSH_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone, Default)]
pub(crate) struct StreamBuffer {
    assistant_written: usize,
    reasoning_written: usize,
    deadline: Option<Instant>,
}

impl TurnEmitContext {
    pub(crate) fn stream_deadline(&self) -> Option<Instant> {
        self.stream_buffer.deadline
    }

    pub(crate) fn collect_stream_events(
        &mut self,
        now_iso: &str,
        force: bool,
    ) -> Result<Vec<DomainEvent>, ServerRuntimeError> {
        let assistant_changed = self.assistant_text.len() != self.stream_buffer.assistant_written;
        let reasoning_changed = self.reasoning_text.len() != self.stream_buffer.reasoning_written;
        if !assistant_changed && !reasoning_changed {
            return Ok(Vec::new());
        }
        let written = self
            .stream_buffer
            .assistant_written
            .saturating_add(self.stream_buffer.reasoning_written);
        let current = self
            .assistant_text
            .len()
            .saturating_add(self.reasoning_text.len());
        let threshold = MIN_FLUSH_BYTES.max(written / 4);
        if !force
            && written != 0
            && current.saturating_sub(written) < threshold
            && self
                .stream_buffer
                .deadline
                .is_none_or(|at| at > Instant::now())
        {
            self.stream_buffer
                .deadline
                .get_or_insert_with(|| Instant::now() + FLUSH_INTERVAL);
            return Ok(Vec::new());
        }
        let mut events = Vec::new();
        if assistant_changed {
            events.extend(self.build_assistant_message_events(true, now_iso)?);
        }
        if reasoning_changed {
            events.push(self.build_reasoning_event(true, now_iso)?);
        }
        self.stream_buffer.assistant_written = self.assistant_text.len();
        self.stream_buffer.reasoning_written = self.reasoning_text.len();
        self.stream_buffer.deadline = None;
        Ok(events)
    }
}

pub(crate) async fn wait(deadline: Option<Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

pub(crate) fn flush(
    sink: &EventSink,
    context: &mut TurnEmitContext,
) -> Result<(), ServerRuntimeError> {
    let now = crate::outbox_state::utc_now_iso();
    let events = context.collect_stream_events(&now, true)?;
    if !events.is_empty() {
        commit_runtime_events(
            sink,
            &context.thread_id,
            "runtime.provider.stream",
            &now,
            events,
            Vec::new(),
        )?;
    }
    Ok(())
}
