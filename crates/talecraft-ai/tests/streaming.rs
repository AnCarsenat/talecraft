//! Replies streamed while they are written: each provider's format puts together the same
//! reply as without streaming, and a turn can be stopped. No real calls.

use std::time::Duration;

use serde_json::{Value, json};
use talecraft_ai::agent::Narrator;
use talecraft_ai::chat::{ChatRequest, Message, ToolSpec};
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::live::Live;
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::{Provider, ProviderError};
use talecraft_core::game::Game;
use talecraft_core::input::Input;
use talecraft_core::state::State;
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

/// A handle that is followed, as the frontends get it.
fn followed() -> Live {
    Narrator::new(Provider::Mock(MockProvider::new(Vec::new())), "", &[]).live()
}

fn provider(kind: Kind, url: &str) -> Provider {
    let mut spec = ProfileSpec::new(kind, "some-model");
    spec.base_url = Some(url.to_owned());
    let mut config = Config::default();
    config.text.insert("p".into(), spec);
    let key = |name: &str| (name == "ANTHROPIC_API_KEY").then(|| "test-key".to_owned());
    Provider::from_config(&config, Some("p"), key).unwrap_or_else(|e| panic!("{e}"))
}

fn request() -> ChatRequest {
    ChatRequest {
        messages: vec![Message::user("Hi")],
        tools: vec![ToolSpec {
            name: "roll".into(),
            description: "Roll.".into(),
            parameters: json!({ "type": "object" }),
        }],
        ..Default::default()
    }
}

fn sse(events: &[Value]) -> ResponseTemplate {
    let lines = events.iter().map(|event| {
        let name = event["type"].as_str().unwrap_or("message");
        format!("event: {name}\r\ndata: {event}\r\n\r\n")
    });
    let body: String = lines.collect();
    ResponseTemplate::new(200).set_body_raw(body, "text/event-stream; charset=utf-8")
}

async fn serve(reply: ResponseTemplate) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(any()).respond_with(reply).mount(&server).await;
    server
}

async fn bodies(server: &MockServer) -> Vec<Value> {
    let requests = server.received_requests().await.unwrap_or_default();
    let parse = |r: &wiremock::Request| serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    requests.iter().map(parse).collect()
}

#[tokio::test]
async fn openai_style_streams_are_put_together() {
    let delta = |delta: Value| json!({ "choices": [{ "index": 0, "delta": delta }] });
    let part = |index: u64, call: Value| {
        let mut call = call;
        call["index"] = json!(index);
        delta(json!({ "tool_calls": [call] }))
    };
    let server = serve(sse(&[
        delta(json!({ "role": "assistant", "content": "The déjà " })),
        delta(json!({ "content": "vu.\nAgain." })),
        part(
            0,
            json!({ "id": "a", "function": { "name": "roll", "arguments": "" } }),
        ),
        part(0, json!({ "function": { "arguments": "{\"di" } })),
        part(0, json!({ "function": { "arguments": "ce\":6}" } })),
        part(1, json!({ "id": "b", "function": { "name": "roll" } })),
        json!({ "choices": [{ "delta": {}, "finish_reason": "tool_calls" }] }),
        json!({ "choices": [], "usage": { "prompt_tokens": 7, "completion_tokens": 3 } }),
    ]))
    .await;
    let live = followed();
    let provider = provider(Kind::OpenaiCompat, &server.uri());
    let reply = provider.chat_live(&request(), &live).await.unwrap();
    assert_eq!(reply.text, "The déjà vu.\nAgain.");
    assert_eq!(live.text(), reply.text);
    let calls: Vec<(&str, &str, &str)> = reply
        .tool_calls
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str(), c.arguments.as_str()))
        .collect();
    assert_eq!(calls, [("a", "roll", "{\"dice\":6}"), ("b", "roll", "{}")]);
    assert_eq!((reply.usage.input, reply.usage.output), (7, 3));
    assert_eq!(bodies(&server).await[0]["stream"], json!(true));
}

#[tokio::test]
async fn nothing_is_streamed_when_nobody_watches() {
    let whole = json!({ "choices": [{ "message": { "content": "Hello." } }] });
    let server = serve(ResponseTemplate::new(200).set_body_json(whole)).await;
    let provider = provider(Kind::OpenaiCompat, &server.uri());
    provider.chat(&request()).await.unwrap();
    assert!(bodies(&server).await[0].get("stream").is_none());
    // A server may also ignore the wish.
    let reply = provider.chat_live(&request(), &followed()).await.unwrap();
    assert_eq!(reply.text, "Hello.");
}

#[tokio::test]
async fn a_server_that_refuses_to_stream_is_asked_again_without() {
    let server = MockServer::start().await;
    let no = ResponseTemplate::new(400).set_body_string("unknown field `stream_options`");
    Mock::given(any())
        .respond_with(no)
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let whole = json!({ "choices": [{ "message": { "content": "Hello." } }] });
    let yes = ResponseTemplate::new(200).set_body_json(whole);
    Mock::given(any()).respond_with(yes).mount(&server).await;
    let provider = provider(Kind::OpenaiCompat, &server.uri());
    let reply = provider.chat_live(&request(), &followed()).await.unwrap();
    assert_eq!(reply.text, "Hello.");
    assert!(bodies(&server).await[1].get("stream").is_none());
}

