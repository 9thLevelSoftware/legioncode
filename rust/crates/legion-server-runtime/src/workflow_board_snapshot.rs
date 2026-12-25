#![forbid(unsafe_code)]
//! Deterministic product snapshot digest computation and automatic evidence staleness binding.
//!
//! Excludes `.legion/workflows/` metadata/briefs/logs so board metadata writes never invalidate
//! product check receipts, review runs, or acceptance observations.

#[path = "workflow_board_snapshot_source_capture.rs"]
mod source_capture;
pub(crate) use source_capture::{capture_check_source_inputs, check_source_paths};

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_persistence::workflow_board_repo::check_source_captures::{
    current_check_runner_captures, has_current_source_captures, reconcile_workflow_source_captures,
    stale_check_runner_captures,
};
use legion_persistence::workflow_board_repo::review_source_captures::has_current_review_source_captures;
use legion_persistence::workflow_board_repo::{
    accepted_product_snapshot, get_card_detail, get_card_planning_detail,
    invalidate_snapshot_bound_evidence, update_card_external_edit_state,
    update_card_product_snapshot_digest,
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::git_checkpoints_cli::{is_git_workspace, resolve_commit_oid, run_git};
use crate::workflow_board_check_identity::CheckLaunchIdentity;
use crate::workflow_board_checks::sync_card_json_file;
use crate::workflow_board_fs::{
    is_git_segment, is_symlink_or_reparse_point, resolve_card_workspace_root,
    resolve_confined_card_dir_if_exists,
};
use crate::workflow_board_journal::read_confined_digest_if_file;
use crate::workflow_board_recovery::{reconcile_card_external_edits, verify_disk_task_contracts};
use crate::workflow_board_render::parse_stored_spec_fields;
use crate::workflow_board_types::map_repo_err;

const MAX_CHECK_INPUT_ENTRIES: usize = 64_000;
const MAX_CHECK_INPUT_BYTES: u64 = 768 * 1024 * 1024;
const NON_GIT_SNAPSHOT_DEPTH: usize = 6;

/// Checks durable source bindings only at explicit verification and acceptance boundaries.
pub(crate) fn reconcile_evidence_source_captures(
    conn: &Connection,
    card_id: &str,
    root: &Path,
    now: &str,
    notify_project: &impl Fn(&str),
) -> Result<bool, WorkflowBoardRequestError> {
    if !has_current_source_captures(conn, card_id).map_err(map_repo_err)?
        && !has_current_review_source_captures(conn, card_id).map_err(map_repo_err)?
    {
        return Ok(false);
    }
    let capture = capture_check_source_inputs(root);
    let source_changed =
        reconcile_workflow_source_captures(conn, card_id, capture.as_deref().ok(), now)
            .map_err(map_repo_err)?;
    let runner_changed = if capture.is_ok() {
        reconcile_check_runner_captures(conn, card_id, root, now)?
    } else {
        false
    };
    let changed = source_changed || runner_changed;
    if changed {
        let card = get_card_detail(conn, card_id).map_err(map_repo_err)?;
        notify_project(&card.card.project_id);
        if let Some(card_dir) = resolve_confined_card_dir_if_exists(root, card_id)? {
            sync_card_json_file(&card_dir, &card.card)?;
        }
    }
    capture.map(|_| changed)
}

fn reconcile_check_runner_captures(
    conn: &Connection,
    card_id: &str,
    root: &Path,
    now: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    let mut current_programs = HashMap::new();
    let mut stale = Vec::new();
    for stored in current_check_runner_captures(conn, card_id).map_err(map_repo_err)? {
        let first_arg = serde_json::from_str::<Vec<String>>(&stored.argv_json)
            .ok()
            .and_then(|argv| argv.into_iter().next());
        let current = first_arg.and_then(|program| {
            current_programs
                .entry(program)
                .or_insert_with_key(|program| {
                    CheckLaunchIdentity::capture(root, program)
                        .ok()
                        .map(|identity| identity.digest)
                })
                .clone()
        });
        if current.as_deref() != Some(stored.runner_digest.as_str())
            || !crate::workflow_board_immutable_route::is_current(
                conn,
                card_id,
                &stored.check_id,
                root,
            )?
        {
            stale.push(stored.check_id);
        }
    }
    stale_check_runner_captures(conn, card_id, &stale, now).map_err(map_repo_err)
}

#[derive(PartialEq)]
enum CheckInputKind {
    File,
    EmptyDirectory,
}

/// Returns `true` when `rel_path` belongs to `.legion/workflows/` or `.git/` board metadata.
pub(crate) fn is_board_metadata_relpath(rel_path: &str) -> bool {
    let norm = rel_path.trim().replace('\\', "/");
    let clean = norm.strip_prefix("./").unwrap_or(&norm);
    clean == ".legion/workflows"
        || clean.starts_with(".legion/workflows/")
        || clean.split('/').any(is_git_segment)
}

/// Resolves the current git `HEAD` commit SHA when `ws_root` is a git worktree with a commit.
pub(crate) fn resolve_head_commit_sha(ws_root: &Path) -> Option<String> {
    if !ws_root.is_dir() || !is_git_workspace(ws_root) {
        return None;
    }
    resolve_commit_oid(ws_root, "HEAD")
}

/// Computes a deterministic `sha256:...` product snapshot digest for `ws_root`,
/// hashing `HEAD` OID, tracked changes, and untracked files **excluding** `.legion/workflows/`.
pub(crate) fn compute_product_snapshot_digest(ws_root: &Path) -> String {
    if !ws_root.is_dir() || !is_git_workspace(ws_root) {
        return compute_non_git_snapshot_digest(ws_root);
    }
    snapshot_digest_from_base(ws_root, resolve_commit_oid(ws_root, "HEAD").as_deref())
}

/// Hashes the files on disk as changes on top of `base`, or on top of nothing before a first commit.
fn snapshot_digest_from_base(ws_root: &Path, base: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"HEAD\0");
    hasher.update(base.unwrap_or("UNBORN").as_bytes());
    hasher.update(b"\0");

    let mut paths = BTreeSet::new();
    let diff = ["diff", "--no-renames", "-z", "--name-status"];
    let mut changes = Vec::new();
    if let Some(base) = base {
        changes.push([&diff[..], &[base]].concat());
        changes.push([&diff[..], &["--cached", base]].concat());
    }
    for args in changes {
        if let Ok(raw) = run_git(ws_root, &args, &[]) {
            paths.extend(parse_name_status_z_paths(&raw));
        }
    }
    let mut listing = vec!["ls-files", "--others", "--exclude-standard", "-z"];
    if base.is_none() {
        listing.push("--cached");
    }
    if let Ok(raw) = run_git(ws_root, &listing, &[]) {
        paths.extend(
            raw.split(|&b| b == 0)
                .filter(|slice| !slice.is_empty())
                .filter_map(|slice| std::str::from_utf8(slice).ok())
                .map(str::to_owned),
        );
    }
    paths.retain(|path| !is_board_metadata_relpath(path));

    for rel in paths {
        hasher.update(b"FILE\0");
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hash_snapshot_entry(&mut hasher, &ws_root.join(&rel), b"PRESENT\0");
    }

    let digest = hasher.finalize();
    format_sha256_prefixed(&digest)
}

