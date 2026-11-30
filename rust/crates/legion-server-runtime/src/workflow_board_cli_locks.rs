#![forbid(unsafe_code)]
//! Active vs stale `.legion-cli/` run lock detection (`engine.lock`, `live-spawn`, `resume.json`).

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use legion_contracts::workflow_board::{
    WorkflowBoardCliImportLockEntry, WorkflowBoardCliImportLockKind,
    WorkflowBoardCliImportLockStatus, WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
};
use legion_persistence::is_process_alive;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::outbox_state::utc_now_iso;
use crate::workflow_board_fs::is_symlink_or_reparse_point;

const MAX_LOCK_BYTES: u64 = 64 * 1024;

pub(crate) struct CliSourceClaim {
    index_dir: PathBuf,
    path: PathBuf,
    payload: Vec<u8>,
}

impl CliSourceClaim {
    pub(crate) fn acquire(cli_root: &Path) -> Result<Self, WorkflowBoardRequestError> {
        let index_dir = cli_root.join("index");
        match fs::create_dir(&index_dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                return Err(lock_conflict(format!(
                    "Couldn't create CLI index directory for the import claim: {error}"
                )));
            }
        }
        require_claim_directory(&index_dir)?;
        require_no_steal_guard(&index_dir)?;

        let path = index_dir.join("engine.lock");
        let mut metadata = json!({
            "pid": std::process::id(),
            "acquiredAt": utc_now_iso(),
            "platform": local_node_platform(),
            "token": Uuid::new_v4().simple().to_string(),
        });
        if let Some(hostname) = claim_hostname() {
            metadata["hostname"] = Value::String(hostname);
        }
        let payload = format!("{metadata}\n").into_bytes();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| {
                if error.kind() == io::ErrorKind::AlreadyExists {
                    lock_conflict("CLI engine.lock already exists. Let Legion CLI release or recover its engine lock before importing.")
                } else {
                    lock_conflict(format!("Couldn't acquire CLI engine.lock: {error}"))
                }
            })?;
        let claim = Self {
            index_dir,
            path,
            payload,
        };
        file.write_all(&claim.payload)
            .map_err(|error| lock_conflict(format!("Couldn't write CLI engine.lock: {error}")))?;
        drop(file);
        claim.verify()?;
        Ok(claim)
    }

    fn owns_lock(&self) -> bool {
        is_regular_non_symlink_dir(&self.index_dir)
            && read_lock_bytes(&self.path).is_ok_and(|payload| payload == self.payload)
    }

    pub(crate) fn verify(&self) -> Result<(), WorkflowBoardRequestError> {
        if !self.owns_lock() {
            return Err(lock_conflict(
                "CLI engine.lock changed during import. Preview the source again before retrying.",
            ));
        }
        require_no_steal_guard(&self.index_dir)
    }

    pub(crate) fn verify_commit(&self, cli_rel: &str) -> Result<(), WorkflowBoardRequestError> {
        let root = self
            .index_dir
            .parent()
            .expect("index directory has a parent");
        let (active, _) = scan_cli_locks(root, cli_rel, Some(self))?;
        reject_active_run_markers(&active)
    }
}

impl Drop for CliSourceClaim {
    fn drop(&mut self) {
        if self.owns_lock() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn require_claim_directory(index_dir: &Path) -> Result<(), WorkflowBoardRequestError> {
    if is_regular_non_symlink_dir(index_dir) {
        Ok(())
    } else {
        Err(lock_conflict(
            "CLI index must be a readable directory without a symlink or reparse point.",
        ))
    }
}

fn require_no_steal_guard(index_dir: &Path) -> Result<(), WorkflowBoardRequestError> {
    match fs::symlink_metadata(index_dir.join("engine.lock.steal")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(lock_conflict(
            "CLI engine.lock.steal exists or cannot be inspected. Let Legion CLI finish recovering the engine lock before importing.",
        )),
    }
}

fn lock_conflict(message: impl Into<String>) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(WorkflowBoardRequestErrorCode::ContractConflict, message)
}

fn read_lock_bytes(path: &Path) -> io::Result<Vec<u8>> {
    if !is_regular_non_symlink_file(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "lock is not a regular file",
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_LOCK_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LOCK_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "lock is too large",
        ));
    }
    Ok(bytes)
}

fn claim_hostname() -> Option<String> {
    #[cfg(target_os = "linux")]
    if let Ok(hostname) = fs::read_to_string("/proc/sys/kernel/hostname") {
        return Some(hostname.trim().to_owned());
    }
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|hostname| !hostname.is_empty())
}

