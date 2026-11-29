use std::{io, process::ExitStatus, time::Duration};
use tokio::process::{Child, Command};
pub(super) struct OwnedGit {
    pub child: Child,
    #[cfg(windows)]
    job: legion_process_ffi::win32_job::JobHandle,
    #[cfg(unix)]
    group: Option<legion_process_ffi::unix_process_group::OwnedProcessGroup>,
}
impl OwnedGit {
    pub async fn spawn(mut command: Command) -> io::Result<Self> {
        #[cfg(windows)]
        let job = legion_process_ffi::win32_job::JobHandle::new_kill_on_close()
            .map_err(io::Error::other)?;
        #[cfg(unix)]
        let prepared = legion_process_ffi::unix_process_group::PreparedProcessGroup::configure(
            command.as_std_mut(),
        );
        command.kill_on_drop(true);
        let mut child = command.spawn()?;
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("Git child identity unavailable"))?;
        #[cfg(windows)]
        let attached = job
            .assign_pid(pid)
            .map(|()| None::<()>)
            .map_err(io::Error::other);
        #[cfg(unix)]
        let attached = prepared.capture(pid).map(Some);
        #[cfg(not(any(unix, windows)))]
        let attached: io::Result<Option<()>> = Ok(None);
        let owned = match attached {
            Ok(owned) => owned,
            Err(error) => {
                let _ = tokio::time::timeout(Duration::from_secs(5), child.kill()).await;
                return Err(error);
            }
        };
        #[cfg(not(unix))]
        let _ = owned;
        Ok(Self {
            child,
            #[cfg(windows)]
            job,
            #[cfg(unix)]
            group: owned,
        })
    }
    fn signal(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        if let Some(group) = self.group.take() {
            return group.terminate();
        }
        #[cfg(windows)]
        self.job.terminate(1).map_err(io::Error::other)?;
        Ok(())
    }
    pub async fn stop(&mut self) -> io::Result<ExitStatus> {
        let signaled = self.signal();
        let _ = self.child.start_kill();
        let status = tokio::time::timeout(Duration::from_secs(5), self.child.wait())
            .await
            .map_err(|_| {
                io::Error::other("Git child reap unavailable within cleanup deadline")
            })??;
        signaled?;
        Ok(status)
    }
    pub async fn finish(&mut self) -> io::Result<ExitStatus> {
        #[cfg(unix)]
        {
            let mut exits = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::child())?;
            while let Some(group) = self.group.as_ref() {
                if group.has_exited()? {
                    break;
                }
                exits
                    .recv()
                    .await
                    .ok_or_else(|| io::Error::other("Git child notification unavailable"))?;
            }
            self.signal()?;
        }
        let status = self.child.wait().await?;
        #[cfg(windows)]
        self.signal()?;
        Ok(status)
    }
}
impl Drop for OwnedGit {
    fn drop(&mut self) {
        let _ = self.signal();
        let _ = self.child.start_kill();
    }
}
