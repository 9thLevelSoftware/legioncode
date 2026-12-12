#[path = "protocol_generation.rs"]
mod generation;
use generation::{acp, claude, codex, cursor, pi};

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

#[cfg(test)]
#[path = "protocol/tests.rs"]
mod tests;
