use legion_providers::drivers::antigravity::{
    antigravity_confirms_model, antigravity_model_unavailable_message,
};

use super::{BTreeMap, Path, ProviderLaunchSpec, Read, TextProcess, Value, json};

pub(super) async fn codex(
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
    file.take((super::super::MAX_OUTPUT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Codex's final response could not be read.")?;
    if bytes.len() > super::super::MAX_OUTPUT_BYTES {
        return Err("Codex exceeded the output limit.".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "Codex returned invalid text.".to_owned())
}

pub(super) async fn claude(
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

pub(super) async fn cursor(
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

pub(super) fn pi_args(configured: &[String]) -> Vec<String> {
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

pub(super) async fn pi(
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
                    .map_or_default(|parts| {
                        parts
                            .iter()
                            .filter(|part| part["type"] == "text")
                            .filter_map(|part| part["text"].as_str())
                            .collect()
                    });
            }
            Some("agent_end" | "agent_settled") => return Ok(output),
            _ => {}
        }
    }
    Err("Pi closed before completing the proposal.".to_owned())
}

pub(super) async fn acp(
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
    if driver == "antigravity" {
        if let Some(model) = model {
            let unavailable = || antigravity_model_unavailable_message(model);
            let response = process
                .rpc(
                    4,
                    "session/set_config_option",
                    json!({"sessionId":session_id,"configId":"model","value":model}),
                    &mut output,
                )
                .await
                .map_err(|_| unavailable())?;
            if !antigravity_confirms_model(&response, model) {
                return Err(unavailable());
            }
        }
    } else if let Some(model) = model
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
