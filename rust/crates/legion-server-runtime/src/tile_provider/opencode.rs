use std::time::Duration;

use legion_providers::non_acp::sse::SseStreamParser;
use reqwest::{Client, RequestBuilder};
use serde_json::{Value, json};

use super::{GENERATION_TIMEOUT, MAX_OUTPUT_BYTES};

struct Session {
    client: Client,
    base: String,
    password: String,
    id: String,
    version_two: bool,
    active: bool,
}

fn authorize(request: RequestBuilder, password: &str) -> RequestBuilder {
    if password.is_empty() {
        request
    } else {
        request.basic_auth("opencode", Some(password))
    }
}

async fn json_response(request: RequestBuilder) -> Result<Value, String> {
    let response = request
        .send()
        .await
        .map_err(|_| "Could not reach the configured OpenCode server.")?;
    decode_response(response).await
}

async fn decode_response(mut response: reqwest::Response) -> Result<Value, String> {
    if !response.status().is_success() {
        return Err(format!(
            "The configured OpenCode server rejected the request (HTTP {}).",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Could not read the OpenCode response.")?
    {
        if bytes.len() + chunk.len() > MAX_OUTPUT_BYTES {
            return Err("The OpenCode response exceeds the output limit.".to_owned());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| "The configured OpenCode server returned invalid JSON.".to_owned())
}

impl Session {
    fn url(&self) -> String {
        format!(
            "{}/{}/{}",
            self.base,
            if self.version_two {
                "api/session"
            } else {
                "session"
            },
            self.id
        )
    }

    async fn remove(&mut self) -> Result<(), String> {
        self.active = false;
        let response = authorize(self.client.delete(self.url()), &self.password)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|_| "The temporary OpenCode session could not be removed.")?;
        if !response.status().is_success() {
            return Err("The temporary OpenCode session could not be removed.".to_owned());
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let client = self.client.clone();
        let url = self.url();
        let password = self.password.clone();
        let interrupt = if self.version_two {
            "interrupt"
        } else {
            "abort"
        };
        runtime.spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), async {
                let _ = authorize(client.post(format!("{url}/{interrupt}")), &password)
                    .send()
                    .await;
                let _ = authorize(client.delete(url), &password).send().await;
            })
            .await;
        });
    }
}

fn validate_url(base: &str) -> Result<&str, String> {
    let parsed =
        reqwest::Url::parse(base).map_err(|_| "The configured OpenCode server URL is invalid.")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err("The configured OpenCode server URL is invalid.".to_owned());
    }
    Ok(base.trim_end_matches('/'))
}

fn selected_model(selection: &Value) -> Result<(&str, &str, Option<&str>), String> {
    let selected = selection["model"]
        .as_str()
        .ok_or("Choose an OpenCode model.")?;
    let (provider, model) = selected
        .split_once('/')
        .filter(|(provider, model)| !provider.is_empty() && !model.is_empty())
        .ok_or("OpenCode models must use provider/model format.")?;
    let (model, embedded_variant) = model
        .split_once('#')
        .map_or((model, None), |(model, variant)| (model, Some(variant)));
    let variant = selection["options"]
        .as_array()
        .and_then(|options| options.iter().find(|option| option["id"] == "variant"))
        .and_then(|option| option["value"].as_str())
        .filter(|value| *value != "legioncode:default")
        .or(embedded_variant);
    Ok((provider, model, variant))
}

async fn server_version(client: &Client, base: &str, password: &str) -> Result<bool, String> {
    let info = authorize(client.get(format!("{base}/api/info")), password)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .map_err(|_| "Could not reach the configured OpenCode server.")?;
    let version_two = if info.status().is_success() {
        let info = decode_response(info).await?;
        if !info["version"]
            .as_str()
            .is_some_and(|version| version.starts_with("2."))
        {
            return Err(
                "The configured endpoint did not identify itself as OpenCode 2.".to_owned(),
            );
        }
        true
    } else if info.status() == reqwest::StatusCode::NOT_FOUND {
        let health = json_response(
            authorize(client.get(format!("{base}/global/health")), password)
                .timeout(Duration::from_secs(5)),
        )
        .await?;
        if health["healthy"] != true
            || !health["version"]
                .as_str()
                .is_some_and(|version| version.starts_with("1."))
        {
            return Err(
                "The configured endpoint did not identify itself as a supported OpenCode server."
                    .to_owned(),
            );
        }
        false
    } else {
        return Err(format!(
            "The configured OpenCode server rejected authentication or discovery (HTTP {}).",
            info.status().as_u16()
        ));
    };
    Ok(version_two)
}

