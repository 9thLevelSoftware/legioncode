//! Inbound notification and JSON-RPC result parser for Codex app-server lines.

use serde_json::{Value, json};

use super::{NonAcpParseError, NonAcpTurnUpdate, id_to_string, str_field, u64_field};

/// Change kind carried by a Codex `fileChange` completion item (`#40874`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodexPatchChangeKind {
    /// Newly added file (diff body contains raw file lines).
    Add,
    /// Deleted file (diff body contains raw file lines).
    Delete,
    /// Updated or moved file (`move_path` when renamed).
    Update {
        /// New relative path when renamed.
        move_path: Option<String>,
    },
}

/// One file entry inside a Codex multi-file `fileChange` notification (`#40874`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexFileUpdateChange {
    /// Original repository-relative path.
    pub path: String,
    /// File mutation kind (`Add`, `Delete`, `Update`).
    pub kind: CodexPatchChangeKind,
    /// Per-file diff/hunk text or raw content for additions/deletions.
    pub diff: String,
}

/// Joins all entries of a Codex `fileChange` patch with per-file `diff --git` and
/// `---`/`+++` headers so diff viewers split and render every file (`#40874`).
#[must_use]
pub fn codex_multi_file_patch(changes: &[CodexFileUpdateChange]) -> String {
    let mut combined = String::new();
    for change in changes {
        let old_path = change.path.as_str();
        let new_path = match &change.kind {
            CodexPatchChangeKind::Update {
                move_path: Some(dest),
            } if !dest.is_empty() => dest.as_str(),
            _ => old_path,
        };
        let git_header = format!(
            "diff --git {} {}\n",
            json!(format!("a/{old_path}")),
            json!(format!("b/{new_path}"))
        );
        let section = match &change.kind {
            CodexPatchChangeKind::Update { .. } if change.diff.starts_with("diff --git ") => {
                change.diff.clone()
            }
            CodexPatchChangeKind::Update { .. } if change.diff.starts_with("--- ") => {
                format!("{git_header}{}", change.diff)
            }
            _ => {
                let hunks = match &change.kind {
                    CodexPatchChangeKind::Update { .. } => change.diff.clone(),
                    CodexPatchChangeKind::Add | CodexPatchChangeKind::Delete => {
                        let mut lines: Vec<&str> = change.diff.split('\n').collect();
                        let has_final_newline = change.diff.ends_with('\n');
                        if has_final_newline {
                            lines.pop();
                        }
                        let added = matches!(change.kind, CodexPatchChangeKind::Add);
                        let range = format!("1,{}", lines.len());
                        let prefix = if added { '+' } else { '-' };
                        let mut body = lines
                            .into_iter()
                            .map(|line| format!("{prefix}{line}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        body.push('\n');
                        if !has_final_newline {
                            body.push_str("\\ No newline at end of file\n");
                        }
                        format!(
                            "@@ -{} +{} @@\n{body}",
                            if added { "0,0" } else { range.as_str() },
                            if added { range.as_str() } else { "0,0" }
                        )
                    }
                };
                let before = if matches!(change.kind, CodexPatchChangeKind::Add) {
                    "/dev/null".to_owned()
                } else {
                    json!(format!("a/{old_path}")).to_string()
                };
                let after = if matches!(change.kind, CodexPatchChangeKind::Delete) {
                    "/dev/null".to_owned()
                } else {
                    json!(format!("b/{new_path}")).to_string()
                };
                format!("{git_header}--- {before}\n+++ {after}\n{hunks}")
            }
        };
        combined.push_str(&section);
        if !section.ends_with('\n') {
            combined.push('\n');
        }
    }
    combined
}

/// Parses one Codex app-server NDJSON line into normalized [`NonAcpTurnUpdate`] items.
pub fn parse_codex_app_server_line(line: &str) -> Result<Vec<NonAcpTurnUpdate>, NonAcpParseError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    parse_codex_app_server_frame(&serde_json::from_str(trimmed)?)
}

/// Whether `update`, read from `frame`, may act on the turn that `main_thread` is running.
///
/// One app-server connection also carries the threads of the helper agents Codex spawns. Their
/// tool activity and approval requests belong in the turn, but only the main thread may end it,
/// write its reply, or report its usage.
pub(super) fn applies_to_main_turn(
    frame: &Value,
    main_thread: Option<&str>,
    update: &NonAcpTurnUpdate,
) -> bool {
    let frame_thread = str_field(frame.get("params"), "threadId");
    let (Some(main), Some(thread)) = (main_thread, frame_thread) else {
        return true;
    };
    main == thread
        || matches!(
            update,
            NonAcpTurnUpdate::ToolCallStarted { .. }
                | NonAcpTurnUpdate::ToolCallCompleted { .. }
                | NonAcpTurnUpdate::PermissionRequested { .. }
        )
}

pub(super) fn parse_codex_app_server_frame(
    val: &Value,
) -> Result<Vec<NonAcpTurnUpdate>, NonAcpParseError> {
    let obj = val.as_object().ok_or(NonAcpParseError::MalformedFrame {
        reason: "codex frame must be a JSON object",
    })?;

    if let Some(err) = obj.get("error") {
        let msg = str_field(Some(err), "message").unwrap_or("Codex JSON-RPC error");
        return Ok(vec![NonAcpTurnUpdate::TurnFailed {
            message: msg.to_owned(),
        }]);
    }

    if let Some(method) = obj.get("method").and_then(Value::as_str) {
        return Ok(translate_codex_method(
            method,
            obj.get("id"),
            obj.get("params"),
        ));
    }

    if let Some(result) = obj.get("result")
        && let Some(thread) = result.get("thread")
        && let Some(id) = str_field(Some(thread), "id")
    {
        return Ok(vec![NonAcpTurnUpdate::SessionStarted {
            provider_session_id: id.to_owned(),
            model: str_field(Some(result), "model").map(ToOwned::to_owned),
        }]);
    }

    Ok(Vec::new())
}

fn translate_codex_method(
    method: &str,
    request_id: Option<&Value>,
    params: Option<&Value>,
) -> Vec<NonAcpTurnUpdate> {
    match method {
        "item/agentMessage/delta" => str_field(params, "delta")
            .filter(|s| !s.is_empty())
            .map(|text| NonAcpTurnUpdate::AssistantTextDelta {
                text: text.to_owned(),
            })
            .into_iter()
            .collect(),
        "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
            str_field(params, "delta")
                .filter(|s| !s.is_empty())
                .map(|text| NonAcpTurnUpdate::ReasoningDelta {
                    text: text.to_owned(),
                })
                .into_iter()
                .collect()
        }
        "item/started" => translate_codex_item_started(params),
        "item/completed" => translate_codex_item_completed(params),
        "item/commandExecution/outputDelta" | "item/fileChange/outputDelta" => {
            let call_id = str_field(params, "itemId").unwrap_or("unknown").to_owned();
            let delta = str_field(params, "delta").unwrap_or("").to_owned();
            vec![NonAcpTurnUpdate::ToolCallStarted {
                call_id,
                name: method.to_owned(),
                input_json: json!({ "delta": delta }),
            }]
        }
        "item/fileChange/patchUpdated" => {
            let call_id = str_field(params, "itemId").unwrap_or("unknown").to_owned();
            vec![NonAcpTurnUpdate::ToolCallCompleted {
                call_id,
                output_json: params.cloned().unwrap_or(Value::Null),
                is_error: false,
            }]
        }
        "execCommandApproval"
        | "applyPatchApproval"
        | "item/commandExecution/requestApproval"
        | "item/fileChange/requestApproval" => {
            let req_id = request_id.map_or_else(|| "0".to_owned(), id_to_string);
            vec![NonAcpTurnUpdate::PermissionRequested {
                request_id: req_id,
                tool_name: method.to_owned(),
                detail: params.cloned().unwrap_or(Value::Null),
            }]
        }
        "thread/tokenUsage/updated" => translate_codex_usage(params),
        "turn/completed" => translate_codex_turn_completed(params),
        _ => Vec::new(),
    }
}

