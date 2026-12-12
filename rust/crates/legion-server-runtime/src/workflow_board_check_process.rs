use std::future::Future;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub(crate) const MAX_CHECK_DRAIN_DURATION: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckSpawnObservation {
    NotAttempted,
    NeverSpawned,
    SpawnAttemptFailed,
    Spawned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckOwnershipObservation {
    NotAttached,
    #[cfg_attr(
        not(windows),
        allow(
            dead_code,
            reason = "Observation vocabulary includes the other native platform boundary."
        )
    )]
    WindowsJob,
    #[cfg_attr(
        not(unix),
        allow(
            dead_code,
            reason = "Observation vocabulary includes the other native platform boundary."
        )
    )]
    UnixProcessGroup,
    AttachmentFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckBoundaryObservation {
    NotObserved,
    Empty,
    Occupied,
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckLifecyclePhase {
    Setup,
    Spawn,
    Attach,
    Signal,
    Reap,
    Boundary,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CheckLifecycleFailure {
    pub(crate) phase: CheckLifecyclePhase,
    pub(crate) kind: io::ErrorKind,
    pub(crate) os_code: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent observed lifecycle facts must not imply one another."
)]
pub(crate) struct CheckLifecycleEvidence {
    pub(crate) spawn: CheckSpawnObservation,
    pub(crate) direct_pid: Option<u32>,
    pub(crate) ownership: CheckOwnershipObservation,
    pub(crate) cleanup_requested: bool,
    pub(crate) signal_accepted: bool,
    pub(crate) direct_reaped: bool,
    pub(crate) exit_code: Option<i32>,
    pub(crate) exit_success: Option<bool>,
    pub(crate) boundary: CheckBoundaryObservation,
    pub(crate) dropped_before_proof: bool,
    pub(crate) last_failure: Option<CheckLifecycleFailure>,
}

impl CheckLifecycleEvidence {
    pub(crate) fn completion_proven(&self) -> bool {
        self.spawn == CheckSpawnObservation::NeverSpawned
            || (self.spawn == CheckSpawnObservation::Spawned
                && matches!(
                    self.ownership,
                    CheckOwnershipObservation::WindowsJob
                        | CheckOwnershipObservation::UnixProcessGroup
                )
                && self.direct_reaped
                && self.boundary == CheckBoundaryObservation::Empty)
    }
}

#[derive(Clone)]
pub(crate) struct CheckLifecycle(Arc<Mutex<CheckLifecycleEvidence>>);

impl CheckLifecycle {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(CheckLifecycleEvidence {
            spawn: CheckSpawnObservation::NotAttempted,
            direct_pid: None,
            ownership: CheckOwnershipObservation::NotAttached,
            cleanup_requested: false,
            signal_accepted: false,
            direct_reaped: false,
            exit_code: None,
            exit_success: None,
            boundary: CheckBoundaryObservation::NotObserved,
            dropped_before_proof: false,
            last_failure: None,
        })))
    }

    pub(crate) fn snapshot(&self) -> io::Result<CheckLifecycleEvidence> {
        self.0
            .lock()
            .map(|state| state.clone())
            .map_err(|_| io::Error::other("Check lifecycle observation lock poisoned"))
    }

    fn update(&self, change: impl FnOnce(&mut CheckLifecycleEvidence)) -> io::Result<()> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| io::Error::other("Check lifecycle observation lock poisoned"))?;
        change(&mut state);
        Ok(())
    }

    fn failure(&self, phase: CheckLifecyclePhase, error: &io::Error) -> io::Result<()> {
        self.update(|state| {
            state.last_failure = Some(CheckLifecycleFailure {
                phase,
                kind: error.kind(),
                os_code: error.raw_os_error(),
            });
        })
    }
}

pub(crate) struct OwnedCheckJob {
    lifecycle: CheckLifecycle,
    #[cfg(windows)]
    job: legion_process_ffi::win32_job::JobHandle,
    #[cfg(unix)]
    group_leader: Mutex<Option<legion_process_ffi::unix_process_group::OwnedProcessGroup>>,
    #[cfg(unix)]
    group_probe: Mutex<Option<legion_process_ffi::unix_process_group::ProcessGroupProbe>>,
}

pub(crate) struct OwnedCheckProcess {
    job: OwnedCheckJob,
    child: tokio::process::Child,
}

impl OwnedCheckProcess {
    pub(crate) fn spawn(command: &mut tokio::process::Command) -> io::Result<Self> {
        Self::spawn_observed(command, &CheckLifecycle::new())
    }

