//! Anthropic's Messages API (`POST {base_url}/messages`), over raw HTTP: Rust has no
//! official Anthropic SDK, so this follows the documented request and response shapes.
//!
//! - Headers: `x-api-key` (or `Authorization: Bearer` for an auth token from
//!   `ant auth print-credentials --access-token`), `anthropic-version: 2026-10-21`.
//! - The first system message becomes the top-level `system`; tools use `input_schema`.
//! - Assistant turns are replayed with their raw content blocks unchanged (thinking
//!   blocks must come back as they were within a tool loop). All tool results of one
//!   turn go back in a single user message, failures with `is_error: true`.
//! - `temperature` is never sent: API version 2026-10-21 rejects it on every model.
//! - Reasoning effort is sent explicitly (`output_config.effort`, default `medium`).
//! - For the models that support it, server-side refusal fallbacks are on by default
//!   (`fallbacks: "default"`); a refusal that still happens is [`ProviderError::Refused`].
//! - Top-level prompt caching (`cache_control`): the system prompt is stable across turns.
//! - 429, 5xx and 529 are retried twice, honouring `retry-after`.
//! - When someone follows the turn ([`crate::live`]), the reply is streamed.

use std::time::Duration;

use serde_json::{Value, json};

use crate::chat::{ChatRequest, ChatResponse, Message, Role, ToolCall, Usage};
use crate::config::Profile;
use crate::live::Live;
use crate::provider::ProviderError;

pub(crate) const API_VERSION: &str = "2026-10-21";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Room for reasoning plus narration, within HTTP timeouts.
const DEFAULT_MAX_TOKENS: u32 = 16_000;
const DEFAULT_EFFORT: &str = "medium";
const RETRIES: usize = 2;
/// Models that accept `fallbacks: "default"` (server-side refusal fallback).
const FALLBACK_MODELS: [&str; 5] = [
    "claude-fable-5-2",
    "claude-fable-5-1",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
];

/// How a request is authenticated.
#[derive(Debug, Clone)]
enum Credential {
    /// `x-api-key`, from the named environment variable.
    Key { value: String, var: String },
    /// `Authorization: Bearer`, from `ANTHROPIC_AUTH_TOKEN`.
    Token(String),
}

/// A client for one Claude model.
#[derive(Debug, Clone)]
pub struct AnthropicClient {
    http: reqwest::Client,
    url: String,
    model: String,
    credential: Credential,
    effort: String,
    fallbacks: bool,
    max_tokens: Option<u32>,
}

