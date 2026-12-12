use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use legion_contracts::policy::ManagedPolicySummary;
use serde_json::{Value, json};

use crate::tile_provider::{check_policy, generate_api, read_api_key};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

pub async fn list_models(
    settings_path: &Path,
    input: &Value,
    policy: Option<&ManagedPolicySummary>,
) -> Result<Value, String> {
    check_policy(policy, "", true)?;
    let id = input["id"]
        .as_str()
        .filter(|id| !id.trim().is_empty())
        .ok_or("Choose a text generator whose models you want to list.")?;
    let settings: Value = serde_json::from_slice(
        &std::fs::read(settings_path)
            .map_err(|_| "Could not read this environment's text generators.")?,
    )
    .map_err(|_| "This environment's settings are invalid.")?;
    let config = connection_config(&settings, input, id)?;
    let key = read_api_key(settings_path, id, &config["apiKey"]).await?;
    let base = config["baseUrl"]
        .as_str()
        .ok_or("The text generator has no endpoint.")?;
    let url = endpoint(base)?;
    let anthropic = match config["kind"].as_str() {
        Some("anthropic") => true,
        Some("openaiCompatible") => false,
        _ => return Err("The text generator driver is unsupported.".into()),
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| "Could not initialize model discovery.")?;
    let models = tokio::time::timeout(REQUEST_TIMEOUT, discover(&client, url, &key, anthropic))
        .await
        .map_err(|_| "The model API took too long to list its models.")??;
    if input["test"].as_bool() == Some(true) {
        let model = input["model"]
            .as_str()
            .or_else(|| {
                models
                    .iter()
                    .find(|(id, _)| {
                        let lower = id.to_ascii_lowercase();
                        ["mini", "haiku", "nano", "flash"]
                            .iter()
                            .any(|part| lower.contains(part))
                    })
                    .map(|(id, _)| id.as_str())
            })
            .or_else(|| models.keys().next().map(String::as_str))
            .ok_or("The text generator listed no models to test.")?;
        tokio::time::timeout(
            Duration::from_secs(120),
            generate_api(settings_path, id, &config, model, "Reply with OK."),
        )
        .await
        .map_err(|_| "The text generator took too long to answer the model test.")??;
        return Ok(json!({"models": model_values(&models), "testedModel": model}));
    }
    Ok(json!({"models": model_values(&models)}))
}

fn connection_config(settings: &Value, input: &Value, id: &str) -> Result<Value, String> {
    let saved = &settings["textGenerators"][id];
    let mut config = input
        .get("config")
        .cloned()
        .unwrap_or_else(|| saved.clone());
    if !config.is_object() {
        return Err("That text generator no longer exists.".into());
    }
    if input.get("config").is_some() && config["apiKey"] == "••••••" {
        config["apiKey"] = if saved["baseUrl"] == config["baseUrl"] {
            saved["apiKey"].clone()
        } else {
            json!("")
        };
    }
    Ok(config)
}

fn endpoint(base: &str) -> Result<reqwest::Url, String> {
    let parsed =
        reqwest::Url::parse(base).map_err(|_| "The text generator endpoint is invalid.")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("The text generator endpoint is invalid.".into());
    }
    reqwest::Url::parse(&format!("{}/models", base.trim_end_matches('/')))
        .map_err(|_| "The text generator endpoint is invalid.".into())
}

