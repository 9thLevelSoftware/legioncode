#![forbid(unsafe_code)]
//! Write-journaled deliverable persistence (`stage_write` -> `.tmp` -> DB commit -> rename -> `commit_journal`).

use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};

use legion_contracts::workflow_board::{WorkflowBoardRequestError, WorkflowBoardRequestErrorCode};
use legion_persistence::workflow_board_repo::types::StageWriteInput;
use legion_persistence::workflow_board_repo::{
    commit_journal, latest_journal_projection_digest, mark_file_written, note_journal_conflict,
    rollback_journal, stage_write,
};
use legion_workflows::sha256_prefixed;
use rusqlite::Connection;
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::workflow_board_fs::{is_symlink_or_reparse_point, validate_artifact_key_strict};
use crate::workflow_board_types::map_repo_err;

/// One deliverable file write tracked by `workflow_board_write_journal`.
#[derive(Debug, Clone)]
pub(crate) struct JournaledWriteSpec {
    pub key: String,
    pub bytes: Vec<u8>,
    pub expected_digest: String,
    pub revision: Option<i64>,
}

pub(crate) struct StagedEntry {
    pub journal_id: String,
    pub card_dir: PathBuf,
    pub target_path: PathBuf,
    pub staging_path: PathBuf,
    pub previous_digest: Option<String>,
    pub expected_digest: String,
}

fn journal_key_err(msg: impl Into<String>) -> WorkflowBoardRequestError {
    WorkflowBoardRequestError::new(WorkflowBoardRequestErrorCode::InvalidArtifactKey, msg)
}

fn target_path_for_key(card_dir: &Path, key: &str) -> Result<PathBuf, WorkflowBoardRequestError> {
    let safe = validate_artifact_key_strict(key)?;
    let mut out = card_dir.to_path_buf();
    for seg in safe.split('/') {
        out.push(seg);
    }
    Ok(out)
}

fn staging_path_for_key(card_dir: &Path, key: &str, journal_id: &str) -> PathBuf {
    let flat = key.replace('/', "_");
    card_dir.join(format!("{flat}.{journal_id}.tmp"))
}

pub(crate) fn ensure_confined_deliverable_target(
    card_dir: &Path,
    target_path: &Path,
    create_parents: bool,
) -> Result<PathBuf, WorkflowBoardRequestError> {
    let canonical_card_dir = fs::canonicalize(card_dir).map_err(|e| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            format!("Failed to canonicalize card directory: {e}"),
        )
    })?;
    let rel = target_path
        .strip_prefix(card_dir)
        .or_else(|_| target_path.strip_prefix(&canonical_card_dir));
    #[cfg(windows)]
    let rel = rel.or_else(|e| {
        if let Some(plain) = canonical_card_dir
            .to_str()
            .and_then(|s| s.strip_prefix(r"\\?\"))
        {
            return target_path.strip_prefix(Path::new(plain));
        }
        Err(e)
    });
    let rel = rel.map_err(|_| journal_key_err("Deliverable path escapes card directory"))?;
    let mut segs = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => segs.push(s),
            _ => return Err(journal_key_err("Deliverable path contains invalid segment")),
        }
    }
    let Some((file_name, parent_segs)) = segs.split_last() else {
        return Err(journal_key_err("Deliverable path cannot be empty"));
    };

    let mut cur = canonical_card_dir.clone();
    for seg in parent_segs {
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if is_symlink_or_reparse_point(&meta) {
                    return Err(journal_key_err(format!(
                        "Deliverable directory `{}` must not be a symlink or directory junction",
                        cur.display()
                    )));
                }
                if !meta.is_dir() {
                    return Err(journal_key_err(format!(
                        "Deliverable parent `{}` is not a directory",
                        cur.display()
                    )));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if !create_parents {
                    return Ok(target_path.to_path_buf());
                }
                fs::create_dir(&cur).map_err(|err| {
                    WorkflowBoardRequestError::new(
                        WorkflowBoardRequestErrorCode::InternalError,
                        format!("Failed to create deliverable parent dir: {err}"),
                    )
                })?;
            }
            Err(e) => {
                return Err(WorkflowBoardRequestError::new(
                    WorkflowBoardRequestErrorCode::InternalError,
                    format!("Failed to inspect deliverable parent dir: {e}"),
                ));
            }
        }
    }

    let canonical_parent = fs::canonicalize(&cur)
        .map_err(|e| journal_key_err(format!("Failed to canonicalize deliverable parent: {e}")))?;
    if canonical_parent.strip_prefix(&canonical_card_dir).is_err() {
        return Err(journal_key_err(
            "Deliverable parent directory escapes card directory",
        ));
    }
    let leaf = canonical_parent.join(file_name);
    if let Ok(meta) = fs::symlink_metadata(&leaf) {
        if is_symlink_or_reparse_point(&meta) {
            return Err(journal_key_err(
                "Deliverable file must not be a symlink or directory junction",
            ));
        }
        if meta.is_dir() {
            return Err(journal_key_err(
                "Deliverable target path points to a directory",
            ));
        }
    }
    Ok(leaf)
}

