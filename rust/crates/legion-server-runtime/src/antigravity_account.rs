//! Cached Antigravity account report, shared by provider discovery and chat launches.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use legion_providers::drivers::ProviderProbeSpec;
use legion_providers::drivers::antigravity::{
    ANTIGRAVITY_SIGNED_OUT_MESSAGE, AntigravityAccount, is_antigravity_sign_in_error,
    parse_antigravity_account,
};
use serde_json::{Value, json};

use crate::error::ServerRuntimeError;
use crate::provider_probe::ProviderProbeService;

/// `agy models` asks Google for the list, which takes a few seconds.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
const SIGNED_IN_TTL: Duration = Duration::from_mins(10);
/// Short, so a sign-in in the terminal shows up on the next check.
const RETRY_TTL: Duration = Duration::from_secs(15);

type Reports = HashMap<String, (Instant, AntigravityAccount)>;

fn reports() -> std::sync::MutexGuard<'static, Reports> {
    static REPORTS: OnceLock<Mutex<Reports>> = OnceLock::new();
    REPORTS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Drops cached reports so that an explicit refresh asks the CLI again.
pub fn forget() {
    reports().clear();
}

/// Default model of the last report for this executable, if it is signed in.
pub(crate) fn cached_default_model(executable: &str) -> Option<String> {
    match reports().get(executable) {
        Some((_, AntigravityAccount::SignedIn(models))) => models.first().map(|(id, _)| id.clone()),
        _ => None,
    }
}

/// Asks the CLI which models the account can use. Never opens a credential.
pub(crate) async fn report(
    probes: &ProviderProbeService,
    mut probe: ProviderProbeSpec,
) -> AntigravityAccount {
    let key = resolved_executable(&probe.executable);
    if let Some((at, account)) = reports().get(&key) {
        let ttl = match account {
            AntigravityAccount::SignedIn(_) => SIGNED_IN_TTL,
            _ => RETRY_TTL,
        };
        if at.elapsed() < ttl {
            return account.clone();
        }
    }
    probe.args = vec!["models".to_owned()];
    let account = probes
        .clone()
        .with_cli_timeout(LIST_TIMEOUT)
        .probe_cli_spec(probe)
        .await
        .map_or(AntigravityAccount::Unknown, |result| {
            parse_antigravity_account(
                result.details["stdout"].as_str().unwrap_or_default(),
                result.details["stderr"].as_str().unwrap_or_default(),
                result.status_code == Some(0),
            )
        });
    reports().insert(key, (Instant::now(), account.clone()));
    account
}

/// Applies the account report to a discovered provider that is installed.
pub(crate) fn apply(provider: &mut Value, account: AntigravityAccount) {
    match account {
        AntigravityAccount::SignedIn(models) => {
            provider["auth"]["status"] = json!("authenticated");
            let custom = provider["models"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|model| {
                    model["isCustom"] == true && !models.iter().any(|(id, _)| model["slug"] == *id)
                })
                .cloned()
                .collect::<Vec<_>>();
            provider["models"] = models
                .into_iter()
                .enumerate()
                .map(|(index, (slug, name))| {
                    let mut model =
                        json!({"slug": slug, "name": name, "isCustom": false, "capabilities": null});
                    if index == 0 {
                        model["isDefault"] = json!(true);
                        model["aliases"] = json!(["antigravity-default"]);
                    }
                    model
                })
                .chain(custom)
                .collect();
        }
        AntigravityAccount::SignedOut => {
            provider["auth"]["status"] = json!("unauthenticated");
            provider["status"] = json!("warning");
            provider["message"] = json!(ANTIGRAVITY_SIGNED_OUT_MESSAGE);
        }
        AntigravityAccount::Unknown => {
            provider["auth"]["status"] = json!("unknown");
            provider["message"] = json!(
                "Antigravity did not list this account's models, so its own default model is used."
            );
        }
    }
}

/// Turns a sign-in failure during a turn into the next step.
pub(crate) fn explain_turn_error(error: ServerRuntimeError) -> ServerRuntimeError {
    if is_antigravity_sign_in_error(&error.to_string()) {
        forget();
        ServerRuntimeError::ProviderNotice(ANTIGRAVITY_SIGNED_OUT_MESSAGE.to_owned())
    } else {
        error
    }
}

fn resolved_executable(executable: &str) -> String {
    crate::driver_resolver::resolved_path(executable).unwrap_or_else(|| executable.to_owned())
}
