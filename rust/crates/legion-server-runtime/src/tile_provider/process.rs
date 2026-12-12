use std::io::{BufRead, BufReader, PipeWriter, Read, Write};
use std::path::Path;

use legion_process_ffi::env::SanitizedChildEnv;
use legion_process_ffi::supervisor::{JobProcessSupervisor, ProcessToken, SpawnSpec};
use legion_providers::drivers::ProviderLaunchSpec;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::MAX_OUTPUT_BYTES;

pub(super) struct TextProcess {
    supervisor: JobProcessSupervisor,
    token: ProcessToken,
    stdin: Option<PipeWriter>,
    lines: mpsc::Receiver<Result<String, String>>,
    bytes: usize,
}

impl TextProcess {
    pub(super) fn spawn(spec: &ProviderLaunchSpec, cwd: &Path) -> Result<Self, String> {
        let mut env = SanitizedChildEnv::from_os_env();
        for key in &spec.removed_env_keys {
            env.remove(key);
        }
        for (key, value) in &spec.env {
            env.set(key, value);
        }
        for key in [
            "LEGION_MCP_URL",
            "LEGION_MCP_BEARER",
            "LEGION_MCP_BEARER_TOKEN",
            "LEGION_PI_MCP_EXTENSION_PATH",
            "LEGION_PI_RUNTIME_MODE",
        ] {
            env.remove(key);
        }
        let (program, args) =
            crate::driver_resolver::resolve_spawn_program_args(&spec.executable, &spec.args);
        let mut supervisor = JobProcessSupervisor::new()
            .map_err(|_| "Could not initialize provider supervision.")?;
        let (token, mut pipes) = supervisor.spawn(&SpawnSpec::new(program).args(args).cwd(cwd).env(env))
            .map_err(|_| "The selected provider CLI could not start. Check its configured executable and authentication.")?;
        let stdout = pipes
            .take_stdout()
            .ok_or("The provider output pipe is unavailable.")?;
        if let Some(mut stderr) = pipes.take_stderr() {
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            });
        }
        let (sender, lines) = mpsc::channel(32);
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut received = 0;
            loop {
                let mut bytes = Vec::new();
                match reader
                    .by_ref()
                    .take((MAX_OUTPUT_BYTES + 1) as u64)
                    .read_until(b'\n', &mut bytes)
                {
                    Ok(0) => break,
                    Ok(_) if received + bytes.len() <= MAX_OUTPUT_BYTES => {
                        received += bytes.len();
                        let line = String::from_utf8(bytes)
                            .map_err(|_| "The provider returned invalid text.".to_owned());
                        if sender.blocking_send(line).is_err() {
                            break;
                        }
                    }
                    _ => {
                        let _ = sender.blocking_send(Err(
                            "The provider response exceeds the output limit.".to_owned(),
                        ));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            supervisor,
            token,
            stdin: pipes.take_stdin(),
            lines,
            bytes: 0,
        })
    }

    pub(super) async fn send(&mut self, value: &Value) -> Result<(), String> {
        let mut line =
            serde_json::to_string(value).map_err(|_| "Could not encode the provider request.")?;
        line.push('\n');
        self.write(&line).await
    }

    pub(super) async fn write(&mut self, value: &str) -> Result<(), String> {
        let mut pipe = self
            .stdin
            .as_ref()
            .ok_or("The provider input pipe is closed.")?
            .try_clone()
            .map_err(|_| "Could not open the provider input pipe.")?;
        let bytes = value.as_bytes().to_vec();
        tokio::task::spawn_blocking(move || pipe.write_all(&bytes).and_then(|()| pipe.flush()))
            .await
            .map_err(|_| "Could not write the provider request.")?
            .map_err(|_| "Could not send the provider request.".to_owned())
    }

    pub(super) fn close_input(&mut self) {
        self.stdin.take();
    }

    pub(super) fn finish(&mut self) -> Result<(), String> {
        match self.supervisor.wait_timeout(self.token, std::time::Duration::from_secs(1)) {
            Ok(Some(status)) if status.success() => Ok(()),
            _ => Err("The provider CLI failed before completing the request. Check its model selection and authentication.".to_owned()),
        }
    }

    pub(super) async fn line(&mut self) -> Result<Option<String>, String> {
        let Some(line) = self.lines.recv().await else {
            return Ok(None);
        };
        let line = line?;
        self.bytes += line.len();
        if self.bytes > MAX_OUTPUT_BYTES {
            return Err("The provider response exceeds the output limit.".to_owned());
        }
        Ok(Some(line))
    }

    pub(super) async fn rpc(
        &mut self,
        id: u64,
        method: &str,
        params: Value,
        output: &mut String,
    ) -> Result<Value, String> {
        self.send(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        while let Some(line) = self.line().await? {
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message.get("id") == Some(&json!(id)) && message.get("method").is_none() {
                if message.get("error").is_some() {
                    return Err(format!(
                        "The selected provider rejected {method}. Check its model selection and authentication."
                    ));
                }
                return Ok(message["result"].clone());
            }
            self.notification(&message, output).await?;
        }
        Err("The selected provider closed before completing the request.".to_owned())
    }

    async fn notification(&mut self, message: &Value, output: &mut String) -> Result<(), String> {
        if let Some(method) = message["method"].as_str() {
            if let Some(id) = message.get("id") {
                if method == "session/request_permission" {
                    self.send(&json!({"jsonrpc":"2.0","id":id,"result":{"outcome":{"outcome":"cancelled"}}})).await?;
                } else {
                    self.send(&json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Tile assistance does not allow tools."}})).await?;
                }
                return Err("The selected provider attempted to use a tool. Tile assistance only generates proposals.".to_owned());
            }
            let update = &message["params"]["update"];
            if matches!(
                update["sessionUpdate"].as_str(),
                Some("tool_call" | "tool_call_update")
            ) {
                return Err(
                    "The selected provider attempted to use a tool during tile assistance."
                        .to_owned(),
                );
            }
            if update["sessionUpdate"] == "agent_message_chunk"
                && update["content"]["type"] == "text"
            {
                output.push_str(update["content"]["text"].as_str().unwrap_or_default());
            }
        }
        Ok(())
    }
}
