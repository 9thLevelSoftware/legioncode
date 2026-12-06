#![forbid(unsafe_code)]
//! Non-shell `argv` CLI probes (`ah --version`, `ah doctor --json`, `ah stats --json`)
//! for `aegis-harness` with honest `unavailable` / `uninitialized` fallback.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use legion_contracts::workbench::{AegisCanaryState, AegisCanaryStatus};
use legion_scm::live_git_cli::collect_safe_base_env;
use serde_json::Value;
use tokio::process::Command;

use crate::aegis_bridge::WorkspaceHarnessInspection;
use crate::outbox_state::utc_now_iso;
use crate::protected_inputs::resolve_safe_executable;

const AH_CLI_TIMEOUT: Duration = Duration::from_secs(3);

/// Probes `ah` on `PATH` and combines CLI output with `.harness/` disk inspection.
///
/// Never fakes `available: true` or `state: Healthy` when `ah` or `.harness/` is absent.
pub(crate) async fn probe_aegis_canary(
    ws_root: &Path,
    inspection: &WorkspaceHarnessInspection,
) -> AegisCanaryStatus {
    let checked_at = utc_now_iso();
    let safe_env = collect_safe_base_env();
    let Some(ah_bin) = find_ah_binary(&safe_env) else {
        let (total, passed) = inspection.hook_test_counts;
        let msg = if inspection.harness_present {
            "`ah` CLI is not installed on PATH; reading `.harness/` files directly with native PreToolUse guards."
        } else {
            "`ah` CLI is not installed on PATH and `.harness/` is not initialized in this workspace."
        };
        return AegisCanaryStatus {
            available: false,
            initialized: inspection.harness_present,
            state: AegisCanaryState::Unavailable,
            cli_version: None,
            policy_path: inspection.policy_path.clone(),
            total_checks: total,
            passed_checks: passed,
            denied_incidents: inspection.denied_incidents,
            asked_incidents: inspection.asked_incidents,
            checked_at: Some(checked_at),
            message: Some(msg.to_owned()),
        };
    };

    let cli_version = run_ah_argv(ws_root, &ah_bin, &["--version"], &safe_env)
        .await
        .and_then(|(ok, stdout, _)| ok.then(|| extract_first_line(&stdout)))
        .flatten();

    if !inspection.harness_present {
        return AegisCanaryStatus {
            available: true,
            initialized: false,
            state: AegisCanaryState::Uninitialized,
            cli_version,
            policy_path: None,
            total_checks: 0,
            passed_checks: 0,
            denied_incidents: 0,
            asked_incidents: 0,
            checked_at: Some(checked_at),
            message: Some(
                "`ah` is installed, but `.harness/` is not initialized in this workspace."
                    .to_owned(),
            ),
        };
    }

    let doctor = run_ah_argv(ws_root, &ah_bin, &["doctor", "--json"], &safe_env).await;
    let stats_probe = run_ah_argv(ws_root, &ah_bin, &["stats", "--json"], &safe_env).await;

    let (mut denied, mut asked) = (inspection.denied_incidents, inspection.asked_incidents);
    if let Some((true, stats_out, _)) = stats_probe
        && let Ok(val) = serde_json::from_str::<Value>(&stats_out)
    {
        if let Some(d) = val
            .get("denied")
            .or_else(|| val.get("deniedIncidents"))
            .and_then(Value::as_u64)
        {
            denied = denied.max(d);
        }
        if let Some(a) = val
            .get("asked")
            .or_else(|| val.get("askedIncidents"))
            .and_then(Value::as_u64)
        {
            asked = asked.max(a);
        }
    }

    let (canary_state, total_checks, passed_checks, message) = match doctor {
        Some((ok, stdout, stderr)) => {
            parse_doctor_result(ok, &stdout, &stderr, inspection.hook_test_counts)
        }
        None => (
            AegisCanaryState::Degraded,
            inspection.hook_test_counts.0,
            inspection.hook_test_counts.1,
            Some("`ah doctor --json` timed out or failed to launch.".to_owned()),
        ),
    };

    AegisCanaryStatus {
        available: true,
        initialized: true,
        state: canary_state,
        cli_version,
        policy_path: inspection.policy_path.clone(),
        total_checks,
        passed_checks,
        denied_incidents: denied,
        asked_incidents: asked,
        checked_at: Some(checked_at),
        message,
    }
}

fn find_ah_binary(safe_env: &[(String, String)]) -> Option<PathBuf> {
    let resolved = resolve_safe_executable("ah", safe_env);
    (resolved.is_absolute() && resolved.is_file()).then_some(resolved)
}

async fn run_ah_argv(
    ws_root: &Path,
    ah_bin: &Path,
    args: &[&str],
    safe_env: &[(String, String)],
) -> Option<(bool, String, String)> {
    let cwd = if ws_root.is_dir() {
        ws_root
    } else {
        Path::new(".")
    };
    let mut cmd = Command::new(ah_bin);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in safe_env {
        cmd.env(k, v);
    }
    let out = tokio::time::timeout(AH_CLI_TIMEOUT, cmd.output())
        .await
        .ok()?
        .ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

fn parse_doctor_result(
    exit_ok: bool,
    stdout: &str,
    stderr: &str,
    fallback_counts: (u64, u64),
) -> (AegisCanaryState, u64, u64, Option<String>) {
    if let Ok(val) = serde_json::from_str::<Value>(stdout.trim()) {
        let total = val
            .get("totalChecks")
            .or_else(|| val.get("total"))
            .and_then(Value::as_u64)
            .or_else(|| {
                val.get("checks")
                    .and_then(Value::as_array)
                    .map(|a| a.len() as u64)
            })
            .unwrap_or(fallback_counts.0);
        let passed = val
            .get("passedChecks")
            .or_else(|| val.get("passed"))
            .and_then(Value::as_u64)
            .or_else(|| {
                val.get("checks").and_then(Value::as_array).map(|arr| {
                    arr.iter()
                        .filter(|c| {
                            c.get("passed").and_then(Value::as_bool) == Some(true)
                                || c.get("status").and_then(Value::as_str) == Some("passed")
                        })
                        .count() as u64
                })
            })
            .unwrap_or(if exit_ok { total } else { fallback_counts.1 });
        let msg = val
            .get("message")
            .or_else(|| val.get("summary"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let healthy = exit_ok && passed >= total;
        let state = if healthy {
            AegisCanaryState::Healthy
        } else {
            AegisCanaryState::Degraded
        };
        return (state, total, passed, msg);
    }

    let summary = extract_first_line(if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    });
    if exit_ok {
        (
            AegisCanaryState::Healthy,
            fallback_counts.0.max(1),
            fallback_counts.1.max(1),
            summary,
        )
    } else {
        (
            AegisCanaryState::Degraded,
            fallback_counts.0.max(1),
            fallback_counts.1,
            summary.or_else(|| Some("`ah doctor` reported a canary failure.".to_owned())),
        )
    }
}

fn extract_first_line(raw: &str) -> Option<String> {
    raw.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(200).collect())
}
