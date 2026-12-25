//! Captured process-group cleanup while its child leader remains unreaped.

use std::io;
use std::os::unix::process::CommandExt as _;

pub struct PreparedProcessGroup {
    _configured: (),
}

pub struct OwnedProcessGroup {
    leader: libc::pid_t,
}

#[derive(Clone, Copy)]
pub struct ProcessGroupProbe {
    group: libc::pid_t,
}

impl ProcessGroupProbe {
    /// Observes only absence. Reused IDs or zombie residue remain occupied or unavailable.
    pub fn is_empty(&self) -> io::Result<bool> {
        // SAFETY: signal zero performs only an existence/permission query, never delivery.
        if unsafe { libc::kill(-self.group, 0) } == 0 {
            return Ok(false);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            Ok(true)
        } else {
            Err(error)
        }
    }
}

impl PreparedProcessGroup {
    /// Configures a fresh group before the caller's exclusively owned command is spawned.
    #[must_use]
    pub fn configure(command: &mut std::process::Command) -> Self {
        command.process_group(0);
        Self { _configured: () }
    }

    /// Captures only the child from the immediately following spawn of that configured command.
    /// The caller must exclusively own this child and keep it unreaped until cleanup.
    pub fn capture(self, pid: u32) -> io::Result<OwnedProcessGroup> {
        let leader = child_pid(pid)?;
        validate_preserved_group(leader, group_of)?;
        Ok(OwnedProcessGroup { leader })
    }
}

impl OwnedProcessGroup {
    #[must_use]
    pub const fn probe(&self) -> ProcessGroupProbe {
        ProcessGroupProbe { group: self.leader }
    }
    /// Observes child exit without releasing the captured PID or group identity.
    pub fn has_exited(&self) -> io::Result<bool> {
        wait_without_reaping(self.leader, true)
    }

    /// Signals only this fresh-spawn group while its exclusively owned leader is unreaped.
    /// The caller must disarm the token after success and before reaping the child.
    pub fn terminate(&self) -> io::Result<()> {
        validate_preserved_group(self.leader, group_of)?;
        // SAFETY: own-child WNOWAIT validation preserves the captured group identity. The
        // consumed preparation configured that exact spawn, including an already exited leader.
        if unsafe { libc::kill(-self.leader, libc::SIGKILL) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(()),
            // Darwin skips zombies and answers EPERM once a group holds nothing it can signal.
            Some(libc::EPERM)
                if cfg!(target_vendor = "apple") && wait_without_reaping(self.leader, true)? =>
            {
                Ok(())
            }
            _ => Err(error),
        }
    }
}

fn child_pid(pid: u32) -> io::Result<libc::pid_t> {
    let pid = libc::pid_t::try_from(pid)
        .map_err(|_| io::Error::other("spawned child identity is out of range"))?;
    if pid <= 1 {
        return Err(io::Error::other("refusing an invalid child process group"));
    }
    Ok(pid)
}

fn wait_without_reaping(pid: libc::pid_t, nonblocking: bool) -> io::Result<bool> {
    let id = libc::id_t::try_from(pid)
        .map_err(|_| io::Error::other("child identity is out of range"))?;
    let options = libc::WEXITED | libc::WNOWAIT | if nonblocking { libc::WNOHANG } else { 0 };
    loop {
        // SAFETY: zero is valid initial storage; waitid fills this correctly sized libc structure.
        let mut information = unsafe { std::mem::zeroed::<libc::siginfo_t>() };
        // SAFETY: writable siginfo storage and WNOWAIT preserve our own child's identity.
        if unsafe { libc::waitid(libc::P_PID, id, &raw mut information, options) } == 0 {
            // SAFETY: WEXITED selects a child-status record; zeroed storage denotes no event.
            return Ok(unsafe { information.si_pid() } == pid);
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn group_of(pid: libc::pid_t) -> io::Result<libc::pid_t> {
    // SAFETY: getpgid only inspects the exclusively owned captured child.
    let group = unsafe { libc::getpgid(pid) };
    if group == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(group)
    }
}

fn validate_preserved_group(
    pid: libc::pid_t,
    lookup: impl FnOnce(libc::pid_t) -> io::Result<libc::pid_t>,
) -> io::Result<()> {
    if wait_without_reaping(pid, true)? {
        // Darwin cannot look up an exited process; the prepared spawn owns its unreaped ID.
        return Ok(());
    }
    match lookup(pid) {
        Ok(group) if group == pid => Ok(()),
        Err(error)
            if error.raw_os_error() == Some(libc::ESRCH) && wait_without_reaping(pid, true)? =>
        {
            Ok(())
        }
        Err(error) => Err(error),
        Ok(_) => Err(io::Error::other(
            "spawned child does not own its process group",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::{PreparedProcessGroup, group_of, validate_preserved_group, wait_without_reaping};
    use std::io::{self, Write as _};
    use std::process::{Command, Stdio};

    #[test]
    fn reaped_leader_is_refused_before_any_group_signal() -> io::Result<()> {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 0"]);
        let prepared = PreparedProcessGroup::configure(&mut command);
        let mut child = command.spawn()?;
        let pid = child.id();
        child.wait()?;
        assert_eq!(
            prepared
                .capture(pid)
                .err()
                .ok_or_else(|| io::Error::other("reaped child accepted"))?
                .raw_os_error(),
            Some(libc::ECHILD)
        );
        Ok(())
    }

    #[test]
    fn inherited_process_group_is_refused() -> io::Result<()> {
        let mut child = Command::new("sh")
            .args(["-c", "read value"])
            .stdin(Stdio::piped())
            .spawn()?;
        let result = validate_preserved_group(super::child_pid(child.id())?, group_of);
        child.kill()?;
        child.wait()?;
        assert!(
            result
                .expect_err("not an owned group")
                .to_string()
                .contains("does not own")
        );
        Ok(())
    }

    #[test]
    fn exited_fresh_leader_needs_no_process_lookup() -> io::Result<()> {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 0"]);
        let prepared = PreparedProcessGroup::configure(&mut command);
        let mut child = command.spawn()?;
        let pid = super::child_pid(child.id())?;
        assert!(wait_without_reaping(pid, false)?);
        validate_preserved_group(pid, |_| {
            panic!("zombie process lookup is unavailable on Darwin")
        })?;
        let group = prepared.capture(child.id())?;
        assert!(group.has_exited()?);
        group.terminate()?;
        child.wait()?;
        assert_eq!(
            group
                .terminate()
                .expect_err("reaped identity")
                .raw_os_error(),
            Some(libc::ECHILD)
        );
        Ok(())
    }

    #[test]
    fn exit_during_process_lookup_preserves_fresh_group() -> io::Result<()> {
        let mut command = Command::new("sh");
        command.args(["-c", "read value"]).stdin(Stdio::piped());
        let prepared = PreparedProcessGroup::configure(&mut command);
        let mut child = command.spawn()?;
        let pid = super::child_pid(child.id())?;
        validate_preserved_group(pid, |_| {
            child
                .stdin
                .take()
                .ok_or_else(|| io::Error::other("stdin"))?
                .write_all(b"exit\n")?;
            assert!(wait_without_reaping(pid, false)?);
            Err(io::Error::from_raw_os_error(libc::ESRCH))
        })?;
        prepared.capture(child.id())?.terminate()?;
        child.wait()?;
        Ok(())
    }
}
