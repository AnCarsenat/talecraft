//! The native Anthropic Messages API provider, against a local mock server.

use serde_json::{Value, json};
use talecraft_ai::chat::{ChatRequest, ChatResponse, Message, ToolSpec};
use talecraft_ai::config::Config;
use talecraft_ai::provider::{Provider, ProviderError};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn request() -> ChatRequest {
    ChatRequest {
        messages: vec![
            Message::system("You are the narrator."),
            Message::user("I take the lamp"),
        ],
        tools: vec![ToolSpec {
            name: "run_command".into(),
            description: "Run a game command.".into(),
            parameters: json!({ "type": "object", "properties": { "command": { "type": "string" } }, "required": ["command"] }),
        }],
        max_tokens: None,
        temperature: Some(0.7),
        conversation: None,
    }
}

fn provider(server: &MockServer, model: &str, extra: &str, env: &[(&str, &str)]) -> Provider {
    let cfg = Config::parse(&format!(
        "[text.claude]\nprovider = \"anthropic\"\nmodel = \"{model}\"\nbase_url = \"{}/v1\"\n{extra}",
        server.uri()
    ))
    .unwrap_or_else(|e| panic!("{e}"));
    let env: Vec<(String, String)> = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Provider::from_config(&cfg, None, move |var| {
        env.iter().find(|(k, _)| k == var).map(|(_, v)| v.clone())
    })
    .unwrap_or_else(|e| panic!("{e}"))
}

fn reply() -> Value {
    json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-5",
        "content": [
            { "type": "thinking", "thinking": "", "signature": "sig-abc" },
            { "type": "text", "text": "You reach for it." },
            { "type": "tool_use", "id": "toolu_1", "name": "run_command", "input": { "command": "/take lamp" } }
        ],
        "stop_reason": "tool_use",
        "usage": { "input_tokens": 200, "output_tokens": 40 }
    })
}

/// The i-th request the server received, parsed. (A helper, not a #[test]: it panics
/// with context instead of unwrapping.)
async fn body(server: &MockServer, i: usize) -> (Value, Request) {
    let Some(requests) = server.received_requests().await else {
        panic!("request recording is off");
    };
    let request = requests[i].clone();
    let json =
        serde_json::from_slice(&request.body).unwrap_or_else(|e| panic!("body is not JSON: {e}"));
    (json, request)
}

#[tokio::test]
async fn sends_the_messages_api_request_and_parses_blocks() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reply()))
        .expect(1)
        .mount(&server)
        .await;
    let p = provider(
        &server,
        "claude-opus-5-5",
        "",
        &[("ANTHROPIC_API_KEY", "sk-ant-test")],
    );

    let response = p.chat(&request()).await.unwrap();

    assert_eq!(response.text, "You reach for it.");
    assert_eq!(response.tool_calls[0].id, "toolu_1");
    assert_eq!(
        serde_json::from_str::<Value>(&response.tool_calls[0].arguments).unwrap(),
        json!({ "command": "/take lamp" })
    );
    assert_eq!((response.usage.input, response.usage.output), (200, 40));
    assert_eq!(
        response.raw.as_ref().unwrap()[0]["signature"],
        "sig-abc",
        "raw blocks kept for replay"
    );

    let (b, r) = body(&server, 0).await;
    assert_eq!(r.headers.get("x-api-key").unwrap(), "sk-ant-test");
    assert_eq!(r.headers.get("anthropic-version").unwrap(), "2026-10-21");
    assert_eq!(
        r.headers.get("anthropic-beta").unwrap(),
        "server-side-fallback-2026-07-01"
    );
    assert_eq!(b["model"], "claude-opus-5-5");
    assert_eq!(b["system"], "You are the narrator.");
    assert_eq!(
        b["messages"],
        json!([{ "role": "user", "content": "I take the lamp" }])
    );
    assert_eq!(b["tools"][0]["name"], "run_command");
    assert_eq!(
        b["tools"][0]["input_schema"]["required"],
        json!(["command"])
    );
    assert_eq!(b["max_tokens"], 16000);
    assert_eq!(b["output_config"], json!({ "effort": "medium" }));
    assert_eq!(b["cache_control"], json!({ "type": "ephemeral" }));
    assert_eq!(b["fallbacks"], "default");
    assert!(
        b.get("temperature").is_none(),
        "temperature is rejected by API version 2026-10-21"
    );
}

#[tokio::test]
async fn the_tool_loop_replays_raw_blocks_and_groups_tool_results() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reply()))
        .mount(&server)
        .await;
    let p = provider(
        &server,
        "claude-opus-5-5",
        "",
        &[("ANTHROPIC_API_KEY", "k")],
    );

    let first: ChatResponse = p.chat(&request()).await.unwrap();
    let mut req = request();
    req.messages.push(Message::from_response(&first));
    req.messages
        .push(Message::tool_result("toolu_1", "Taken: brass lamp."));
    req.messages
        .push(Message::tool_error("toolu_2", "error: unknown tool `fly`"));
    req.messages.push(Message::user(
        "(No more tool calls this turn: narrate the outcome now.)",
    ));
    p.chat(&req).await.unwrap();

    let (b, _) = body(&server, 1).await;
    let messages = b["messages"].as_array().unwrap();
    assert_eq!(
        messages.len(),
        3,
        "user, assistant, one user message with all results: {messages:?}"
    );
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(
        messages[1]["content"],
        reply()["content"],
        "assistant content replayed unchanged"
    );
    assert_eq!(messages[2]["role"], "user");
    assert_eq!(
        messages[2]["content"],
        json!([
            { "type": "tool_result", "tool_use_id": "toolu_1", "content": "Taken: brass lamp." },
            { "type": "tool_result", "tool_use_id": "toolu_2", "content": "error: unknown tool `fly`", "is_error": true },
            { "type": "text", "text": "(No more tool calls this turn: narrate the outcome now.)" }
        ])
    );
}