fn local_hostname() -> String {
    claim_hostname().unwrap_or_default().to_ascii_lowercase()
}

fn local_node_platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

fn is_local_host(hostname: Option<&str>, platform: Option<&str>) -> bool {
    if let Some(p) = platform
        && !p.trim().eq_ignore_ascii_case(local_node_platform())
    {
        return false;
    }
    if let Some(h) = hostname {
        let local = local_hostname();
        if !local.is_empty() && !h.trim().eq_ignore_ascii_case(&local) {
            return false;
        }
    }
    true
}

fn is_regular_non_symlink_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| !is_symlink_or_reparse_point(&meta) && meta.is_file())
}

fn is_regular_non_symlink_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|meta| !is_symlink_or_reparse_point(&meta) && meta.is_dir())
}

fn scan_marker_directory(dir: &Path) -> Result<Option<fs::ReadDir>, WorkflowBoardRequestError> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if meta.is_dir() && !is_symlink_or_reparse_point(&meta) => {
            fs::read_dir(dir).map(Some).map_err(|error| {
                lock_conflict(format!(
                    "Couldn't read CLI marker directory `{}`: {error}",
                    dir.display()
                ))
            })
        }
        Ok(_) => Err(lock_conflict(format!(
            "CLI marker path `{}` must be a directory without a symlink or reparse point.",
            dir.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(lock_conflict(format!(
            "Couldn't inspect CLI marker directory `{}`: {error}",
            dir.display()
        ))),
    }
}

fn collect_json_files(dir: &Path) -> Result<Vec<PathBuf>, WorkflowBoardRequestError> {
    let mut out = Vec::new();
    let Some(entries) = scan_marker_directory(dir)? else {
        return Ok(out);
    };
    for entry in entries {
        let entry = entry.map_err(|error| {
            lock_conflict(format!("Couldn't read CLI marker directory entry: {error}"))
        })?;
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

pub(crate) fn scan_cli_locks(
    cli_root: &Path,
    cli_rel_prefix: &str,
    claim: Option<&CliSourceClaim>,
) -> Result<
    (
        Vec<WorkflowBoardCliImportLockEntry>,
        Vec<WorkflowBoardCliImportLockEntry>,
    ),
    WorkflowBoardRequestError,
> {
    let mut active = Vec::new();
    let mut stale = Vec::new();

    let index_dir = cli_root.join("index");
    if let Some(claim) = claim {
        claim.verify()?;
    } else if lock_path_present(&index_dir)? {
        require_claim_directory(&index_dir)?;
        for name in ["engine.lock", "engine.lock.steal"] {
            let path = index_dir.join(name);
            if lock_path_present(&path)? {
                let rel = format!("{cli_rel_prefix}/index/{name}");
                let entry =
                    inspect_lock_file(&path, &rel, WorkflowBoardCliImportLockKind::EngineLock)?;
                push_lock(&mut active, &mut stale, entry);
            }
        }
    }

    let cache_dir = cli_root.join("cache");
    if scan_marker_directory(&cache_dir)?.is_some() {
        let legacy_live = cache_dir.join("live-spawn.json");
        if lock_path_present(&legacy_live)? {
            let rel = format!("{cli_rel_prefix}/cache/live-spawn.json");
            let entry = inspect_lock_file(
                &legacy_live,
                &rel,
                WorkflowBoardCliImportLockKind::LiveSpawn,
            )?;
            push_lock(&mut active, &mut stale, entry);
        }

        for folder in ["live-spawn", "live-spawns"] {
            let dir = cache_dir.join(folder);
            for path in collect_json_files(&dir)? {
                let file_name = path
                    .file_name()
                    .map_or_default(|s| s.to_string_lossy().into_owned());
                let rel = format!("{cli_rel_prefix}/cache/{folder}/{file_name}");
                let entry =
                    inspect_lock_file(&path, &rel, WorkflowBoardCliImportLockKind::LiveSpawn)?;
                push_lock(&mut active, &mut stale, entry);
            }
        }

        let runs_dir = cache_dir.join("runs");
        if let Some(entries) = scan_marker_directory(&runs_dir)? {
            let mut run_dirs: Vec<PathBuf> = entries
                .map(|entry| entry.map(|e| e.path()))
                .collect::<io::Result<_>>()
                .map_err(|error| {
                    lock_conflict(format!(
                        "Couldn't read CLI run marker directory entry: {error}"
                    ))
                })?;
            run_dirs.sort();
            for run_dir in run_dirs {
                let metadata = fs::symlink_metadata(&run_dir).map_err(|error| {
                    lock_conflict(format!(
                        "Couldn't inspect CLI run marker directory entry: {error}"
                    ))
                })?;
                if is_symlink_or_reparse_point(&metadata) {
                    return Err(lock_conflict(
                        "CLI run marker directory entry points through a symlink or reparse point.",
                    ));
                }
                if !metadata.is_dir() {
                    continue;
                }
                let resume_path = run_dir.join("resume.json");
                if lock_path_present(&resume_path)? {
                    let run_name = run_dir
                        .file_name()
                        .map_or_default(|s| s.to_string_lossy().into_owned());
                    let rel = format!("{cli_rel_prefix}/cache/runs/{run_name}/resume.json");
                    let entry = inspect_lock_file(
                        &resume_path,
                        &rel,
                        WorkflowBoardCliImportLockKind::ResumeJson,
                    )?;
                    push_lock(&mut active, &mut stale, entry);
                }
            }
        }
    }

    Ok((active, stale))
}

fn push_lock(
    active: &mut Vec<WorkflowBoardCliImportLockEntry>,
    stale: &mut Vec<WorkflowBoardCliImportLockEntry>,
    entry: WorkflowBoardCliImportLockEntry,
) {
    match entry.status {
        WorkflowBoardCliImportLockStatus::Active => active.push(entry),
        WorkflowBoardCliImportLockStatus::Stale => stale.push(entry),
    }
}

fn inspect_lock_file(
    path: &Path,
    rel_path: &str,
    kind: WorkflowBoardCliImportLockKind,
) -> Result<WorkflowBoardCliImportLockEntry, WorkflowBoardRequestError> {
    let raw = read_lock_bytes(path)
        .and_then(|bytes| {
            String::from_utf8(bytes)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
        })
        .map_err(|e| {
            WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ContractConflict,
                format!("Failed to read active CLI lock `{rel_path}`: {e}"),
            )
        })?;
    let metadata = parse_lock_metadata(&raw);
    let status = if lock_is_active(kind, &metadata) {
        WorkflowBoardCliImportLockStatus::Active
    } else {
        WorkflowBoardCliImportLockStatus::Stale
    };
    let message = match status {
        WorkflowBoardCliImportLockStatus::Active => format!(
            "Active CLI run lock at `{rel_path}`{}",
            metadata
                .pid
                .map_or_else(String::new, |pid| format!(" (pid {pid})"))
        ),
        WorkflowBoardCliImportLockStatus::Stale => format!(
            "Stale CLI lock at `{rel_path}` (process {} is no longer running)",
            metadata
                .pid
                .map_or_else(|| "unknown".to_owned(), |pid| pid.to_string())
        ),
    };

    Ok(WorkflowBoardCliImportLockEntry {
        kind,
        relative_path: rel_path.to_owned(),
        status,
        pid: metadata.pid,
        run_id: metadata.run_id,
        started_at: metadata.started_at,
        message,
    })
}

struct LockMetadata {
    pid: Option<u64>,
    agent_pid: Option<u64>,
    run_id: Option<String>,
    started_at: Option<String>,
    hostname: Option<String>,
    platform: Option<String>,
    stage: Option<String>,
    uncertain: bool,
}

fn parse_lock_metadata(raw: &str) -> LockMetadata {
    let value: Value = serde_json::from_str(raw.trim()).unwrap_or(Value::Null);
    let positive_pid = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_u64)
            .filter(|pid| *pid > 0)
    };
    let optional_trimmed = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    LockMetadata {
        pid: positive_pid("pid")
            .or_else(|| positive_pid("enginePid"))
            .or_else(|| positive_pid("agentPid")),
        agent_pid: positive_pid("agentPid"),
        run_id: optional_trimmed(value.get("runId").and_then(Value::as_str)),
        started_at: optional_trimmed(
            value
                .get("startedAt")
                .or_else(|| value.get("acquiredAt"))
                .and_then(Value::as_str),
        ),
        hostname: value
            .get("hostname")
            .and_then(Value::as_str)
            .map(str::to_owned),
        platform: value
            .get("platform")
            .and_then(Value::as_str)
            .map(str::to_owned),
        stage: optional_trimmed(value.get("stage").and_then(Value::as_str)),
        uncertain: value
            .get("childTerminationUncertain")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

fn lock_is_active(kind: WorkflowBoardCliImportLockKind, metadata: &LockMetadata) -> bool {
    let pid_alive = |pid: u64| i64::try_from(pid).is_ok_and(is_process_alive);
    let local = is_local_host(metadata.hostname.as_deref(), metadata.platform.as_deref());
    match kind {
        WorkflowBoardCliImportLockKind::EngineLock => {
            if !local || metadata.uncertain {
                true
            } else {
                metadata.pid.is_none_or(pid_alive)
            }
        }
        WorkflowBoardCliImportLockKind::LiveSpawn => {
            if !local || metadata.uncertain {
                true
            } else {
                let primary_alive = metadata.pid.is_some_and(pid_alive);
                let agent_alive = metadata.agent_pid.is_some_and(pid_alive);
                primary_alive
                    || agent_alive
                    || (metadata.pid.is_none() && metadata.agent_pid.is_none())
            }
        }
        WorkflowBoardCliImportLockKind::ResumeJson => {
            if metadata.stage.as_deref() == Some("completed")
                && !metadata.uncertain
                && !metadata.pid.is_some_and(pid_alive)
            {
                false
            } else if !local || metadata.uncertain {
                true
            } else {
                metadata.pid.is_none_or(pid_alive)
            }
        }
    }
}

fn lock_path_present(path: &Path) -> Result<bool, WorkflowBoardRequestError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(lock_conflict(format!(
            "Couldn't inspect CLI run lock: {error}"
        ))),
    }
}