fn read_digest_if_file(path: &Path) -> Result<Option<String>, WorkflowBoardRequestError> {
    let read_error = |error: io::Error| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            format!(
                "Could not read workflow artifact `{}`: {error}",
                path.display()
            ),
        )
    };
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(read_error(error)),
    };
    if is_symlink_or_reparse_point(&meta) || !meta.is_file() {
        return Err(journal_key_err(
            "Workflow artifact must be a regular unlinked file",
        ));
    }
    let mut file = fs::File::open(path).map_err(read_error)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(read_error)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(Some(format!("sha256:{}", hex::encode(hasher.finalize()))))
}

pub(crate) fn read_confined_digest_if_file(
    card_dir: &Path,
    target_path: &Path,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let safe_path = ensure_confined_deliverable_target(card_dir, target_path, false)?;
    read_digest_if_file(&safe_path)
}

pub(crate) fn read_confined_utf8_if_file(
    card_dir: &Path,
    target_path: &Path,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let safe_path = ensure_confined_deliverable_target(card_dir, target_path, false)?;
    let Ok(meta) = fs::symlink_metadata(&safe_path) else {
        return Ok(None);
    };
    if is_symlink_or_reparse_point(&meta) || !meta.is_file() {
        return Ok(None);
    }
    Ok(fs::read_to_string(&safe_path).ok())
}

fn is_confined_unlinked_card_dir(card_dir: &Path) -> bool {
    let mut cur = Some(card_dir);
    for _ in 0..3 {
        let Some(dir) = cur else {
            return false;
        };
        let Ok(meta) = fs::symlink_metadata(dir) else {
            return false;
        };
        if is_symlink_or_reparse_point(&meta) || !meta.is_dir() {
            return false;
        }
        cur = dir.parent();
    }
    true
}

fn is_owned_staging_file(journal_id: &str, staging_path: &Path) -> bool {
    staging_path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            journal_id.starts_with("wj-") && name.ends_with(&format!(".{journal_id}.tmp"))
        })
}

pub(crate) fn remove_confined_staging_file(
    card_dir: &Path,
    journal_id: &str,
    staging_path: &Path,
) -> bool {
    if !is_owned_staging_file(journal_id, staging_path) || !is_confined_unlinked_card_dir(card_dir)
    {
        return false;
    }
    let Ok(safe_st) = ensure_confined_deliverable_target(card_dir, staging_path, false) else {
        return false;
    };
    if fs::symlink_metadata(&safe_st)
        .is_ok_and(|meta| !is_symlink_or_reparse_point(&meta) && meta.is_file())
    {
        return fs::remove_file(&safe_st).is_ok();
    }
    false
}

fn cleanup_staged_failure(conn: &Connection, staged: &[StagedEntry], reason: &str, now_iso: &str) {
    for entry in staged {
        remove_confined_staging_file(&entry.card_dir, &entry.journal_id, &entry.staging_path);
        let _ = rollback_journal(conn, &entry.journal_id, Some(reason), now_iso);
    }
}