    pub(crate) fn spawn_observed(
        command: &mut tokio::process::Command,
        lifecycle: &CheckLifecycle,
    ) -> io::Result<Self> {
        if command.as_std().get_program().is_empty() {
            let error = io::Error::new(
                io::ErrorKind::InvalidInput,
                "planned Check program is empty",
            );
            lifecycle.update(|state| state.spawn = CheckSpawnObservation::NeverSpawned)?;
            lifecycle.failure(CheckLifecyclePhase::Setup, &error)?;
            return Err(error);
        }
        let job = OwnedCheckJob::new_observed(lifecycle.clone()).inspect_err(|error| {
            let _ = lifecycle.update(|state| state.spawn = CheckSpawnObservation::NeverSpawned);
            let _ = lifecycle.failure(CheckLifecyclePhase::Setup, error);
        })?;
        #[cfg(unix)]
        let prepared = legion_process_ffi::unix_process_group::PreparedProcessGroup::configure(
            command.as_std_mut(),
        );
        let child = command.spawn().inspect_err(|error| {
            let _ =
                lifecycle.update(|state| state.spawn = CheckSpawnObservation::SpawnAttemptFailed);
            let _ = lifecycle.failure(CheckLifecyclePhase::Spawn, error);
        })?;
        let recorded = lifecycle.update(|state| {
            state.spawn = CheckSpawnObservation::Spawned;
            state.direct_pid = child.id();
        });
        let process = Self { job, child };
        #[cfg(unix)]
        let attached = process.job.attach_group(&process.child, prepared);
        #[cfg(not(unix))]
        let attached = process.job.attach(&process.child);
        if let Err(error) = attached {
            lifecycle
                .update(|state| state.ownership = CheckOwnershipObservation::AttachmentFailed)?;
            lifecycle.failure(CheckLifecyclePhase::Attach, &error)?;
            return Err(error);
        }
        recorded?;
        Ok(process)
    }

    pub(crate) fn parts(&mut self) -> (&OwnedCheckJob, &mut tokio::process::Child) {
        (&self.job, &mut self.child)
    }

    pub(crate) async fn finish_cleanup(&mut self) -> io::Result<CheckLifecycleEvidence> {
        self.job.terminate()?;
        if let Ok(result) =
            tokio::time::timeout(MAX_CHECK_DRAIN_DURATION, self.job.wait(&mut self.child)).await
        {
            result?;
        } else {
            let error = io::Error::new(
                io::ErrorKind::TimedOut,
                "owned Check direct-child reaping was not observed within cleanup budget",
            );
            self.job
                .lifecycle
                .failure(CheckLifecyclePhase::Reap, &error)?;
            return Err(error);
        }
        self.job.observe_boundary()?;
        self.job.lifecycle.snapshot()
    }
}

impl Drop for OwnedCheckProcess {
    fn drop(&mut self) {
        let _ = self.job.lifecycle.update(|state| {
            if !state.completion_proven() {
                state.dropped_before_proof = true;
            }
        });
        // The child remains owned and unreaped until group cleanup, including cancelled futures.
        let _ = self.job.terminate();
    }
}

