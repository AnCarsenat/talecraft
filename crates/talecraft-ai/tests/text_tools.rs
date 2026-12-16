//! Tool calls written as text, for models without native tool calling (SPEC §10.3).

use serde_json::json;
use talecraft_ai::chat::{ChatRequest, ChatResponse, Message, Role, ToolCall, ToolSpec};
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::provider::Provider;
use talecraft_ai::text_tools::{parse_reply, to_text_request};
use wiremock::matchers::{body_string_contains, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn tool() -> ToolSpec {
    ToolSpec {
        name: "run_command".into(),
        description: "Run a game command.".into(),
        parameters: json!({ "type": "object", "properties": { "command": { "type": "string" } } }),
    }
}

fn request() -> ChatRequest {
    ChatRequest {
        messages: vec![
            Message::system("You narrate."),
            Message::user("open the door"),
            Message::assistant_with_tools(
                "Let me try.",
                vec![ToolCall {
                    id: "c1".into(),
                    name: "run_command".into(),
                    arguments: r#"{"command":"open door"}"#.into(),
                }],
            ),
            Message::tool_result("c1", "The door opens."),
        ],
        tools: vec![tool()],
        max_tokens: None,
        temperature: None,
        conversation: None,
    }
}

#[test]
fn the_request_describes_tools_in_text_and_replays_calls_as_text() {
    let text = to_text_request(&request());
    assert!(text.tools.is_empty(), "no native tools");
    let system = &text.messages[0];
    assert_eq!(system.role, Role::System);
    assert!(system.content.starts_with("You narrate."));
    assert!(
        system.content.contains("<tool_call>") && system.content.contains("run_command"),
        "{}",
        system.content
    );
    assert!(
        system.content.contains("\"command\""),
        "the schema is included"
    );

    let call = &text.messages[2];
    assert!(call.tool_calls.is_empty());
    assert!(
        call.content.contains(
            r#"<tool_call>{"name":"run_command","arguments":{"command":"open door"}}</tool_call>"#
        ),
        "{}",
        call.content
    );
    let result = &text.messages[3];
    assert_eq!(result.role, Role::User);
    assert_eq!(result.tool_call_id, None);
    assert_eq!(
        result.content,
        "<tool_result name=\"run_command\">\nThe door opens.\n</tool_result>"
    );
}

#[test]
fn calls_are_parsed_out_of_the_reply_text() {
    let reply = ChatResponse::text(
        "The hinge creaks.\n<tool_call>{\"name\": \"run_command\", \"arguments\": {\"command\": \"go north\"}}</tool_call>\n\
         <tool_call>\n```json\n{\"name\":\"get_state\",\"arguments\":{}}\n```\n</tool_call>",
    );
    let parsed = parse_reply(reply);
    assert_eq!(parsed.text, "The hinge creaks.");
    let names: Vec<&str> = parsed.tool_calls.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["run_command", "get_state"]);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&parsed.tool_calls[0].arguments).unwrap(),
        json!({ "command": "go north" })
    );
    assert_ne!(parsed.tool_calls[0].id, parsed.tool_calls[1].id);
}

#[test]
fn broken_calls_stay_as_text() {
    let parsed = parse_reply(ChatResponse::text("Hmm <tool_call>{not json}</tool_call>"));
    assert!(parsed.tool_calls.is_empty());
    assert!(parsed.text.contains("{not json}"));
}

fn profile(server: &MockServer, tools: Option<&str>) -> Provider {
    let mut spec = ProfileSpec::new(Kind::OpenaiCompat, "free-model");
    spec.base_url = Some(format!("{}/v1", server.uri()));
    spec.tools = tools.map(str::to_owned);
    let mut config = Config::default();
    config.text.insert("t".into(), spec);
    Provider::from_config(&config, Some("t"), |_| None).unwrap_or_else(|e| panic!("{e}"))
}

fn reply(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "choices": [{ "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 1, "completion_tokens": 1 }
    }))
}

#[tokio::test]
async fn auto_mode_falls_back_to_text_when_the_server_refuses_tools_and_remembers() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("\"tools\""))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "message": "No endpoints found that support tool use." }
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(reply("<tool_call>{\"name\":\"run_command\",\"arguments\":{\"command\":\"look\"}}</tool_call>"))
        .mount(&server)
        .await;
    let provider = profile(&server, None);
    for _ in 0..2 {
        let response = provider.chat(&request()).await.unwrap();
        assert_eq!(response.tool_calls.len(), 1);
        assert_eq!(response.tool_calls[0].name, "run_command");
    }
    // .expect(1): the native attempt happened once, then text mode was remembered.
}

#[tokio::test]
async fn native_mode_reports_the_error_and_text_mode_never_sends_tools() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_string_contains("\"tools\""))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "message": "No endpoints found that support tool use." }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(reply("plain"))
        .mount(&server)
        .await;
    assert!(
        profile(&server, Some("native"))
            .chat(&request())
            .await
            .is_err()
    );
    assert_eq!(
        profile(&server, Some("text"))
            .chat(&request())
            .await
            .unwrap()
            .text,
        "plain"
    );
}
