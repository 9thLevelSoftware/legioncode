#![forbid(unsafe_code)]
//! Runtime Qualification (`ouroboros` binary SHA-256 identity + sandbox capability probe)
//! persisted in SQLite `workbench_qualifications` via `legion_persistence::workbench_repo`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use legion_contracts::ids::ProviderDriverKind;
use legion_contracts::workbench::{
    QualificationStatus, RuntimeQualificationRecord, SandboxBackend, WorkbenchQualifyRuntimeInput,
    WorkbenchRequestError, WorkbenchRequestErrorCode,
};
use legion_persistence::project_store::find_project_by_id_or_workspace;
use legion_persistence::workbench_repo::{ensure_workbench_schema, upsert_qualification};
use legion_providers::drivers::find_builtin_driver_spec;
use legion_scm::live_git_cli::collect_safe_base_env;
use legion_workflows::sha256_prefixed;
use rusqlite::Connection;
use tokio::process::Command;

use crate::SERVER_RUNTIME_VERSION;
use crate::context_pack::{internal_wb, map_wb_repo_err};
use crate::outbox_state::utc_now_iso;
use crate::protected_inputs::resolve_safe_executable;

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Probes a provider runtime binary and sandbox backend, persisting a [`RuntimeQualificationRecord`].
pub async fn qualify_runtime(
    conn: &std::sync::Mutex<Connection>,
    input: &WorkbenchQualifyRuntimeInput,
) -> Result<RuntimeQualificationRecord, WorkbenchRequestError> {
    let (project_id, ws_root) = {
        let db = conn
            .lock()
            .map_err(|_| internal_wb("Database mutex poisoned"))?;
        ensure_workbench_schema(&db).map_err(map_wb_repo_err)?;
        let proj = find_project_by_id_or_workspace(&*db, input.project_id.as_str())
            .map_err(|e| internal_wb(e.to_string()))?
            .ok_or_else(|| {
                WorkbenchRequestError::new(
                    WorkbenchRequestErrorCode::ProjectNotFound,
                    format!("Project `{}` was not found", input.project_id.as_str()),
                )
            })?;
        (proj.id, PathBuf::from(proj.workspace_root))
    };

    let safe_env = collect_safe_base_env();
    let instance_raw = input.provider_instance_id.as_str().trim();
    let probed_bin = probe_provider_binary(&ws_root, instance_raw, &safe_env).await;
    let (sandbox_backend, sandbox_ok, sandbox_note) =
        probe_sandbox_backend(&ws_root, input.sandbox_backend, &safe_env).await;

    let verified_at = utc_now_iso();
    let (status, detail) = classify_qualification_outcome(
        instance_raw == "devReplay",
        &probed_bin,
        input.sandbox_backend,
        sandbox_backend,
        sandbox_ok,
        &sandbox_note,
    );

    let record = RuntimeQualificationRecord {
        provider_instance_id: input.provider_instance_id.clone(),
        driver: probed_bin.driver,
        executable_path: probed_bin.executable_path,
        runtime_version: probed_bin.runtime_version,
        binary_sha256: probed_bin.binary_sha256,
        sandbox_backend,
        status,
        detail: Some(detail),
        verified_at,
    };

    let db = conn
        .lock()
        .map_err(|_| internal_wb("Database mutex poisoned"))?;
    upsert_qualification(&db, &project_id, &record).map_err(map_wb_repo_err)
}

struct ProbedBinary {
    found: bool,
    driver: Option<ProviderDriverKind>,
    executable_path: Option<String>,
    runtime_version: Option<String>,
    binary_sha256: Option<String>,
    note: String,
}

async fn probe_provider_binary(
    ws_root: &Path,
    instance_id: &str,
    safe_env: &[(String, String)],
) -> ProbedBinary {
    if instance_id == "devReplay" {
        let exe_opt = std::env::current_exe().ok();
        let sha = exe_opt
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .map(|b| sha256_prefixed(&b))
            .or_else(|| Some(sha256_prefixed(SERVER_RUNTIME_VERSION.as_bytes())));
        let exe_str = exe_opt.map_or_else(
            || "builtin:devReplay".to_owned(),
            |p| p.to_string_lossy().into_owned(),
        );
        return ProbedBinary {
            found: true,
            driver: ProviderDriverKind::new("devReplay").ok(),
            executable_path: Some(exe_str),
            runtime_version: Some(SERVER_RUNTIME_VERSION.to_owned()),
            binary_sha256: sha,
            note: "Built-in Replay (dev) runtime verified".to_owned(),
        };
    }

    let inferred_driver = infer_driver_slug(instance_id);
    let candidate_exe = inferred_driver
        .and_then(driver_default_binary)
        .unwrap_or(instance_id);
    let resolved = resolve_safe_executable(candidate_exe, safe_env);
    let driver = inferred_driver.and_then(|d| ProviderDriverKind::new(d).ok());

    if !resolved.is_file() {
        return ProbedBinary {
            found: false,
            driver,
            executable_path: None,
            runtime_version: None,
            binary_sha256: None,
            note: format!("Executable `{candidate_exe}` was not found on PATH"),
        };
    }

    let binary_sha256 = fs::read(&resolved).ok().map(|b| sha256_prefixed(&b));
    let exe_str = resolved.to_string_lossy().into_owned();
    let version_out = run_argv_probe(ws_root, &resolved, &["--version"], safe_env).await;
    let (ok, runtime_version, note) = match version_out {
        Some((true, stdout, stderr)) => {
            let ver = first_non_empty_line(&stdout).or_else(|| first_non_empty_line(&stderr));
            (true, ver, format!("Verified `{candidate_exe}` binary"))
        }
        Some((false, stdout, stderr)) => {
            let ver = first_non_empty_line(&stdout).or_else(|| first_non_empty_line(&stderr));
            (
                false,
                ver,
                format!("`{candidate_exe} --version` exited with non-zero status"),
            )
        }
        None => (
            false,
            None,
            format!("`{candidate_exe} --version` timed out or failed to spawn"),
        ),
    };

    ProbedBinary {
        found: ok,
        driver,
        executable_path: Some(exe_str),
        runtime_version,
        binary_sha256,
        note,
    }
}

