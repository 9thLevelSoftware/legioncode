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
    let defaults =
        read_settings(&directory.path().join("missing-settings.json")).expect("default settings");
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
