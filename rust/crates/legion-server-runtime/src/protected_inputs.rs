#![forbid(unsafe_code)]
//! Protected verification input (`verification.inputs`) checksumming, tamper detection,
//! and scrubbed `PATH`/`PATHEXT` executable resolution for `ouroboros`-grade check integrity.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use legion_persistence::workflow_board_repo::types_m2::CardPlanningDetail;
use legion_workflows::sha256_prefixed;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::workflow_board_diff_glob::{
    normalize_rel, path_matches_pattern, read_worktree_file_digest,
};
use crate::workflow_board_fs::{is_git_segment, is_symlink_or_reparse_point};
use crate::workflow_board_journal::ensure_confined_deliverable_target;

/// Default Windows executable extensions when `PATHEXT` is unset or empty (`PATHEXT=""`).
#[cfg(windows)]
const DEFAULT_WINDOWS_PATHEXT: &[&str] = &[".com", ".exe", ".bat", ".cmd"];

/// Default workspace config files treated as verification inputs when present on disk.
const STANDING_VERIFICATION_CONFIGS: &[&str] = &[
    "tsconfig.json",
    "tsconfig.base.json",
    "oxlint.json",
    ".oxlintrc.json",
    "vitest.config.ts",
    "vitest.config.mts",
    "vite.config.ts",
    ".harness/policy.json",
];

/// Persisted snapshot of protected `verification.inputs` digests captured before candidate verification.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtectedVerificationManifest {
    /// Captured relative path -> `sha256:...` digest (`None` when absent at capture time).
    pub inputs: BTreeMap<String, Option<String>>,
    ///Explicitly declared `verification.inputs` paths from contract/baseline metadata.
    #[serde(default)]
    pub declared_inputs: Vec<String>,
    /// ISO-8601 capture timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captured_at: Option<String>,
}

/// Outcome of verifying protected verification inputs in a candidate workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationInputCheckOutcome {
    /// Total protected verification input files checked.
    pub checked_count: usize,
    /// Relative paths whose content or presence drifted since baseline capture.
    pub tampered_paths: Vec<String>,
}

impl VerificationInputCheckOutcome {
    /// Returns `true` when zero protected verification inputs were modified or deleted.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.tampered_paths.is_empty()
    }

    /// Formats an actionable error message for agents and check receipts when tampering is detected.
    #[must_use]
    pub fn format_tamper_message(&self) -> Option<String> {
        if self.tampered_paths.is_empty() {
            return None;
        }
        Some(format!(
            "Protected verification.inputs tampered ({}): {}. Do instead: revert changes to protected test/lint/config files and fix product code within allowed contract paths.",
            self.tampered_paths.len(),
            self.tampered_paths.join(", ")
        ))
    }
}