async fn discover(
    client: &reqwest::Client,
    url: reqwest::Url,
    key: &str,
    anthropic: bool,
) -> Result<BTreeMap<String, String>, String> {
    let mut models = BTreeMap::new();
    let mut after = None::<String>;
    for page in 0..10 {
        let mut request = client.get(url.clone());
        if anthropic {
            request = request
                .header("anthropic-version", "2023-06-01")
                .query(&[("limit", "1000")]);
            if !key.is_empty() {
                request = request.header("x-api-key", key);
            }
            if let Some(after) = &after {
                request = request.query(&[("after_id", after)]);
            }
        } else if !key.is_empty() {
            request = request.bearer_auth(key);
        }
        let mut response = request
            .send()
            .await
            .map_err(|_| "Could not reach the model API.")?;
        if !response.status().is_success() {
            return Err(format!(
                "The model API rejected discovery (HTTP {}).",
                response.status().as_u16()
            ));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Could not read the model list.")?
        {
            if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err("The model API returned a model list larger than 4 MiB.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| "The model API returned an invalid model list.")?;
        let data = body["data"]
            .as_array()
            .ok_or("The model API returned an invalid model list.")?;
        for entry in data {
            let id = entry["id"]
                .as_str()
                .ok_or("The model API returned a model without an ID.")?
                .trim();
            if id.is_empty() {
                continue;
            }
            let name = entry[if anthropic { "display_name" } else { "name" }]
                .as_str()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or(id);
            models.insert(id.to_owned(), name.to_owned());
        }
        if !anthropic || body["has_more"].as_bool() != Some(true) {
            break;
        }
        let next = body["last_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("The model API did not provide its next page cursor.")?;
        if after.as_deref() == Some(next) || page == 9 {
            return Err("The model API's paginated list is incomplete. Retry discovery.".into());
        }
        after = Some(next.to_owned());
    }
    Ok(models)
}

fn model_values(models: &BTreeMap<String, String>) -> Vec<Value> {
    models
        .iter()
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    #[test]
    fn generator_model_discovery_never_reuses_saved_credentials_for_an_unsaved_endpoint() {
        let saved = json!({"textGenerators":{"local":{"kind":"openaiCompatible","baseUrl":"http://localhost:8080/v1","apiKey":"saved"}}});
        let mut input = json!({"config":{"kind":"openaiCompatible","baseUrl":"http://localhost:8081/v1","apiKey":"••••••"}});
        assert_eq!(
            connection_config(&saved, &input, "local").expect("config")["apiKey"],
            ""
        );
        input["config"]["baseUrl"] = saved["textGenerators"]["local"]["baseUrl"].clone();
        assert_eq!(
            connection_config(&saved, &input, "local").expect("config")["apiKey"],
            "saved"
        );
        assert!(endpoint("https://key:secret@example.invalid/v1").is_err());
        assert!(endpoint("https://example.invalid/v1?key=secret").is_err());
    }

    #[tokio::test]
    async fn generator_model_discovery_reads_real_models_and_paginates_anthropic()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let fixture = tokio::spawn(async move {
            for (page, body) in [
                json!({"data":[{"id":"second","display_name":"Second"}],"has_more":true,"last_id":"second"}),
                json!({"data":[{"id":"first","display_name":"First"}],"has_more":false}),
            ].into_iter().enumerate() {
                let (mut socket, _) = listener.accept().await.expect("fixture connection");
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                while !request.windows(4).any(|value| value == b"\r\n\r\n") {
                    let count = socket.read(&mut buffer).await.expect("fixture request");
                    assert_ne!(count, 0);
                    request.extend_from_slice(&buffer[..count]);
                }
                let request = String::from_utf8(request).expect("HTTP request");
                assert!(request.starts_with("GET /v1/models?limit=1000"));
                assert!(request.to_ascii_lowercase().contains("x-api-key: fixture-key"));
                if page == 1 {
                    assert!(request.contains("after_id=second"));
                }
                let body = body.to_string();
                socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.expect("fixture response");
            }
        });
        let temp = tempfile::tempdir()?;
        let settings = temp.path().join("settings.json");
        std::fs::write(&settings, json!({"textGenerators":{"local":{"kind":"anthropic","baseUrl":format!("http://{address}/v1"),"apiKey":"fixture-key","enabled":true}}}).to_string())?;
        let result = list_models(&settings, &json!({"id":"local"}), None).await?;
        assert_eq!(
            result,
            json!({"models":[{"id":"first","name":"First"},{"id":"second","name":"Second"}]})
        );
        fixture.await?;
        Ok(())
    }
}