/// Computes a card's live snapshot digest. An accepted card keeps its accepted digest while `HEAD`
/// is one commit of exactly the accepted files: the base moved, the accepted content did not.
pub(crate) fn card_product_snapshot_digest(
    conn: &Connection,
    card_id: &str,
    ws_root: &Path,
) -> Result<String, WorkflowBoardRequestError> {
    let current = compute_product_snapshot_digest(ws_root);
    match accepted_product_snapshot(conn, card_id).map_err(map_repo_err)? {
        Some(accepted) if accepted != current && head_commits_snapshot(ws_root, &accepted) => {
            Ok(accepted)
        }
        _ => Ok(current),
    }
}

fn head_commits_snapshot(ws_root: &Path, accepted: &str) -> bool {
    let Some(head) = resolve_head_commit_sha(ws_root) else {
        return false;
    };
    let parent = resolve_commit_oid(ws_root, &format!("{head}^"));
    snapshot_digest_from_base(ws_root, parent.as_deref()) == accepted
        && worktree_matches_commit(ws_root, &head)
        && resolve_head_commit_sha(ws_root).as_deref() == Some(head.as_str())
}

/// Requires every file outside board metadata to be in `commit` with the content git would store.
fn worktree_matches_commit(ws_root: &Path, commit: &str) -> bool {
    let is_clean = |env: &[(&str, &str)]| {
        run_git(
            ws_root,
            &[
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.untrackedCache=false",
                "status",
                "--porcelain=v1",
                "--untracked-files=all",
                "--ignore-submodules=none",
                "--",
                ":(top)",
                ":(exclude).legion/workflows",
            ],
            env,
        )
        .is_ok_and(|status| status.is_empty())
    };
    let hides_edits = run_git(ws_root, &["ls-files", "-v", "-z"], &[]).map_or(true, |entries| {
        entries
            .split(|&byte| byte == 0)
            .filter_map(|entry| entry.first())
            .any(|tag| tag.is_ascii_lowercase() || *tag == b'S')
    });
    if !hides_edits && is_clean(&[]) {
        return true;
    }
    // The real index can hide edits, or lag HEAD while `git commit` finishes; a fresh one does neither.
    let Ok(directory) = tempfile::tempdir() else {
        return false;
    };
    let index = directory
        .path()
        .join("index")
        .to_string_lossy()
        .into_owned();
    let env = [("GIT_INDEX_FILE", index.as_str())];
    run_git(ws_root, &["read-tree", commit], &env).is_ok() && is_clean(&env)
}

