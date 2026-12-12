use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use legion_protocol::provider_env::SanitizedEnv;
use legion_providers::core::resolve_cli_model_arg;
use legion_providers::drivers::{
    AntigravityInstallTarget, ProviderLaunchSpec, build_antigravity_launch_spec,
    resolve_antigravity_instance_directories,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::driver_resolver::config::InstanceConfig;

use super::process::TextProcess;

pub(super) async fn generate(
    settings_path: &Path,
    cfg: &InstanceConfig,
    selection: &Value,
    prompt: &str,
) -> Result<String, String> {
    let directory = tempfile::Builder::new()
        .prefix("legion-tile-")
        .tempdir()
        .map_err(|_| "Could not create the isolated provider workspace.")?;
    let model = resolve_cli_model_arg(&cfg.driver, selection["model"].as_str().unwrap_or_default());
    let mut spec = launch_spec(settings_path, cfg, selection, directory.path())?;
    let text = match cfg.driver.as_str() {
        "codex" => codex(&mut spec, model.as_deref(), prompt, directory.path()).await?,
        "claudeAgent" => claude(&mut spec, model.as_deref(), prompt, directory.path()).await?,
        "pi" => pi(&mut spec, model.as_deref(), prompt, directory.path()).await?,
        "cursor" => cursor(&mut spec, model.as_deref(), prompt, directory.path()).await?,
        "grok" | "opencode" | "kiro" | "antigravity" => {
            acp(
                &spec,
                &cfg.driver,
                model.as_deref(),
                prompt,
                directory.path(),
            )
            .await?
        }
        _ => return Err("The selected provider has no tile generation adapter.".to_owned()),
    };
    if text.trim().is_empty() {
        return Err("The selected provider returned no proposal text.".to_owned());
    }
    Ok(text)
}

fn add_cursor_credentials(
    settings_path: &Path,
    selection: &Value,
    env: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    if !env.contains_key("CURSOR_API_KEY") && std::env::var("CURSOR_API_KEY").is_err() {
        let binding = selection["instanceId"].as_str().unwrap_or("cursor");
        let hash = hex::encode(Sha256::digest(format!("6:cursor{binding}")));
        if let Some(root) = settings_path.parent() {
            let credentials = legion_remote::secrets::FileSecretStore::from_state_dir(root)
                .ok()
                .and_then(|store| {
                    store
                        .get_utf8(&format!("provider-auth-{hash}"))
                        .ok()
                        .flatten()
                })
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
            if let Some(credentials) = credentials {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis());
                if credentials["apiKeyExpiresAtMs"]
                    .as_u64()
                    .is_some_and(|expiry| u128::from(expiry) <= now)
                {
                    return Err(
                        "The Cursor sign-in has expired. Sign in again in provider settings."
                            .to_owned(),
                    );
                }
                if let Some(key) = credentials["apiKey"].as_str().filter(|key| !key.is_empty()) {
                    env.insert("CURSOR_API_KEY".to_owned(), key.to_owned());
                }
            }
        }
    }
    Ok(())
}

fn append_reasoning_args(args: &mut Vec<String>, driver: &str, selection: &Value) {
    if let Some(effort) = selection["options"]
        .as_array()
        .and_then(|options| {
            options
                .iter()
                .find(|option| option["id"] == "reasoningEffort")
        })
        .and_then(|option| option["value"].as_str())
    {
        match driver {
            "codex" => args.extend([
                "--config".to_owned(),
                format!("model_reasoning_effort={}", json!(effort)),
            ]),
            "claudeAgent" => args.extend(["--effort".to_owned(), effort.to_owned()]),
            "grok" => args.extend(["--reasoning-effort".to_owned(), effort.to_owned()]),
            _ => {}
        }
    }
}

