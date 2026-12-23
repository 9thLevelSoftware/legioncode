//! VCS RPC handlers (`vcs.*`, `worktreeSetup.cancel`, `review.*`, and delegation to `git.*`).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use legion_protocol::rpc_codec::RpcExit;
use legion_scm::git_ref_cache::read_ref_snapshot;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::process::Command;

use super::{AppState, git_actions, parse_payload, rpc_fail, rpc_fail_obj, vcs_review};

#[path = "vcs_git_refs.rs"]
mod refs;
pub(crate) use refs::current_branch;
use refs::{vcs_create_ref, vcs_init, vcs_switch_ref};

pub(crate) async fn dispatch(state: &Arc<AppState>, tag: &str, payload: Value) -> RpcExit {
    match tag {
        "vcs.pull" => vcs_pull(payload).await,
        "vcs.refreshStatus" => vcs_refresh_status(payload).await,
        "vcs.refreshBranch" => vcs_refresh_branch(payload).await,
        "vcs.listRefs" => vcs_list_refs(payload).await,
        "vcs.createWorktree" => git_actions::vcs_create_worktree(state, payload).await,
        "vcs.removeWorktree" => git_actions::vcs_remove_worktree(payload).await,
        "vcs.createRef" => vcs_create_ref(state, payload).await,
        "vcs.switchRef" => vcs_switch_ref(state, payload).await,
        "vcs.init" => vcs_init(payload).await,
        "worktreeSetup.cancel" => RpcExit::Success {
            value: json!({ "cancelled": false }),
        },
        _ if tag.starts_with("git.") => git_actions::dispatch(state, tag, payload).await,
        "review.getBranchCommits" => vcs_review::get_branch_commits(payload).await,
        "review.getDiffPreview" => vcs_review::get_diff_preview(payload).await,
        "review.getDiffFileContents" => vcs_review::get_diff_file_contents(payload).await,
        _ => rpc_fail(
            "UnsupportedRpcMethod",
            &format!("Unsupported RPC method `{tag}`"),
        ),
    }
}

pub(super) async fn run_git_cmd(cwd: &Path, args: &[&str]) -> Result<String, (String, String)> {
    let out = Command::new("git")
        .current_dir(cwd)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| (format!("git {}", args.join(" ")), e.to_string()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        Err((
            format!("git {}", args.join(" ")),
            if stderr.is_empty() { stdout } else { stderr },
        ))
    }
}