fn infer_driver_slug(instance_id: &str) -> Option<&'static str> {
    if let Some(spec) = find_builtin_driver_spec(instance_id) {
        return Some(spec.slug);
    }
    let prefix = instance_id.split('-').next().unwrap_or(instance_id);
    find_builtin_driver_spec(prefix).map(|s| s.slug)
}

fn driver_default_binary(driver_slug: &str) -> Option<&'static str> {
    match driver_slug {
        "codex" => Some("codex"),
        "claudeAgent" => Some("claude"),
        "cursor" => Some("cursor-agent"),
        "opencode" => Some("opencode"),
        "pi" => Some("pi"),
        "kiro" => Some("kiro-cli"),
        "fx" => Some("fx"),
        _ => None,
    }
}

async fn probe_sandbox_backend(
    ws_root: &Path,
    requested: Option<SandboxBackend>,
    safe_env: &[(String, String)],
) -> (SandboxBackend, bool, String) {
    if let Some(backend) = requested {
        let (ok, note) = probe_single_sandbox(ws_root, backend, safe_env).await;
        return (backend, ok, note);
    }
    let candidates: &[SandboxBackend] = if cfg!(target_os = "linux") {
        &[
            SandboxBackend::Bwrap,
            SandboxBackend::Docker,
            SandboxBackend::Copy,
        ]
    } else if cfg!(target_os = "macos") {
        &[
            SandboxBackend::Seatbelt,
            SandboxBackend::Docker,
            SandboxBackend::Copy,
        ]
    } else {
        &[SandboxBackend::Docker, SandboxBackend::Copy]
    };
    for &cand in candidates {
        let (ok, note) = probe_single_sandbox(ws_root, cand, safe_env).await;
        if ok {
            return (cand, true, note);
        }
    }
    (
        SandboxBackend::Copy,
        true,
        "Using isolated worktree/directory copy fallback".to_owned(),
    )
}

async fn probe_single_sandbox(
    ws_root: &Path,
    backend: SandboxBackend,
    safe_env: &[(String, String)],
) -> (bool, String) {
    match backend {
        SandboxBackend::Bwrap => {
            let bin = resolve_safe_executable("bwrap", safe_env);
            if !bin.is_file() {
                return (false, "`bwrap` binary is not installed on PATH".to_owned());
            }
            match run_argv_probe(ws_root, &bin, &["--version"], safe_env).await {
                Some((true, out, _)) => (
                    true,
                    format!(
                        "bubblewrap available ({})",
                        first_non_empty_line(&out).unwrap_or_default()
                    ),
                ),
                _ => (false, "`bwrap --version` probe failed".to_owned()),
            }
        }
        SandboxBackend::Seatbelt => {
            let bin = resolve_safe_executable("sandbox-exec", safe_env);
            if bin.is_file() || Path::new("/usr/bin/sandbox-exec").is_file() {
                (true, "macOS Seatbelt `sandbox-exec` available".to_owned())
            } else {
                (
                    false,
                    "`sandbox-exec` is unavailable on this host".to_owned(),
                )
            }
        }
        SandboxBackend::Docker => {
            let bin = resolve_safe_executable("docker", safe_env);
            if !bin.is_file() {
                return (false, "`docker` CLI is not installed on PATH".to_owned());
            }
            match run_argv_probe(ws_root, &bin, &["--version"], safe_env).await {
                Some((true, out, _)) => (
                    true,
                    format!(
                        "Docker CLI available ({})",
                        first_non_empty_line(&out).unwrap_or_default()
                    ),
                ),
                _ => (false, "`docker --version` probe failed".to_owned()),
            }
        }
        SandboxBackend::Copy => (
            true,
            "Isolated git worktree / directory copy backend ready".to_owned(),
        ),
    }
}

fn classify_qualification_outcome(
    is_dev_replay: bool,
    bin: &ProbedBinary,
    requested_backend: Option<SandboxBackend>,
    resolved_backend: SandboxBackend,
    sandbox_ok: bool,
    sandbox_note: &str,
) -> (QualificationStatus, String) {
    let combined = format!("{}; {}", bin.note, sandbox_note);
    if !bin.found || !sandbox_ok {
        return (QualificationStatus::Failed, combined);
    }
    if is_dev_replay
        || resolved_backend != SandboxBackend::Copy
        || requested_backend == Some(SandboxBackend::Copy)
    {
        (QualificationStatus::Qualified, combined)
    } else {
        (QualificationStatus::Degraded, combined)
    }
}

async fn run_argv_probe(
    ws_root: &Path,
    bin: &Path,
    args: &[&str],
    safe_env: &[(String, String)],
) -> Option<(bool, String, String)> {
    let cwd = if ws_root.is_dir() {
        ws_root
    } else {
        Path::new(".")
    };
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in safe_env {
        cmd.env(k, v);
    }
    let out = tokio::time::timeout(PROBE_TIMEOUT, cmd.output())
        .await
        .ok()?
        .ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

fn first_non_empty_line(raw: &str) -> Option<String> {
    raw.lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .map(|s| s.chars().take(160).collect())
}