fn previous_projection_digest(
    conn: &Connection,
    card_id: &str,
    card_dir: &Path,
    target: &Path,
    spec: &JournaledWriteSpec,
) -> Result<Option<String>, WorkflowBoardRequestError> {
    let actual = read_confined_digest_if_file(card_dir, target)?;
    // Runtime card metadata is also refreshed outside the journal, so its journal can lag the disk.
    if spec.key != "card.json"
        && let Some(actual_digest) = actual.as_deref()
        && actual_digest != spec.expected_digest
        && latest_journal_projection_digest(conn, card_id, &target.to_string_lossy())
            .map_err(map_repo_err)?
            .is_some_and(|committed| committed != actual_digest)
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ExternalEditDetected,
            format!(
                "Workflow artifact `{}` has changed from its recorded content. Review it before saving.",
                spec.key
            ),
        ));
    }
    Ok(actual)
}

fn write_staging_contents(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    #[cfg(unix)]
    let result = result.and_then(|()| sync_projection_parent(path));
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

#[cfg(unix)]
fn sync_projection_parent(path: &Path) -> io::Result<()> {
    path.parent()
        .map_or(Ok(()), |parent| fs::File::open(parent)?.sync_all())
}

pub(crate) fn stage_and_write_temp_files(
    conn: &Connection,
    card_id: &str,
    card_dir: &Path,
    writes: &[JournaledWriteSpec],
    now_iso: &str,
) -> Result<Vec<StagedEntry>, WorkflowBoardRequestError> {
    let mut staged = Vec::with_capacity(writes.len());
    for spec in writes {
        if sha256_prefixed(&spec.bytes) != spec.expected_digest {
            let err = WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::ExternalEditDetected,
                format!(
                    "Workflow artifact `{}` has changed from its recorded content. Review it before saving.",
                    spec.key
                ),
            );
            cleanup_staged_failure(conn, &staged, &err.message, now_iso);
            return Err(err);
        }
        let target_and_previous = target_path_for_key(card_dir, &spec.key).and_then(|target| {
            let digest = previous_projection_digest(conn, card_id, card_dir, &target, spec)?;
            Ok((target, digest))
        });
        let (raw_target, prev_digest) = match target_and_previous {
            Ok(previous) => previous,
            Err(err) => {
                cleanup_staged_failure(conn, &staged, &err.message, now_iso);
                return Err(err);
            }
        };
        let journal_id = format!("wj-{}", Uuid::new_v4().simple());
        let staging_path = staging_path_for_key(card_dir, &spec.key, &journal_id);
        let target_str = raw_target.to_string_lossy().into_owned();
        let staging_str = staging_path.to_string_lossy().into_owned();
        if let Err(err) = stage_write(
            conn,
            &StageWriteInput {
                id: &journal_id,
                card_id,
                target_path: &target_str,
                staging_path: Some(&staging_str),
                operation: "write",
                expected_digest: Some(&spec.expected_digest),
                previous_digest: prev_digest.as_deref(),
                revision: spec.revision,
            },
            now_iso,
        ) {
            let mapped = map_repo_err(err);
            cleanup_staged_failure(conn, &staged, &mapped.message, now_iso);
            return Err(mapped);
        }
        let safe_staging = match ensure_confined_deliverable_target(card_dir, &staging_path, false)
        {
            Ok(path) => path,
            Err(err) => {
                let _ = rollback_journal(conn, &journal_id, Some(&err.message), now_iso);
                cleanup_staged_failure(conn, &staged, &err.message, now_iso);
                return Err(err);
            }
        };
        if let Err(err) = write_staging_contents(&safe_staging, &spec.bytes) {
            let _ = rollback_journal(conn, &journal_id, Some(&err.to_string()), now_iso);
            cleanup_staged_failure(conn, &staged, &err.to_string(), now_iso);
            return Err(WorkflowBoardRequestError::new(
                WorkflowBoardRequestErrorCode::InternalError,
                format!(
                    "Failed to write staging deliverable `{}`: {err}",
                    staging_path.display()
                ),
            ));
        }
        staged.push(StagedEntry {
            journal_id,
            card_dir: card_dir.to_path_buf(),
            target_path: raw_target,
            staging_path,
            previous_digest: prev_digest,
            expected_digest: spec.expected_digest.clone(),
        });
    }
    Ok(staged)
}

