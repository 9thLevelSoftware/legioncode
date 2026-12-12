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
    let result = OwnedCheckProcess::spawn_observed(&mut tokio::process::Command::new(""), &never);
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
async fn unix_output_failure_stops_owned_descendant() -> Result<(), Box<dyn std::error::Error>> {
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
async fn unix_cancellation_drop_stops_owned_descendant() -> Result<(), Box<dyn std::error::Error>> {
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
        r"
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
",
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
