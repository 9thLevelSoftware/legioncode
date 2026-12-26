use std::collections::BTreeSet;
use std::path::Path;

use futures_util::future::join_all;
use legion_contracts::policy::ManagedPolicySummary;
use legion_protocol::provider_env::SanitizedEnv;
use legion_providers::core::{ProviderDiscoveryOutcome, build_server_provider_snapshot};
use legion_providers::drivers::{
    BUILTIN_DRIVER_SPECS, ProviderProbeStatus, builtin_cli_probe_spec, find_builtin_driver_spec,
};
use serde_json::{Value, json};

use crate::driver_resolver::config::read_instance_config;
use crate::outbox_state::utc_now_iso;
use crate::provider_probe::ProviderProbeService;

pub async fn discover(
    probes: &ProviderProbeService,
    settings_path: &Path,
    settings: &Value,
    policy: Option<&ManagedPolicySummary>,
) -> Vec<Value> {
    let mut instances = BUILTIN_DRIVER_SPECS
        .iter()
        .map(|driver| driver.slug.to_owned())
        .collect::<BTreeSet<_>>();
    if let Some(configured) = settings["providerInstances"].as_object() {
        instances.extend(configured.keys().cloned());
    }
    let checked = utc_now_iso();
    join_all(instances.iter().map(|instance| {
        discover_instance(probes, settings_path, settings, policy, instance, &checked)
    }))
    .await
    .into_iter()
    .flatten()
    .collect()
}

async fn discover_instance(
    probes: &ProviderProbeService,
    settings_path: &Path,
    settings: &Value,
    policy: Option<&ManagedPolicySummary>,
    instance: &str,
    checked: &str,
) -> Option<Value> {
    if settings["textGenerators"].get(instance).is_some() {
        return None;
    }
    let config = read_instance_config(Some(settings_path), instance);
    let spec = find_builtin_driver_spec(&config.driver)?;
    if spec.slug == "devReplay" {
        return probes
            .probe_driver_snapshot("devReplay", checked)
            .await
            .ok()
            .and_then(|provider| serde_json::to_value(provider).ok());
    }
    let mut antigravity = None;
    let denied = crate::tile_provider::check_policy(policy, spec.slug, false).is_err();
    let outcome = if denied {
        ProviderDiscoveryOutcome {
            instance_id: instance.to_owned(),
            probe_status: ProviderProbeStatus::Error,
            version: None,
            checked_at: checked.to_owned(),
            message: Some(
                "Your organization's provider policy does not allow this provider.".to_owned(),
            ),
        }
    } else if config.driver == "opencode"
        && settings["providerInstances"][instance]["config"]["serverUrl"]
            .as_str()
            .or(config.base_url.as_deref())
            .is_some_and(|url| !url.trim().is_empty())
    {
        ProviderDiscoveryOutcome {
            instance_id: instance.to_owned(),
            probe_status: ProviderProbeStatus::Ready,
            version: None,
            checked_at: checked.to_owned(),
            message: Some(
                "Remote OpenCode server configured. Connection checked on use.".to_owned(),
            ),
        }
    } else {
        let environment = SanitizedEnv::from_entries(std::env::vars(), cfg!(windows));
        let mut probe = builtin_cli_probe_spec(&environment, spec.slug)?;
        if let Some(binary) = config.binary_path {
            probe.executable = binary;
        }
        probe.env.extend(config.env);
        if let Some(home) = config.home_path {
            match spec.slug {
                "codex" => {
                    probe.env.insert("CODEX_HOME".into(), home);
                }
                "claudeAgent" => {
                    probe.env.insert("CLAUDE_CONFIG_DIR".into(), home);
                }
                _ => {}
            }
        }
        if spec.slug == "antigravity" {
            antigravity = Some(probe.clone());
        }
        match probes.probe_cli_spec(probe).await {
            Ok(result) => ProviderDiscoveryOutcome {
                instance_id: instance.to_owned(),
                probe_status: result.status,
                version: result.details["version"].as_str().map(str::to_owned),
                checked_at: checked.to_owned(),
                message: Some(result.message),
            },
            Err(_) => ProviderDiscoveryOutcome {
                instance_id: instance.to_owned(),
                probe_status: ProviderProbeStatus::Error,
                version: None,
                checked_at: checked.to_owned(),
                message: Some("The configured provider could not be inspected.".to_owned()),
            },
        }
    };
    let mut provider = serde_json::to_value(build_server_provider_snapshot(spec, outcome)).ok()?;
    apply_configuration(&mut provider, settings, instance, denied);
    if let Some(probe) = antigravity
        && provider["enabled"] == true
        && provider["status"] == "ready"
    {
        let account = crate::antigravity_account::report(probes, probe).await;
        crate::antigravity_account::apply(&mut provider, account);
    }
    Some(provider)
}