#[tokio::test]
async fn streams_that_break_are_errors() {
    let half = json!({ "choices": [{ "delta": { "content": "Once upon" } }] });
    let failed = json!({ "error": { "message": "out of memory" } });
    for (events, why) in [
        (vec![half.clone()], "broke off"),
        (vec![half, failed], "out of memory"),
    ] {
        let server = serve(sse(&events)).await;
        let provider = provider(Kind::OpenaiCompat, &server.uri());
        let reply = provider.chat_live(&request(), &followed()).await;
        let error = reply.unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
    }
}

fn anthropic(events: Vec<Value>) -> Vec<Value> {
    let start = json!({ "type": "message_start", "message": {
        "role": "assistant", "content": [], "stop_reason": null,
        "usage": { "input_tokens": 25, "output_tokens": 1 } } });
    let mut all = vec![start, json!({ "type": "ping" })];
    all.extend(events);
    all
}

#[tokio::test]
async fn anthropic_streams_keep_every_block_as_it_was() {
    let block = |i: u64, block: Value| json!({ "type": "content_block_start", "index": i, "content_block": block });
    let delta =
        |i: u64, delta: Value| json!({ "type": "content_block_delta", "index": i, "delta": delta });
    let input = |part: &str| {
        delta(
            3,
            json!({ "type": "input_json_delta", "partial_json": part }),
        )
    };
    let text = |part: &str| delta(2, json!({ "type": "text_delta", "text": part }));
    let events = anthropic(vec![
        block(
            0,
            json!({ "type": "thinking", "thinking": "", "signature": "" }),
        ),
        delta(0, json!({ "type": "thinking_delta", "thinking": "Hm" })),
        delta(0, json!({ "type": "thinking_delta", "thinking": "m." })),
        delta(0, json!({ "type": "signature_delta", "signature": "c2ln" })),
        json!({ "type": "content_block_stop", "index": 0 }),
        block(
            1,
            json!({ "type": "fallback", "from": { "model": "a" }, "to": { "model": "b" } }),
        ),
        block(2, json!({ "type": "text", "text": "" })),
        text("You "),
        text("run."),
        block(
            3,
            json!({ "type": "tool_use", "id": "t1", "name": "roll", "input": {} }),
        ),
        input("{\"dice\":"),
        input(" 6}"),
        json!({ "type": "something_new" }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 89 } }),
        json!({ "type": "message_stop" }),
    ]);
    let server = serve(sse(&events)).await;
    let live = followed();
    let provider = provider(Kind::Anthropic, &server.uri());
    let reply = provider.chat_live(&request(), &live).await.unwrap();
    assert_eq!(live.text(), "You run.");
    assert_eq!(reply.text, "You run.");
    assert_eq!(reply.tool_calls[0].arguments, "{\"dice\":6}");
    assert_eq!((reply.usage.input, reply.usage.output), (25, 89));
    assert_eq!(
        reply.raw,
        Some(json!([
            { "type": "thinking", "thinking": "Hmm.", "signature": "c2ln" },
            { "type": "fallback", "from": { "model": "a" }, "to": { "model": "b" } },
            { "type": "text", "text": "You run." },
            { "type": "tool_use", "id": "t1", "name": "roll", "input": { "dice": 6 } },
        ]))
    );
}

#[tokio::test]
async fn anthropic_refusals_and_errors_in_a_stream_are_seen() {
    let refused = anthropic(vec![
        json!({ "type": "message_delta", "delta": { "stop_reason": "refusal", "stop_details": { "category": "cyber" } } }),
        json!({ "type": "message_stop" }),
    ]);
    let server = serve(sse(&refused)).await;
    let reply = provider(Kind::Anthropic, &server.uri());
    let reply = reply.chat_live(&request(), &followed()).await;
    assert!(
        matches!(&reply, Err(ProviderError::Refused { category }) if category == "cyber"),
        "{reply:?}"
    );
    let overloaded = json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded" } });
    let server = serve(sse(&anthropic(vec![overloaded]))).await;
    let reply = provider(Kind::Anthropic, &server.uri());
    let error = reply.chat_live(&request(), &followed()).await.unwrap_err();
    assert!(error.to_string().contains("Overloaded"), "{error}");
}

#[tokio::test]
async fn a_stopped_turn_never_happened_and_the_next_one_works() {
    let whole = json!({ "choices": [{ "message": { "content": "You hum." } }] });
    let slow = ResponseTemplate::new(200)
        .set_body_json(whole)
        .set_delay(Duration::from_millis(400));
    let server = serve(slow).await;
    let provider = provider(Kind::OpenaiCompat, &server.uri());
    let mut narrator = Narrator::new(provider, "Cave", &[]);
    let mut game = Game::new(State::new());
    game.join("ana").unwrap();
    let live = narrator.live();
    let hum = Input::InStory {
        text: "I hum".into(),
    };
    let stop = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        live.stop();
    };
    let started = std::time::Instant::now();
    let (turn, ()) = tokio::join!(narrator.turn(&mut game, "ana", &hum), stop);
    assert!(matches!(turn, Err(ProviderError::Stopped)), "{turn:?}");
    assert!(started.elapsed() < Duration::from_millis(350));
    assert!(game.log().is_empty());

    let turn = narrator.turn(&mut game, "ana", &hum).await.unwrap();
    assert_eq!(turn.narration, "You hum.");
}