pub(super) fn git_err(op: &str, cwd: &str, detail: &str) -> RpcExit {
    rpc_fail_obj(json!({
        "_tag": "GitCommandError",
        "operation": op,
        "command": op,
        "cwd": cwd,
        "detail": detail,
        "message": format!("{op} failed: {detail}"),
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CwdPayload {
    pub(super) cwd: String,
}

async fn vcs_pull(payload: Value) -> RpcExit {
    let req: CwdPayload = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let cwd = Path::new(&req.cwd);
    let branch = current_branch(cwd)
        .await
        .unwrap_or_else(|| "HEAD".to_owned());
    match run_git_cmd(cwd, &["pull", "--ff-only"]).await {
        Ok(stdout) => {
            let status = if stdout.contains("Already up to date") {
                "skipped_up_to_date"
            } else {
                "pulled"
            };
            RpcExit::Success {
                value: json!({
                    "status": status,
                    "refName": branch,
                    "upstreamRef": Value::Null,
                }),
            }
        }
        Err((op, detail)) => git_err(&op, &req.cwd, &detail),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RefreshStatusPayload {
    cwd: String,
    #[serde(default)]
    local_only: Option<bool>,
}

async fn vcs_refresh_status(payload: Value) -> RpcExit {
    let req: RefreshStatusPayload = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let cwd = Path::new(&req.cwd);
    if !cwd.is_dir()
        || run_git_cmd(cwd, &["rev-parse", "--is-inside-work-tree"])
            .await
            .is_err()
    {
        return RpcExit::Success {
            value: json!({
                "isRepo": false,
                "hasPrimaryRemote": false,
                "isDefaultRef": false,
                "refName": Value::Null,
                "hasWorkingTreeChanges": false,
                "workingTree": { "files": [], "insertions": 0, "deletions": 0 },
                "hasUpstream": false,
                "aheadCount": 0,
                "behindCount": 0,
                "pr": Value::Null,
            }),
        };
    }
    let branch = current_branch(cwd).await;
    let has_origin = run_git_cmd(cwd, &["remote", "get-url", "origin"])
        .await
        .is_ok();
    let files = collect_status_files(cwd).await;
    let (has_upstream, ahead, behind) = match run_git_cmd(
        cwd,
        &["rev-list", "--left-right", "--count", "@{upstream}...HEAD"],
    )
    .await
    {
        Ok(txt) => {
            let mut parts = txt.split_whitespace();
            let b = parts
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let a = parts
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            (true, a, b)
        }
        Err(_) => (false, 0, 0),
    };
    let is_default = matches!(branch.as_deref(), Some("main" | "master"));
    let refs_digest = if req.local_only == Some(true) {
        None
    } else {
        compute_refs_digest(cwd).await
    };
    let mut out = json!({
        "isRepo": true,
        "hasPrimaryRemote": has_origin,
        "isDefaultRef": is_default,
        "refName": branch,
        "hasWorkingTreeChanges": !files.is_empty(),
        "workingTree": { "files": files, "insertions": 0, "deletions": 0 },
        "hasUpstream": has_upstream,
        "aheadCount": ahead,
        "behindCount": behind,
        "pr": Value::Null,
    });
    if let Some(digest) = refs_digest
        && let Some(obj) = out.as_object_mut()
    {
        obj.insert("refsDigest".to_owned(), Value::String(digest));
    }
    RpcExit::Success { value: out }
}

async fn compute_refs_digest(cwd: &Path) -> Option<String> {
    use std::fmt::Write as _;
    let raw = run_git_cmd(cwd, &["rev-parse", "--git-common-dir"])
        .await
        .ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let common_dir = if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else {
        cwd.join(trimmed)
    };
    let snapshot = read_ref_snapshot(&common_dir)?;
    let digest = Sha256::digest(snapshot.as_bytes());
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Some(hex)
}

async fn collect_status_files(cwd: &Path) -> Vec<Value> {
    let status_out = run_git_cmd(cwd, &["status", "--porcelain=v1", "-z"])
        .await
        .unwrap_or_default();
    let mut files = Vec::new();
    for entry in status_out.split('\0').filter(|s| s.len() >= 4) {
        let path = entry[3..].trim();
        if !path.is_empty() {
            files.push(json!({
                "path": path,
                "insertions": 0,
                "deletions": 0,
            }));
        }
    }
    files
}

async fn vcs_refresh_branch(payload: Value) -> RpcExit {
    let req: CwdPayload = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let _ = current_branch(Path::new(&req.cwd)).await;
    RpcExit::Success { value: Value::Null }
}

async fn vcs_list_refs(payload: Value) -> RpcExit {
    let req: CwdPayload = match parse_payload(payload) {
        Ok(p) => p,
        Err(e) => return e,
    };
    let cwd = Path::new(&req.cwd);
    let is_repo = cwd.is_dir()
        && run_git_cmd(cwd, &["rev-parse", "--is-inside-work-tree"])
            .await
            .is_ok();
    let has_remote = is_repo
        && run_git_cmd(cwd, &["remote", "get-url", "origin"])
            .await
            .is_ok();
    let current = if is_repo {
        current_branch(cwd).await
    } else {
        None
    };
    let Ok(out) = run_git_cmd(
        cwd,
        &[
            "for-each-ref",
            "--format=%(refname:short)\t%(refname)\t%(HEAD)\t%(worktreepath)",
            "refs/heads",
            "refs/remotes",
        ],
    )
    .await
    else {
        return RpcExit::Success {
            value: json!({
                "refs": [],
                "isRepo": is_repo,
                "hasPrimaryRemote": has_remote,
                "nextCursor": Value::Null,
                "totalCount": 0,
            }),
        };
    };
    let mut refs = Vec::new();
    for line in out.lines() {
        let mut cols = line.split('\t');
        let short = cols.next().unwrap_or("").trim();
        let full = cols.next().unwrap_or("").trim();
        let head_marker = cols.next().unwrap_or("").trim();
        // Git keeps listing a worktree whose folder was deleted. Rebuilding gives native separators.
        let worktree = cols
            .next()
            .map(|path| Path::new(path).components().collect::<PathBuf>())
            .filter(|path| path.is_dir());
        if short.is_empty() || full.ends_with("/HEAD") {
            continue;
        }
        let is_remote = full.starts_with("refs/remotes/");
        let is_current = !is_remote && (head_marker == "*" || current.as_deref() == Some(short));
        let is_default = matches!(short, "main" | "master");
        refs.push(json!({
            "name": short,
            "current": is_current,
            "isDefault": is_default,
            "isRemote": is_remote,
            "worktreePath": worktree.map(|path| path.to_string_lossy().into_owned()),
        }));
    }
    let total = refs.len();
    RpcExit::Success {
        value: json!({
            "refs": refs,
            "isRepo": is_repo,
            "hasPrimaryRemote": has_remote,
            "nextCursor": Value::Null,
            "totalCount": total,
        }),
    }
}
