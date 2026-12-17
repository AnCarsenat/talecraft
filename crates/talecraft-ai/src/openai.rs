//! The OpenAI-compatible chat client (`POST {base_url}/chat/completions`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use crate::chat::{ChatRequest, ChatResponse, Message, Role, ToolCall, Usage};
use crate::config::Profile;
use crate::live::Live;
use crate::provider::ProviderError;

/// A client for one OpenAI-compatible server and model.
#[derive(Debug, Clone)]
pub struct OpenAiCompat {
    http: reqwest::Client,
    url: String,
    model: String,
    key: Option<String>,
    key_env: Option<String>,
    kind: &'static str,
    temperature: Option<f32>,
    max_tokens: Option<u32>,
    tools: ToolsMode,
    /// Set once the server said the model can't do native tool calls (`auto` mode):
    /// later turns go straight to text tools.
    text_tools: Arc<AtomicBool>,
}

/// How tools are offered (the profile's `tools`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolsMode {
    Auto,
    Native,
    Text,
}

impl OpenAiCompat {
    pub(crate) fn new(profile: &Profile, key: Option<String>) -> Result<Self, String> {
        let timeout = Duration::from_secs(profile.spec.timeout_secs.unwrap_or(300));
        let http = crate::http::client()
            .timeout(timeout)
            .build()
            .map_err(|e| format!("could not set up HTTP: {e}"))?;
        let tools = match profile.spec.tools.as_deref() {
            None | Some("auto") => ToolsMode::Auto,
            Some("native") => ToolsMode::Native,
            Some("text") => ToolsMode::Text,
            Some(other) => {
                return Err(format!(
                    "profile `{}`: tools = \"{other}\" should be \"auto\", \"native\" or \"text\"",
                    profile.name
                ));
            }
        };
        Ok(OpenAiCompat {
            tools,
            text_tools: Arc::new(AtomicBool::new(tools == ToolsMode::Text)),
            http,
            url: format!(
                "{}/chat/completions",
                profile.base_url().trim_end_matches('/')
            ),
            model: profile.spec.model.clone(),
            key,
            key_env: profile.api_key_env().map(str::to_owned),
            kind: profile.spec.provider.as_str(),
            temperature: profile.spec.temperature,
            max_tokens: profile.spec.max_tokens,
        })
    }

    pub(crate) fn label(&self) -> String {
        format!("{} · {}", self.kind, self.model)
    }

    pub(crate) async fn chat(
        &self,
        request: &ChatRequest,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        if self.text_tools.load(Ordering::Relaxed) {
            return self.chat_with_text_tools(request, live).await;
        }
        match self.send(request, live).await {
            Err(ProviderError::Http { status, body, .. })
                if self.tools == ToolsMode::Auto
                    && !request.tools.is_empty()
                    && crate::text_tools::means_no_tool_support(status, &body) =>
            {
                self.text_tools.store(true, Ordering::Relaxed);
                self.chat_with_text_tools(request, live).await
            }
            other => other,
        }
    }

    async fn chat_with_text_tools(
        &self,
        request: &ChatRequest,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        let response = self
            .send(&crate::text_tools::to_text_request(request), live)
            .await?;
        Ok(crate::text_tools::parse_reply(response))
    }

    /// Sends a request, streaming if someone follows and the server can.
    async fn send(
        &self,
        request: &ChatRequest,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        let mut body = self.body(request);
        if live.followed() {
            body["stream"] = json!(true);
            body["stream_options"] = json!({ "include_usage": true });
            match self.post(&body, live).await {
                // A server that doesn't know these fields: ask for it in one piece.
                Err(ProviderError::Http { status, body, .. })
                    if matches!(status, 400 | 422) && body.to_lowercase().contains("stream") => {}
                other => return other,
            }
        }
        self.post(&self.body(request), live).await
    }

    async fn post(&self, body: &Value, live: &Live) -> Result<ChatResponse, ProviderError> {
        let mut call = self.http.post(&self.url).json(body);
        if let Some(key) = &self.key {
            call = call.bearer_auth(key);
        }
        let response = call.send().await.map_err(|e| ProviderError::Unreachable {
            url: self.url.clone(),
            detail: e.to_string(),
        })?;
        let status = response.status();
        if status.is_success() && crate::sse::is_stream(&response) {
            return self.read_stream(response, live).await;
        }
        let text = response.text().await.map_err(|e| ProviderError::BadReply {
            url: self.url.clone(),
            detail: e.to_string(),
        })?;
        if !status.is_success() {
            let hint = match (status.as_u16(), &self.key_env) {
                (401 | 403, Some(var)) => format!(" (check the API key in ${var})"),
                (404, _) => format!(" (is the model `{}` available on this server?)", self.model),
                _ => String::new(),
            };
            return Err(ProviderError::Http {
                url: self.url.clone(),
                status: status.as_u16(),
                body: crate::provider::error_body(&text),
                hint,
            });
        }
        parse_reply(&text).map_err(|detail| ProviderError::BadReply {
            url: self.url.clone(),
            detail,
        })
    }

