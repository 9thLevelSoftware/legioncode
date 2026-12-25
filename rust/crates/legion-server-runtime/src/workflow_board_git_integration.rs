use legion_contracts::workflow_board::product::{
    ProductTargetErrorCode, ProductTargetRequestError,
};
use legion_contracts::workflow_board::release::ProductReleaseGitIntegrationProof;
use legion_process_ffi::{
    env::SanitizedChildEnv,
    pipes::PipeSetConfig,
    supervisor::{JobProcessSupervisor, SpawnSpec},
};
use std::collections::BTreeSet;
use std::io::{Read, Write as _};
use std::path::Path;
use std::time::{Duration, Instant};
#[path = "workflow_board_git_integration_conversion.rs"]
mod conversion;
#[path = "workflow_board_git_integration_ref.rs"]
pub(crate) mod integration_ref;
type Result<T> = std::result::Result<T, ProductTargetRequestError>;
fn invalid() -> ProductTargetRequestError {
    ProductTargetRequestError::new(
        ProductTargetErrorCode::InvalidTransition,
        "Git integration could not verify every selected accepted commit at the exact approved source anchor within its bounded local history",
    )
}
pub(super) fn collect(
    root: &Path,
    proof: ProductReleaseGitIntegrationProof,
) -> Result<ProductReleaseGitIntegrationProof> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let git = crate::workflow_board_check_identity::CheckLaunchIdentity::capture(root, "git")
        .map_err(|_| invalid())?
        .program;
    let grafts = tempfile::NamedTempFile::new().map_err(|_| invalid())?;
    let env = environment(grafts.path());
    let target = format!("{}^{{commit}}", proof.anchor_commit);
    let resolved = run_git(
        &git,
        root,
        &[
            "--no-replace-objects",
            "-c",
            "core.commitGraph=false",
            "rev-parse",
            "--verify",
            &target,
        ],
        &env,
        deadline,
    )?;
    if resolved.trim() != proof.anchor_commit {
        return Err(invalid());
    }
    let commits = run_git(
        &git,
        root,
        &[
            "--no-replace-objects",
            "-c",
            "core.commitGraph=false",
            "rev-list",
            "--max-count=10001",
            &proof.anchor_commit,
            "--",
        ],
        &env,
        deadline,
    )?;
    let commits: BTreeSet<_> = commits.lines().collect();
    if commits.len() > 10000
        || proof
            .accepted_changes
            .iter()
            .any(|change| !commits.contains(change.commit_sha.as_str()))
    {
        return Err(invalid());
    }
    Ok(proof)
}
fn run_git(
    git: &Path,
    root: &Path,
    args: &[&str],
    env: &SanitizedChildEnv,
    deadline: Instant,
) -> Result<String> {
    let (code, stdout) = run_git_exit(git, root, args, env, deadline)?;
    if code != 0 {
        return Err(invalid());
    }
    Ok(stdout)
}
fn run_git_exit(
    git: &Path,
    root: &Path,
    args: &[&str],
    env: &SanitizedChildEnv,
    deadline: Instant,
) -> Result<(i32, String)> {
    run_git_input(git, root, args, None, env, deadline)
}
fn run_git_input(
    git: &Path,
    root: &Path,
    args: &[&str],
    input: Option<String>,
    env: &SanitizedChildEnv,
    deadline: Instant,
) -> Result<(i32, String)> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(invalid)?;
    let spec = SpawnSpec::new(git)
        .args(args.iter().copied())
        .cwd(root)
        .env(env.clone())
        .stdio(PipeSetConfig::piped())
        .windows_no_window(true);
    let mut supervisor = JobProcessSupervisor::new().map_err(|_| invalid())?;
    supervisor.set_kill_on_drop(true);
    let (token, mut pipes) = supervisor.spawn(&spec).map_err(|_| invalid())?;
    let stdin = pipes.take_stdin();
    // Written beside the readers: Git answers while it still reads, and either pipe can fill.
    let writer = std::thread::spawn(move || {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            let _ = stdin.write_all(input.as_bytes());
        }
    });
    let stdout = reader(pipes.take_stdout());
    let stderr = reader(pipes.take_stderr());
    let exit = supervisor
        .wait_timeout(token, remaining)
        .map_err(|_| invalid())?;
    if exit.is_none() {
        let _ = supervisor.terminate_child(token);
        let _ = supervisor.terminate_tree(1);
    }
    let stdout = stdout.join().map_err(|_| invalid())?;
    let _ = stderr.join();
    let _ = writer.join();
    if stdout.len() > 1_048_576 {
        return Err(invalid());
    }
    let code = exit.and_then(|status| status.code()).ok_or_else(invalid)?;
    let output = String::from_utf8(stdout).map_err(|_| invalid())?;
    Ok((code, output))
}
fn reader(pipe: Option<std::io::PipeReader>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut result = Vec::new();
        if let Some(mut pipe) = pipe {
            let mut buffer = [0; 8192];
            while let Ok(count) = pipe.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                let available = 1_048_577usize.saturating_sub(result.len());
                result.extend_from_slice(&buffer[..count.min(available)]);
            }
        }
        result
    })
}
fn environment(grafts: &Path) -> SanitizedChildEnv {
    let mut env = SanitizedChildEnv::from_entries(
        std::env::vars().filter(|(key, _)| {
            [
                "PATH",
                "PATHEXT",
                "SYSTEMROOT",
                "WINDIR",
                "TEMP",
                "TMP",
                "HOME",
                "USERPROFILE",
            ]
            .iter()
            .any(|allowed| key.eq_ignore_ascii_case(allowed))
        }),
        cfg!(windows),
    );
    for (key, value) in [
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_OPTIONAL_LOCKS", "0"),
        ("GIT_NO_LAZY_FETCH", "1"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
    ] {
        env.set(key, value);
    }
    env.set("GIT_GRAFT_FILE", grafts.to_string_lossy());
    env.set("GIT_CONFIG_GLOBAL", grafts.to_string_lossy());
    env
}

pub(crate) fn verify_accepted_commit_source(root: &Path, anchor: &str) -> Result<String> {
    capture_source(root, anchor, true)
}

fn capture_source(root: &Path, anchor: &str, allow_board_metadata: bool) -> Result<String> {
    let git = crate::workflow_board_check_identity::CheckLaunchIdentity::capture(root, "git")
        .map_err(|_| invalid())?
        .program;
    let grafts = tempfile::NamedTempFile::new().map_err(|_| invalid())?;
    let env = environment(grafts.path());
    let deadline = Instant::now() + Duration::from_secs(10);
    let top = run_git(
        &git,
        root,
        &["rev-parse", "--show-toplevel"],
        &env,
        deadline,
    )?;
    if root.canonicalize().ok() != Path::new(top.trim()).canonicalize().ok()
        || root.canonicalize().is_err()
    {
        return Err(source_unavailable());
    }
    let head = run_git(
        &git,
        root,
        &[
            "--no-replace-objects",
            "rev-parse",
            "--verify",
            "HEAD^{commit}",
        ],
        &env,
        deadline,
    )?;
    if head.trim() != anchor {
        return Err(invalid());
    }
    let line_endings = conversion::line_ending_settings(root);
    let mut status_args: Vec<&str> = line_endings.iter().map(String::as_str).collect();
    status_args.extend([
        "--no-replace-objects",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.untrackedCache=false",
        "status",
        "--porcelain=v1",
        "--untracked-files=all",
        "--ignore-submodules=none",
    ]);
    if allow_board_metadata {
        status_args.extend(["--", ".", ":(top,exclude).legion/workflows"]);
    }
    let status = run_git(&git, root, &status_args, &env, deadline)?;
    if !status.is_empty() {
        return Err(invalid());
    }
    let tree = run_git(
        &git,
        root,
        &["--no-replace-objects", "ls-tree", "-r", "-z", anchor],
        &env,
        deadline,
    )?;
    let converted =
        super::tree_entries_with_other_bytes(root, &tree).map_err(|_| source_unavailable())?;
    conversion::require_git_stores(&git, root, &converted, &line_endings, &env, deadline)?;
    crate::workflow_board_snapshot::capture_check_source_inputs(root).map_err(|_| invalid())
}

fn source_unavailable() -> ProductTargetRequestError {
    ProductTargetRequestError::new(
        ProductTargetErrorCode::InvalidTransition,
        "Exact Git source proof requires complete regular files whose content, as Git would store it, and modes match the candidate tree; files with a custom Git filter, symlinks and submodules are unavailable in this boundary.",
    )
}
