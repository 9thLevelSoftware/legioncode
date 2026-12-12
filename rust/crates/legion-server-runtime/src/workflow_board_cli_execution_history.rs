use legion_contracts::workflow_board::{
    WorkflowBoardCliHistoricalExecutionEvidence as Evidence,
    WorkflowBoardCliHistoricalIntegrationCommand as Command,
    WorkflowBoardCliHistoricalLogPresence as Presence,
    WorkflowBoardCliHistoricalLogReference as Log,
    WorkflowBoardCliImportHistoricalReceipt as Receipt, WorkflowBoardCliSourceInput,
    is_valid_input_path,
};
use legion_workflows::sha256_prefixed;
use serde_json::Value;
use std::{fs, path::Path};

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)?
        .as_str()
        .filter(|s| s.len() <= 512)
        .map(str::to_owned)
}

fn timestamp(value: &Value, key: &str) -> Option<String> {
    text(value, key).filter(|s| super::valid_timestamp(s))
}

fn log(root: &Path, path: String) -> Log {
    let mut presence = Presence::Unavailable;
    if is_valid_input_path(&path) {
        let mut current = root.to_path_buf();
        let components: Vec<_> = Path::new(&path).components().collect();
        for (index, component) in components.iter().enumerate() {
            current.push(component);
            match fs::symlink_metadata(&current) {
                Ok(meta) if crate::workflow_board_fs::is_symlink_or_reparse_point(&meta) => break,
                Ok(meta) if index + 1 == components.len() => {
                    if meta.is_file() {
                        presence = Presence::Present;
                    }
                }
                Ok(meta) if meta.is_dir() => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    presence = Presence::Missing;
                    break;
                }
                Ok(_) | Err(_) => break,
            }
        }
    }
    Log {
        path,
        presence,
        content_captured: false,
        diagnostic: Some(
            "Availability observed during import; raw log contents were not captured or trusted."
                .into(),
        ),
    }
}

fn command(root: &Path, index: usize, value: &Value) -> Command {
    let encoded = value.to_string();
    let oversized = encoded.len() > 16 * 1024;
    let mut row = Command {
        index,
        source_value_digest: sha256_prefixed(encoded.as_bytes()),
        command: None,
        ok: None,
        started: None,
        status: None,
        timed_out: None,
        error: None,
        trust_tier: None,
        trust_tier_note: None,
        log: None,
        diagnostics: Vec::new(),
    };
    if oversized || !value.is_object() {
        row.diagnostics.push("Source command unavailable: malformed or exceeds 16 KiB; exact source value digest retained.".into());
        return row;
    }
    row.command = value
        .get("command")
        .and_then(Value::as_str)
        .filter(|s| s.len() <= 8192)
        .map(str::to_owned);
    row.ok = value.get("ok").and_then(Value::as_bool);
    row.started = value.get("started").and_then(Value::as_bool);
    row.status = value
        .get("status")
        .and_then(Value::as_i64)
        .filter(|status| status.unsigned_abs() <= 9_007_199_254_740_991);
    if value.get("status").is_some_and(|status| !status.is_null()) && row.status.is_none() {
        row.diagnostics.push("Source status unavailable: not an exact JavaScript-safe integer; source value digest retained.".into());
    }
    row.timed_out = value.get("timedOut").and_then(Value::as_bool);
    row.error = text(value, "error");
    row.trust_tier = text(value, "trustTier");
    row.trust_tier_note = text(value, "trustTierNote");
    row.log = text(value, "logPath").map(|path| log(root, path));
    if ["error", "trustTier", "trustTierNote", "logPath"]
        .iter()
        .any(|key| value.get(key).is_some_and(|v| !v.is_null()) && text(value, key).is_none())
    {
        row.diagnostics.push("Additional command text unavailable: malformed or exceeds 512 bytes; original value digest retained.".into());
    }
    if row.command.is_none() || row.ok.is_none() || row.started.is_none() {
        row.diagnostics
            .push("Missing or malformed source command facts remain unknown.".into());
    }
    if value.as_object().is_some_and(|fields| {
        fields.keys().any(|key| {
            ![
                "command",
                "ok",
                "started",
                "status",
                "timedOut",
                "error",
                "trustTier",
                "trustTierNote",
                "logPath",
            ]
            .contains(&key.as_str())
        })
    }) {
        row.diagnostics.push(
            "Additional source fields are not interpreted; source value digest retained.".into(),
        );
    }
    bounded(row)
}