/// Resolves `program` against `base_env`'s `PATH` and `PATHEXT` (falling back to `.com;.exe;.bat;.cmd`
/// when `PATHEXT` is missing or empty on Windows) without invoking a shell.
#[must_use]
pub fn resolve_safe_executable(program: &str, base_env: &[(String, String)]) -> PathBuf {
    let p = Path::new(program);
    if p.components().count() > 1 || p.is_absolute() {
        return p.to_path_buf();
    }
    let Some((_, path_val)) = base_env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
    else {
        return p.to_path_buf();
    };
    #[cfg(windows)]
    let exts: Vec<String> = {
        let configured: Vec<String> = base_env
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATHEXT"))
            .into_iter()
            .flat_map(|(_, val)| val.split(';'))
            .map(str::trim)
            .filter(|ext| !ext.is_empty())
            .map(|ext| {
                let lower = ext.to_ascii_lowercase();
                if lower.starts_with('.') {
                    lower
                } else {
                    format!(".{lower}")
                }
            })
            .collect();
        if configured.is_empty() {
            DEFAULT_WINDOWS_PATHEXT
                .iter()
                .map(|s| (*s).to_owned())
                .collect()
        } else {
            configured
        }
    };
    for dir in std::env::split_paths(path_val) {
        #[cfg(windows)]
        if p.extension().is_none() {
            for ext in &exts {
                let candidate = dir.join(format!("{program}{ext}"));
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
        let plain = dir.join(program);
        if plain.is_file() {
            return plain;
        }
    }
    p.to_path_buf()
}

struct TaskFileScope {
    allowed: Vec<String>,
    forbidden: Vec<String>,
}

impl TaskFileScope {
    fn permits(&self, rel: &str) -> bool {
        matches_any(rel, &self.allowed) && !matches_any(rel, &self.forbidden)
    }

    fn names_exactly(&self, rel: &str) -> bool {
        self.permits(rel) && self.allowed.iter().any(|pat| normalize_rel(pat) == rel)
    }
}

fn matches_any(rel: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|pat| path_matches_pattern(rel, pat))
}

/// `filesForbidden` limits one task, so it does not protect a file another task may edit. A
/// standing config that any task forbids is released only by a task that names it exactly.
fn plan_permits(rel: &str, scopes: &[TaskFileScope]) -> bool {
    if STANDING_VERIFICATION_CONFIGS.contains(&rel)
        && scopes
            .iter()
            .any(|scope| matches_any(rel, &scope.forbidden))
    {
        return scopes.iter().any(|scope| scope.names_exactly(rel));
    }
    scopes.iter().any(|scope| scope.permits(rel))
}

/// Discovers protected `verification.inputs` for `planning` in `ws_root`, excluding paths a
/// planned task may edit unless they are explicitly listed in `verification.inputs`.
#[must_use]
pub fn collect_protected_verification_inputs(
    ws_root: &Path,
    planning: Option<&CardPlanningDetail>,
    extra_declared: &[String],
) -> (Vec<String>, BTreeMap<String, Option<String>>) {
    let mut declared = BTreeSet::new();
    let mut scopes = Vec::new();
    let mut candidate_paths = BTreeSet::new();

    for raw in extra_declared {
        let norm = normalize_rel(raw);
        if is_safe_rel(&norm) {
            declared.insert(norm.clone());
            candidate_paths.insert(norm);
        }
    }

    if let Some(plan) = planning {
        extract_json_verification_inputs(&plan.card_detail.card.spec_json, &mut declared);
        if let Some(ref pj) = plan.card_detail.card.plan_json {
            extract_json_verification_inputs(pj, &mut declared);
        }
        if let Some(ref pd) = plan.plan_design {
            extract_json_verification_inputs(&pd.strategy_metadata_json, &mut declared);
        }
        for task in &plan.tasks {
            let scope = TaskFileScope {
                allowed: serde_json::from_str(&task.files_allowed_json).unwrap_or_default(),
                forbidden: serde_json::from_str(&task.files_forbidden_json).unwrap_or_default(),
            };
            scopes.push(scope);
            if let Some(ref notes) = task.notes {
                extract_json_verification_inputs(notes, &mut declared);
            }
        }
        for pat in scopes.iter().flat_map(|scope| &scope.forbidden) {
            let norm = normalize_rel(pat);
            if !norm.contains('*')
                && !norm.contains('?')
                && is_safe_rel(&norm)
                && !plan_permits(&norm, &scopes)
            {
                declared.insert(norm);
            }
        }
        for chk in &plan.planned_checks {
            if let Ok(argv) = serde_json::from_str::<Vec<String>>(&chk.argv_json) {
                for arg in argv.iter().skip(1) {
                    let norm = normalize_rel(arg);
                    if is_safe_rel(&norm) && is_regular_workspace_file(ws_root, &norm) {
                        candidate_paths.insert(norm);
                    }
                }
            }
        }
    }

    for cfg in STANDING_VERIFICATION_CONFIGS {
        if is_regular_workspace_file(ws_root, cfg) {
            candidate_paths.insert((*cfg).to_owned());
        }
    }
    for d in &declared {
        candidate_paths.insert(d.clone());
    }

    let mut digests = BTreeMap::new();
    for rel in candidate_paths {
        if !declared.contains(&rel) && plan_permits(&rel, &scopes) {
            continue;
        }
        digests.insert(rel.clone(), read_worktree_file_digest(ws_root, &rel));
    }

    (declared.into_iter().collect(), digests)
}

/// Captures and persists `.legion/workflows/<card-id>/verification-inputs.json` for `card_dir`.
pub fn capture_and_save_verification_manifest(
    ws_root: &Path,
    card_dir: &Path,
    planning: Option<&CardPlanningDetail>,
    extra_declared: &[String],
    now_iso: &str,
) -> Option<ProtectedVerificationManifest> {
    let (declared_inputs, inputs) =
        collect_protected_verification_inputs(ws_root, planning, extra_declared);
    let manifest = ProtectedVerificationManifest {
        inputs,
        declared_inputs,
        captured_at: Some(now_iso.to_owned()),
    };
    let target = card_dir.join("verification-inputs.json");
    let safe = ensure_confined_deliverable_target(card_dir, &target, true).ok()?;
    let bytes = serde_json::to_vec_pretty(&manifest).ok()?;
    fs::write(safe, bytes).ok()?;
    Some(manifest)
}

/// Refreshes `verification-inputs.json` for an updated or approved plan.
pub fn refresh_plan_verification_manifest(
    ws_root: &Path,
    card_dir: &Path,
    planning: &CardPlanningDetail,
    now_iso: &str,
) {
    let _ = capture_and_save_verification_manifest(ws_root, card_dir, Some(planning), &[], now_iso);
}

/// Checks `verification-inputs.json` in `card_dir` and returns `Some(WorkflowBoardRequestError)` if tampered.
pub(crate) fn check_card_verification_tampering(
    ws_root: &Path,
    card_dir: &Path,
) -> Option<legion_contracts::workflow_board::WorkflowBoardRequestError> {
    use legion_contracts::workflow_board::{
        WorkflowBoardRequestError, WorkflowBoardRequestErrorCode,
    };
    let manifest = load_verification_manifest(card_dir)?;
    let msg = verify_protected_inputs_unchanged(ws_root, &manifest).format_tamper_message()?;
    Some(WorkflowBoardRequestError::new(
        WorkflowBoardRequestErrorCode::ContractConflict,
        msg,
    ))
}

/// Loads `.legion/workflows/<card-id>/verification-inputs.json` when present.
#[must_use]
pub fn load_verification_manifest(card_dir: &Path) -> Option<ProtectedVerificationManifest> {
    let target = card_dir.join("verification-inputs.json");
    let safe = ensure_confined_deliverable_target(card_dir, &target, false).ok()?;
    let bytes = fs::read(safe).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Computes a combined SHA-256 digest over `inputs`.
#[must_use]
pub fn compute_verification_inputs_digest(inputs: &BTreeMap<String, Option<String>>) -> String {
    let mut buf = String::new();
    for (path, dg) in inputs {
        buf.push_str(path);
        buf.push(':');
        buf.push_str(dg.as_deref().unwrap_or("ABSENT"));
        buf.push('\n');
    }
    sha256_prefixed(buf.as_bytes())
}

/// Verifies that no protected verification input in `manifest` has been modified or deleted in `ws_root`.
#[must_use]
pub fn verify_protected_inputs_unchanged(
    ws_root: &Path,
    manifest: &ProtectedVerificationManifest,
) -> VerificationInputCheckOutcome {
    let mut tampered = Vec::new();
    for (rel, expected_digest) in &manifest.inputs {
        let actual_digest = read_worktree_file_digest(ws_root, rel);
        if &actual_digest != expected_digest {
            tampered.push(rel.clone());
        }
    }
    VerificationInputCheckOutcome {
        checked_count: manifest.inputs.len(),
        tampered_paths: tampered,
    }
}

fn extract_json_verification_inputs(raw_json: &str, out: &mut BTreeSet<String>) {
    let Ok(val) = serde_json::from_str::<Value>(raw_json) else {
        return;
    };
    let candidates = [
        val.get("verificationInputs"),
        val.pointer("/verification/inputs"),
        val.get("protectedPaths"),
    ];
    for arr in candidates.into_iter().flatten().filter_map(Value::as_array) {
        for item in arr.iter().filter_map(Value::as_str) {
            let norm = normalize_rel(item);
            if is_safe_rel(&norm) {
                out.insert(norm);
            }
        }
    }
}

fn is_safe_rel(norm: &str) -> bool {
    !norm.is_empty()
        && !norm.starts_with('/')
        && !norm.contains(':')
        && !norm.contains('\0')
        && !norm.starts_with(".legion/workflows")
        && norm
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !is_git_segment(seg))
}

fn is_regular_workspace_file(ws_root: &Path, rel: &str) -> bool {
    let full = ws_root.join(rel);
    fs::symlink_metadata(full)
        .is_ok_and(|meta| !is_symlink_or_reparse_point(&meta) && meta.is_file())
}
