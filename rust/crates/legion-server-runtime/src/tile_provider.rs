//! Ephemeral text generation for spatial authoring proposals.

use std::path::Path;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use legion_contracts::policy::ManagedPolicySummary;
use legion_providers::drivers::{BUILTIN_DRIVER_SPECS, normalize_driver_slug};
use serde_json::{Value, json};

#[path = "tile_provider/opencode.rs"]
mod opencode;
#[path = "tile_provider/process.rs"]
mod process;
#[path = "tile_provider/protocol.rs"]
mod protocol;

const MAX_OUTPUT_BYTES: usize = 2 * 1024 * 1024;
const GENERATION_TIMEOUT: Duration = Duration::from_secs(180);

/// Runs the explicitly selected model without attaching it to a conversation or checkout.
pub async fn generate(
    settings_path: &Path,
    project_id: &str,
    selection: &Value,
    prompt: &str,
    policy: Option<&ManagedPolicySummary>,
) -> Result<String, String> {
    if prompt.is_empty() || prompt.len() > 8 * 1024 * 1024 {
        return Err("The tile context exceeds the generation input limit.".to_owned());
    }
    let settings = read_settings(settings_path)?;
    let instance = selection["instanceId"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("Choose a configured provider.")?;
    let model = selection["model"]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 512 && !s.contains(['\r', '\n', '\0']))
        .ok_or("Choose a model for tile authoring.")?;
    let generators = &settings["textGenerators"];
    let generator = generators.get(instance);
    let configured = settings["providerInstances"].get(instance);
    let driver = normalize_driver_slug(
        configured
            .and_then(|v| v["driver"].as_str())
            .unwrap_or(instance),
    );
    check_policy(policy, driver, generator.is_some())?;
    if let Some(config) = generator {
        if config["enabled"].as_bool() == Some(false) {
            return Err("The selected text generator is disabled.".to_owned());
        }
        return tokio::time::timeout(
            GENERATION_TIMEOUT,
            generate_api(settings_path, instance, config, model, prompt),
        )
        .await
        .map_err(|_| {
            "The selected provider timed out. Try again or choose another model.".to_owned()
        })?;
    }
    if !BUILTIN_DRIVER_SPECS
        .iter()
        .any(|spec| spec.slug == driver && spec.supports_text_generation)
    {
        return Err("The selected provider does not support text generation.".to_owned());
    }
    let legacy = settings["providers"].get(driver);
    if configured.is_none() && legacy.is_none() && !matches!(instance, "codex" | "claudeAgent") {
        return Err("The selected provider is not configured in this environment.".to_owned());
    }
    let enabled = provider_enabled(&settings, project_id, instance, driver);
    if !enabled {
        return Err("The selected provider is disabled for this project.".to_owned());
    }
    let mut cfg =
        crate::driver_resolver::config::read_instance_config(Some(settings_path), instance);
    hydrate_environment(settings_path, &settings, instance, &mut cfg).await?;
    let config = &settings["providerInstances"][instance]["config"];
    if cfg.driver == "opencode"
        && let Some(url) = config["serverUrl"]
            .as_str()
            .filter(|url| !url.trim().is_empty())
            .or(cfg.base_url.as_deref())
    {
        let password = provider_secret(
            settings_path,
            &settings,
            instance,
            "opencode",
            "serverPassword",
            &config["serverPassword"],
        )
        .await?;
        return tokio::time::timeout(
            GENERATION_TIMEOUT,
            opencode::generate(url, &password, selection, prompt),
        )
        .await
        .map_err(|_| "The configured OpenCode server timed out.".to_owned())?;
    }
    tokio::time::timeout(
        GENERATION_TIMEOUT,
        protocol::generate(settings_path, &cfg, selection, prompt),
    )
    .await
    .map_err(|_| "The selected provider timed out. Try again or choose another model.".to_owned())?
}

fn read_settings(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(bytes) if bytes.iter().all(u8::is_ascii_whitespace) => Ok(json!({})),
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "This environment's provider settings are invalid.".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(_) => Err("Could not read this environment's provider settings.".to_owned()),
    }
}

