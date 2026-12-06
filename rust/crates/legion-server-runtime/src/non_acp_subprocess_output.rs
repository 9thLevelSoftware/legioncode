use std::{
    io::{self, BufReader, PipeReader},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};
#[path = "non_acp_subprocess_output_budget.rs"]
mod budget;
use budget::{AcquireError, Budget, Credit};
pub(crate) const MAX_FRAME_BYTES: usize = legion_protocol::provider_env::MAX_NDJSON_LINE_BYTES;
const MAX_QUEUED_BYTES: usize = MAX_FRAME_BYTES;
const MAX_QUEUED_EVENTS: usize = 64;
#[derive(Debug)]
pub(crate) enum LineIoEvent {
    Line(String),
    Eof,
    Error(String),
}
struct Queued {
    event: LineIoEvent,
    _credit: Option<Credit>,
}
#[derive(Default)]
struct CaptureState {
    stopping: bool,
    failure: Option<String>,
}
pub(crate) struct LineReceiver {
    receiver: mpsc::Receiver<Queued>,
    budget: Arc<Budget>,
    failure: Arc<Mutex<CaptureState>>,
    done: Option<oneshot::Receiver<()>>,
    failure_delivered: bool,
}
impl LineReceiver {
    pub async fn recv(&mut self) -> Option<LineIoEvent> {
        if self.failure_delivered {
            return None;
        }
        if let Some(error) = self.failure() {
            self.failure_delivered = true;
            return Some(LineIoEvent::Error(error));
        }
        let next = self.receiver.recv().await;
        if let Some(error) = self.failure() {
            self.failure_delivered = true;
            return Some(LineIoEvent::Error(error));
        }
        next.map(|queued| queued.event)
    }
    fn failure(&self) -> Option<String> {
        self.failure.lock().map_or_else(
            |_| Some("Provider output monitor unavailable".into()),
            |state| state.failure.clone(),
        )
    }
    pub fn close(&mut self) {
        if let Ok(mut state) = self.failure.lock() {
            state.stopping = true;
        }
        self.receiver.close();
        self.budget.close();
        while self.receiver.try_recv().is_ok() {}
    }
    pub async fn finish(&mut self) -> Result<(), String> {
        self.close();
        if let Some(done) = self.done.take() {
            tokio::time::timeout(Duration::from_secs(5), done)
                .await
                .map_err(|_| {
                    "Provider output reader did not settle after owned process cleanup".to_owned()
                })?
                .map_err(|_| {
                    "Provider output reader terminated without a completion observation".to_owned()
                })?;
        }
        self.failure().map_or(Ok(()), Err)
    }
}
impl Drop for LineReceiver {
    fn drop(&mut self) {
        self.close();
    }
}
pub(crate) fn spawn_line_reader(stdout: PipeReader) -> LineReceiver {
    spawn_with_limits(stdout, MAX_FRAME_BYTES, MAX_QUEUED_BYTES, MAX_QUEUED_EVENTS)
}
pub(super) fn spawn_with_limits(
    stdout: PipeReader,
    frame_limit: usize,
    byte_limit: usize,
    events: usize,
) -> LineReceiver {
    assert!(frame_limit > 0 && byte_limit >= frame_limit && events > 0);
    let (sender, receiver) = mpsc::channel(events);
    let budget = Budget::new(byte_limit);
    let failure = Arc::new(Mutex::new(CaptureState::default()));
    let (completed, done) = oneshot::channel();
    let thread_budget = Arc::clone(&budget);
    let thread_failure = Arc::clone(&failure);
    std::thread::spawn(move || {
        collect(
            stdout,
            frame_limit,
            &sender,
            &thread_budget,
            &thread_failure,
        );
        let _ = completed.send(());
    });
    LineReceiver {
        receiver,
        budget,
        failure,
        done: Some(done),
        failure_delivered: false,
    }
}
fn collect(
    stdout: PipeReader,
    frame_limit: usize,
    sender: &mpsc::Sender<Queued>,
    budget: &Arc<Budget>,
    failure: &Mutex<CaptureState>,
) {
    let mut reader = BufReader::with_capacity(8192, stdout);
    loop {
        let event = match read_frame(&mut reader, frame_limit) {
            Ok(Some(line)) => LineIoEvent::Line(line),
            Ok(None) => LineIoEvent::Eof,
            Err(error) => {
                record_failure(sender, failure, error.to_string());
                return;
            }
        };
        let terminal = matches!(event, LineIoEvent::Eof);
        let credit = if let LineIoEvent::Line(line) = &event {
            match budget.acquire(line.capacity()) {
                Ok(credit) => Some(credit),
                Err(AcquireError::Closed) => return,
                Err(error) => {
                    record_failure(
                        sender,
                        failure,
                        format!(
                            "Provider output queued allocation unavailable ({error:?}); no partial frame was accepted"
                        ),
                    );
                    return;
                }
            }
        } else {
            None
        };
        if sender
            .blocking_send(Queued {
                event,
                _credit: credit,
            })
            .is_err()
            || terminal
        {
            return;
        }
    }
}
fn record_failure(sender: &mpsc::Sender<Queued>, failure: &Mutex<CaptureState>, message: String) {
    if let Ok(mut state) = failure.lock() {
        if state.stopping {
            return;
        }
        state.failure.get_or_insert_with(|| message.clone());
    }
    let _ = sender.blocking_send(Queued {
        event: LineIoEvent::Error(message),
        _credit: None,
    });
}

fn read_frame(reader: &mut impl io::BufRead, limit: usize) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let newline = available.iter().position(|byte| *byte == b'\n');
        let end = newline.unwrap_or(available.len());
        if bytes.len().saturating_add(end) > limit {
            return Err(io::Error::other(format!(
                "Provider protocol frame exceeded the {limit}-byte output limit; no partial frame was accepted"
            )));
        }
        let needed = bytes.len() + end;
        if needed > bytes.capacity() {
            let capacity = bytes
                .capacity()
                .max(128)
                .saturating_mul(2)
                .max(needed)
                .min(limit);
            bytes.reserve_exact(capacity - bytes.len());
        }
        bytes.extend_from_slice(&available[..end]);
        reader.consume(end + usize::from(newline.is_some()));
        if newline.is_some() {
            break;
        }
    }
    let mut line = String::from_utf8(bytes).map_err(|_| {
        io::Error::other("Provider output frame is not valid UTF-8; no partial frame was accepted")
    })?;
    line.truncate(line.trim_end_matches(['\r', '\n']).len());
    Ok(Some(line))
}

#[cfg(test)]
#[path = "non_acp_subprocess_output_queue_tests.rs"]
mod tests;