#[tokio::test]
async fn fallbacks_only_for_models_that_support_them_and_can_be_turned_off() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reply()))
        .mount(&server)
        .await;

    provider(
        &server,
        "claude-haiku-5-5",
        "",
        &[("ANTHROPIC_API_KEY", "k")],
    )
    .chat(&request())
    .await
    .unwrap();
    provider(
        &server,
        "claude-opus-5-5",
        "fallbacks = false\neffort = \"high\"\n",
        &[("ANTHROPIC_API_KEY", "k")],
    )
    .chat(&request())
    .await
    .unwrap();

    for i in 0..2 {
        let (b, r) = body(&server, i).await;
        assert!(b.get("fallbacks").is_none(), "request {i}: {b}");
        assert!(r.headers.get("anthropic-beta").is_none(), "request {i}");
    }
    assert_eq!(body(&server, 1).await.0["output_config"]["effort"], "high");
}

#[tokio::test]
async fn a_refusal_is_an_error_with_its_category() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": [], "stop_reason": "refusal",
            "stop_details": { "type": "refusal", "category": "cyber", "explanation": "..." },
            "usage": { "input_tokens": 10, "output_tokens": 0 }
        })))
        .mount(&server)
        .await;
    let err = provider(
        &server,
        "claude-opus-5-5",
        "",
        &[("ANTHROPIC_API_KEY", "k")],
    )
    .chat(&request())
    .await
    .unwrap_err();
    assert!(matches!(err, ProviderError::Refused { .. }), "{err}");
    assert!(err.to_string().contains("cyber"), "{err}");
}

#[tokio::test]
async fn overloaded_and_rate_limited_calls_are_retried() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(529)
                .insert_header("retry-after", "0")
                .set_body_string("{\"type\":\"error\"}"),
        )
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reply()))
        .mount(&server)
        .await;

    let response = provider(
        &server,
        "claude-opus-5-5",
        "",
        &[("ANTHROPIC_API_KEY", "k")],
    )
    .chat(&request())
    .await
    .unwrap();
    assert_eq!(response.text, "You reach for it.");
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn auth_errors_name_the_credential() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_string("{\"error\":{\"type\":\"authentication_error\"}}"),
        )
        .mount(&server)
        .await;
    let err = provider(
        &server,
        "claude-opus-5-5",
        "",
        &[("ANTHROPIC_API_KEY", "bad")],
    )
    .chat(&request())
    .await
    .unwrap_err();
    assert!(matches!(err, ProviderError::Http { status: 401, .. }));
    assert!(err.to_string().contains("ANTHROPIC_API_KEY"), "{err}");
}

#[tokio::test]
async fn an_auth_token_is_sent_as_a_bearer_token_when_there_is_no_key() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(reply()))
        .mount(&server)
        .await;
    provider(
        &server,
        "claude-opus-5-5",
        "",
        &[("ANTHROPIC_AUTH_TOKEN", "tok-123")],
    )
    .chat(&request())
    .await
    .unwrap();

    let (_, r) = body(&server, 0).await;
    assert_eq!(r.headers.get("authorization").unwrap(), "Bearer tok-123");
    assert!(r.headers.get("x-api-key").is_none());
}

#[test]
fn the_anthropic_preset_and_missing_credentials() {
    let cfg =
        Config::parse("[text.c]\nprovider = \"anthropic\"\nmodel = \"claude-opus-5-5\"\n").unwrap();
    let profile = cfg.profile(None).unwrap();
    assert_eq!(profile.base_url(), "https://api.anthropic.com/v1");
    assert_eq!(profile.api_key_env(), Some("ANTHROPIC_API_KEY"));

    let err = Provider::from_config(&cfg, None, |_| None).unwrap_err();
    assert!(
        err.contains("ANTHROPIC_API_KEY") && err.contains("ANTHROPIC_AUTH_TOKEN"),
        "{err}"
    );
}

#[tokio::test]
async fn api_errors_show_the_message_not_raw_json() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_string(
            r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."},"request_id":"req_1"}"#,
        ))
        .mount(&server)
        .await;
    let err = provider(
        &server,
        "claude-opus-5-5",
        "",
        &[("ANTHROPIC_API_KEY", "k")],
    )
    .chat(&request())
    .await
    .unwrap_err()
    .to_string();
    assert!(err.contains("Your credit balance is too low"), "{err}");
    assert!(!err.contains("\"type\""), "no raw JSON: {err}");
}