fn provider_enabled(settings: &Value, project: &str, instance: &str, driver: &str) -> bool {
    if let Some(value) = settings["projectSettingsOverrides"][project]["providerInstances"]
        [instance]["enabled"]
        .as_bool()
    {
        return value;
    }
    let config = settings["providerInstances"].get(instance);
    let legacy = settings["providers"].get(driver);
    let outer = config.and_then(|value| value["enabled"].as_bool());
    let inner = config
        .and_then(|value| value["config"]["enabled"].as_bool())
        .or_else(|| legacy.and_then(|value| value["enabled"].as_bool()));
    if outer == Some(false) || inner == Some(false) {
        return false;
    }
    outer
        .or(inner)
        .unwrap_or(matches!(driver, "codex" | "claudeAgent"))
}

async fn hydrate_environment(
    settings_path: &Path,
    settings: &Value,
    instance: &str,
    cfg: &mut crate::driver_resolver::config::InstanceConfig,
) -> Result<(), String> {
    let mut store = None;
    let config = &settings["providerInstances"][instance]["config"];
    if config["apiKey"].is_object() {
        cfg.api_key = Some(read_reference(settings, &config["apiKey"]).await?);
    } else if config["apiKey"] == "••••••" {
        let secret_name = format!(
            "provider-config-{}-{}-{}",
            URL_SAFE_NO_PAD.encode(instance),
            URL_SAFE_NO_PAD.encode(&cfg.driver),
            URL_SAFE_NO_PAD.encode("apiKey")
        );
        cfg.api_key = legion_remote::secrets::FileSecretStore::from_state_dir(
            settings_path
                .parent()
                .ok_or("The provider secret is unavailable.")?,
        )
        .and_then(|store| store.get_utf8(&secret_name))
        .map_err(|_| "The provider API key could not be read.")?;
        if cfg.api_key.is_none() {
            return Err("The provider API key is missing.".to_owned());
        }
    }
    for entry in settings["providerInstances"][instance]["environment"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
    {
        let Some(name) = entry["name"].as_str() else {
            continue;
        };
        if entry["value"].is_object() {
            cfg.env.insert(
                name.to_owned(),
                read_reference(settings, &entry["value"]).await?,
            );
            continue;
        }
        if entry["valueRedacted"] == true || entry["value"] == "••••••" {
            if store.is_none() {
                store = Some(
                    legion_remote::secrets::FileSecretStore::from_state_dir(
                        settings_path
                            .parent()
                            .ok_or("The provider secret is unavailable.")?,
                    )
                    .map_err(|_| "Could not open the provider secret store.")?,
                );
            }
            let secret_name = format!(
                "provider-env-{}-{}",
                URL_SAFE_NO_PAD.encode(instance),
                URL_SAFE_NO_PAD.encode(name)
            );
            let value = store
                .as_ref()
                .ok_or("The provider secret is unavailable.")?
                .get_utf8(&secret_name)
                .map_err(|_| "A provider environment secret could not be read.")?
                .ok_or("A provider environment secret is missing.")?;
            cfg.env.insert(name.to_owned(), value);
        }
    }
    Ok(())
}

pub(crate) fn check_policy(
    policy: Option<&ManagedPolicySummary>,
    driver: &str,
    generator: bool,
) -> Result<(), String> {
    if let Some(allowed) = policy
        .and_then(|p| p.limits.as_ref())
        .and_then(|limits| limits.providers.as_ref())
        .and_then(|providers| providers.allowed_drivers.as_ref())
        && (generator || !allowed.iter().any(|entry| entry.as_str() == driver))
    {
        return Err("Your organization's provider policy does not allow this provider.".to_owned());
    }
    Ok(())
}

pub(crate) fn api_key(
    settings_path: &Path,
    instance: &str,
    value: &Value,
) -> Result<String, String> {
    if value.is_object() {
        return Err("The selected text generator's secret reference could not be resolved by the native server.".to_owned());
    }
    let literal = value.as_str().unwrap_or_default();
    if literal != "••••••" {
        return Ok(literal.to_owned());
    }
    let state_dir = settings_path
        .parent()
        .ok_or("The provider secret is unavailable.")?;
    let secret_name = format!(
        "text-generator-{}-{}",
        URL_SAFE_NO_PAD.encode(instance),
        URL_SAFE_NO_PAD.encode("apiKey")
    );
    legion_remote::secrets::FileSecretStore::from_state_dir(state_dir)
        .and_then(|store| store.get_utf8(&secret_name))
        .map_err(|_| "The selected text generator's API key could not be read.".to_owned())?
        .ok_or_else(|| "The selected text generator's API key is missing.".to_owned())
}

pub(crate) async fn read_api_key(
    settings_path: &Path,
    instance: &str,
    value: &Value,
) -> Result<String, String> {
    if !value.is_object() {
        return api_key(settings_path, instance, value);
    }
    let settings: Value = serde_json::from_slice(
        &std::fs::read(settings_path).map_err(|_| "Could not read secret provider settings.")?,
    )
    .map_err(|_| "The secret provider settings are invalid.")?;
    read_reference(&settings, value).await
}

async fn provider_secret(
    settings_path: &Path,
    settings: &Value,
    instance: &str,
    driver: &str,
    field: &str,
    value: &Value,
) -> Result<String, String> {
    if value.is_object() {
        return read_reference(settings, value).await;
    }
    let literal = value.as_str().unwrap_or_default();
    if literal != "••••••" {
        return Ok(literal.to_owned());
    }
    let name = format!(
        "provider-config-{}-{}-{}",
        URL_SAFE_NO_PAD.encode(instance),
        URL_SAFE_NO_PAD.encode(driver),
        URL_SAFE_NO_PAD.encode(field)
    );
    legion_remote::secrets::FileSecretStore::from_state_dir(
        settings_path
            .parent()
            .ok_or("The provider secret is unavailable.")?,
    )
    .and_then(|store| store.get_utf8(&name))
    .map_err(|_| "The configured provider password could not be read.".to_owned())?
    .ok_or_else(|| "The configured provider password is missing.".to_owned())
}

async fn read_reference(settings: &Value, reference: &Value) -> Result<String, String> {
    let provider = reference["provider"]
        .as_str()
        .ok_or("The API key secret reference is invalid.")?;
    let path = reference["reference"]
        .as_str()
        .ok_or("The API key secret reference is invalid.")?;
    let config = &settings["secretProviders"][provider];
    if config["kind"] != "one_password" || legion_remote::secrets::SecretRef::parse(path).is_err() {
        return Err("The configured secret reference is unavailable.".to_owned());
    }
    let account = config["config"]["account"]
        .as_str()
        .filter(|account| {
            !account.is_empty()
                && account.len() <= 253
                && account.as_bytes()[0].is_ascii_alphanumeric()
                && account
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
        .ok_or("The configured 1Password account is invalid.")?;
    let directory = tempfile::Builder::new()
        .prefix("legion-tile-secret-")
        .tempdir()
        .map_err(|_| "Could not isolate the secret provider request.")?;
    let spec = legion_providers::drivers::ProviderLaunchSpec {
        executable: "op".to_owned(),
        args: vec![
            "--cache=false".to_owned(),
            "read".to_owned(),
            format!("--account={account}"),
            "--no-newline".to_owned(),
            path.to_owned(),
        ],
        env: std::collections::BTreeMap::new(),
        removed_env_keys: vec![],
        cwd: None,
        cancel_behavior: "interrupt",
    };
    tokio::time::timeout(Duration::from_secs(45), async {
        let mut process = process::TextProcess::spawn(&spec, directory.path())?;
        process.close_input();
        let mut value = String::new();
        while let Some(line) = process.line().await? {
            value.push_str(&line);
        }
        process.finish()?;
        if value.trim().is_empty() {
            return Err("The configured secret could not be read.".to_owned());
        }
        Ok(value)
    })
    .await
    .map_err(|_| "The secret provider timed out. Unlock 1Password and try again.".to_owned())?
}

pub(crate) async fn generate_api(
    settings_path: &Path,
    instance: &str,
    config: &Value,
    model: &str,
    prompt: &str,
) -> Result<String, String> {
    let base = config["baseUrl"]
        .as_str()
        .ok_or("The text generator has no endpoint.")?;
    let kind = config["kind"]
        .as_str()
        .ok_or("The text generator has no driver.")?;
    let parsed =
        reqwest::Url::parse(base).map_err(|_| "The text generator endpoint is invalid.")?;
    if !matches!(parsed.scheme(), "https" | "http")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("The text generator endpoint is invalid.".to_owned());
    }
    let key = read_api_key(settings_path, instance, &config["apiKey"]).await?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(GENERATION_TIMEOUT)
        .build()
        .map_err(|_| "Could not initialize the text generator connection.")?;
    let anthropic = match kind {
        "anthropic" => true,
        "openaiCompatible" => false,
        _ => return Err("The selected text generator driver is unsupported.".to_owned()),
    };
    let endpoint = format!(
        "{}/{}",
        base.trim_end_matches('/'),
        if anthropic {
            "messages"
        } else {
            "chat/completions"
        }
    );
    let mut request = client.post(endpoint).json(&if anthropic {
        json!({"model":model,"max_tokens":16384,"messages":[{"role":"user","content":prompt}]})
    } else {
        json!({"model":model,"messages":[{"role":"user","content":prompt}]})
    });
    if anthropic {
        request = request.header("anthropic-version", "2023-06-01");
        if !key.is_empty() {
            request = request.header("x-api-key", &key);
        }
    } else if !key.is_empty() {
        request = request.bearer_auth(&key);
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| "Could not reach the selected text generator.")?;
    if !response.status().is_success() {
        return Err(format!(
            "The selected text generator rejected the request (HTTP {}).",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Could not read the text generator response.")?
    {
        if bytes.len() + chunk.len() > MAX_OUTPUT_BYTES {
            return Err("The text generator response exceeds the output limit.".to_owned());
        }
        bytes.extend_from_slice(&chunk);
    }
    let body: Value =
        serde_json::from_slice(&bytes).map_err(|_| "The text generator returned invalid JSON.")?;
    let text = if anthropic {
        body["content"]
            .as_array()
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|p| p["text"].as_str())
                    .collect::<String>()
            })
            .unwrap_or_default()
    } else {
        body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    if text.trim().is_empty() {
        return Err("The selected text generator returned no text.".to_owned());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_allowlist_rejects_unlisted_drivers_and_api_generators() {
        let policy: ManagedPolicySummary = serde_json::from_value(json!({
            "organization":"Acme", "lockedSettings":[],
            "limits":{"providers":{"allowedDrivers":["codex"]}}
        }))
        .expect("policy fixture");
        assert!(check_policy(Some(&policy), "codex", false).is_ok());
        assert!(check_policy(Some(&policy), "claudeAgent", false).is_err());
        assert!(check_policy(Some(&policy), "codex", true).is_err());
    }

    #[tokio::test]
    async fn explicit_disabled_provider_never_falls_back() {
        let directory = tempfile::tempdir().expect("settings directory");
        let settings = directory.path().join("settings.json");
        std::fs::write(
            &settings,
            json!({"providerInstances":{
                "claude":{"driver":"claudeAgent","enabled":false},
                "codex":{"driver":"codex","enabled":true}
            }})
            .to_string(),
        )
        .expect("settings fixture");
        let result = generate(
            &settings,
            "p",
            &json!({"instanceId":"claude","model":"sonnet"}),
            "answer",
            None,
        )
        .await;
        assert!(result.expect_err("disabled provider").contains("disabled"));
        let defaults = read_settings(&directory.path().join("missing-settings.json"))
            .expect("default settings");
        assert!(provider_enabled(&defaults, "p", "codex", "codex"));
        assert!(provider_enabled(
            &defaults,
            "p",
            "claudeAgent",
            "claudeAgent"
        ));
        assert!(!provider_enabled(&defaults, "p", "cursor", "cursor"));
    }

    #[tokio::test]
    async fn live_fixture_full_generate_uses_configured_binary_and_project_selection() {
        let directory = tempfile::tempdir().expect("fixture directory");
        let script = directory.path().join("provider.mjs");
        std::fs::write(
            &script,
            r#"
            import assert from 'node:assert/strict';
            assert.equal(process.argv[process.argv.indexOf('--model') + 1], 'fixture-model');
            assert.equal(process.argv[process.argv.indexOf('--tools') + 1], '');
            let text = ''; for await (const chunk of process.stdin) text += chunk;
            assert.equal(text, 'synthetic tile context');
            console.log(JSON.stringify({is_error:false,result:'{"summary":"fixture proposal"}'}));
        "#,
        )
        .expect("fixture script");
        let settings = directory.path().join("settings.json");
        std::fs::write(&settings, json!({
            "providerInstances":{"chosen":{"driver":"claudeAgent","enabled":false,"config":{"binaryPath":"node","launchArgs":[script]}}},
            "projectSettingsOverrides":{"project":{"providerInstances":{"chosen":{"enabled":true}}}}
        }).to_string()).expect("fixture settings");
        let answer = generate(
            &settings,
            "project",
            &json!({"instanceId":"chosen","model":"fixture-model"}),
            "synthetic tile context",
            None,
        )
        .await
        .expect("native generation");
        assert_eq!(answer, r#"{"summary":"fixture proposal"}"#);
    }

    #[tokio::test]
    async fn live_fixture_api_generators_send_selected_model_without_tools() {
        use axum::{Json, Router, extract::OriginalUri, http::HeaderMap, routing::post};
        async fn response(
            OriginalUri(uri): OriginalUri,
            headers: HeaderMap,
            Json(body): Json<Value>,
        ) -> Json<Value> {
            assert_eq!(body["model"], "fixture-model");
            assert_eq!(body["messages"][0]["content"], "synthetic tile context");
            assert!(body.get("tools").is_none());
            if uri.path().ends_with("/messages") {
                assert_eq!(headers["x-api-key"], "fixture-key");
                Json(json!({"content":[{"type":"text","text":"fixture proposal"}]}))
            } else {
                assert_eq!(headers["authorization"], "Bearer fixture-key");
                Json(json!({"choices":[{"message":{"content":"fixture proposal"}}]}))
            }
        }
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("fixture listener");
        let address = listener.local_addr().expect("fixture address");
        let server = tokio::spawn(async move {
            axum::serve(
                listener,
                Router::new()
                    .route("/v1/chat/completions", post(response))
                    .route("/v1/messages", post(response)),
            )
            .await
            .expect("fixture server");
        });
        let directory = tempfile::tempdir().expect("fixture settings");
        let settings = directory.path().join("settings.json");
        let secret_name = format!(
            "text-generator-{}-{}",
            URL_SAFE_NO_PAD.encode("anthropic"),
            URL_SAFE_NO_PAD.encode("apiKey")
        );
        legion_remote::secrets::FileSecretStore::from_state_dir(directory.path())
            .expect("secret store")
            .set(&secret_name, b"fixture-key")
            .expect("fixture key");
        std::fs::write(&settings, json!({"textGenerators":{
            "openai":{"kind":"openaiCompatible","baseUrl":format!("http://{address}/v1"),"apiKey":"fixture-key","enabled":true},
            "anthropic":{"kind":"anthropic","baseUrl":format!("http://{address}/v1"),"apiKey":"••••••","enabled":true}
        }}).to_string()).expect("fixture settings");
        for instance in ["openai", "anthropic"] {
            assert_eq!(
                generate(
                    &settings,
                    "project",
                    &json!({"instanceId":instance,"model":"fixture-model"}),
                    "synthetic tile context",
                    None
                )
                .await
                .expect("model API response"),
                "fixture proposal"
            );
        }
        server.abort();
    }
}