#[cfg_attr(
    not(any(windows, unix)),
    allow(
        clippy::unnecessary_wraps,
        reason = "This target has no native owned-process group implementation."
    )
)]
impl OwnedCheckJob {
    #[cfg_attr(
        not(windows),
        allow(
            clippy::unnecessary_wraps,
            reason = "The shared constructor allocates a fallible kernel Job Object on Windows."
        )
    )]
    #[cfg(all(test, windows))]
    pub(crate) fn new() -> io::Result<Self> {
        Self::new_observed(CheckLifecycle::new())
    }

    #[cfg_attr(
        not(windows),
        allow(
            clippy::unnecessary_wraps,
            reason = "The shared constructor allocates a fallible kernel Job Object on Windows."
        )
    )]
    fn new_observed(lifecycle: CheckLifecycle) -> io::Result<Self> {
        Ok(Self {
            lifecycle,
            #[cfg(windows)]
            job: legion_process_ffi::win32_job::JobHandle::new_kill_on_close()
                .map_err(io::Error::other)?,
            #[cfg(unix)]
            group_leader: Mutex::new(None),
            #[cfg(unix)]
            group_probe: Mutex::new(None),
        })
    }

    #[cfg(not(unix))]
    pub(crate) fn attach(&self, child: &tokio::process::Child) -> io::Result<()> {
        #[cfg(windows)]
        self.job.assign_pid(child.id().ok_or_else(||io::Error::other("spawned check has no live process identity"))?).map_err(|error| io::Error::other(format!("planned-check job attachment failed: {error}; pre-attachment descendants are outside the owned job")))?;
        #[cfg(windows)]
        self.lifecycle
            .update(|state| state.ownership = CheckOwnershipObservation::WindowsJob)?;
        #[cfg(not(any(windows, unix)))]
        let _ = child;
        Ok(())
    }

    #[cfg(unix)]
    fn attach_group(
        &self,
        child: &tokio::process::Child,
        prepared: legion_process_ffi::unix_process_group::PreparedProcessGroup,
    ) -> io::Result<()> {
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("spawned check has no live process identity"))?;
        let group = prepared.capture(pid)?;
        let probe = group.probe();
        *self
            .group_leader
            .lock()
            .map_err(|_| io::Error::other("owned Check group lock poisoned"))? = Some(group);
        *self
            .group_probe
            .lock()
            .map_err(|_| io::Error::other("owned Check probe lock poisoned"))? = Some(probe);
        self.lifecycle
            .update(|state| state.ownership = CheckOwnershipObservation::UnixProcessGroup)?;
        Ok(())
    }

    pub(crate) fn terminate(&self) -> io::Result<()> {
        if self
            .lifecycle
            .snapshot()
            .is_ok_and(|state| state.completion_proven())
        {
            return Ok(());
        }
        let recorded = self
            .lifecycle
            .update(|state| state.cleanup_requested = true);
        let signalled = self.terminate_owned().inspect_err(|error| {
            let _ = self.lifecycle.failure(CheckLifecyclePhase::Signal, error);
        })?;
        if signalled {
            self.lifecycle
                .update(|state| state.signal_accepted = true)?;
        }
        recorded?;
        self.observe_boundary()
    }

    fn terminate_owned(&self) -> io::Result<bool> {
        #[cfg(windows)]
        {
            self.job.terminate(1).map_err(io::Error::other)?;
            Ok(true)
        }
        #[cfg(unix)]
        {
            let mut leader = self
                .group_leader
                .lock()
                .map_err(|_| io::Error::other("owned Check group lock poisoned"))?;
            if let Some(group) = leader.as_ref() {
                group.terminate()?;
                *leader = None;
                Ok(true)
            } else {
                Ok(false)
            }
        }
        #[cfg(not(any(windows, unix)))]
        {
            Ok(false)
        }
    }

    fn empty_boundary(&self) -> io::Result<bool> {
        #[cfg(windows)]
        {
            self.job
                .active_processes()
                .map(|count| count == 0)
                .map_err(io::Error::other)
        }
        #[cfg(unix)]
        {
            self.group_probe
                .lock()
                .map_err(|_| io::Error::other("owned Check probe lock poisoned"))?
                .as_ref()
                .ok_or_else(|| io::Error::other("owned Check group probe absent"))?
                .is_empty()
        }
        #[cfg(not(any(windows, unix)))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "owned Check boundary observation unavailable",
            ))
        }
    }

    fn observe_boundary(&self) -> io::Result<()> {
        let state = self.lifecycle.snapshot()?;
        if !state.direct_reaped || state.boundary == CheckBoundaryObservation::Empty {
            return Ok(());
        }
        if !matches!(
            state.ownership,
            CheckOwnershipObservation::WindowsJob | CheckOwnershipObservation::UnixProcessGroup
        ) {
            return self
                .lifecycle
                .update(|state| state.boundary = CheckBoundaryObservation::Unavailable);
        }
        let observed = match self.empty_boundary() {
            Ok(true) => CheckBoundaryObservation::Empty,
            Ok(false) => CheckBoundaryObservation::Occupied,
            Err(error) => {
                self.lifecycle
                    .failure(CheckLifecyclePhase::Boundary, &error)?;
                CheckBoundaryObservation::Unavailable
            }
        };
        self.lifecycle.update(|state| state.boundary = observed)
    }

    pub(crate) async fn wait(
        &self,
        child: &mut tokio::process::Child,
    ) -> io::Result<std::process::ExitStatus> {
        #[cfg(unix)]
        {
            let mut exits = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::child())?;
            loop {
                let exited = self
                    .group_leader
                    .lock()
                    .map_err(|_| io::Error::other("owned Check group lock poisoned"))?
                    .as_ref()
                    .map(legion_process_ffi::unix_process_group::OwnedProcessGroup::has_exited)
                    .transpose()?
                    .unwrap_or(true);
                if exited {
                    break;
                }
                exits
                    .recv()
                    .await
                    .ok_or_else(|| io::Error::other("child-exit notification closed"))?;
            }
            self.terminate()?;
        }
        let status = child.wait().await.inspect_err(|error| {
            let _ = self.lifecycle.failure(CheckLifecyclePhase::Reap, error);
        })?;
        self.lifecycle.update(|state| {
            state.direct_reaped = true;
            state.exit_code = status.code();
            state.exit_success = Some(status.success());
        })?;
        self.observe_boundary()?;
        Ok(status)
    }
}

pub(crate) async fn collect<T>(
    wait: impl Future<Output = io::Result<T>>,
    output: impl Future<Output = io::Result<(Vec<u8>, Vec<u8>)>>,
    terminate: impl Fn() -> io::Result<()>,
) -> io::Result<(T, Vec<u8>, Vec<u8>)> {
    let result = tokio::time::timeout(crate::workflow_board_checks::MAX_CHECK_DURATION, async {
        tokio::pin!(output, wait);
        tokio::select! {
            status = &mut wait => {
                let status = status?;
                terminate()?;
                let (stdout, stderr) = tokio::time::timeout(MAX_CHECK_DRAIN_DURATION, output).await.map_err(|_|io::Error::other("planned check output pipes remained open after direct-child exit; capture is incomplete and cannot establish acceptance"))??;
                Ok((status, stdout, stderr))
            }
            captured = &mut output => {
                let (stdout, stderr) = captured?;
                Ok((wait.await?, stdout, stderr))
            }
        }
    }).await;
    terminate()?;
    result.map_err(|_|io::Error::other("planned check runtime limit exceeded; owned process cleanup requested, capture cannot establish acceptance"))?
}

#[cfg(test)]
#[path = "workflow_board_check_process/tests.rs"]
mod tests;
