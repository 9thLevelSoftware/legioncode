use std::sync::{Arc, Condvar, Mutex};
struct State {
    remaining: usize,
    closed: bool,
}
pub(super) struct Budget {
    ceiling: usize,
    state: Mutex<State>,
    changed: Condvar,
}
pub(super) struct Credit {
    budget: Arc<Budget>,
    bytes: usize,
}
impl Budget {
    pub fn new(bytes: usize) -> Arc<Self> {
        Arc::new(Self {
            ceiling: bytes,
            state: Mutex::new(State {
                remaining: bytes,
                closed: false,
            }),
            changed: Condvar::new(),
        })
    }
    pub fn acquire(self: &Arc<Self>, bytes: usize) -> Result<Credit, AcquireError> {
        if bytes > self.ceiling {
            return Err(AcquireError::AllocationTooLarge);
        }
        let mut state = self.state.lock().map_err(|_| AcquireError::Unavailable)?;
        while !state.closed && state.remaining < bytes {
            state = self
                .changed
                .wait(state)
                .map_err(|_| AcquireError::Unavailable)?;
        }
        if state.closed {
            return Err(AcquireError::Closed);
        }
        state.remaining -= bytes;
        Ok(Credit {
            budget: Arc::clone(self),
            bytes,
        })
    }
    pub fn close(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.closed = true;
            self.changed.notify_all();
        }
    }
    #[cfg(test)]
    pub fn remaining(&self) -> usize {
        self.state.lock().expect("budget").remaining
    }
}
impl Drop for Credit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.budget.state.lock() {
            state.remaining += self.bytes;
            self.budget.changed.notify_one();
        }
    }
}

#[derive(Debug)]
pub(super) enum AcquireError {
    Closed,
    AllocationTooLarge,
    Unavailable,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn impossible_allocation_fails_without_entering_backpressure_wait() {
        assert!(matches!(
            Budget::new(4).acquire(5),
            Err(AcquireError::AllocationTooLarge)
        ));
    }
}