impl AnthropicClient {
    pub(crate) fn new(
        profile: &Profile,
        env: &impl Fn(&str) -> Option<String>,
    ) -> Result<Self, String> {
        let var = profile
            .api_key_env()
            .unwrap_or("ANTHROPIC_API_KEY")
            .to_owned();
        let present = |name: &str| env(name).filter(|v| !v.trim().is_empty());
        let credential = match (present(&var), present("ANTHROPIC_AUTH_TOKEN")) {
            (Some(value), _) => Credential::Key { value, var },
            (None, Some(token)) => Credential::Token(token),
            (None, None) => {
                return Err(format!(
                    "profile `{}` needs Anthropic credentials: run `talecraft key set {var}` or \
                     set {var} to an API key from the Claude Console, or set ANTHROPIC_AUTH_TOKEN (for example from \
                     `ant auth print-credentials --access-token`). Credentials are read from \
                     the environment and never stored",
                    profile.name
                ));
            }
        };
        let timeout = Duration::from_secs(profile.spec.timeout_secs.unwrap_or(300));
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| format!("could not set up HTTP: {e}"))?;
        Ok(AnthropicClient {
            http,
            url: format!("{}/messages", profile.base_url().trim_end_matches('/')),
            model: profile.spec.model.clone(),
            credential,
            effort: profile
                .spec
                .effort
                .clone()
                .unwrap_or_else(|| DEFAULT_EFFORT.to_owned()),
            fallbacks: profile.spec.fallbacks.unwrap_or(true),
            max_tokens: profile.spec.max_tokens,
        })
    }

    pub(crate) fn label(&self) -> String {
        format!("anthropic · {}", self.model)
    }

    fn uses_fallbacks(&self) -> bool {
        self.fallbacks && FALLBACK_MODELS.contains(&self.model.as_str())
    }

    pub(crate) async fn chat(
        &self,
        request: &ChatRequest,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        let mut body = self.body(request);
        if live.followed() {
            body["stream"] = json!(true);
        }
        let mut attempt = 0;
        loop {
            let mut call = self
                .http
                .post(&self.url)
                .header("anthropic-version", API_VERSION)
                .json(&body);
            call = match &self.credential {
                Credential::Key { value, .. } => call.header("x-api-key", value),
                Credential::Token(token) => call.bearer_auth(token),
            };
            if self.uses_fallbacks() {
                call = call.header("anthropic-beta", FALLBACK_BETA);
            }
            let response = call.send().await.map_err(|e| ProviderError::Unreachable {
                url: self.url.clone(),
                detail: e.to_string(),
            })?;
            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            let bad = |detail: String| ProviderError::BadReply {
                url: self.url.clone(),
                detail,
            };
            let text = if status == 200 && crate::sse::is_stream(&response) {
                read_stream(response, live).await.map_err(bad)?
            } else {
                response.text().await.map_err(|e| bad(e.to_string()))?
            };
            let retryable = status == 429 || status == 529 || (500..600).contains(&status);
            if retryable && attempt < RETRIES {
                attempt += 1;
                let wait = retry_after.unwrap_or(attempt as u64).min(30);
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }
            if !(200..300).contains(&status) {
                let hint = match (status, &self.credential) {
                    (401 | 403, Credential::Key { var, .. }) => {
                        format!(" (check the API key in ${var})")
                    }
                    (401 | 403, Credential::Token(_)) => {
                        " (check ANTHROPIC_AUTH_TOKEN; access tokens expire)".to_owned()
                    }
                    (404, _) => format!(" (is `{}` a model your account can use?)", self.model),
                    (429, _) => " (rate limited; try again shortly)".to_owned(),
                    (529, _) => " (the API is overloaded; try again shortly)".to_owned(),
                    _ => String::new(),
                };
                return Err(ProviderError::Http {
                    url: self.url.clone(),
                    status,
                    body: crate::provider::error_body(&text),
                    hint,
                });
            }
            return parse_reply(&text).map_err(|e| match e {
                Parsed::Refused(category) => ProviderError::Refused { category },
                Parsed::Bad(detail) => ProviderError::BadReply {
                    url: self.url.clone(),
                    detail,
                },
            });
        }
    }

    fn body(&self, request: &ChatRequest) -> Value {
        let (system, messages) = convert_messages(&request.messages);
        let mut body = json!({
            "model": self.model,
            "max_tokens": request.max_tokens.or(self.max_tokens).unwrap_or(DEFAULT_MAX_TOKENS),
            "messages": messages,
            "output_config": { "effort": self.effort },
            "cache_control": { "type": "ephemeral" },
        });
        if let Some(system) = system {
            body["system"] = json!(system);
        }
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": t.parameters }))
                .collect();
        }
        if self.uses_fallbacks() {
            body["fallbacks"] = json!("default");
        }
        body
    }
}

/// Splits off the leading system prompt and converts the rest to Messages API turns:
/// consecutive user-side messages (tool results, then text) merge into one user turn.
fn convert_messages(messages: &[Message]) -> (Option<String>, Vec<Value>) {
    let mut rest = messages;
    let mut system = None;
    if let Some(first) = messages.first()
        && first.role == Role::System
    {
        system = Some(first.content.clone());
        rest = &messages[1..];
    }

    let mut turns: Vec<Value> = Vec::new();
    let mut pending_user: Vec<Value> = Vec::new();
    let flush = |turns: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if pending.is_empty() {
            return;
        }
        let content = if pending.len() == 1 && pending[0]["type"] == "text" {
            pending[0]["text"].clone()
        } else {
            Value::Array(std::mem::take(pending))
        };
        pending.clear();
        turns.push(json!({ "role": "user", "content": content }));
    };

    for message in rest {
        match message.role {
            Role::User => pending_user.push(json!({ "type": "text", "text": message.content })),
            Role::Tool => {
                let mut block = json!({
                    "type": "tool_result",
                    "tool_use_id": message.tool_call_id.clone().unwrap_or_default(),
                    "content": message.content,
                });
                if message.is_error {
                    block["is_error"] = json!(true);
                }
                pending_user.push(block);
            }
            Role::System => {
                flush(&mut turns, &mut pending_user);
                turns.push(json!({ "role": "system", "content": message.content }));
            }
            Role::Assistant => {
                flush(&mut turns, &mut pending_user);
                let content = match &message.raw {
                    Some(raw) => raw.clone(),
                    None if message.tool_calls.is_empty() => json!(message.content),
                    None => {
                        let mut blocks = Vec::new();
                        if !message.content.is_empty() {
                            blocks.push(json!({ "type": "text", "text": message.content }));
                        }
                        for call in &message.tool_calls {
                            let input: Value =
                                serde_json::from_str(&call.arguments).unwrap_or_else(|_| json!({}));
                            blocks.push(json!({
                                "type": "tool_use", "id": call.id, "name": call.name, "input": input,
                            }));
                        }
                        Value::Array(blocks)
                    }
                };
                turns.push(json!({ "role": "assistant", "content": content }));
            }
        }
    }
    flush(&mut turns, &mut pending_user);
    (system, turns)
}

