//! Internal copied-input runner; callers must separately bind approval and receipt authority.

use std::io;

pub(crate) struct ImmutableCheckOutput {
    pub(crate) exit_code: Option<i32>,
    pub(crate) source_digest: String,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

const MAX_SOURCE_BYTES: usize = 8 * 1024 * 1024;

#[cfg_attr(
    not(target_os = "linux"),
    expect(
        clippy::unused_async,
        reason = "Portable call shape for the Linux-only runner"
    )
)]
pub(crate) async fn run(
    source_name: &str,
    source: &[u8],
    argv: &[String],
) -> io::Result<ImmutableCheckOutput> {
    validate(source_name, source, argv)?;
    #[cfg(target_os = "linux")]
    return linux::run(source_name, source, argv).await;
    #[cfg(not(target_os = "linux"))]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Immutable copied-input checks require a Linux Bubblewrap host",
    ))
}

fn validate(name: &str, source: &[u8], argv: &[String]) -> io::Result<()> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        || matches!(name, "." | "..")
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Candidate requires one plain file name",
        ));
    }
    if source.len() > MAX_SOURCE_BYTES
        || argv.is_empty()
        || argv.len() > 128
        || argv
            .iter()
            .any(|arg| arg.len() > 8192 || arg.contains('\0'))
        || !argv[0].starts_with("/usr/bin/")
        || std::path::Path::new(&argv[0])
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Candidate exceeds input bounds or requires a direct /usr/bin program",
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{ImmutableCheckOutput, io};
    use std::{fs, process::Stdio};
    use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::process::Command;

    pub(super) async fn run(
        name: &str,
        source: &[u8],
        argv: &[String],
    ) -> io::Result<ImmutableCheckOutput> {
        require_host_program("/usr/bin/bwrap")?;
        require_host_program(&argv[0])?;
        let mut child = sandbox_command(name, argv).spawn().map_err(|error| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                format!("Linux Bubblewrap is unavailable: {error}"),
            )
        })?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("Candidate input pipe unavailable"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Candidate stdout unavailable"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| io::Error::other("Candidate stderr unavailable"))?;
        let (status, stdout, stderr) = crate::workflow_board_check_process::collect(
            child.wait(),
            async {
                let send = async {
                    input.write_all(source).await?;
                    input.shutdown().await?;
                    drop(input);
                    Ok::<(), io::Error>(())
                };
                let ((), stdout, stderr) = tokio::try_join!(send, output(stdout), output(stderr))?;
                Ok((stdout, stderr))
            },
            || Ok(()),
        )
        .await?;
        Ok(ImmutableCheckOutput {
            exit_code: status.code(),
            source_digest: legion_workflows::sha256_prefixed(source),
            stdout,
            stderr,
        })
    }

    fn sandbox_command(name: &str, argv: &[String]) -> Command {
        let mut command = Command::new("/usr/bin/bwrap");
        command
            .args([
                "--unshare-all",
                "--unshare-user",
                "--disable-userns",
                "--die-with-parent",
                "--new-session",
                "--ro-bind",
                "/usr",
                "/usr",
                "--symlink",
                "usr/bin",
                "/bin",
                "--symlink",
                "usr/lib",
                "/lib",
                "--symlink",
                "usr/lib64",
                "/lib64",
                "--proc",
                "/proc",
                "--dev",
                "/dev",
                "--tmpfs",
                "/candidate",
                "--perms",
                "0444",
                "--ro-bind-data",
                "0",
            ])
            .arg(format!("/candidate/{name}"))
            .args([
                "--remount-ro",
                "/candidate",
                "--tmpfs",
                "/output",
                "--tmpfs",
                "/tmp",
                "--tmpfs",
                "/home",
                "--clearenv",
                "--setenv",
                "PATH",
                "/usr/bin",
                "--setenv",
                "HOME",
                "/home",
                "--setenv",
                "TMPDIR",
                "/tmp",
                "--setenv",
                "XDG_CACHE_HOME",
                "/output/cache",
                "--chdir",
                "/candidate",
                "--",
            ])
            .args(argv)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }

    fn require_host_program(path: &str) -> io::Result<()> {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        let metadata = fs::metadata(path).map_err(|error| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                format!("Candidate host runtime is unavailable: {error}"),
            )
        })?;
        if !metadata.is_file() || metadata.uid() != 0 || metadata.permissions().mode() & 0o022 != 0
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Candidate runtime must be a root-owned host program without group or world writes",
            ));
        }
        Ok(())
    }

    async fn output(mut stream: impl AsyncRead + Unpin) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        (&mut stream)
            .take(crate::workflow_board_checks::MAX_CHECK_STREAM_BYTES + 1)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() as u64 > crate::workflow_board_checks::MAX_CHECK_STREAM_BYTES {
            return Err(io::Error::other(
                "Immutable check exceeded output capture limit",
            ));
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn copied_candidate_refuses_writes_and_excludes_host_workspace()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = b"import errno, pathlib\np=pathlib.Path('/candidate/probe.py')\ntry:\n p.write_text('changed')\nexcept OSError as e:\n assert e.errno == errno.EROFS\nelse:\n raise AssertionError('candidate writable')\nassert not pathlib.Path('/mnt/d').exists()\nassert not pathlib.Path('/home/dasbl').exists()\npathlib.Path('/output/result').write_text('ok')\nprint('IMMUTABLE_INPUT_OK')\n";
        let result = super::run(
            "probe.py",
            source,
            &[
                "/usr/bin/python3".into(),
                "-I".into(),
                "/candidate/probe.py".into(),
            ],
        )
        .await;
        #[cfg(target_os = "linux")]
        {
            if std::env::var_os("LEGION_TEST_REQUIRE_IMMUTABLE_CHECK").is_none() {
                match &result {
                    Err(error) if error.kind() == std::io::ErrorKind::Unsupported => return Ok(()),
                    Ok(output)
                        if output.exit_code != Some(0)
                            && String::from_utf8_lossy(&output.stderr).starts_with("bwrap:") =>
                    {
                        return Ok(());
                    }
                    _ => {}
                }
            }
            let output = result?;
            assert_eq!(
                output.exit_code,
                Some(0),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(output.stdout, b"IMMUTABLE_INPUT_OK\n");
            assert_eq!(
                output.source_digest,
                legion_workflows::sha256_prefixed(source)
            );
        }
        #[cfg(not(target_os = "linux"))]
        assert_eq!(
            result
                .err()
                .ok_or("unsupported host accepted candidate")?
                .kind(),
            std::io::ErrorKind::Unsupported
        );
        Ok(())
    }
}