fn hash_snapshot_entry(hasher: &mut Sha256, path: &Path, present_marker: &[u8]) {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) => {
            hasher.update(if error.kind() == std::io::ErrorKind::NotFound {
                b"DELETED\0".as_slice()
            } else {
                b"UNREADABLE_METADATA\0"
            });
            return;
        }
    };
    if is_symlink_or_reparse_point(&meta) {
        hasher.update(b"LINK\0");
        match fs::read_link(path) {
            Ok(target) => hash_size_and_bytes(hasher, target.as_os_str().as_encoded_bytes()),
            Err(_) => hasher.update(b"UNREADABLE_LINK\0"),
        }
    } else if meta.is_file() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let execute_bits = meta.permissions().mode() & 0o111;
            if execute_bits != 0 {
                hasher.update(b"EXECUTABLE\0");
                hasher.update(execute_bits.to_le_bytes());
            }
        }
        match fs::read(path) {
            Ok(bytes) => {
                hasher.update(present_marker);
                hash_size_and_bytes(hasher, &bytes);
            }
            Err(_) => hasher.update(b"UNREADABLE_FILE\0"),
        }
    } else {
        hasher.update(b"OTHER_FILE_TYPE\0");
    }
}

fn hash_size_and_bytes(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn format_sha256_prefixed(digest: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity("sha256:".len() + digest.len() * 2);
    hex.push_str("sha256:");
    for b in digest {
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

fn parse_name_status_z_paths(raw: &[u8]) -> Vec<String> {
    let tokens: Vec<&[u8]> = raw.split(|&b| b == 0).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        if !tokens[i].is_empty()
            && !tokens[i + 1].is_empty()
            && let Ok(p) = std::str::from_utf8(tokens[i + 1])
        {
            out.push(p.to_owned());
        }
        i += 2;
    }
    out
}

fn compute_non_git_snapshot_digest(ws_root: &Path) -> String {
    let mut files = BTreeSet::new();
    collect_non_git_files(ws_root, ws_root, 0, &mut files);
    let mut hasher = Sha256::new();
    hasher.update(b"NONGIT\0");
    for rel in files {
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hash_snapshot_entry(&mut hasher, &ws_root.join(&rel), b"");
    }
    let digest = hasher.finalize();
    format_sha256_prefixed(&digest)
}

fn collect_non_git_files(base: &Path, dir: &Path, depth: usize, out: &mut BTreeSet<String>) {
    if depth > NON_GIT_SNAPSHOT_DEPTH {
        if let Ok(relative) = dir.strip_prefix(base) {
            out.insert(relative.to_string_lossy().replace('\\', "/"));
        }
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        if let Ok(relative) = dir.strip_prefix(base) {
            out.insert(relative.to_string_lossy().replace('\\', "/"));
        }
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(base) else {
            continue;
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if is_board_metadata_relpath(&rel_str) {
            continue;
        }
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() && !is_symlink_or_reparse_point(&meta) => {
                collect_non_git_files(base, &path, depth + 1, out);
            }
            Ok(meta) if meta.is_file() || is_symlink_or_reparse_point(&meta) => {
                out.insert(rel_str);
            }
            Err(_) => {
                out.insert(rel_str);
            }
            Ok(_) => {}
        }
    }
}

/// Synchronizes `product_snapshot_digest` on `card_id` and invalidates bound checks/review/AC
/// evidence whenever the workspace product snapshot has drifted.
pub(crate) fn sync_product_snapshot_and_invalidate(
    conn: &Connection,
    card_id: &str,
    ws_root: &Path,
    now_iso: &str,
) -> Result<(String, bool), WorkflowBoardRequestError> {
    let current_snap = card_product_snapshot_digest(conn, card_id, ws_root)?;
    let detail = get_card_detail(conn, card_id).map_err(map_repo_err)?;
    let changed = detail.card.product_snapshot_digest.as_deref() != Some(current_snap.as_str());
    let mut staled = false;
    if changed {
        if detail.card.product_snapshot_digest.is_some() {
            let count = invalidate_snapshot_bound_evidence(
                conn,
                card_id,
                &current_snap,
                "product_snapshot_changed",
                now_iso,
            )
            .map_err(map_repo_err)?;
            staled = count > 0;
        }
        update_card_product_snapshot_digest(conn, card_id, &current_snap, now_iso)
            .map_err(map_repo_err)?;
    }
    Ok((current_snap, staled))
}

/// Runs external deliverable edit reconciliation plus product snapshot drift detection for M3 cards.
pub(crate) fn reconcile_card_and_snapshot(
    conn: &Connection,
    card_id: &str,
    ws_root: &Path,
    now_iso: &str,
) -> Result<(bool, String), WorkflowBoardRequestError> {
    let ext_invalidated = reconcile_card_external_edits(conn, card_id, now_iso)?;
    let (snap, snap_staled) =
        sync_product_snapshot_and_invalidate(conn, card_id, ws_root, now_iso)?;
    Ok((ext_invalidated || snap_staled, snap))
}

/// Resets `external_edit_state` from `'deliverable_stale'` to `'clean'` once all persisted
/// spec and plan deliverables match their files on disk.
pub(crate) fn clear_deliverable_stale_if_clean(
    conn: &Connection,
    card_id: &str,
    now_iso: &str,
) -> Result<bool, WorkflowBoardRequestError> {
    let planning = get_card_planning_detail(conn, card_id).map_err(map_repo_err)?;
    let detail = &planning.card_detail;
    if detail.card.external_edit_state.as_deref() != Some("deliverable_stale") {
        return Ok(false);
    }
    let ws_root = resolve_card_workspace_root(conn, &detail.card)?;
    let Some(card_dir) = resolve_confined_card_dir_if_exists(&ws_root, card_id)? else {
        return Ok(false);
    };
    if let Some(ref sd) = detail.card.spec_digest
        && read_confined_digest_if_file(&card_dir, &card_dir.join("spec.md"))?.as_deref()
            != Some(sd.as_str())
    {
        return Ok(false);
    }
    let wf_dg = detail
        .approvals
        .iter()
        .find(|a| a.gate == "spec" && a.status == "valid")
        .and_then(|a| a.wireframes_digest.as_deref())
        .or(detail.card.wireframes_digest.as_deref());
    if let Some(dg) = wf_dg {
        let fields = parse_stored_spec_fields(&detail.card.spec_json);
        let wf_key = fields
            .wireframes_index
            .as_deref()
            .unwrap_or("wireframes/index.html");
        let wf_path = wf_key.split('/').fold(card_dir.clone(), |p, s| p.join(s));
        if read_confined_digest_if_file(&card_dir, &wf_path)
            .ok()
            .flatten()
            .as_deref()
            != Some(dg)
        {
            return Ok(false);
        }
    }
    if let Some(ref pd) = detail.card.plan_digest {
        if read_confined_digest_if_file(&card_dir, &card_dir.join("plan.md"))?.as_deref()
            != Some(pd.as_str())
        {
            return Ok(false);
        }
        if let Some(ref dd) = detail.card.design_digest
            && read_confined_digest_if_file(&card_dir, &card_dir.join("design.md"))?.as_deref()
                != Some(dd.as_str())
        {
            return Ok(false);
        }
        if !verify_disk_task_contracts(&card_dir, card_id, &planning) {
            return Ok(false);
        }
    }
    update_card_external_edit_state(conn, card_id, "clean", None, now_iso).map_err(map_repo_err)?;
    Ok(true)
}

pub(crate) fn clear_deliverable_stale_if_clean_and_reload(
    conn: &Connection,
    card_id: &str,
    current: legion_persistence::workflow_board_repo::types_m2::CardPlanningDetail,
    now_iso: &str,
) -> Result<
    legion_persistence::workflow_board_repo::types_m2::CardPlanningDetail,
    WorkflowBoardRequestError,
> {
    if clear_deliverable_stale_if_clean(conn, card_id, now_iso)? {
        get_card_planning_detail(conn, card_id).map_err(map_repo_err)
    } else {
        Ok(current)
    }
}

#[cfg(test)]
#[path = "workflow_board_snapshot/capture_tests.rs"]
mod capture_tests;

#[cfg(all(test, unix))]
#[path = "workflow_board_snapshot/tests.rs"]
mod tests;
