//! Keeps the last scan of each mapped folder, and decides when it can be reused.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use legion_architecture::{AnalysisOptions, ArchitectureSnapshot};

use crate::architecture_service::ArchitectureRequestError;

/// Which earlier scan answers a request instead of a new one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reuse {
    /// The last one, whatever its age.
    Last,
    /// One from the last 30 seconds.
    Recent,
    /// The last one, if no source file changed since.
    Unchanged,
    /// Only one that started after the request did.
    Never,
}

struct CachedSnapshot {
    snapshot: Arc<ArchitectureSnapshot>,
    /// Taken before the scan, so a file written while it ran counts as changed.
    fingerprint: String,
    captured: Instant,
}

type SnapshotKey = (PathBuf, Option<PathBuf>);
type RootSnapshot = Arc<RootState>;

#[derive(Default)]
struct RootState {
    /// Held for a whole scan, so `latest` stays readable meanwhile.
    scan: Mutex<()>,
    latest: Mutex<Option<CachedSnapshot>>,
}

fn root_snapshot(key: SnapshotKey) -> Result<RootSnapshot, ArchitectureRequestError> {
    static SNAPSHOTS: OnceLock<Mutex<BTreeMap<SnapshotKey, RootSnapshot>>> = OnceLock::new();
    let mut roots = SNAPSHOTS
        .get_or_init(|| Mutex::new(BTreeMap::new()))
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?;
    if roots.len() >= 4 && !roots.contains_key(&key) {
        let unused = roots
            .iter()
            .filter(|(_, value)| Arc::strong_count(value) == 1)
            .filter_map(|(key, value)| {
                value.latest.try_lock().ok().map(|cached| {
                    (
                        key.clone(),
                        cached.as_ref().map(|snapshot| snapshot.captured),
                    )
                })
            })
            .min_by_key(|(_, captured)| *captured)
            .map(|(key, _)| key);
        if let Some(unused) = unused {
            roots.remove(&unused);
        }
    }
    Ok(Arc::clone(
        roots
            .entry(key)
            .or_insert_with(|| Arc::new(RootState::default())),
    ))
}

pub(crate) fn cached_snapshot(
    root: &Path,
    options: &AnalysisOptions,
    reuse: Reuse,
) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
    cached_snapshot_cancellable(root, options, reuse, None)
}

pub(crate) fn cached_snapshot_cancellable(
    root: &Path,
    options: &AnalysisOptions,
    reuse: Reuse,
    cancellation: Option<&AtomicBool>,
) -> Result<Arc<ArchitectureSnapshot>, ArchitectureRequestError> {
    let requested = Instant::now();
    let cancelled = || cancellation.is_some_and(|flag| flag.load(Ordering::Relaxed));
    if cancelled() {
        return Err(ArchitectureRequestError::new(
            "cancelled",
            "Architecture analysis was cancelled",
        ));
    }
    let state = root_snapshot((root.to_path_buf(), options.cache_dir.clone()))?;
    let latest = || {
        state
            .latest
            .lock()
            .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))
    };
    // Answered without the scan lock, so the map stays usable while a rescan runs.
    if reuse == Reuse::Last
        && let Some(last) = latest()?.as_ref()
    {
        return Ok(Arc::clone(&last.snapshot));
    }
    let _scan = state
        .scan
        .lock()
        .map_err(|error| ArchitectureRequestError::new("internal_error", error.to_string()))?;
    if cancelled() {
        return Err(ArchitectureRequestError::new(
            "cancelled",
            "Architecture analysis was cancelled",
        ));
    }
    if let Some(last) = latest()?.as_ref()
        && (last.captured >= requested
            || match reuse {
                Reuse::Last => true,
                Reuse::Recent => last.captured.elapsed() < Duration::from_secs(30),
                Reuse::Unchanged | Reuse::Never => false,
            })
    {
        return Ok(Arc::clone(&last.snapshot));
    }
    // From the start, because a check asked for during a scan must see files written since then.
    let captured = Instant::now();
    let fingerprint = legion_architecture::source_fingerprint(root, options)
        .map_err(|error| ArchitectureRequestError::new("analysis_failed", error.to_string()))?;
    if reuse == Reuse::Unchanged
        && let Some(last) = latest()?.as_ref()
        && last.fingerprint == fingerprint
    {
        return Ok(Arc::clone(&last.snapshot));
    }
    let snapshot = Arc::new(
        legion_architecture::analyze_with_cancellation(root, options, &cancelled)
            .map_err(|error| ArchitectureRequestError::new("analysis_failed", error.to_string()))?,
    );
    *latest()? = Some(CachedSnapshot {
        snapshot: Arc::clone(&snapshot),
        fingerprint,
        captured,
    });
    Ok(snapshot)
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    #[test]
    fn workspace_analysis_locks_are_independent() -> Result<(), Box<dyn std::error::Error>> {
        let temporary = tempfile::tempdir()?;
        let first = root_snapshot((temporary.path().join("first"), None)).map_err(|e| e.message)?;
        let locked = first.scan.lock().map_err(|_| "first lock")?;
        let same = root_snapshot((temporary.path().join("first"), None)).map_err(|e| e.message)?;
        assert!(Arc::ptr_eq(&first, &same));
        let second =
            root_snapshot((temporary.path().join("second"), None)).map_err(|e| e.message)?;
        assert!(second.scan.try_lock().is_ok());
        // A running scan must not block readers of the last one.
        assert!(first.latest.try_lock().is_ok());
        drop(locked);
        Ok(())
    }
}
