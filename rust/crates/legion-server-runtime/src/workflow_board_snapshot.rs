#![forbid(unsafe_code)]
//! Deterministic product snapshot digest computation and automatic evidence staleness binding.
//!
//! Excludes `.legion/workflows/` metadata/briefs/logs so board metadata writes never invalidate
//! product check receipts, review runs, or acceptance observations.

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
    get_card_detail, get_card_planning_detail, invalidate_snapshot_bound_evidence,
    update_card_external_edit_state, update_card_product_snapshot_digest,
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

/// Captures tracked/nonignored Git source, or bounded non-Git source, excluding board metadata.
/// Ignored dependencies, toolchains, and external inputs remain outside this mutable-source boundary.
pub(crate) fn capture_check_source_inputs(
    root: &Path,
) -> Result<String, WorkflowBoardRequestError> {
    let paths = check_source_paths(root)?;
    let mut hasher = Sha256::new();
    let mut remaining = MAX_CHECK_INPUT_BYTES;
    for relative in paths {
        let path = root.join(&relative);
        if fs::symlink_metadata(&path)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            hasher.update(relative.as_os_str().as_encoded_bytes());
            hasher.update(b"\0DELETED\0");
            continue;
        }
        if check_input_kind(root, &relative)? == CheckInputKind::EmptyDirectory {
            hasher.update(relative.as_os_str().as_encoded_bytes());
            hasher.update(b"\0EMPTY_DIRECTORY\0");
            continue;
        }
        let mut file =
            fs::File::open(&path).map_err(|error| incomplete_capture(&relative, error))?;
        let metadata = file
            .metadata()
            .map_err(|error| incomplete_capture(&relative, error))?;
        if metadata.len() > remaining {
            return Err(incomplete_capture(
                &relative,
                "source byte budget exceeded (768 MiB)",
            ));
        }
        hasher.update(relative.as_os_str().as_encoded_bytes());
        hasher.update(b"\0");
        hasher.update(metadata.len().to_le_bytes());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            hasher.update((metadata.permissions().mode() & 0o111).to_le_bytes());
        }
        let mut buffer = [0_u8; 16 * 1024];
        let mut received = 0_u64;
        loop {
            let count = file
                .read(&mut buffer)
                .map_err(|error| incomplete_capture(&relative, error))?;
            if count == 0 {
                break;
            }
            received += count as u64;
            if received > remaining || received > metadata.len() {
                return Err(incomplete_capture(
                    &relative,
                    "source changed during capture or exceeded its byte budget",
                ));
            }
            hasher.update(&buffer[..count]);
        }
        if received != metadata.len() {
            return Err(incomplete_capture(
                &relative,
                "source changed during capture",
            ));
        }
        remaining -= received;
    }
    Ok(format_sha256_prefixed(&hasher.finalize()))
}

pub(crate) fn check_source_paths(
    root: &Path,
) -> Result<BTreeSet<PathBuf>, WorkflowBoardRequestError> {
    let mut paths = BTreeSet::new();
    if is_git_workspace(root) {
        let inventory = run_git(
            root,
            &[
                "ls-files",
                "--cached",
                "--others",
                "--exclude-standard",
                "-z",
                "--",
                ".",
            ],
            &[],
        )
        .map_err(|error| incomplete_capture(root, error))?;
        for entry in inventory
            .split(|&byte| byte == 0)
            .filter(|entry| !entry.is_empty())
        {
            let relative = std::str::from_utf8(entry)
                .map_err(|_| incomplete_capture(root, "source path is not UTF-8"))?;
            if !is_board_metadata_relpath(relative) {
                paths.insert(PathBuf::from(relative));
                require_capture_entry_budget(paths.len(), root)?;
            }
        }
    } else {
        if fs::symlink_metadata(root.join(".git")).is_ok() {
            return Err(incomplete_capture(
                root,
                "Git source inventory is unavailable",
            ));
        }
        collect_check_input_paths(root, &mut paths)?;
    }
    Ok(paths)
}

fn require_capture_entry_budget(
    count: usize,
    path: &Path,
) -> Result<(), WorkflowBoardRequestError> {
    if count > MAX_CHECK_INPUT_ENTRIES {
        Err(incomplete_capture(
            path,
            "source entry budget exceeded (64000 entries)",
        ))
    } else {
        Ok(())
    }
}

fn check_input_kind(
    root: &Path,
    relative: &Path,
) -> Result<CheckInputKind, WorkflowBoardRequestError> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        current.push(component);
        let metadata =
            fs::symlink_metadata(&current).map_err(|error| incomplete_capture(relative, error))?;
        if is_symlink_or_reparse_point(&metadata) {
            return Err(incomplete_capture(
                relative,
                "linked source inputs are unsupported",
            ));
        }
    }
    if current.is_file() {
        return Ok(CheckInputKind::File);
    }
    if current.is_dir() {
        let first = fs::read_dir(&current)
            .map_err(|error| incomplete_capture(relative, error))?
            .next()
            .transpose()
            .map_err(|error| incomplete_capture(relative, error))?;
        if first.is_none() {
            return Ok(CheckInputKind::EmptyDirectory);
        }
    }
    Err(incomplete_capture(
        relative,
        "nonempty submodules/directory inputs and nonregular source inputs are unsupported",
    ))
}

