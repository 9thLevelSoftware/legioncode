//! HTTP request execution for provider specifications.

use crate::error::ServerRuntimeError;
use legion_providers::non_acp::NonAcpHttpRequestSpec;

pub(super) async fn send_spec(
    client: &reqwest::Client,
    spec: NonAcpHttpRequestSpec,
    auth_override: Option<&str>,
) -> Result<reqwest::Response, ServerRuntimeError> {
    let method = spec
        .method
        .parse::<reqwest::Method>()
        .map_err(|e| ServerRuntimeError::BadRequest(e.to_string()))?;
    let mut req = client.request(method, &spec.url);
    for (k, v) in &spec.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(auth) = auth_override {
        req = req.header("Authorization", auth);
    }
    if let Some(body) = spec.body {
        req = req.json(&body);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| ServerRuntimeError::Upstream(e.to_string()))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(ServerRuntimeError::Upstream(format!(
            "HTTP {status} from {}: {text}",
            spec.url
        )));
    }
    Ok(resp)
}