fn bounded(row: Command) -> Command {
    if serde_json::to_vec(&row).is_ok_and(|bytes| bytes.len() <= 16 * 1024) {
        return row;
    }
    Command {
        index: row.index,
        source_value_digest: row.source_value_digest,
        command: None,
        ok: None,
        started: None,
        status: None,
        timed_out: None,
        error: None,
        trust_tier: None,
        trust_tier_note: None,
        log: None,
        diagnostics: vec![
            "Command detail exceeds 16 KiB serialized bound; exact source value digest retained."
                .into(),
        ],
    }
}

pub(crate) fn attach_execution_evidence(
    root: &Path,
    path: &str,
    value: Option<&Value>,
    parts: &[(String, Vec<u8>)],
    receipt: &mut Option<Receipt>,
) {
    let (Some(value), Some(receipt)) = (value, receipt) else {
        return;
    };
    if value.get("integration").is_none()
        && value.get("schemaVersion").and_then(Value::as_str)
            != Some("legion-cli-workflow-evidence/v1")
    {
        return;
    }
    let mut evidence = header(value, path, parts);
    let commands = value.get("integration").and_then(Value::as_array);
    if let Some(commands) = commands {
        for (index, value) in commands.iter().take(64).enumerate() {
            let row = command(root, index, value);
            let size = serde_json::to_vec(&evidence).map_or(usize::MAX, |bytes| bytes.len());
            let row_size = serde_json::to_vec(&row).map_or(usize::MAX, |bytes| bytes.len());
            if size.saturating_add(row_size) > 120 * 1024 {
                break;
            }
            evidence.commands.push(row);
        }
        evidence.omitted_command_count = commands.len() - evidence.commands.len();
        if evidence.omitted_command_count > 0 {
            let tail = Value::Array(commands[evidence.commands.len()..].to_vec()).to_string();
            evidence.omitted_commands_digest = Some(sha256_prefixed(tail.as_bytes()));
            evidence.diagnostics.push("Additional commands unavailable within bounded historical detail; exact omitted value digest retained.".into());
        }
    } else {
        evidence
            .diagnostics
            .push("Source integration command array unavailable.".into());
    }
    receipt.execution_evidence = Some(evidence);
}

