//! Listing a provider's models, for model selection (no real APIs: wiremock).

use serde_json::json;
use talecraft_ai::config::Kind;
use talecraft_ai::models::{ModelInfo, list_models};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn openai_compatible_servers_list_their_models_with_the_key() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", "Bearer sk-test"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{ "id": "zeta-model" }, { "id": "alpha-model" }]
        })))
        .mount(&server)
        .await;
    let models = list_models(
        Kind::Openai,
        &format!("{}/v1", server.uri()),
        Some("sk-test"),
    )
    .await
    .unwrap();
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["alpha-model", "zeta-model"], "sorted by name");
}

#[tokio::test]
async fn openrouter_marks_free_models_and_lists_them_first() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": [
            { "id": "paid/big", "context_length": 200000, "pricing": { "prompt": "0.000003", "completion": "0.000015" } },
            { "id": "some/model:free", "context_length": 131072, "pricing": { "prompt": "0", "completion": "0" } },
        ]})))
        .mount(&server)
        .await;
    let models = list_models(
        Kind::Openrouter,
        &format!("{}/api/v1", server.uri()),
        Some("sk-or-x"),
    )
    .await
    .unwrap();
    assert_eq!(
        models,
        vec![
            ModelInfo {
                id: "some/model:free".into(),
                free: true,
                context: Some(131072)
            },
            ModelInfo {
                id: "paid/big".into(),
                free: false,
                context: Some(200000)
            },
        ]
    );
}

#[tokio::test]
async fn anthropic_lists_models_with_its_own_headers() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("x-api-key", "sk-ant-api03-x"))
        .and(header("anthropic-version", "2026-10-21"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{ "id": "claude-opus-5-5", "type": "model" }, { "id": "claude-haiku-5-5", "type": "model" }]
        })))
        .mount(&server)
        .await;
    let models = list_models(
        Kind::Anthropic,
        &format!("{}/v1", server.uri()),
        Some("sk-ant-api03-x"),
    )
    .await
    .unwrap();
    assert_eq!(models.len(), 2);
}

#[tokio::test]
async fn gemini_ids_lose_their_models_prefix() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1beta/openai/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{ "id": "models/gemini-flash" }]
        })))
        .mount(&server)
        .await;
    let models = list_models(
        Kind::Gemini,
        &format!("{}/v1beta/openai", server.uri()),
        Some("k"),
    )
    .await
    .unwrap();
    assert_eq!(models[0].id, "gemini-flash");
}

#[tokio::test]
async fn a_rejected_key_is_a_readable_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_json(json!({ "error": { "message": "Invalid API key" } })),
        )
        .mount(&server)
        .await;
    let err = list_models(
        Kind::Groq,
        &format!("{}/openai/v1", server.uri()),
        Some("bad"),
    )
    .await
    .unwrap_err();
    assert!(
        err.contains("401") && err.contains("Invalid API key"),
        "{err}"
    );
}

#[test]
fn hosted_presets_know_their_urls_and_keys() {
    assert_eq!(Kind::Gemini.default_key_env(), Some("GEMINI_API_KEY"));
    assert_eq!(Kind::Groq.default_key_env(), Some("GROQ_API_KEY"));
    assert!(
        Kind::Gemini
            .default_base_url()
            .unwrap()
            .starts_with("https://generativelanguage.googleapis.com/")
    );
    assert_eq!(
        Kind::Groq.default_base_url(),
        Some("https://api.groq.com/openai/v1")
    );
    let hosted: Vec<&str> = Kind::hosted().iter().map(|k| k.as_str()).collect();
    assert_eq!(
        hosted,
        vec!["anthropic", "openrouter", "openai", "gemini", "groq"]
    );
}
