//! Providers: the OpenAI-compatible client (against a local mock server), the mock
//! provider, and profiles from config.

use serde_json::{Value, json};
use talecraft_ai::chat::{ChatRequest, ChatResponse, Message, ToolCall, ToolSpec};
use talecraft_ai::config::Config;
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::{Provider, ProviderError};
use wiremock::matchers::{header, method, path};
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
            parameters: json!({ "type": "object", "properties": { "command": { "type": "string" } } }),
        }],
        max_tokens: Some(300),
        temperature: Some(0.7),
        conversation: None,
    }
}

fn config(text: &str) -> Config {
    Config::parse(text).unwrap_or_else(|e| panic!("{e}"))
}

fn no_env(_: &str) -> Option<String> {
    None
}

#[tokio::test]
async fn openai_compatible_sends_the_standard_request_and_parses_tool_calls() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": {
                "role": "assistant",
                "content": "You reach for it.",
                "tool_calls": [{ "id": "call_1", "type": "function",
                    "function": { "name": "run_command", "arguments": "{\"command\":\"/take lamp\"}" } }]
            }, "finish_reason": "tool_calls" }],
            "usage": { "prompt_tokens": 120, "completion_tokens": 30 }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let cfg = config(&format!(
        "[text.local]\nprovider = \"openai_compat\"\nmodel = \"qwen3:14b\"\nbase_url = \"{}/v1\"\n",
        server.uri()
    ));
    let provider = Provider::from_config(&cfg, None, no_env).unwrap();
    let response = provider.chat(&request()).await.unwrap();

    assert_eq!(response.text, "You reach for it.");
    assert_eq!(
        response.tool_calls,
        vec![ToolCall {
            id: "call_1".into(),
            name: "run_command".into(),
            arguments: "{\"command\":\"/take lamp\"}".into()
        }]
    );
    assert_eq!((response.usage.input, response.usage.output), (120, 30));

    let sent: Vec<Request> = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
    assert_eq!(body["model"], "qwen3:14b");
    assert_eq!(
        body["messages"][0],
        json!({ "role": "system", "content": "You are the narrator." })
    );
    assert_eq!(
        body["messages"][1],
        json!({ "role": "user", "content": "I take the lamp" })
    );
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "run_command");
    assert_eq!(body["max_tokens"], 300);
    assert!(
        sent[0].headers.get("authorization").is_none(),
        "no key, no auth header"
    );
}

#[tokio::test]
async fn tool_results_and_assistant_tool_calls_are_sent_back_in_openai_format() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "role": "assistant", "content": "Taken." } }]
        })))
        .mount(&server)
        .await;
    let cfg = config(&format!(
        "[text.x]\nprovider = \"openai_compat\"\nmodel = \"m\"\nbase_url = \"{}\"\n",
        server.uri()
    ));
    let provider = Provider::from_config(&cfg, None, no_env).unwrap();

    let call = ToolCall {
        id: "call_1".into(),
        name: "run_command".into(),
        arguments: "{}".into(),
    };
    let mut req = request();
    req.messages
        .push(Message::assistant_with_tools("", vec![call]));
    req.messages
        .push(Message::tool_result("call_1", "Taken: brass lamp."));
    provider.chat(&req).await.unwrap();

    let sent = server.received_requests().await.unwrap();
    let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
    assert_eq!(
        body["messages"][2]["tool_calls"][0]["function"]["name"],
        "run_command"
    );
    assert_eq!(
        body["messages"][3],
        json!({ "role": "tool", "tool_call_id": "call_1", "content": "Taken: brass lamp." })
    );
}

#[tokio::test]
async fn api_keys_come_from_the_environment_and_go_in_the_auth_header() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(header("authorization", "Bearer sk-test-123"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "choices": [{ "message": { "content": "ok" } }] })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let cfg = config(&format!(
        "[text.r]\nprovider = \"openai_compat\"\nmodel = \"m\"\nbase_url = \"{}\"\napi_key_env = \"MY_KEY\"\n",
        server.uri()
    ));
    let provider = Provider::from_config(&cfg, None, |var| {
        (var == "MY_KEY").then(|| "sk-test-123".to_owned())
    })
    .unwrap();
    assert_eq!(provider.chat(&request()).await.unwrap().text, "ok");
}