async fn subscribe(
    client: &Client,
    base: &str,
    password: &str,
    version_two: bool,
) -> Result<Option<reqwest::Response>, String> {
    let events = if version_two {
        let response = authorize(
            client
                .get(format!("{base}/api/event"))
                .header("accept", "text/event-stream"),
            password,
        )
        .send()
        .await
        .map_err(|_| "The OpenCode event stream could not be opened.")?;
        if !response.status().is_success() {
            return Err("The configured OpenCode server rejected its event stream.".to_owned());
        }
        Some(response)
    } else {
        None
    };
    Ok(events)
}

async fn prompt_legacy(
    session: &Session,
    provider: &str,
    model: &str,
    variant: Option<&str>,
    prompt: &str,
) -> Result<String, String> {
    let mut body = json!({"model":{"providerID":provider,"modelID":model},"parts":[{"type":"text","text":prompt}],"tools":{}});
    if let Some(variant) = variant {
        body["variant"] = json!(variant);
    }
    let response = json_response(authorize(
        session
            .client
            .post(format!("{}/message", session.url()))
            .json(&body),
        &session.password,
    ))
    .await?;
    if response["info"]
        .get("error")
        .is_some_and(|error| !error.is_null())
    {
        return Err("OpenCode could not generate the tile proposal.".to_owned());
    }
    if response["parts"]
        .as_array()
        .is_some_and(|parts| parts.iter().any(|part| part["type"] == "tool"))
    {
        return Err("OpenCode attempted to use tools during tile assistance.".to_owned());
    }
    let text = response["parts"].as_array().map_or_default(|parts| {
        parts
            .iter()
            .filter(|part| part["type"] == "text")
            .filter_map(|part| part["text"].as_str())
            .collect::<String>()
    });
    Ok(text)
}

pub(super) async fn generate(
    base: &str,
    password: &str,
    selection: &Value,
    prompt: &str,
) -> Result<String, String> {
    let base = validate_url(base)?;
    let (provider, model, variant) = selected_model(selection)?;
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(GENERATION_TIMEOUT)
        .build()
        .map_err(|_| "Could not initialize the OpenCode connection.")?;
    let version_two = server_version(&client, base, password).await?;
    let mut events = subscribe(&client, base, password, version_two).await?;
    let mut model_ref = json!({"providerID":provider,"id":model});
    if let Some(variant) = variant {
        model_ref["variant"] = json!(variant);
    }
    let body = if version_two {
        json!({"title":"LegionCode tile proposal","model":model_ref,"permissions":[{"action":"*","resource":"*","effect":"deny"}]})
    } else {
        json!({"title":"LegionCode tile proposal","permission":[{"permission":"*","pattern":"*","action":"deny"}]})
    };
    let prefix = if version_two {
        "api/session"
    } else {
        "session"
    };
    let created = json_response(authorize(
        client.post(format!("{base}/{prefix}")).json(&body),
        password,
    ))
    .await?;
    let id = if version_two {
        created["data"]["id"].as_str()
    } else {
        created["id"].as_str()
    }
    .filter(|id| {
        !id.is_empty()
            && id.len() <= 160
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    })
    .ok_or("The configured OpenCode server returned an invalid session ID.")?;
    let mut session = Session {
        client,
        base: base.to_owned(),
        password: password.to_owned(),
        id: id.to_owned(),
        version_two,
        active: true,
    };
    let text = if version_two {
        json_response(authorize(
            session
                .client
                .post(format!("{}/prompt", session.url()))
                .json(&json!({"text":prompt})),
            password,
        ))
        .await?;
        read_events(
            &session,
            events
                .as_mut()
                .ok_or("The OpenCode event stream is unavailable.")?,
        )
        .await?
    } else {
        prompt_legacy(&session, provider, model, variant, prompt).await?
    };
    if text.trim().is_empty() {
        return Err("The configured OpenCode server returned no proposal text.".to_owned());
    }
    session.remove().await?;
    Ok(text)
}

