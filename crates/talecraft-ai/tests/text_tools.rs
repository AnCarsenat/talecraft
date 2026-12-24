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
fn broken_calls_are_not_text_for_the_player_and_are_sent_back_as_written() {
    for (reply, written) in [
        ("Hmm <tool_call>{not json}</tool_call> so.", "{not json}"),
        (
            "Hmm <tool_call>{\"args\": 1}</tool_call> so.",
            "{\"args\": 1}",
        ),
        (
            "Hmm  so.<tool_call>{\"name\": \"look\", ",
            "{\"name\": \"look\",",
        ),
    ] {
        let parsed = parse_reply(ChatResponse::text(reply));
        assert_eq!(parsed.text, "Hmm  so.");
        let call = &parsed.tool_calls[0];
        assert_eq!(call.name, ToolCall::UNREADABLE);
        assert_eq!(call.arguments, written);
        assert!(call.unreadable().unwrap().contains("Make the call again"));

        let mut request = request();
        request.messages.push(Message::from_response(&parsed));
        let problem = call.unreadable().unwrap();
        request
            .messages
            .push(Message::tool_error(call.id.clone(), problem));
        let sent = to_text_request(&request).messages;
        assert!(sent[sent.len() - 2].content.contains(written));
        assert!(
            sent[sent.len() - 1]
                .content
                .starts_with("<tool_error name=\"tool_call\">")
        );
    }
}

#[test]
fn near_json_is_understood() {
    let script = "tc.command{\n\tname = \"dig\",\n}";
    let quoted = script.replace('"', "\\\"");
    for block in [
        format!(
            "{{\"name\": \"mechanic\",\n \"arguments\": {{\"script\": \"{quoted}\"}}}}</tool_call>"
        ),
        format!(
            "{{\"name\": \"mechanic\", \"arguments\": {{\"script\": \"{quoted}\"}}}}}}</tool_call>"
        ),
        format!("{{\"name\": \"mechanic\", \"arguments\": {{\"script\": \"{quoted}\"}}}}"),
    ] {
        let parsed = parse_reply(ChatResponse::text(format!("<tool_call>{block}")));
        let call = &parsed.tool_calls[0];
        assert_eq!((call.name.as_str(), call.unreadable()), ("mechanic", None));
        let arguments: serde_json::Value = serde_json::from_str(&call.arguments).unwrap();
        assert_eq!(arguments["script"], script);
    }
    let nothing = ToolCall {
        id: "c".into(),
        name: "look".into(),
        arguments: String::new(),
    };
    assert_eq!(nothing.unreadable(), None, "no arguments is fine");
    let two = "<tool_call>{\"name\": \"a\"} {\"name\": \"b\"}</tool_call>";
    let parsed = parse_reply(ChatResponse::text(two));
    assert_eq!(
        parsed.tool_calls[0].name,
        ToolCall::UNREADABLE,
        "half of it isn't it"
    );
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

#[test]
fn results_the_model_makes_up_are_never_shown() {
    let reply = "<tool_result name=\"mechanic\">\n-- Dating sim\nlocal DAYS = 14\n... (truncated)\n</tool_result>\n\n\
                 Three new women are in town.\n\nSay hello.";
    let parsed = parse_reply(ChatResponse::text(reply));
    assert_eq!(parsed.text, "Three new women are in town.\n\nSay hello.");
    assert!(parsed.tool_calls.is_empty());
    // Without its end, it goes to the end; a real call before it still runs.
    let reply = "Let me look.\n<tool_call>{\"name\": \"get_state\"}</tool_call>\n<tool_error name=\"x\">oops";
    let parsed = parse_reply(ChatResponse::text(reply));
    assert_eq!(parsed.text, "Let me look.");
    assert_eq!(parsed.tool_calls[0].name, "get_state");
    // A word like it in the story is a word.
    let parsed = parse_reply(ChatResponse::text("The tool_result of the night: rain."));
    assert_eq!(parsed.text, "The tool_result of the night: rain.");
}