fn apply_configuration(provider: &mut Value, settings: &Value, instance: &str, denied: bool) {
    let config = &settings["providerInstances"][instance];
    let driver = provider["driver"].as_str().unwrap_or_default();
    let legacy = &settings["providers"][driver];
    let enabled = if config["enabled"] == false || config["config"]["enabled"] == false {
        false
    } else {
        config["enabled"]
            .as_bool()
            .or_else(|| config["config"]["enabled"].as_bool())
            .or_else(|| legacy["enabled"].as_bool())
            .unwrap_or(matches!(driver, "codex" | "claudeAgent"))
    };
    provider["enabled"] = json!(enabled && !denied);
    if let Some(name) = config["displayName"].as_str() {
        provider["displayName"] = json!(name);
    }
    if !enabled || denied {
        provider["status"] = json!("disabled");
    }
    if denied {
        provider["availability"] = json!("unavailable");
        provider["unavailableReason"] =
            json!("Your organization's provider policy does not allow this provider.");
    }
    if provider["auth"]["status"] == "authenticated" {
        // A successful version probe confirms installation, while credentials remain unverified.
        provider["auth"]["status"] = json!("unknown");
    }
    let custom = config["config"]
        .get("customModels")
        .or_else(|| config.get("customModels"))
        .or_else(|| legacy.get("customModels"));
    if let Some(custom) = custom.and_then(Value::as_array) {
        for model in custom {
            let Some(slug) = model
                .as_str()
                .or_else(|| model["slug"].as_str())
                .filter(|slug| !slug.trim().is_empty())
            else {
                continue;
            };
            let entry = json!({"slug": slug, "name": model["name"].as_str().unwrap_or(slug), "isCustom": true, "capabilities": model.get("capabilities").cloned().unwrap_or(Value::Null)});
            if let Some(models) = provider["models"].as_array_mut() {
                if let Some(existing) = models.iter_mut().find(|existing| existing["slug"] == slug)
                {
                    *existing = entry;
                } else {
                    models.push(entry);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_provider_discovery_preserves_configured_instance_identity_and_models() {
        let settings = json!({"providerInstances":{"personal":{"driver":"codex","displayName":"Personal account","enabled":false,"config":{"customModels":[{"slug":"custom","name":"Custom model"}]}}}});
        let mut provider = json!({"instanceId":"personal","driver":"codex","status":"ready","enabled":true,"installed":true,"models":[],"auth":{"status":"authenticated"}});
        apply_configuration(&mut provider, &settings, "personal", false);
        assert_eq!(provider["instanceId"], "personal");
        assert_eq!(provider["displayName"], "Personal account");
        assert_eq!(provider["enabled"], false);
        assert_eq!(provider["installed"], true);
        assert_eq!(provider["auth"]["status"], "unknown");
        assert_eq!(provider["models"][0]["slug"], "custom");
        apply_configuration(&mut provider, &settings, "personal", true);
        assert_eq!(provider["availability"], "unavailable");
    }

    #[tokio::test]
    async fn remote_opencode_discovery_does_not_require_a_local_cli()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("settings.json");
        let settings = json!({"providerInstances":{"remote":{"driver":"opencode","enabled":true,"config":{"serverUrl":"http://localhost:4000","binaryPath":"no-cli-installed"}}}});
        std::fs::write(&path, settings.to_string())?;
        let provider = discover_instance(
            &ProviderProbeService::default(),
            &path,
            &settings,
            None,
            "remote",
            "2026-12-11T12:00:00Z",
        )
        .await
        .ok_or("missing remote provider")?;
        assert_eq!(provider["availability"], "available");
        assert_eq!(provider["auth"]["status"], "unknown");
        assert_eq!(provider["supportsTextGeneration"], true);
        Ok(())
    }

    #[tokio::test]
    async fn tile_provider_discovery_checks_the_configured_binary()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let settings_path = temp.path().join("settings.json");
        let settings = json!({"providerInstances":{"isolated":{"driver":"codex","enabled":true,"config":{"binaryPath":temp.path().join("unavailable-provider").to_string_lossy()}}}});
        std::fs::write(&settings_path, settings.to_string())?;
        let provider = discover_instance(
            &ProviderProbeService::default(),
            &settings_path,
            &settings,
            None,
            "isolated",
            "2026-12-11T12:00:00Z",
        )
        .await
        .ok_or("missing snapshot")?;
        assert_eq!(provider["instanceId"], "isolated");
        assert_eq!(provider["driver"], "codex");
        assert_eq!(provider["enabled"], true);
        assert_eq!(provider["installed"], false);
        assert_eq!(provider["availability"], "unavailable");
        assert_eq!(provider["auth"]["status"], "unauthenticated");
        Ok(())
    }

    /// Writes a stand-in `agy` that prints `models` for `agy models` and a version otherwise.
    fn scripted_agy(dir: &Path, models: &str) -> std::io::Result<String> {
        std::fs::write(dir.join("models.txt"), models)?;
        let path = dir.join(if cfg!(windows) { "agy.cmd" } else { "agy" });
        std::fs::write(
            &path,
            if cfg!(windows) {
                "@if \"%1\"==\"models\" (type \"%~dp0models.txt\") else (echo 1.6.4)\r\n"
            } else {
                "#!/bin/sh\nif [ \"$1\" = models ]; then cat \"$(dirname \"$0\")/models.txt\"; else echo 1.6.4; fi\n"
            },
        )?;
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        Ok(path.to_string_lossy().into_owned())
    }

    #[tokio::test]
    async fn antigravity_reports_its_account_models_and_sign_in()
    -> Result<(), Box<dyn std::error::Error>> {
        let listed =
            "gemini-4-neon-high\tGemini Neon (High)\ngemini-4-carbon-low\tGemini Carbon (Low)\n";
        for (enabled, output, auth, status, models) in [
            (
                true,
                listed,
                "authenticated",
                "ready",
                vec!["gemini-4-neon-high", "gemini-4-carbon-low"],
            ),
            (
                true,
                "Please sign in to view available models.",
                "unauthenticated",
                "warning",
                vec!["antigravity-default"],
            ),
            (true, "", "unknown", "ready", vec!["antigravity-default"]),
            (
                false,
                listed,
                "unknown",
                "disabled",
                vec!["antigravity-default"],
            ),
        ] {
            let temp = tempfile::tempdir()?;
            let binary = scripted_agy(temp.path(), output)?;
            let path = temp.path().join("settings.json");
            let settings = json!({"providerInstances":{"antigravity":{"driver":"antigravity","enabled":enabled,"config":{"binaryPath":binary}}}});
            std::fs::write(&path, settings.to_string())?;
            let provider = discover_instance(
                &ProviderProbeService::default(),
                &path,
                &settings,
                None,
                "antigravity",
                "2026-12-11T12:00:00Z",
            )
            .await
            .ok_or("missing snapshot")?;
            assert_eq!(provider["installed"], true, "{provider}");
            assert_eq!(provider["auth"]["status"], auth, "{provider}");
            assert_eq!(provider["status"], status, "{provider}");
            assert_eq!(provider["setup"]["canAuthenticate"], false);
            let slugs = provider["models"]
                .as_array()
                .ok_or("missing models")?
                .iter()
                .filter_map(|model| model["slug"].as_str())
                .collect::<Vec<_>>();
            assert_eq!(slugs, models);
            assert_eq!(provider["models"][0]["isDefault"], true);
            // A chat on the account default runs the same model that the picker shows.
            assert_eq!(
                crate::antigravity_account::cached_default_model(&binary).as_deref(),
                (auth == "authenticated").then_some("gemini-4-neon-high")
            );
        }
        Ok(())
    }
}