fn header(value: &Value, path: &str, parts: &[(String, Vec<u8>)]) -> Evidence {
    let source =
        parts
            .iter()
            .find(|(key, _)| key == path)
            .map(|(_, bytes)| WorkflowBoardCliSourceInput {
                path: path.into(),
                digest: sha256_prefixed(bytes),
            });
    let mut diagnostics = vec!["Historical source claims only; no current approval, process observation, or trusted evidence.".into()];
    if source.is_none() {
        diagnostics.push("Raw source capture unavailable.".into());
    }
    let completed_task_ids = value
        .get("completedTaskIds")
        .and_then(Value::as_array)
        .filter(|ids| ids.len() <= 64)
        .and_then(|ids| {
            ids.iter()
                .map(|id| id.as_str().filter(|s| s.len() <= 256).map(str::to_owned))
                .collect()
        });
    if value.get("schemaVersion").and_then(Value::as_str) != Some("legion-cli-workflow-evidence/v1")
    {
        diagnostics.push(
            "Unrecognized source schema; retained claims have no validated producer authority."
                .into(),
        );
    }
    if value.get("completedTaskIds").is_some() && completed_task_ids.is_none() {
        diagnostics.push(
            "Completed task declarations unavailable: malformed or exceeds historical bounds."
                .into(),
        );
    }
    for key in [
        "schemaVersion",
        "specId",
        "approvalId",
        "status",
        "updatedAt",
        "executedAt",
    ] {
        if value.get(key).is_some_and(|v| !v.is_null()) && text(value, key).is_none() {
            diagnostics.push(format!(
                "Source {key} unavailable: malformed or exceeds 512 bytes."
            ));
        }
    }
    if value.get("review").is_some_and(|v| !v.is_null()) {
        diagnostics.push("Source Review detail is outside this integration history projection; original source digest retained.".into());
    }
    Evidence {
        source,
        schema_version: text(value, "schemaVersion"),
        spec_id: text(value, "specId"),
        approval_id: text(value, "approvalId"),
        plan_fingerprint: super::fingerprint(value, "planFingerprint"),
        product_fingerprint: super::fingerprint(value, "productFingerprint"),
        environment_fingerprint: super::fingerprint(value, "environmentFingerprint"),
        document_status: text(value, "status"),
        updated_at: timestamp(value, "updatedAt"),
        executed_at: timestamp(value, "executedAt"),
        completed_task_ids,
        commands: Vec::new(),
        omitted_command_count: 0,
        omitted_commands_digest: None,
        diagnostics,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_and_oversized_history_remains_bounded_and_unprivileged() {
        let mut receipt:Option<Receipt>=Some(serde_json::from_value(serde_json::json!({"id":"hist-exec-1","kind":"execution","status":"historical","sourcePath":".legion-cli/workflow/execution.yaml","recordedAt":null,"recordedBy":null,"summary":"Prior claim","requiresNativeRevalidation":true})).expect("valid fixture history"));
        let rows = vec![
            serde_json::json!({"command":"x".repeat(17000),"ok":"not a boolean","logPath":"../private.log"});
            65
        ];
        let value = serde_json::json!({"schemaVersion":"foreign/v9","integration":rows,"completedTaskIds":[false]});
        attach_execution_evidence(
            Path::new("."),
            ".legion-cli/workflow/execution.yaml",
            Some(&value),
            &[],
            &mut receipt,
        );
        let detail = receipt
            .as_ref()
            .expect("valid fixture history")
            .execution_evidence
            .as_ref()
            .expect("valid fixture history");
        assert_eq!(detail.commands.len(), 64);
        assert_eq!(detail.omitted_command_count, 1);
        assert_eq!(detail.source, None);
        assert_eq!(detail.completed_task_ids, None);
        assert_eq!(detail.commands[0].command, None);
        assert_eq!(detail.commands[0].ok, None);
        assert_eq!(detail.commands[0].log, None);
        assert!(
            serde_json::to_vec(detail)
                .expect("valid fixture history")
                .len()
                < 128 * 1024
        );
        assert!(
            detail
                .diagnostics
                .iter()
                .any(|d| d == "Raw source capture unavailable.")
        );
        assert!(
            receipt
                .as_ref()
                .expect("valid fixture history")
                .requires_native_revalidation
        );
        let unsafe_status = serde_json::json!({"schemaVersion":"legion-cli-workflow-evidence/v1","integration":[{"command":"git diff --exit-code","ok":true,"started":true,"status":9_007_199_254_740_992_i64}]});
        attach_execution_evidence(
            Path::new("."),
            ".legion-cli/workflow/execution.yaml",
            Some(&unsafe_status),
            &[],
            &mut receipt,
        );
        let unsafe_detail = receipt
            .expect("valid fixture history")
            .execution_evidence
            .expect("valid fixture history");
        assert_eq!(unsafe_detail.commands[0].status, None);
        assert!(
            unsafe_detail.commands[0]
                .diagnostics
                .iter()
                .any(|d| d.contains("JavaScript-safe integer"))
        );
    }
}