#[tokio::test]
async fn http_errors_are_explained() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_string("{\"error\":\"bad key\"}"))
        .mount(&server)
        .await;
    let cfg = config(&format!(
        "[text.r]\nprovider = \"openai_compat\"\nmodel = \"m\"\nbase_url = \"{}\"\napi_key_env = \"MY_KEY\"\n",
        server.uri()
    ));
    let provider = Provider::from_config(&cfg, None, |_| Some("wrong".into())).unwrap();
    let err = provider.chat(&request()).await.unwrap_err();
    assert!(
        matches!(err, ProviderError::Http { status: 401, .. }),
        "{err}"
    );
    assert!(
        err.to_string().contains("MY_KEY"),
        "401 mentions where the key comes from: {err}"
    );
}

#[tokio::test]
async fn an_unreachable_server_says_where_it_looked() {
    let cfg = config(
        "[text.o]\nprovider = \"openai_compat\"\nmodel = \"m\"\nbase_url = \"http://127.0.0.1:9/v1\"\n",
    );
    let provider = Provider::from_config(&cfg, None, no_env).unwrap();
    let err = provider.chat(&request()).await.unwrap_err();
    assert!(matches!(err, ProviderError::Unreachable { .. }), "{err}");
    assert!(err.to_string().contains("127.0.0.1:9"), "{err}");
}

#[test]
fn presets_fill_in_urls_and_key_variables() {
    let cfg = config(
        "default = \"cloud\"\n\
         [text.local]\nprovider = \"ollama\"\nmodel = \"qwen3:14b\"\n\
         [text.cloud]\nprovider = \"openrouter\"\nmodel = \"some/model\"\n",
    );
    let local = cfg.profile(Some("local")).unwrap();
    assert_eq!(local.base_url(), "http://localhost:11434/v1");
    assert_eq!(local.api_key_env(), None);

    let cloud = cfg.profile(None).unwrap();
    assert_eq!(cloud.name, "cloud", "`default` picks the profile");
    assert_eq!(cloud.base_url(), "https://openrouter.ai/api/v1");
    assert_eq!(cloud.api_key_env(), Some("OPENROUTER_API_KEY"));
}

#[test]
fn a_hosted_provider_without_its_key_is_an_error_naming_the_variable() {
    let cfg = config("[text.c]\nprovider = \"openai\"\nmodel = \"gpt-x\"\n");
    let err = Provider::from_config(&cfg, None, no_env).unwrap_err();
    assert!(err.contains("OPENAI_API_KEY"), "{err}");
    assert!(err.contains("never stored"), "{err}");
}

#[test]
fn config_problems_are_explained() {
    assert!(
        Config::parse("[text.a]\nprovider = \"nope\"\nmodel = \"m\"\n")
            .unwrap_err()
            .contains("nope")
    );
    assert!(Config::parse("[text.a]\nprovider = \"openai_compat\"\nmodel = \"m\"\n").is_ok());
    let cfg = config("[text.a]\nprovider = \"openai_compat\"\nmodel = \"m\"\n");
    assert!(
        Provider::from_config(&cfg, None, no_env)
            .unwrap_err()
            .contains("base_url")
    );
    assert!(
        config("")
            .profile(None)
            .unwrap_err()
            .contains("no text profile")
    );
    assert!(
        config("[text.a]\nprovider = \"ollama\"\nmodel = \"m\"\n")
            .profile(Some("b"))
            .unwrap_err()
            .contains("`b`")
    );
}

#[tokio::test]
async fn the_mock_provider_replays_scripted_replies_and_records_requests() {
    let mock = MockProvider::new(vec![
        ChatResponse::text("first"),
        ChatResponse::tool_call("call_1", "run_command", json!({ "command": "/look" })),
    ]);
    let provider = Provider::Mock(mock.clone());
    assert_eq!(provider.chat(&request()).await.unwrap().text, "first");
    assert_eq!(
        provider.chat(&request()).await.unwrap().tool_calls[0].name,
        "run_command"
    );
    assert_eq!(
        provider.chat(&request()).await.unwrap().text,
        "(mock narrator)",
        "then a default"
    );
    assert_eq!(mock.requests().len(), 3);
}
