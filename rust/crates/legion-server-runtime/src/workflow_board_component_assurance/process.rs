use super::{ComponentCollection, ComponentLifecycle};
use legion_process_ffi::{
    env::SanitizedChildEnv,
    pipes::PipeSetConfig,
    supervisor::{JobProcessSupervisor, SpawnSpec},
};
use std::{
    io::{Read, Write},
    path::Path,
    time::Instant,
};

pub(super) fn run(
    image: &Path,
    probe: bool,
    input: Vec<u8>,
    deadline: Instant,
    result: &mut ComponentCollection,
) -> Result<Vec<u8>, String> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or("Component parent deadline exceeded before spawn")?;
    let mut spec = SpawnSpec::new(image)
        .cwd(image.parent().ok_or("Private host directory unavailable")?)
        .env(SanitizedChildEnv::from_entries(
            Vec::<(String, String)>::new(),
            cfg!(windows),
        ))
        .stdio(PipeSetConfig::piped())
        .windows_no_window(true);
    if probe {
        spec = spec.args(["--probe"]);
    }
    let mut supervisor =
        JobProcessSupervisor::new().map_err(|_| "Native component supervisor unavailable")?;
    supervisor.set_kill_on_drop(true);
    let (token, mut pipes) = supervisor
        .spawn(&spec)
        .map_err(|_| "Pinned native component host could not start")?;
    result.lifecycle = ComponentLifecycle::Unobserved;
    let stdin = pipes.take_stdin();
    let writer = std::thread::spawn(move || -> std::io::Result<()> {
        let mut stdin =
            stdin.ok_or_else(|| std::io::Error::other("Host input pipe unavailable"))?;
        stdin.write_all(&input)
    });
    let stdout = reader(pipes.take_stdout());
    let stderr = reader(pipes.take_stderr());
    let status = supervisor
        .wait_timeout(token, remaining)
        .map_err(|_| "Native component wait lifecycle unavailable")?;
    if status.is_none() {
        let _ = supervisor.terminate_child(token);
        let _ = supervisor.terminate_tree(1);
    }
    if status.is_some() {
        result.lifecycle = ComponentLifecycle::Settled;
    }
    let sent = writer
        .join()
        .map_err(|_| "Native component input writer unavailable")?;
    let stdout = stdout
        .join()
        .map_err(|_| "Native component output reader unavailable")??;
    let stderr = stderr
        .join()
        .map_err(|_| "Native component diagnostic reader unavailable")??;
    let Some(status) = status else {
        return Err("Component native child exceeded the shared 20-second parent deadline; lifecycle remains unobserved".into());
    };
    result.lifecycle = ComponentLifecycle::Settled;
    if !status.success() {
        return Err(format!(
            "Native component host refused invocation: {}",
            String::from_utf8_lossy(&stderr)
                .chars()
                .filter(|c| !c.is_control())
                .take(2048)
                .collect::<String>()
        ));
    }
    sent.map_err(|_| "Native component input was not sent completely")?;
    if !stderr.is_empty() {
        return Err("Native component host emitted unexpected diagnostics".into());
    }
    Ok(stdout)
}
fn reader(pipe: Option<std::io::PipeReader>) -> std::thread::JoinHandle<Result<Vec<u8>, String>> {
    std::thread::spawn(move || {
        let pipe = pipe.ok_or("Component output pipe unavailable")?;
        let mut bytes = vec![];
        pipe.take(1_048_577)
            .read_to_end(&mut bytes)
            .map_err(|_| "Component output read failed")?;
        if bytes.len() > 1_048_576 {
            return Err("Native component output exceeds 1 MiB".into());
        }
        Ok(bytes)
    })
}