fn antigravity_launch(
    settings_path: &Path,
    selection: &Value,
    cwd: &Path,
    executable: &str,
) -> Result<ProviderLaunchSpec, String> {
    let san = SanitizedEnv::from_entries(std::env::vars(), cfg!(windows));
    let root = settings_path.parent().unwrap_or(Path::new("."));
    let dirs = resolve_antigravity_instance_directories(
        &root.to_string_lossy(),
        &cwd.to_string_lossy(),
        selection["instanceId"].as_str().unwrap_or("antigravity"),
    );
    reject_antigravity_hooks(Path::new(&dirs.gemini_home))?;
    let launch = build_antigravity_launch_spec(
        &san,
        &AntigravityInstallTarget::AgyCli {
            executable: executable.to_owned(),
        },
        &dirs,
        None,
    );
    Ok(launch)
}

fn launch_spec(
    settings_path: &Path,
    cfg: &InstanceConfig,
    selection: &Value,
    cwd: &Path,
) -> Result<ProviderLaunchSpec, String> {
    let executable = cfg
        .binary_path
        .as_deref()
        .unwrap_or(match cfg.driver.as_str() {
            "codex" => "codex",
            "claudeAgent" => "claude",
            "cursor" => "cursor-agent",
            "grok" => "grok",
            "opencode" => "opencode",
            "kiro" => "kiro-cli",
            "antigravity" => "agy",
            "pi" => "pi",
            _ => return Err("The selected provider has no executable.".to_owned()),
        });
    let mut env = cfg.env.clone();
    if let Some(key) = cfg.api_key.as_ref().filter(|key| !key.is_empty()) {
        let variable = match cfg.driver.as_str() {
            "antigravity" => Some("GEMINI_API_KEY"),
            "grok" => Some("XAI_API_KEY"),
            "claudeAgent" => Some("ANTHROPIC_API_KEY"),
            _ => None,
        };
        if let Some(variable) = variable {
            env.insert(variable.to_owned(), key.clone());
        }
    }
    if cfg.driver == "cursor" {
        add_cursor_credentials(settings_path, selection, &mut env)?;
    }
    let mut removed_env_keys = vec![
        "CLAUDECODE".to_owned(),
        "CLAUDE_CODE_SSE_PORT".to_owned(),
        "CLAUDE_CODE_ENTRYPOINT".to_owned(),
        "ELECTRON_RUN_AS_NODE".to_owned(),
    ];
    if let Some(home) = &cfg.home_path {
        match cfg.driver.as_str() {
            "codex" => {
                env.insert("CODEX_HOME".to_owned(), home.clone());
            }
            "claudeAgent" => {
                env.insert("CLAUDE_CONFIG_DIR".to_owned(), home.clone());
            }
            "pi" => {
                env.insert("PI_CODING_AGENT_DIR".to_owned(), home.clone());
            }
            _ => {}
        }
    }
    let mut args = cfg.extra_args.clone();
    append_reasoning_args(&mut args, &cfg.driver, selection);
    match cfg.driver.as_str() {
        "grok" => {
            args.extend(["--permission-mode", "default", "agent", "stdio"].map(str::to_owned));
        }
        "opencode" => {
            args.insert(0, "acp".to_owned());
            args.push("--pure".to_owned());
            env.insert(
                "OPENCODE_CONFIG_CONTENT".to_owned(),
                json!({"permission":"deny","mcp":{}}).to_string(),
            );
        }
        "kiro" => {
            args.splice(
                0..0,
                ["acp", "--agent-engine=v3", "--auth-method=cli"].map(str::to_owned),
            );
        }
        "antigravity" => {
            let launch = antigravity_launch(settings_path, selection, cwd, executable)?;
            let mut inherited = launch.env;
            inherited.extend(env);
            env = inherited;
            removed_env_keys.extend(launch.removed_env_keys);
            args.splice(0..0, launch.args);
            args.extend(["--include-default-customizations=false", "--sandbox"].map(str::to_owned));
        }
        _ => {}
    }
    Ok(ProviderLaunchSpec {
        executable: executable.to_owned(),
        args,
        env,
        removed_env_keys,
        cwd: None,
        cancel_behavior: "interrupt",
    })
}