pub(crate) fn finalize_staged_files(
    conn: &Connection,
    staged: &[StagedEntry],
    now_iso: &str,
) -> Result<(), WorkflowBoardRequestError> {
    for entry in staged {
        if let Err(error) = publish_staged_file(entry) {
            note_journal_conflict(conn, &entry.journal_id, &error.message, now_iso)
                .map_err(map_repo_err)?;
            return Err(error);
        }
        mark_file_written(conn, &entry.journal_id, now_iso).map_err(map_repo_err)?;
        commit_journal(conn, &entry.journal_id, now_iso).map_err(map_repo_err)?;
    }
    Ok(())
}

pub(crate) fn publish_staged_file(entry: &StagedEntry) -> Result<bool, WorkflowBoardRequestError> {
    if !is_confined_unlinked_card_dir(&entry.card_dir) {
        return Err(journal_key_err(
            "Card directory must not traverse a symlink or directory junction",
        ));
    }
    let target_digest = read_confined_digest_if_file(&entry.card_dir, &entry.target_path)?;
    let publish_error = |error| {
        WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::InternalError,
            format!("Could not publish staged workflow artifact: {error}"),
        )
    };
    if target_digest.as_deref() == Some(entry.expected_digest.as_str()) {
        #[cfg(unix)]
        sync_projection_parent(&entry.target_path).map_err(publish_error)?;
        return Ok(remove_confined_staging_file(
            &entry.card_dir,
            &entry.journal_id,
            &entry.staging_path,
        ));
    }
    if target_digest != entry.previous_digest {
        let key = entry
            .target_path
            .strip_prefix(&entry.card_dir)
            .unwrap_or(&entry.target_path);
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ExternalEditDetected,
            format!(
                "Workflow artifact `{}` changed since staging. Preserve the external edit and restore the previously recorded file state before retrying recovery.",
                key.display()
            ),
        ));
    }
    if !is_owned_staging_file(&entry.journal_id, &entry.staging_path)
        || read_confined_digest_if_file(&entry.card_dir, &entry.staging_path)?.as_deref()
            != Some(&entry.expected_digest)
    {
        return Err(WorkflowBoardRequestError::new(
            WorkflowBoardRequestErrorCode::ExternalEditDetected,
            "Staged workflow artifact is missing or has changed. Review the pending projection before retrying recovery.",
        ));
    }
    let safe_target =
        ensure_confined_deliverable_target(&entry.card_dir, &entry.target_path, true)?;
    fs::rename(&entry.staging_path, &safe_target).map_err(publish_error)?;
    #[cfg(unix)]
    sync_projection_parent(&safe_target).map_err(publish_error)?;
    Ok(false)
}

/// Executes staged deliverable writes coordinated with an atomic SQLite commit closure.
pub(crate) fn execute_journaled_writes<F, R>(
    conn: &Connection,
    card_id: &str,
    card_dir: &Path,
    writes: &[JournaledWriteSpec],
    now_iso: &str,
    db_commit: F,
) -> Result<R, WorkflowBoardRequestError>
where
    F: FnOnce(&Connection) -> Result<R, WorkflowBoardRequestError>,
{
    let staged = stage_and_write_temp_files(conn, card_id, card_dir, writes, now_iso)?;
    let outcome = match db_commit(conn) {
        Ok(res) => res,
        Err(err) => {
            cleanup_staged_failure(conn, &staged, &err.message, now_iso);
            return Err(err);
        }
    };
    finalize_staged_files(conn, &staged, now_iso)?;
    Ok(outcome)
}

#[cfg(all(test, windows))]
#[path = "workflow_board_journal_recovery_tests.rs"]
mod recovery_tests;