    async fn read_stream(
        &self,
        response: reqwest::Response,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        let bad = |detail: String| ProviderError::BadReply {
            url: self.url.clone(),
            detail,
        };
        let mut events = crate::sse::Events::new(response);
        let mut reply = Streamed::default();
        while let Some(data) = events.next().await.map_err(|e| bad(e.to_string()))? {
            if data == "[DONE]" {
                break;
            }
            let event: Value =
                serde_json::from_str(&data).map_err(|e| bad(format!("not JSON: {e}")))?;
            if event.get("error").is_some_and(|error| !error.is_null()) {
                return Err(bad(crate::provider::error_body(&data)));
            }
            reply.add(&event, live);
        }
        if !reply.finished {
            return Err(bad("the reply broke off".to_owned()));
        }
        Ok(reply.response())
    }

    fn body(&self, request: &ChatRequest) -> Value {
        let mut body = json!({
            "model": self.model,
            "messages": request.messages.iter().map(message_json).collect::<Vec<_>>(),
        });
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|t| {
                    json!({ "type": "function", "function": {
                        "name": t.name, "description": t.description, "parameters": t.parameters,
                    }})
                })
                .collect();
        }
        if let Some(max) = request.max_tokens.or(self.max_tokens) {
            body["max_tokens"] = json!(max);
        }
        if let Some(t) = request.temperature.or(self.temperature) {
            body["temperature"] = json!(t);
        }
        body
    }
}

/// A streamed reply, put together.
#[derive(Default)]
struct Streamed {
    text: String,
    /// By the index the server gives them.
    calls: std::collections::BTreeMap<u64, ToolCall>,
    usage: Usage,
    /// Whether the server said how it ended.
    finished: bool,
}

impl Streamed {
    fn add(&mut self, event: &Value, live: &Live) {
        if let Some(usage) = event.get("usage").filter(|usage| usage.is_object()) {
            self.usage = read_usage(usage);
        }
        let Some(choice) = event.pointer("/choices/0") else {
            return; // the last event may hold nothing but the usage
        };
        self.finished |= choice.get("finish_reason").is_some_and(|r| !r.is_null());
        let Some(delta) = choice.get("delta") else {
            return;
        };
        if let Some(text) = delta.get("content").and_then(Value::as_str) {
            self.text.push_str(text);
            live.push(text);
        }
        let calls = delta.get("tool_calls").and_then(Value::as_array);
        for call in calls.into_iter().flatten() {
            let text = |path: &str| call.pointer(path).and_then(Value::as_str);
            // Some servers leave the index out, and send each call whole.
            let index = call.get("index").and_then(Value::as_u64);
            let index = index.unwrap_or(self.calls.len() as u64);
            let known = self.calls.entry(index).or_insert_with(|| ToolCall {
                id: format!("call_{index}"),
                name: String::new(),
                arguments: String::new(),
            });
            if let Some(id) = text("/id").filter(|id| !id.is_empty()) {
                id.clone_into(&mut known.id);
            }
            known
                .name
                .push_str(text("/function/name").unwrap_or_default());
            match call.pointer("/function/arguments") {
                Some(Value::String(part)) => known.arguments.push_str(part),
                Some(whole) if whole.is_object() => known.arguments = whole.to_string(),
                _ => {}
            }
        }
    }

    fn response(self) -> ChatResponse {
        let calls = self.calls.into_values().map(|mut call| {
            if call.arguments.trim().is_empty() {
                call.arguments = "{}".to_owned();
            }
            call
        });
        ChatResponse {
            text: self.text,
            tool_calls: calls.collect(),
            usage: self.usage,
            raw: None,
        }
    }
}

fn read_usage(usage: &Value) -> Usage {
    let count = |name: &str| usage.get(name).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input: count("prompt_tokens"),
        output: count("completion_tokens"),
    }
}

fn message_json(message: &Message) -> Value {
    let role = match message.role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    };
    let mut json = json!({ "role": role, "content": message.content });
    if !message.tool_calls.is_empty() {
        json["tool_calls"] = message
            .tool_calls
            .iter()
            .map(|c| {
                json!({ "id": c.id, "type": "function",
                        "function": { "name": c.name, "arguments": sendable(&c.arguments) } })
            })
            .collect();
    }
    if let Some(id) = &message.tool_call_id {
        json["tool_call_id"] = json!(id);
    }
    json
}

fn parse_reply(text: &str) -> Result<ChatResponse, String> {
    let json: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let message = json
        .pointer("/choices/0/message")
        .ok_or("no choices[0].message")?;
    let tool_calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .enumerate()
                .map(|(i, c)| ToolCall {
                    id: c
                        .get("id")
                        .and_then(Value::as_str)
                        .map_or_else(|| format!("call_{i}"), str::to_owned),
                    name: c
                        .pointer("/function/name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    arguments: match c.pointer("/function/arguments") {
                        Some(Value::String(s)) => s.clone(),
                        Some(other) => other.to_string(),
                        None => "{}".to_owned(),
                    },
                })
                .collect()
        })
        .unwrap_or_default();
    let usage = json.get("usage").map(read_usage).unwrap_or_default();
    Ok(ChatResponse {
        text: message
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        tool_calls,
        usage,
        raw: None,
    })
}

/// Arguments to replay. Servers refuse a request with broken ones, even old ones.
fn sendable(arguments: &str) -> &str {
    match serde_json::from_str::<Value>(arguments) {
        Ok(_) => arguments,
        Err(_) => "{}",
    }
}
