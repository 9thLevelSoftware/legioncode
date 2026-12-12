use super::{LoadedThreadContext, ProviderDriverMode as Mode, ServerRuntimeError as Error};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use legion_contracts::orchestration::{
    ConversationMessage, NativeRefStrength, ProviderThread, Run, RunStatus,
};
use legion_orchestrator::Orchestrator;
use rusqlite::OptionalExtension;
use serde_json::Value;
use std::fmt::Write;
use std::path::Path;

/// Current message and provider-specific continuation material.
#[derive(Debug, Clone, Default)]
pub struct ProviderInput {
    pub(crate) text: String,
    pub(crate) resume_id: Option<String>,
    pub(crate) images: Vec<(String, String)>,
    pub(crate) history: Vec<(String, String)>,
    pub(crate) fallback_images: Vec<(String, String)>,
    pub(crate) fallback_error: Option<String>,
}

impl ProviderInput {
    pub(super) fn load(
        orchestrator: &Orchestrator,
        ctx: &LoadedThreadContext,
        run: &Run,
        mode: &Mode,
    ) -> Result<Self, Error> {
        let msg = ctx
            .messages_by_id
            .get(run.user_message_id.as_str())
            .ok_or_else(|| Error::NotFound("Missing user message".into()))?;
        let mut eligible: Vec<_> = ctx
            .runs
            .iter()
            .filter(|r| {
                r.ordinal < run.ordinal
                    && r.status == RunStatus::Completed
                    && !(r.fresh_context == Some(true)
                        && ctx
                            .messages_by_id
                            .get(r.user_message_id.as_str())
                            .is_some_and(|m| m.scheduled_task_id.is_some()))
            })
            .collect();
        eligible.sort_by_key(|r| r.ordinal);
        if run.fresh_context == Some(true) {
            eligible.clear();
        }
        let prior = eligible.last().map_or(0, |r| r.ordinal);
        let (base, resume_id) = provider_binding(orchestrator, run, mode, prior)?;
        let mut input = Self {
            resume_id,
            ..Self::default()
        };
        if (input.resume_id.is_none() || matches!(mode, Mode::AcpCli(_)))
            && !matches!(mode, Mode::DevReplay)
        {
            let boundary = eligible
                .iter()
                .rposition(|r| r.fresh_context == Some(true))
                .unwrap_or(0);
            let by_run: std::collections::HashMap<_, _> = eligible[boundary..]
                .iter()
                .map(|r| (&r.id, r.ordinal))
                .collect();
            let mut messages: Vec<_> = ctx
                .messages_by_id
                .values()
                .filter_map(|m| {
                    let ordinal = *by_run.get(m.run_id.as_ref()?)?;
                    (!m.streaming && matches!(m.role.as_str(), "assistant" | "user"))
                        .then_some((ordinal, m))
                })
                .collect();
            messages.sort_by_key(|(n, m)| (*n, m.role != "user", &m.created_at));
            for (_, previous) in messages {
                let mut entry = Self::default();
                if let Err(error) = entry.format_message(previous, base.as_deref(), mode) {
                    if input.resume_id.is_none() {
                        return Err(error);
                    }
                    // ACP reports session loading capabilities during initialization.
                    input.fallback_error = Some(error.to_string());
                    break;
                }
                if input.resume_id.is_some() {
                    input.fallback_images.extend(entry.images);
                } else {
                    input.images.extend(entry.images);
                }
                input.history.push((previous.role.clone(), entry.text));
            }
        }
        input.format_message(msg, base.as_deref(), mode)?;
        if !is_command(msg)
            && input.resume_id.is_none()
            && !matches!(
                mode,
                Mode::GrokHttp { .. } | Mode::AcpCli(_) | Mode::PiCli(_)
            )
        {
            input.text = input.with_history();
            input.history.clear();
        }
        Ok(input)
    }

    fn format_message(
        &mut self,
        msg: &ConversationMessage,
        base: Option<&Path>,
        mode: &Mode,
    ) -> Result<(), Error> {
        self.text.clone_from(&msg.text);
        if msg.role == "user" && !is_command(msg) {
            if let Some(context) = msg.context.as_ref().filter(|v| !v.is_null()) {
                let _ = write!(self.text, "\n\nSelected context:\n{context}");
            }
            for value in &msg.attachments {
                self.attach(value, base, mode)?;
            }
        }
        Ok(())
    }