fn collect_check_input_paths(
    root: &Path,
    paths: &mut BTreeSet<PathBuf>,
) -> Result<(), WorkflowBoardRequestError> {
    let mut pending = vec![root.to_path_buf()];
    let mut visited = 0;
    while let Some(directory) = pending.pop() {
        let directory_relative = directory.strip_prefix(root).unwrap_or(&directory);
        let entries = fs::read_dir(&directory)
            .map_err(|error| incomplete_capture(directory_relative, error))?;
        for entry in entries {
            let entry = entry.map_err(|error| incomplete_capture(directory_relative, error))?;
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|error| incomplete_capture(&path, error))?;
            let rel_str = relative
                .to_str()
                .ok_or_else(|| incomplete_capture(relative, "source path is not UTF-8"))?;
            if is_board_metadata_relpath(rel_str) {
                continue;
            }
            visited += 1;
            require_capture_entry_budget(visited, relative)?;
            let metadata =
                fs::symlink_metadata(&path).map_err(|error| incomplete_capture(relative, error))?;
            if metadata.is_dir() && !is_symlink_or_reparse_point(&metadata) {
                pending.push(path);
            } else {
                paths.insert(relative.to_path_buf());
            }
        }
    }
    Ok(())
}

fn incomplete_capture(path: &Path, detail: impl std::fmt::Display) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::InputCaptureIncomplete,
        format!(
            "Source input capture is incomplete at `{}`: {detail}. Resolve the input limitation before rerunning the check.",
            path.to_string_lossy().replace('\\', "/")
        ),
    )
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

    let mut hasher = Sha256::new();
    let head_oid = resolve_commit_oid(ws_root, "HEAD").unwrap_or_else(|| "UNBORN".to_owned());
    hasher.update(b"HEAD\0");
    hasher.update(head_oid.as_bytes());
    hasher.update(b"\0");

    let mut paths = BTreeSet::new();
    if head_oid != "UNBORN"
        && let Ok(raw) = run_git(
            ws_root,
            &["diff", "--no-renames", "-z", "--name-status", "HEAD"],
            &[],
        )
    {
        for p in parse_name_status_z_paths(&raw) {
            if !is_board_metadata_relpath(&p) {
                paths.insert(p);
            }
        }
    }
    if let Ok(raw) = run_git(
        ws_root,
        &["diff", "--cached", "--no-renames", "-z", "--name-status"],
        &[],
    ) {
        for p in parse_name_status_z_paths(&raw) {
            if !is_board_metadata_relpath(&p) {
                paths.insert(p);
            }
        }
    }
    if let Ok(raw) = run_git(
        ws_root,
        &["ls-files", "--others", "--exclude-standard", "-z"],
        &[],
    ) {
        for slice in raw.split(|&b| b == 0) {
            if !slice.is_empty()
                && let Ok(p) = std::str::from_utf8(slice)
                && !is_board_metadata_relpath(p)
            {
                paths.insert(p.to_owned());
            }
        }
    }

    for rel in paths {
        hasher.update(b"FILE\0");
        hasher.update(rel.as_bytes());
        hasher.update(b"\0");
        hash_snapshot_entry(&mut hasher, &ws_root.join(&rel), b"PRESENT\0");
    }

    let digest = hasher.finalize();
    format_sha256_prefixed(&digest)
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
    let current_snap = compute_product_snapshot_digest(ws_root);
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
mod capture_tests {
    use super::*;

    #[test]
    fn check_source_capture_enforces_byte_budget_and_refuses_linked_sources()
    -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        fs::write(root.join("source"), b"source")?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("outside-target", root.join("linked-input"))?;
            let error = capture_check_source_inputs(root)
                .expect_err("linked source must remain unsupported");
            assert_eq!(
                error.code,
                WorkflowBoardRequestErrorCode::InputCaptureIncomplete
            );
            assert!(error.message.contains("linked source inputs"));
        }
        let other = tempfile::tempdir()?;
        fs::File::create(other.path().join("oversized"))?.set_len(MAX_CHECK_INPUT_BYTES + 1)?;
        let error = capture_check_source_inputs(other.path())
            .expect_err("oversized source must be incomplete");
        assert_eq!(
            error.code,
            WorkflowBoardRequestErrorCode::InputCaptureIncomplete
        );
        assert!(error.message.contains("byte budget"));
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    #[test]
    fn dirty_tracked_link_target_and_executable_mode_change_snapshot()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let script = root.join("script");
        let link = root.join("link");
        run_git(root, &["init", "-q"], &[])?;
        run_git(root, &["config", "core.filemode", "true"], &[])?;
        fs::write(&script, b"original")?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o644))?;
        symlink("original-missing-target", &link)?;
        run_git(root, &["add", "script", "link"], &[])?;
        run_git(
            root,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.test",
                "commit",
                "-qm",
                "initial",
            ],
            &[],
        )?;

        fs::write(&script, b"dirty")?;
        fs::remove_file(&link)?;
        symlink("first-missing-target", &link)?;
        let dirty = compute_product_snapshot_digest(root);

        fs::remove_file(&link)?;
        symlink("second-missing-target", &link)?;
        let changed_link = compute_product_snapshot_digest(root);
        assert_ne!(changed_link, dirty);

        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
        assert_ne!(compute_product_snapshot_digest(root), changed_link);
        Ok(())
    }
}
