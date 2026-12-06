use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncRead, process::Command, time::Instant};
#[path = "workspace_walk_git_process.rs"]
mod process;
#[path = "workspace_walk_git_records.rs"]
mod records;
use records::Listing;
#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub entries: usize,
    pub bytes: usize,
    pub record: usize,
    pub duration: Duration,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            entries: super::MAX_WALK_ENTRIES,
            bytes: 8 * 1024 * 1024,
            record: 16 * 1024,
            duration: Duration::from_secs(10),
        }
    }
}
#[derive(PartialEq, Eq)]
pub(super) enum RepositoryKind {
    NonGit,
    Git,
    Unavailable,
}
pub(super) fn repository_kind(root: &Path) -> RepositoryKind {
    let Ok(root) = root.canonicalize() else {
        return RepositoryKind::Unavailable;
    };
    for ancestor in root.ancestors() {
        match fs::symlink_metadata(ancestor.join(".git")) {
            Ok(_) => return RepositoryKind::Git,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return RepositoryKind::Unavailable,
        }
        match fs::symlink_metadata(ancestor.join("HEAD")) {
            Ok(_) => match fs::symlink_metadata(ancestor.join("objects")) {
                Ok(_) => return RepositoryKind::Git,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return RepositoryKind::Unavailable,
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return RepositoryKind::Unavailable,
        }
    }
    RepositoryKind::NonGit
}
pub(super) async fn collect(root: &Path) -> (Vec<Value>, bool, usize) {
    collect_with_limits(root, Limits::default()).await
}
async fn collect_with_limits(root: &Path, limits: Limits) -> (Vec<Value>, bool, usize) {
    let root = root.to_owned();
    // Dropping the requesting future leaves the bounded owner responsible for kill and reap.
    tokio::spawn(async move { run(root, limits).await })
        .await
        .unwrap_or_else(|_| (Vec::new(), true, 1))
}
fn command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        command.env_remove(key);
    }
    #[cfg(windows)]
    {
        command.creation_flags(legion_process_ffi::spawn_flags::CREATE_NO_WINDOW);
    }
    command
}
async fn run(root: PathBuf, limits: Limits) -> (Vec<Value>, bool, usize) {
    let deadline = Instant::now() + limits.duration;
    let Ok(mut child) = process::OwnedGit::spawn(command(&root)).await else {
        return (Vec::new(), true, 1);
    };
    let Some(stdout) = child.child.stdout.take() else {
        let _ = child.stop().await;
        return (Vec::new(), true, 1);
    };
    let mut listing = read_records(stdout, limits, deadline).await;
    if listing.incomplete {
        if child.stop().await.is_err() {
            listing.skipped += 1;
        }
    } else if !matches!(tokio::time::timeout_at(deadline,child.finish()).await,Ok(Ok(status)) if status.success())
    {
        listing.incomplete = true;
        listing.skipped += 1;
        let _ = child.stop().await;
    }
    listing.output()
}
async fn read_records(
    mut stdout: impl AsyncRead + Unpin,
    limits: Limits,
    deadline: Instant,
) -> Listing {
    use tokio::io::AsyncReadExt as _;
    let mut listing = Listing::new(limits);
    let mut buffer = [0; 8192];
    loop {
        let length = buffer
            .len()
            .min(limits.bytes.saturating_sub(listing.read_bytes) + 1);
        match tokio::time::timeout_at(deadline, stdout.read(&mut buffer[..length])).await {
            Ok(Ok(0)) => {
                listing.eof();
                break;
            }
            Ok(Ok(count)) => {
                if !listing.feed(&buffer[..count]) {
                    break;
                }
            }
            _ => {
                listing.incomplete = true;
                listing.skipped += 1;
                break;
            }
        }
    }
    listing
}
#[cfg(test)]
#[path = "workspace_walk_git_tests.rs"]
mod tests;