fn translate_codex_item_started(params: Option<&Value>) -> Vec<NonAcpTurnUpdate> {
    let Some(item) = params.and_then(|p| p.get("item")) else {
        return Vec::new();
    };
    let kind = str_field(Some(item), "type").unwrap_or("");
    if !matches!(kind, "commandExecution" | "fileChange") {
        return Vec::new();
    }
    let call_id = str_field(Some(item), "id").unwrap_or("unknown").to_owned();
    vec![NonAcpTurnUpdate::ToolCallStarted {
        call_id,
        name: kind.to_owned(),
        input_json: item.clone(),
    }]
}

fn translate_codex_item_completed(params: Option<&Value>) -> Vec<NonAcpTurnUpdate> {
    let Some(item) = params.and_then(|p| p.get("item")) else {
        return Vec::new();
    };
    let kind = str_field(Some(item), "type").unwrap_or("");
    if !matches!(kind, "commandExecution" | "fileChange") {
        return Vec::new();
    }
    let call_id = str_field(Some(item), "id").unwrap_or("unknown").to_owned();
    let status = str_field(Some(item), "status").unwrap_or("completed");
    let exit_err = item
        .get("exitCode")
        .and_then(Value::as_i64)
        .is_some_and(|code| code != 0);
    let is_error = matches!(status, "failed" | "declined") || exit_err;
    vec![NonAcpTurnUpdate::ToolCallCompleted {
        call_id,
        output_json: item.clone(),
        is_error,
    }]
}

fn translate_codex_usage(params: Option<&Value>) -> Vec<NonAcpTurnUpdate> {
    let usage = params
        .and_then(|p| p.get("tokenUsage").or(Some(p)))
        .and_then(|u| u.get("last").or(Some(u)));
    let input = u64_field(usage, "inputTokens")
        .or_else(|| u64_field(usage, "input_tokens"))
        .unwrap_or(0);
    let output = u64_field(usage, "outputTokens")
        .or_else(|| u64_field(usage, "output_tokens"))
        .unwrap_or(0);
    if input == 0 && output == 0 {
        Vec::new()
    } else {
        vec![NonAcpTurnUpdate::UsageReported {
            input_tokens: input,
            output_tokens: output,
        }]
    }
}

fn translate_codex_turn_completed(params: Option<&Value>) -> Vec<NonAcpTurnUpdate> {
    let turn = params.and_then(|p| p.get("turn"));
    let status = str_field(turn, "status").or_else(|| str_field(params, "status"));
    if status == Some("failed")
        || turn
            .and_then(|t| t.get("error"))
            .is_some_and(|e| !e.is_null())
    {
        let err_obj = turn.and_then(|t| t.get("error"));
        let message = str_field(err_obj, "message")
            .unwrap_or("Codex turn failed")
            .to_owned();
        vec![NonAcpTurnUpdate::TurnFailed { message }]
    } else {
        vec![NonAcpTurnUpdate::TurnCompleted {
            stop_reason: status.map(ToOwned::to_owned),
        }]
    }
}