pub(crate) fn reject_active_run_markers(
    active: &[WorkflowBoardCliImportLockEntry],
) -> Result<(), WorkflowBoardRequestError> {
    if active.is_empty() {
        return Ok(());
    }
    let paths: Vec<_> = active
        .iter()
        .map(|entry| entry.relative_path.as_str())
        .collect();
    Err(lock_conflict(format!(
        "Refusing CLI import takeover while a conflicting CLI run marker is present: {}",
        paths.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_claim_is_exclusive_and_withdraws_only_exact_owned_payload()
    -> Result<(), Box<dyn std::error::Error>> {
        let source = tempfile::tempdir()?;
        let root = source.path();
        let lock_path = root.join("index/engine.lock");
        let claim = CliSourceClaim::acquire(root)?;
        let payload = fs::read(&lock_path)?;
        let contents: Value = serde_json::from_slice(&payload)?;
        assert_eq!(contents["pid"], std::process::id());
        assert_eq!(contents["platform"], local_node_platform());
        assert_eq!(contents["token"].as_str().map(str::len), Some(32));
        assert!(CliSourceClaim::acquire(root).is_err());
        assert_eq!(fs::read(&lock_path)?, payload);

        let steal_path = root.join("index/engine.lock.steal");
        fs::write(&steal_path, b"")?;
        let blocked = claim
            .verify()
            .expect_err("a concurrent steal marker must block commit");
        assert_eq!(
            blocked.code,
            WorkflowBoardRequestErrorCode::ContractConflict
        );
        fs::remove_file(steal_path)?;

        let replacement = br#"{"pid":123,"token":"another-holder"}"#;
        fs::write(&lock_path, replacement)?;
        assert!(claim.verify().is_err());
        drop(claim);
        assert_eq!(fs::read(&lock_path)?, replacement);
        fs::remove_file(&lock_path)?;

        let next = CliSourceClaim::acquire(root)?;
        next.verify_commit(".legion-cli")?;
        let run = root.join("cache/runs/late-run");
        fs::create_dir_all(&run)?;
        fs::write(run.join("resume.json"), b"{}")?;
        let late = next
            .verify_commit(".legion-cli")
            .expect_err("a resume marker added after acquisition must block commit");
        assert!(late.message.contains("resume.json"));
        drop(next);
        assert!(!lock_path.exists());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn engine_claim_rejects_linked_index_and_lock_paths() -> Result<(), Box<dyn std::error::Error>>
    {
        let source = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let index = source.path().join("index");
        std::os::unix::fs::symlink(other.path(), &index)?;
        assert!(CliSourceClaim::acquire(source.path()).is_err());
        assert!(!other.path().join("engine.lock").exists());

        fs::remove_file(&index)?;
        fs::create_dir(&index)?;
        let lock = index.join("engine.lock");
        let foreign = other.path().join("marker");
        fs::write(&foreign, b"foreign")?;
        std::os::unix::fs::symlink(&foreign, &lock)?;
        assert!(CliSourceClaim::acquire(source.path()).is_err());
        assert!(fs::symlink_metadata(&lock)?.is_symlink());
        assert_eq!(fs::read(&foreign)?, b"foreign");
        Ok(())
    }
}