    pub(crate) fn image_pairs(&self) -> Vec<(&str, &str)> {
        self.images
            .iter()
            .map(|(mime, data)| (mime.as_str(), data.as_str()))
            .collect()
    }

    pub(crate) fn with_history(&self) -> String {
        if self.history.is_empty() {
            return self.text.clone();
        }
        let mut text = String::from("Previous conversation:\n");
        for (role, content) in &self.history {
            let _ = writeln!(text, "{role}: {content}");
        }
        text.push_str("\nCurrent request:\n");
        text.push_str(&self.text);
        text
    }

    fn attach(&mut self, att: &Value, dir: Option<&Path>, mode: &Mode) -> Result<(), Error> {
        let invalid =
            || Error::Process("The attachment is missing or invalid. Attach it again.".into());
        let mime = att["mimeType"].as_str().ok_or_else(invalid)?;
        let bytes = if let Some(data) = att["dataUrl"].as_str() {
            let data = data
                .strip_prefix(&format!("data:{mime};base64,"))
                .ok_or_else(invalid)?;
            STANDARD.decode(data).map_err(|_| invalid())?
        } else {
            let id = att["id"]
                .as_str()
                .filter(|s| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                })
                .ok_or_else(invalid)?;
            let dir = dir.ok_or_else(invalid)?;
            let path = std::fs::read_dir(dir)
                .map_err(|_| invalid())?
                .flatten()
                .find(|e| {
                    e.path().file_stem() == Some(id.as_ref())
                        && e.file_type().is_ok_and(|t| t.is_file())
                })
                .ok_or_else(invalid)?;
            std::fs::read(path.path()).map_err(|_| invalid())?
        };
        if mime.starts_with("text/") || mime == "application/json" {
            let content = String::from_utf8(bytes).map_err(|_| invalid())?;
            let _ = write!(
                self.text,
                "\n\nAttachment {}:\n{content}",
                att["name"].as_str().unwrap_or("file")
            );
        } else if matches!(
            mime,
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) && matches!(
            mode,
            Mode::CodexAppServer(_) | Mode::ClaudeStreamJson(_) | Mode::AcpCli(_)
        ) {
            self.images.push((mime.into(), STANDARD.encode(bytes)));
        } else {
            return Err(Error::Process(format!(
                "The selected provider cannot accept this attachment ({mime}). Remove it or select a compatible provider."
            )));
        }
        Ok(())
    }
}

fn is_command(msg: &ConversationMessage) -> bool {
    msg.attachments.is_empty()
        && msg
            .text
            .split_whitespace()
            .next()
            .and_then(|s| s.strip_prefix('/'))
            .is_some_and(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))
            })
}

fn provider_binding(
    orchestrator: &Orchestrator,
    run: &Run,
    mode: &Mode,
    prior: u64,
) -> Result<(Option<std::path::PathBuf>, Option<String>), Error> {
    let driver = match mode {
        Mode::CodexAppServer(_) => "codex",
        Mode::ClaudeStreamJson(_) => "claudeAgent",
        Mode::CursorSidecar(_) => "cursor",
        Mode::OpenCodeHttp { .. } => "opencode",
        Mode::AcpCli(spec) => spec.driver_slug.as_deref().unwrap_or_else(|| {
            legion_providers::drivers::normalize_driver_slug(run.provider_instance_id.as_str())
        }),
        _ => "",
    };

    let conn = orchestrator
        .sink()
        .db()
        .lock()
        .map_err(|_| Error::Persistence("database lock poisoned".into()))?;
    let base = conn
        .path()
        .and_then(|p| Path::new(p).parent())
        .map(|p| p.join("attachments"));
    let raw: Option<String> = if driver.is_empty() || run.fresh_context == Some(true) {
        None
    } else {
        conn.query_row("SELECT payload_json FROM orchestration_v2_projection_provider_threads WHERE thread_id=?1 AND driver=?2 AND provider_instance_id=?3 AND coalesce(last_run_ordinal,0)=?4 ORDER BY updated_at DESC LIMIT 1",
                rusqlite::params![run.thread_id.as_str(),driver,run.provider_instance_id.as_str(),prior],|r|r.get(0)).optional()?
    };
    let thread = raw
        .map(|s| serde_json::from_str::<ProviderThread>(&s))
        .transpose()?;
    let id = thread
        .and_then(|t| t.native_thread_ref)
        .filter(|r| r.driver.as_str() == driver && r.strength == NativeRefStrength::Strong)
        .and_then(|r| r.native_id)
        .filter(|s| !s.trim().is_empty());
    Ok((base, id))
}