/// Puts a streamed message together again, as the JSON a request without streaming
/// returns: its blocks must be replayed exactly, thinking and signatures included.
async fn read_stream(response: reqwest::Response, live: &Live) -> Result<String, String> {
    let mut events = crate::sse::Events::new(response);
    let mut message = json!({});
    let mut blocks: Vec<Value> = Vec::new();
    // Tool inputs arrive as pieces of JSON text.
    let mut inputs: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    let mut finished = false;
    while let Some(data) = events.next().await.map_err(|e| e.to_string())? {
        let event: Value = serde_json::from_str(&data).map_err(|e| format!("not JSON: {e}"))?;
        let index = event.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        match event.get("type").and_then(Value::as_str).unwrap_or("") {
            "message_start" => message = event["message"].clone(),
            "content_block_start" => {
                // Blocks come in order, each at its place in the message.
                if index != blocks.len() {
                    return Err(format!("content block {index} out of order"));
                }
                let block = event["content_block"].clone();
                if block["type"] == "text" {
                    live.push(block["text"].as_str().unwrap_or(""));
                }
                blocks.push(block);
            }
            "content_block_delta" => {
                let delta = &event["delta"];
                let Some(block) = blocks.get_mut(index) else {
                    return Err(format!("a delta for a missing content block {index}"));
                };
                let mut append = |field: &str| {
                    let more = delta[field].as_str().unwrap_or("");
                    let text = block[field].as_str().unwrap_or("").to_owned() + more;
                    block[field] = json!(text);
                };
                match delta["type"].as_str().unwrap_or("") {
                    "text_delta" => {
                        append("text");
                        live.push(delta["text"].as_str().unwrap_or(""));
                    }
                    "thinking_delta" => append("thinking"),
                    "signature_delta" => append("signature"),
                    "input_json_delta" => inputs
                        .entry(index)
                        .or_default()
                        .push_str(delta["partial_json"].as_str().unwrap_or("")),
                    _ => {}
                }
            }
            "message_delta" => {
                for (key, value) in event["delta"].as_object().into_iter().flatten() {
                    message[key] = value.clone();
                }
                // Cumulative counts: the last ones are the whole.
                for (key, value) in event["usage"].as_object().into_iter().flatten() {
                    message["usage"][key] = value.clone();
                }
            }
            "message_stop" => finished = true,
            "error" => return Err(crate::provider::error_body(&data)),
            _ => {} // pings, and whatever is added later
        }
    }
    if !finished {
        return Err("the reply broke off".to_owned());
    }
    for (index, input) in inputs {
        // An input cut off by max_tokens stays `{}`; such calls are never run.
        if let Ok(input) = serde_json::from_str::<Value>(&input) {
            blocks[index]["input"] = input;
        }
    }
    message["content"] = Value::Array(blocks);
    Ok(message.to_string())
}

enum Parsed {
    Refused(String),
    Bad(String),
}

fn parse_reply(text: &str) -> Result<ChatResponse, Parsed> {
    let json: Value =
        serde_json::from_str(text).map_err(|e| Parsed::Bad(format!("not JSON: {e}")))?;
    let stop_reason = json
        .get("stop_reason")
        .and_then(Value::as_str)
        .unwrap_or("");
    if stop_reason == "refusal" {
        let category = json
            .pointer("/stop_details/category")
            .and_then(Value::as_str)
            .unwrap_or("unspecified")
            .to_owned();
        return Err(Parsed::Refused(category));
    }
    let blocks = json
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| Parsed::Bad("no content array".to_owned()))?;
    let mut text_parts = Vec::new();
    let mut tool_calls = Vec::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(t) = block.get("text").and_then(Value::as_str) {
                    text_parts.push(t.to_owned());
                }
            }
            Some("tool_use") => tool_calls.push(ToolCall {
                id: block
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                name: block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                arguments: block
                    .get("input")
                    .cloned()
                    .unwrap_or_else(|| json!({}))
                    .to_string(),
            }),
            _ => {} // thinking and other blocks: kept in `raw` for replay
        }
    }
    // A reply cut off by max_tokens may hold an incomplete tool call: don't run it.
    if stop_reason == "max_tokens" {
        tool_calls.clear();
    }
    let usage = Usage {
        input: json
            .pointer("/usage/input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output: json
            .pointer("/usage/output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    };
    Ok(ChatResponse {
        text: text_parts.join(""),
        tool_calls,
        usage,
        raw: Some(Value::Array(blocks.clone())),
    })
}