fn reject_antigravity_hooks(profile: &Path) -> Result<(), String> {
    for (name, field) in [("hooks.json", "hooks"), ("mcp_config.json", "mcpServers")] {
        let path = profile.join("config").join(name);
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                return Err(
                    "Antigravity global tool configuration could not be inspected.".to_owned(),
                );
            }
        };
        if !metadata.is_file() || metadata.is_symlink() || metadata.len() > 64_000 {
            return Err(
                "Antigravity tile assistance is unavailable for this global tool configuration."
                    .to_owned(),
            );
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|_| "Antigravity global tool configuration could not be read.")?;
        if raw.trim().is_empty() {
            continue;
        }
        let configuration: Value = serde_json::from_str(&raw)
            .map_err(|_| "Antigravity global tool configuration is invalid.")?;
        let entries = configuration.get(field).unwrap_or(&configuration);
        if entries
            .as_object()
            .is_none_or(|entries| !entries.is_empty())
        {
            return Err("Antigravity tile assistance is unavailable for profiles with global hooks or MCP servers. Choose another text provider.".to_owned());
        }
    }
    Ok(())
}

async fn codex(
    spec: &mut ProviderLaunchSpec,
    model: Option<&str>,
    prompt: &str,
    cwd: &Path,
) -> Result<String, String> {
    let mut discovery = spec.clone();
    discovery
        .args
        .extend(["mcp", "list", "--json"].map(str::to_owned));
    let mut process = TextProcess::spawn(&discovery, cwd)?;
    process.close_input();
    let mut servers = String::new();
    while let Some(line) = process.line().await? {
        servers.push_str(&line);
    }
    process.finish()?;
    let servers: Vec<Value> = serde_json::from_str(&servers)
        .map_err(|_| "Codex could not list MCP servers for an isolated text request.")?;
    drop(process);
    let table: BTreeMap<String, &'static str> = servers
        .iter()
        .filter_map(|server| {
            server["name"].as_str().map(|name| {
                let transport = if server["transport"]["type"] == "streamable_http" {
                    "url=\"https://legion-disabled.invalid\""
                } else {
                    "command=\"legion-disabled-mcp\""
                };
                (name.to_owned(), transport)
            })
        })
        .collect();
    let output = cwd.join("answer.txt");
    let mut args = vec!["exec".to_owned()];
    args.extend(spec.args.clone());
    for setting in [
        "features.connectors=false",
        "features.plugins=false",
        "features.apps=false",
        "features.hooks=false",
        "features.codex_hooks=false",
        "features.shell_tool=false",
        "features.unified_exec=false",
        "features.apply_patch_freeform=false",
        "web_search=\"disabled\"",
    ] {
        args.extend(["--config".to_owned(), setting.to_owned()]);
    }
    if !table.is_empty() {
        // Codex validates transport fields even on disabled MCP entries.
        let entries = table
            .iter()
            .map(|(name, transport)| format!("{}={{enabled=false,{transport}}}", json!(name)))
            .collect::<Vec<_>>()
            .join(",");
        args.extend(["--config".to_owned(), format!("mcp_servers={{{entries}}}")]);
    }
    args.extend(
        [
            "--ephemeral",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
        ]
        .map(str::to_owned),
    );
    if let Some(model) = model {
        args.extend(["--model".to_owned(), model.to_owned()]);
    }
    args.extend([
        "--output-last-message".to_owned(),
        output.to_string_lossy().into_owned(),
        "-".to_owned(),
    ]);
    spec.args = args;
    let mut process = TextProcess::spawn(spec, cwd)?;
    process.write(prompt).await?;
    process.close_input();
    while process.line().await?.is_some() {}
    process.finish()?;
    let file = std::fs::File::open(&output).map_err(
        |_| "Codex did not complete the proposal. Check its model selection and authentication.",
    )?;
    let mut bytes = Vec::new();
    file.take((super::MAX_OUTPUT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Codex's final response could not be read.")?;
    if bytes.len() > super::MAX_OUTPUT_BYTES {
        return Err("Codex exceeded the output limit.".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "Codex returned invalid text.".to_owned())
}

async fn claude(
    spec: &mut ProviderLaunchSpec,
    model: Option<&str>,
    prompt: &str,
    cwd: &Path,
) -> Result<String, String> {
    spec.args.extend(
        [
            "-p",
            "--output-format",
            "json",
            "--tools",
            "",
            "--settings",
            "{\"disableAllHooks\":true}",
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--mcp-config",
            "{\"mcpServers\":{}}",
            "--permission-mode",
            "dontAsk",
            "--disable-slash-commands",
            "--no-session-persistence",
        ]
        .map(str::to_owned),
    );
    if let Some(model) = model {
        spec.args.extend(["--model".to_owned(), model.to_owned()]);
    }
    let mut process = TextProcess::spawn(spec, cwd)?;
    process.write(prompt).await?;
    process.close_input();
    let mut output = String::new();
    while let Some(line) = process.line().await? {
        output.push_str(&line);
    }
    process.finish()?;
    let reply: Value = serde_json::from_str(&output)
        .map_err(|_| "Claude Code did not return a valid text response.")?;
    if reply["is_error"] == true {
        return Err("Claude Code could not generate the proposal. Check its model selection and authentication.".to_owned());
    }
    Ok(reply["result"].as_str().unwrap_or_default().to_owned())
}

async fn cursor(
    spec: &mut ProviderLaunchSpec,
    model: Option<&str>,
    prompt: &str,
    cwd: &Path,
) -> Result<String, String> {
    let config_dir = cwd.join("cursor-config");
    std::fs::create_dir(&config_dir).map_err(|_| "Could not isolate Cursor configuration.")?;
    let mut isolated = json!({
        "version":1,"permissions":{"allow":[],"deny":["Shell(*)","Read(*)","Write(*)","Mcp(*)","WebSearch(*)","WebFetch(*)"]},
        "approvalMode":"allowlist","sandbox":{"mode":"enabled"},"autoAcceptWebSearch":false
    });
    let original = spec
        .env
        .get("CURSOR_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("CURSOR_CONFIG_DIR").map(std::path::PathBuf::from))
        .or_else(|| {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|home| std::path::PathBuf::from(home).join(".cursor"))
        });
    if let Some(auth) = original
        .and_then(|root| std::fs::read(root.join("cli-config.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|config| config.get("authInfo").cloned())
    {
        isolated["authInfo"] = auth;
    }
    std::fs::write(config_dir.join("cli-config.json"), isolated.to_string())
        .map_err(|_| "Could not isolate Cursor permissions.")?;
    spec.env.insert(
        "CURSOR_CONFIG_DIR".to_owned(),
        config_dir.to_string_lossy().into_owned(),
    );
    spec.env.insert(
        "CURSOR_DATA_DIR".to_owned(),
        cwd.join("cursor-data").to_string_lossy().into_owned(),
    );
    spec.env
        .insert("CURSOR_AGENT_SETTING_SOURCES".to_owned(), String::new());
    spec.args.extend(
        [
            "--print",
            "--output-format",
            "stream-json",
            "--mode",
            "ask",
            "--sandbox",
            "enabled",
        ]
        .map(str::to_owned),
    );
    if let Some(model) = model {
        spec.args.extend(["--model".to_owned(), model.to_owned()]);
    }
    let mut process = TextProcess::spawn(spec, cwd)?;
    process.write(prompt).await?;
    process.close_input();
    let mut result = String::new();
    while let Some(line) = process.line().await? {
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if matches!(value["type"].as_str(), Some("tool_call" | "tool_result")) {
            return Err("Cursor attempted to use tools during tile assistance.".to_owned());
        }
        if value["type"] == "result" {
            if value["is_error"] == true {
                return Err("Cursor could not generate the proposal.".to_owned());
            }
            value["result"]
                .as_str()
                .unwrap_or_default()
                .clone_into(&mut result);
        }
    }
    process.finish()?;
    Ok(result)
}

fn pi_args(configured: &[String]) -> Vec<String> {
    let mut args = Vec::new();
    let mut configured = configured.iter();
    while let Some(arg) = configured.next() {
        if matches!(
            arg.as_str(),
            "--extension"
                | "-e"
                | "--tools"
                | "-t"
                | "--exclude-tools"
                | "-xt"
                | "--skill"
                | "--prompt-template"
                | "--system-prompt"
                | "--append-system-prompt"
        ) {
            configured.next();
        } else if ![
            "--extension=",
            "-e=",
            "--tools=",
            "-t=",
            "--exclude-tools=",
            "-xt=",
            "--skill=",
            "--prompt-template=",
            "--system-prompt=",
            "--append-system-prompt=",
        ]
        .iter()
        .any(|prefix| arg.starts_with(prefix))
        {
            args.push(arg.clone());
        }
    }
    args
}

async fn pi(
    spec: &mut ProviderLaunchSpec,
    model: Option<&str>,
    prompt: &str,
    cwd: &Path,
) -> Result<String, String> {
    spec.args = pi_args(&spec.args);
    spec.args.extend(
        [
            "--mode",
            "rpc",
            "--no-session",
            "--offline",
            "--no-extensions",
            "--no-tools",
            "--no-context-files",
            "--no-skills",
            "--no-prompt-templates",
        ]
        .map(str::to_owned),
    );
    let mut process = TextProcess::spawn(spec, cwd)?;
    if let Some(model) = model {
        let (provider, model) = model
            .split_once('/')
            .ok_or("Pi models must use provider/model format.")?;
        process
            .send(&json!({"id":"model","type":"set_model","provider":provider,"modelId":model}))
            .await?;
        loop {
            let line = process
                .line()
                .await?
                .ok_or("Pi closed before selecting the model.")?;
            if let Ok(value) = serde_json::from_str::<Value>(&line)
                && value["id"] == "model"
            {
                if value["success"] != true {
                    return Err("Pi rejected the selected model.".to_owned());
                }
                break;
            }
        }
    }
    process
        .send(&json!({"id":"prompt","type":"prompt","message":prompt}))
        .await?;
    let mut output = String::new();
    while let Some(line) = process.line().await? {
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        match value["type"].as_str() {
            Some("tool_execution_start" | "tool_execution_update" | "tool_execution_end") => {
                return Err("Pi attempted to use tools during tile assistance.".to_owned());
            }
            Some("response") if value["success"] == false => {
                return Err("Pi rejected the text generation request.".to_owned());
            }
            Some("message_end") if value["message"]["role"] == "assistant" => {
                if value["message"]["stopReason"] == "error" {
                    return Err("Pi could not generate the proposal. Check its model selection and authentication.".to_owned());
                }
                output = value["message"]["content"]
                    .as_array()
                    .map(|parts| {
                        parts
                            .iter()
                            .filter(|part| part["type"] == "text")
                            .filter_map(|part| part["text"].as_str())
                            .collect()
                    })
                    .unwrap_or_default();
            }
            Some("agent_end" | "agent_settled") => return Ok(output),
            _ => {}
        }
    }
    Err("Pi closed before completing the proposal.".to_owned())
}

async fn acp(
    spec: &ProviderLaunchSpec,
    driver: &str,
    model: Option<&str>,
    prompt: &str,
    cwd: &Path,
) -> Result<String, String> {
    let mut process = TextProcess::spawn(spec, cwd)?;
    let mut output = String::new();
    process.rpc(1, "initialize", json!({"protocolVersion":1,"clientInfo":{"name":"legion-tile-assistant","version":"1"},"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}}), &mut output).await?;
    let session = process
        .rpc(
            2,
            "session/new",
            json!({"cwd":cwd.to_string_lossy(),"mcpServers":[]}),
            &mut output,
        )
        .await?;
    let session_id = session["sessionId"]
        .as_str()
        .ok_or("The provider returned an invalid session.")?;
    if driver == "kiro" {
        process
            .rpc(
                3,
                "session/set_config_option",
                json!({"sessionId":session_id,"configId":"autopilot","value":"off"}),
                &mut output,
            )
            .await?;
    }
    if let Some(model) = model
        && session["models"]["currentModelId"].as_str() != Some(model)
    {
        process
            .rpc(
                4,
                "session/set_model",
                json!({"sessionId":session_id,"modelId":model}),
                &mut output,
            )
            .await?;
    }
    let available_modes = session["modes"]["availableModes"].as_array();
    if let Some(mode) = available_modes.and_then(|modes| {
        modes
            .iter()
            .find(|m| matches!(m["id"].as_str(), Some("ask" | "default" | "plan")))
    }) {
        process
            .rpc(
                5,
                "session/set_mode",
                json!({"sessionId":session_id,"modeId":mode["id"]}),
                &mut output,
            )
            .await?;
    }
    let result = process
        .rpc(
            6,
            "session/prompt",
            json!({"sessionId":session_id,"prompt":[{"type":"text","text":prompt}]}),
            &mut output,
        )
        .await?;
    if result["stopReason"] == "cancelled" {
        return Err("The provider cancelled tile generation.".to_owned());
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_launch_covers_every_advertised_cli_driver() {
        let selection = json!({"instanceId":"chosen","model":"selected"});
        for spec in legion_providers::drivers::BUILTIN_DRIVER_SPECS
            .iter()
            .filter(|s| s.supports_text_generation)
        {
            let cfg = InstanceConfig {
                driver: spec.slug.to_owned(),
                binary_path: None,
                home_path: None,
                base_url: None,
                api_key: None,
                extra_args: vec![],
                env: BTreeMap::new(),
            };
            let launch = launch_spec(
                Path::new("settings.json"),
                &cfg,
                &selection,
                Path::new("isolated"),
            )
            .expect("supported adapter");
            assert!(!launch.executable.is_empty());
            assert!(!launch.args.iter().any(|arg| arg == "--always-approve" || arg == "--dangerously-skip-permissions"));
        }
    }

    fn fixture(source: &str) -> (tempfile::TempDir, ProviderLaunchSpec) {
        let directory = tempfile::tempdir().expect("fixture directory");
        let script = directory.path().join("provider.mjs");
        std::fs::write(&script, source).expect("fixture source");
        let spec = ProviderLaunchSpec {
            executable: "node".to_owned(),
            args: vec![script.to_string_lossy().into_owned()],
            env: BTreeMap::new(),
            removed_env_keys: vec![],
            cwd: None,
            cancel_behavior: "interrupt",
        };
        (directory, spec)
    }

    #[tokio::test]
    async fn live_fixture_claude_runs_explicit_selection_without_tools() {
        let (directory, mut spec) = fixture(
            r#"
            import assert from 'node:assert/strict';
            const args = process.argv.slice(2);
            assert.equal(args[args.indexOf('--tools') + 1], '');
            assert.equal(args[args.indexOf('--permission-mode') + 1], 'dontAsk');
            assert.equal(args[args.indexOf('--model') + 1], 'chosen-model');
            assert.ok(args.includes('--no-session-persistence'));
            let input = ''; for await (const part of process.stdin) input += part;
            assert.equal(input, 'synthetic tile');
            process.stdout.write(JSON.stringify({is_error:false,result:'{"answer":"fixture"}'}));
        "#,
        );
        let result = claude(
            &mut spec,
            Some("chosen-model"),
            "synthetic tile",
            directory.path(),
        )
        .await
        .expect("headless response");
        assert_eq!(result, r#"{"answer":"fixture"}"#);
    }

    #[tokio::test]
    async fn live_fixture_codex_disables_discovered_mcp_and_reads_final_message() {
        let (directory, mut spec) = fixture(
            r#"
            import assert from 'node:assert/strict'; import fs from 'node:fs';
            const args = process.argv.slice(2);
            if (args.includes('mcp')) {
                console.log(JSON.stringify([{name:'with.dot',enabled:true,transport:{type:'stdio'}}]));
            } else {
                assert.equal(args[0], 'exec');
                assert.equal(args[args.indexOf('--model') + 1], 'chosen-model');
                assert.equal(args[args.indexOf('--sandbox') + 1], 'read-only');
                assert.ok(args.includes('features.shell_tool=false'));
                assert.ok(args.includes('features.hooks=false'));
                assert.ok(args.includes('mcp_servers={"with.dot"={enabled=false,command="legion-disabled-mcp"}}'));
                assert.ok(args.includes('--ephemeral'));
                let text = ''; for await (const part of process.stdin) text += part;
                assert.equal(text, 'synthetic tile');
                fs.writeFileSync(args[args.indexOf('--output-last-message') + 1], 'fixture answer');
            }
        "#,
        );
        let script = &spec.args[0];
        let shim = directory.path().join(if cfg!(windows) {
            "provider.cmd"
        } else {
            "provider.sh"
        });
        if cfg!(windows) {
            std::fs::write(&shim, format!("@node \"{script}\" %*\r\n")).expect("fixture shim");
        } else {
            std::fs::write(&shim, format!("#!/bin/sh\nexec node \"{script}\" \"$@\"\n"))
                .expect("fixture shim");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o700))
                    .expect("executable shim");
            }
        }
        spec.executable = shim.to_string_lossy().into_owned();
        spec.args.clear();
        assert_eq!(
            codex(
                &mut spec,
                Some("chosen-model"),
                "synthetic tile",
                directory.path()
            )
            .await
            .expect("codex response"),
            "fixture answer"
        );
    }

    #[tokio::test]
    async fn live_fixture_cursor_uses_isolated_denials_and_explicit_model() {
        let (directory, mut spec) = fixture(
            r#"
            import assert from 'node:assert/strict'; import fs from 'node:fs';
            const config = JSON.parse(fs.readFileSync(process.env.CURSOR_CONFIG_DIR + '/cli-config.json', 'utf8'));
            assert.deepEqual(config.permissions.allow, []);
            for (const tool of ['Read(*)','Write(*)','Shell(*)','Mcp(*)']) assert.ok(config.permissions.deny.includes(tool));
            assert.ok(process.argv.includes('chosen-model'));
            let input = ''; for await (const part of process.stdin) input += part;
            assert.equal(input, 'synthetic tile');
            process.stdout.write(JSON.stringify({type:'result',is_error:false,result:'fixture answer'}) + '\n');
        "#,
        );
        assert_eq!(
            cursor(
                &mut spec,
                Some("chosen-model"),
                "synthetic tile",
                directory.path()
            )
            .await
            .expect("cursor response"),
            "fixture answer"
        );
    }

    #[tokio::test]
    async fn live_fixture_pi_sets_model_and_collects_only_assistant_text() {
        let (directory, mut spec) = fixture(
            r#"
            import assert from 'node:assert/strict'; import readline from 'node:readline';
            for (const flag of ['--no-tools','--no-extensions','--no-session']) assert.ok(process.argv.includes(flag));
            for await (const line of readline.createInterface({input:process.stdin})) {
                const m = JSON.parse(line);
                if (m.type === 'set_model') {
                    assert.equal(m.provider, 'vendor'); assert.equal(m.modelId, 'chosen');
                    console.log(JSON.stringify({id:m.id,type:'response',success:true}));
                } else if (m.type === 'prompt') {
                    assert.equal(m.message, 'synthetic tile');
                    console.log(JSON.stringify({type:'message_end',message:{role:'assistant',content:[{type:'thinking',text:'private'},{type:'text',text:'fixture answer'}]}}));
                    console.log(JSON.stringify({type:'agent_end'}));
                    break;
                }
            }
        "#,
        );
        assert_eq!(
            pi(
                &mut spec,
                Some("vendor/chosen"),
                "synthetic tile",
                directory.path()
            )
            .await
            .expect("pi response"),
            "fixture answer"
        );
    }

    const ACP_FIXTURE: &str = r#"
        import assert from 'node:assert/strict'; import readline from 'node:readline';
        for await (const line of readline.createInterface({input:process.stdin})) {
            const m = JSON.parse(line); let result = {};
            if (m.method === 'initialize') {
                assert.equal(m.params.clientCapabilities.fs.readTextFile, false);
                assert.equal(m.params.clientCapabilities.fs.writeTextFile, false);
                assert.equal(m.params.clientCapabilities.terminal, false);
            } else if (m.method === 'session/new') {
                assert.deepEqual(m.params.mcpServers, []);
                result = {sessionId:'fixture-session',models:{currentModelId:'old-model'},modes:{availableModes:[{id:'ask'}]}};
            } else if (m.method === 'session/set_config_option') {
                assert.equal(m.params.configId, 'autopilot'); assert.equal(m.params.value, 'off');
            } else if (m.method === 'session/set_model') {
                assert.equal(m.params.modelId, 'chosen-model');
            } else if (m.method === 'session/set_mode') {
                assert.equal(m.params.modeId, 'ask');
            } else if (m.method === 'session/prompt') {
                assert.equal(m.params.prompt[0].text, 'synthetic tile');
                console.log(JSON.stringify({jsonrpc:'2.0',method:'session/update',params:{update:{sessionUpdate:'agent_message_chunk',content:{type:'text',text:'fixture answer'}}}}));
                result = {stopReason:'end_turn'};
            }
            console.log(JSON.stringify({jsonrpc:'2.0',id:m.id,result}));
        }
    "#;

    #[tokio::test]
    async fn live_fixture_acp_negotiates_denied_client_capabilities_for_each_driver() {
        for driver in ["grok", "opencode", "kiro", "antigravity"] {
            let (directory, spec) = fixture(ACP_FIXTURE);
            assert_eq!(
                acp(
                    &spec,
                    driver,
                    Some("chosen-model"),
                    "synthetic tile",
                    directory.path()
                )
                .await
                .expect("acp response"),
                "fixture answer"
            );
        }
    }

    #[tokio::test]
    async fn live_fixture_acp_rejects_tools_instead_of_granting_permission() {
        let source = ACP_FIXTURE.replace("assert.equal(m.params.prompt[0].text, 'synthetic tile');", "console.log(JSON.stringify({jsonrpc:'2.0',id:99,method:'session/request_permission',params:{}}));");
        let (directory, spec) = fixture(&source);
        let error = acp(
            &spec,
            "grok",
            Some("chosen-model"),
            "synthetic tile",
            directory.path(),
        )
        .await
        .expect_err("tools refused");
        assert!(error.contains("attempted to use a tool"));
    }

    #[tokio::test]
    async fn live_fixture_failed_cli_cannot_return_a_successful_proposal() {
        let (directory, mut spec) = fixture(
            "process.stdin.resume(); process.stdin.on('end', () => {console.log(JSON.stringify({result:'pretend success'}));process.exitCode=1});",
        );
        assert!(
            claude(
                &mut spec,
                Some("chosen-model"),
                "synthetic tile",
                directory.path()
            )
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn live_fixture_oversized_output_is_rejected() {
        let (directory, mut spec) = fixture(
            "process.stdin.resume(); process.stdin.on('end', () => process.stdout.write('x'.repeat(2 * 1024 * 1024 + 1)));",
        );
        let error = claude(
            &mut spec,
            Some("chosen-model"),
            "synthetic tile",
            directory.path(),
        )
        .await
        .expect_err("output bound");
        assert!(error.contains("output limit"));
    }
}