async fn read_events(
    session: &Session,
    response: &mut reqwest::Response,
) -> Result<String, String> {
    let mut parser = SseStreamParser::new();
    let mut bytes = 0;
    let mut completed = Vec::<(String, String)>::new();
    let mut delta = String::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "The OpenCode event stream was lost.")?
    {
        bytes += chunk.len();
        if bytes > MAX_OUTPUT_BYTES {
            return Err("The OpenCode event stream exceeds the response limit.".to_owned());
        }
        for frame in parser
            .push_bytes(&chunk)
            .map_err(|_| "The OpenCode server sent invalid stream data.")?
        {
            let Ok(event) = serde_json::from_str::<Value>(&frame.data) else {
                continue;
            };
            let data = &event["data"];
            if data["sessionID"].as_str() != Some(session.id.as_str()) {
                continue;
            }
            match event["type"].as_str() {
                Some("session.text.delta") => {
                    delta.push_str(data["delta"].as_str().unwrap_or_default());
                }
                Some("session.text.ended") => {
                    let key = format!("{}:{}", data["assistantMessageID"], data["ordinal"]);
                    let text = data["text"].as_str().unwrap_or_default().to_owned();
                    if let Some(entry) = completed.iter_mut().find(|entry| entry.0 == key) {
                        entry.1 = text;
                    } else {
                        completed.push((key, text));
                    }
                }
                Some("permission.asked") => {
                    if let Some(id) = data["id"].as_str().filter(|id| {
                        id.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                    }) {
                        let _ = authorize(session.client.post(format!("{}/permission/{id}/reply",session.url())).json(&json!({"decision":"reject","message":"Tools are disabled for tile assistance."})),&session.password).send().await;
                    }
                    return Err("OpenCode requested a tool during tile assistance.".to_owned());
                }
                Some(kind) if kind.starts_with("session.tool.") => {
                    return Err(
                        "OpenCode attempted to use tools during tile assistance.".to_owned()
                    );
                }
                Some("session.execution.succeeded") => {
                    return Ok(if completed.is_empty() {
                        delta
                    } else {
                        completed
                            .into_iter()
                            .map(|(_, text)| text)
                            .collect::<Vec<_>>()
                            .join("\n")
                    });
                }
                Some("session.execution.failed" | "session.execution.interrupted") => {
                    return Err("OpenCode stopped before completing the tile proposal.".to_owned());
                }
                _ => {}
            }
        }
    }
    Err("The OpenCode event stream ended before the proposal completed.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Json, Router,
        extract::{OriginalUri, State},
        http::{HeaderMap, StatusCode},
        routing::{delete, get, post},
    };
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[derive(Clone)]
    struct Fixture {
        version_two: bool,
        removed: Arc<AtomicUsize>,
    }

    fn auth(headers: &HeaderMap) {
        assert_eq!(
            headers["authorization"],
            legion_providers::drivers::opencode_basic_auth_header("fixture-password")
        );
    }

    async fn info(State(state): State<Fixture>, headers: HeaderMap) -> (StatusCode, Json<Value>) {
        auth(&headers);
        if state.version_two {
            (StatusCode::OK, Json(json!({"version":"2.0.28"})))
        } else {
            (StatusCode::NOT_FOUND, Json(json!({})))
        }
    }

    async fn health(headers: HeaderMap) -> Json<Value> {
        auth(&headers);
        Json(json!({"healthy":true,"version":"1.18.21"}))
    }

    async fn create(
        State(state): State<Fixture>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        auth(&headers);
        if state.version_two {
            assert_eq!(
                body["permissions"],
                json!([{"action":"*","resource":"*","effect":"deny"}])
            );
            assert_eq!(body["model"], json!({"providerID":"vendor","id":"chosen"}));
            Json(json!({"data":{"id":"fixture-session"}}))
        } else {
            assert_eq!(
                body["permission"],
                json!([{"permission":"*","pattern":"*","action":"deny"}])
            );
            Json(json!({"id":"fixture-session"}))
        }
    }

    async fn prompt(
        OriginalUri(uri): OriginalUri,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Json<Value> {
        auth(&headers);
        if uri.path().ends_with("/prompt") {
            assert_eq!(body["text"], "synthetic tile");
            Json(json!({"data":{"id":"fixture-inbox"}}))
        } else {
            assert_eq!(
                body["model"],
                json!({"providerID":"vendor","modelID":"chosen"})
            );
            assert_eq!(body["parts"][0]["text"], "synthetic tile");
            assert_eq!(body["tools"], json!({}));
            Json(json!({"info":{},"parts":[{"type":"text","text":"fixture proposal"}]}))
        }
    }

    async fn remove(State(state): State<Fixture>, headers: HeaderMap) -> StatusCode {
        auth(&headers);
        state.removed.fetch_add(1, Ordering::SeqCst);
        StatusCode::NO_CONTENT
    }

    async fn events(headers: HeaderMap) -> ([(&'static str, &'static str); 1], String) {
        auth(&headers);
        let events = [
            json!({"type":"session.execution.failed","data":{"sessionID":"other-session"}}),
            json!({"type":"session.text.ended","data":{"sessionID":"fixture-session","assistantMessageID":"assistant","ordinal":0,"text":"fixture proposal"}}),
            json!({"type":"session.execution.succeeded","data":{"sessionID":"fixture-session"}}),
        ].into_iter().fold(String::new(), |mut output,event| {
            use std::fmt::Write as _;
            writeln!(output,"data: {event}\n").expect("writing a String cannot fail");
            output
        });
        ([("content-type", "text/event-stream")], events)
    }

    #[tokio::test]
    async fn live_fixture_remote_opencode_preserves_configured_auth_model_and_cleans_session() {
        for version_two in [false, true] {
            let removed = Arc::new(AtomicUsize::new(0));
            let router = Router::new()
                .route("/api/info", get(info))
                .route("/global/health", get(health))
                .route("/api/event", get(events))
                .route("/session", post(create))
                .route("/api/session", post(create))
                .route("/session/fixture-session/message", post(prompt))
                .route("/api/session/fixture-session/prompt", post(prompt))
                .route("/session/fixture-session", delete(remove))
                .route("/api/session/fixture-session", delete(remove))
                .with_state(Fixture {
                    version_two,
                    removed: removed.clone(),
                });
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("fixture listener");
            let address = listener.local_addr().expect("fixture address");
            let server = tokio::spawn(async move {
                axum::serve(listener, router).await.expect("fixture server");
            });
            let directory = tempfile::tempdir().expect("fixture directory");
            let settings = directory.path().join("settings.json");
            let secret_name = format!(
                "provider-config-{}-{}-{}",
                URL_SAFE_NO_PAD.encode("chosen"),
                URL_SAFE_NO_PAD.encode("opencode"),
                URL_SAFE_NO_PAD.encode("serverPassword")
            );
            legion_remote::secrets::FileSecretStore::from_state_dir(directory.path())
                .expect("fixture secrets")
                .set(&secret_name, b"fixture-password")
                .expect("fixture password");
            std::fs::write(&settings,json!({"providerInstances":{"chosen":{"driver":"opencode","enabled":true,"config":{
                "binaryPath":"must-not-run","serverUrl":format!("http://{address}"),"serverPassword":"••••••"
            }}}}).to_string()).expect("fixture settings");
            let result = crate::tile_provider::generate(
                &settings,
                "project",
                &json!({"instanceId":"chosen","model":"vendor/chosen"}),
                "synthetic tile",
                None,
            )
            .await
            .expect("remote proposal");
            assert_eq!(result, "fixture proposal");
            assert_eq!(removed.load(Ordering::SeqCst), 1);
            server.abort();
        }
    }
}
