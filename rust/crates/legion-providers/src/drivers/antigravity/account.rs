//! What the `agy` CLI itself reports about the signed-in account and its session model.

use serde_json::Value;

/// Account state read from `agy models`, which lists models only for a signed-in account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AntigravityAccount {
    /// Signed in. Holds `(model id, display name)` in the CLI's order.
    SignedIn(Vec<(String, String)>),
    /// The CLI asked the user to sign in.
    SignedOut,
    /// The CLI could not say, for example while offline.
    Unknown,
}

/// Next step shown when the CLI has no Google sign-in.
pub const ANTIGRAVITY_SIGNED_OUT_MESSAGE: &str = "Antigravity is not signed in on this computer. Run \"agy login\" in a terminal there, then refresh providers and try again.";

/// Reads the output of `agy models`.
#[must_use]
pub fn parse_antigravity_account(stdout: &str, stderr: &str, success: bool) -> AntigravityAccount {
    if is_antigravity_sign_in_error(stdout) || is_antigravity_sign_in_error(stderr) {
        return AntigravityAccount::SignedOut;
    }
    let mut models: Vec<(String, String)> = Vec::new();
    for (id, name) in stdout.lines().filter_map(|line| line.split_once('\t')) {
        let (id, name) = (id.trim(), name.trim());
        if id.is_empty() || models.iter().any(|(seen, _)| seen == id) {
            continue;
        }
        models.push((
            id.to_owned(),
            if name.is_empty() { id } else { name }.to_owned(),
        ));
    }
    if success && !models.is_empty() {
        AntigravityAccount::SignedIn(models)
    } else {
        AntigravityAccount::Unknown
    }
}

/// Whether CLI or ACP error text means that nobody is signed in.
#[must_use]
pub fn is_antigravity_sign_in_error(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    [
        "please sign in",
        "not signed in",
        "not logged in",
        "auth_required",
        "authentication required",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

/// Explains that the requested model cannot run.
#[must_use]
pub fn antigravity_model_unavailable_message(model: &str) -> String {
    format!(
        "Antigravity can't use the model \"{model}\" on this account. Choose another model, then send your message again."
    )
}

/// Explains that Antigravity did not answer the model request in time.
#[must_use]
pub fn antigravity_model_unconfirmed_message(model: &str) -> String {
    format!(
        "Antigravity didn't confirm the model \"{model}\" in time. Send your message again, or choose another model."
    )
}

/// Checks the `configOptions` that Antigravity returns after a model change. It reports a
/// model such as `gemini-4-carbon-low` as model `gemini-4-carbon` with thought level `low`.
#[must_use]
pub fn antigravity_confirms_model(response: &Value, model: &str) -> bool {
    let current = |id: &str| {
        response["configOptions"]
            .as_array()?
            .iter()
            .find(|option| option["id"] == id)?["currentValue"]
            .as_str()
    };
    let Some(family) = current("model") else {
        return false;
    };
    family == model
        || current("thought_level").is_some_and(|level| {
            model
                .strip_prefix(family)
                .and_then(|rest| rest.strip_prefix('-'))
                == Some(level)
        })
}
