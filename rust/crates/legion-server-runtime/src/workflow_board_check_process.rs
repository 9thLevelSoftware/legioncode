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
#[allow(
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
mod tests {
    use super::{
        CheckBoundaryObservation, CheckLifecycle, CheckSpawnObservation, OwnedCheckProcess, collect,
    };
    use std::cell::Cell;
    use std::io;

    fn observed_node(script: &str) -> tokio::process::Command {
        let mut command = tokio::process::Command::new("node");
        command
            .arg("-e")
            .arg(script)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(legion_process_ffi::spawn_flags::CREATE_NO_WINDOW);
        command
    }

    #[test]
    fn pre_spawn_refusal_differs_from_unobserved_os_spawn_failure() -> io::Result<()> {
        let never = CheckLifecycle::new();
        let result =
            OwnedCheckProcess::spawn_observed(&mut tokio::process::Command::new(""), &never);
        assert!(result.is_err());
        let state = never.snapshot()?;
        assert_eq!(state.spawn, CheckSpawnObservation::NeverSpawned);
        assert!(state.completion_proven());
        assert_eq!(state.direct_pid, None);
        let unknown = CheckLifecycle::new();
        let temp = tempfile::tempdir()?;
        let result = OwnedCheckProcess::spawn_observed(
            &mut tokio::process::Command::new(temp.path().join("absent-program")),
            &unknown,
        );
        assert!(result.is_err());
        assert_eq!(
            unknown.snapshot()?.spawn,
            CheckSpawnObservation::SpawnAttemptFailed
        );
        assert!(!unknown.snapshot()?.completion_proven());
        Ok(())
    }

    #[tokio::test]
    async fn successful_check_reports_observed_reap_and_empty_owned_boundary()
    -> Result<(), Box<dyn std::error::Error>> {
        use tokio::io::AsyncReadExt as _;
        let lifecycle = CheckLifecycle::new();
        let mut process = OwnedCheckProcess::spawn_observed(
            &mut observed_node("process.stdout.write('OK')"),
            &lifecycle,
        )?;
        let (owner, child) = process.parts();
        let mut stdout = child.stdout.take().ok_or("stdout")?;
        let mut stderr = child.stderr.take().ok_or("stderr")?;
        let (status, output, _) = collect(
            owner.wait(child),
            async {
                let mut out = Vec::new();
                let mut err = Vec::new();
                tokio::try_join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err))?;
                Ok((out, err))
            },
            || owner.terminate(),
        )
        .await?;
        assert!(status.success());
        assert_eq!(output, b"OK");
        let state = process.finish_cleanup().await?;
        assert_eq!(state.spawn, CheckSpawnObservation::Spawned);
        assert!(state.direct_reaped);
        assert_eq!(state.exit_success, Some(true));
        assert_eq!(state.boundary, CheckBoundaryObservation::Empty);
        assert!(state.completion_proven());
        drop(process);
        assert!(!lifecycle.snapshot()?.dropped_before_proof);
        Ok(())
    }

    #[tokio::test]
    async fn failed_capture_can_prove_cleanup_without_reporting_check_success()
    -> Result<(), Box<dyn std::error::Error>> {
        use tokio::io::AsyncReadExt as _;
        let lifecycle = CheckLifecycle::new();
        let mut process = OwnedCheckProcess::spawn_observed(
            &mut observed_node("process.stdout.write('R');setInterval(()=>{},60000)"),
            &lifecycle,
        )?;
        let (owner, child) = process.parts();
        let mut stdout = child.stdout.take().ok_or("stdout")?;
        let result = collect(
            owner.wait(child),
            async {
                assert_eq!(stdout.read_u8().await?, b'R');
                Err(io::Error::other("output capture failed"))
            },
            || owner.terminate(),
        )
        .await;
        assert!(result.is_err());
        let before = lifecycle.snapshot()?;
        assert!(before.signal_accepted);
        assert!(!before.direct_reaped);
        assert!(!before.completion_proven());
        let state = process.finish_cleanup().await?;
        assert!(state.direct_reaped);
        assert_eq!(state.exit_success, Some(false));
        assert_eq!(state.boundary, CheckBoundaryObservation::Empty);
        assert!(state.completion_proven());
        Ok(())
    }

    #[cfg(unix)]
    async fn unix_fixture(
        mode: &str,
    ) -> Result<
        (
            tempfile::TempDir,
            super::OwnedCheckProcess,
            tokio::net::TcpStream,
        ),
        Box<dyn std::error::Error>,
    > {
        use std::process::Stdio;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let temp = tempfile::tempdir()?;
        let script = temp.path().join("owned-check.cjs");
        std::fs::write(
            &script,
            r#"
const {spawn}=require('node:child_process');
const net=require('node:net');
if(process.argv[2]==='descendant') {
  const socket=net.connect(Number(process.argv[3]),'127.0.0.1',()=>{
    socket.write('R');
    process.send('ready');
  });
  socket.on('data',()=>process.exit(0));
  socket.on('end',()=>process.exit(0));
} else {
  process.stdin.once('data',()=>{
    const child=spawn(process.execPath,[__filename,'descendant',process.argv[3]],{stdio:['ignore',1,2,'ipc']});
    child.once('message',()=>process.stdout.write('DESCENDANT_READY\n',()=>{
      if(process.argv[2]==='parent') process.exit(0);
    }));
  });
}
"#,
        )?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let mut command = tokio::process::Command::new("node");
        command
            .arg(script)
            .arg(mode)
            .arg(listener.local_addr()?.port().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut process = super::OwnedCheckProcess::spawn(&mut command)?;
        let (_, child) = process.parts();
        child
            .stdin
            .take()
            .ok_or("stdin")?
            .write_all(b"start\n")
            .await?;
        let (mut socket, _) = listener.accept().await?;
        assert_eq!(socket.read_u8().await?, b'R');
        Ok((temp, process, socket))
    }

    #[cfg(unix)]
    async fn assert_descendant_closed(
        mut socket: tokio::net::TcpStream,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use tokio::io::AsyncReadExt as _;
        assert_eq!(
            socket.read_u8().await.err().map(|error| error.kind()),
            Some(io::ErrorKind::UnexpectedEof)
        );
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unix_owned_descendant_stops_before_check_capture_returns()
    -> Result<(), Box<dyn std::error::Error>> {
        use tokio::io::AsyncReadExt as _;
        let (_temp, mut process, socket) = unix_fixture("parent").await?;
        let (owner, child) = process.parts();
        let mut stdout = child.stdout.take().ok_or("stdout")?;
        let mut stderr = child.stderr.take().ok_or("stderr")?;
        let (status, out, err) = collect(
            owner.wait(child),
            async {
                let mut out = Vec::new();
                let mut err = Vec::new();
                tokio::try_join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err))?;
                Ok((out, err))
            },
            || owner.terminate(),
        )
        .await?;
        assert!(status.success());
        assert_eq!(out, b"DESCENDANT_READY\n");
        assert_eq!(err, b"");
        assert_descendant_closed(socket).await
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unix_output_failure_stops_owned_descendant() -> Result<(), Box<dyn std::error::Error>>
    {
        let (_temp, mut process, socket) = unix_fixture("live").await?;
        let (owner, child) = process.parts();
        let error = collect(
            owner.wait(child),
            async { Err(io::Error::other("output limit exceeded")) },
            || owner.terminate(),
        )
        .await
        .expect_err("output failure");
        assert!(error.to_string().contains("output limit"));
        assert_descendant_closed(socket).await
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unix_cancellation_drop_stops_owned_descendant()
    -> Result<(), Box<dyn std::error::Error>> {
        let (_temp, process, socket) = unix_fixture("live").await?;
        let lifecycle = process.job.lifecycle.clone();
        drop(process);
        assert_descendant_closed(socket).await?;
        let state = lifecycle.snapshot()?;
        assert!(state.dropped_before_proof);
        assert!(state.signal_accepted);
        assert!(!state.direct_reaped);
        assert!(!state.completion_proven());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn direct_exit_bounds_held_output_pipes_and_requests_owned_cleanup() {
        let terminated = Cell::new(false);
        let error = collect(
            async { Ok::<_, io::Error>(0) },
            std::future::pending(),
            || {
                terminated.set(true);
                Ok(())
            },
        )
        .await
        .expect_err("held output pipes cannot produce usable check evidence");
        assert!(error.to_string().contains("output pipes"), "{error}");
        assert!(terminated.get());
    }

    #[tokio::test(start_paused = true)]
    async fn deadline_requests_owned_cleanup_before_returning_failure() {
        let terminated = Cell::new(false);
        let error = collect::<()>(std::future::pending(), std::future::pending(), || {
            terminated.set(true);
            Ok(())
        })
        .await
        .expect_err("runtime deadline");
        assert!(error.to_string().contains("runtime limit"));
        assert!(terminated.get());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn owned_descendant_pipe_closes_when_direct_child_exits()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::process::Stdio;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let tmp = tempfile::tempdir()?;
        let script = tmp.path().join("owned-check.cjs");
        std::fs::write(
            &script,
            r#"
const {spawn}=require('node:child_process');
if(process.argv[2]==='descendant') {
  setInterval(()=>{},60000);
  process.send('ready');
} else {
  process.stdin.once('data',()=>{
    const child=spawn(process.execPath,[__filename,'descendant'],{stdio:['ignore',1,2,'ipc']});
    child.once('message',()=>{
      process.stderr.write('STDERR_OK\n');
      process.stdout.write('DESCENDANT_READY\n',()=>process.exit(0));
    });
  });
}
"#,
        )?;
        let owner = super::OwnedCheckJob::new()?;
        let mut child = tokio::process::Command::new("node")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .creation_flags(legion_process_ffi::spawn_flags::CREATE_NO_WINDOW)
            .spawn()?;
        owner.attach(&child)?;
        child
            .stdin
            .take()
            .ok_or("stdin")?
            .write_all(b"start\n")
            .await?;
        let mut stdout = child.stdout.take().ok_or("stdout")?;
        let mut stderr = child.stderr.take().ok_or("stderr")?;
        let (status, stdout, stderr) = collect(
            child.wait(),
            async {
                let mut out = Vec::new();
                let mut err = Vec::new();
                tokio::try_join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut err))?;
                Ok((out, err))
            },
            || owner.terminate(),
        )
        .await?;
        assert!(status.success());
        assert_eq!(stdout, b"DESCENDANT_READY\n");
        assert_eq!(stderr, b"STDERR_OK\n");
        Ok(())
    }
}
