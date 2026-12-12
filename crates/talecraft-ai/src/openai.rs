//! The OpenAI-compatible chat client (`POST {base_url}/chat/completions`).

use std::time::Duration;

use serde_json::{Value, json};

use crate::chat::{ChatRequest, ChatResponse, Message, Role, ToolCall, Usage};
use crate::config::Profile;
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
}

impl OpenAiCompat {
    pub(crate) fn new(profile: &Profile, key: Option<String>) -> Result<Self, String> {
        let timeout = Duration::from_secs(profile.spec.timeout_secs.unwrap_or(300));
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| format!("could not set up HTTP: {e}"))?;
        Ok(OpenAiCompat {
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

    pub(crate) async fn chat(&self, request: &ChatRequest) -> Result<ChatResponse, ProviderError> {
        let body = self.body(request);
        let mut call = self.http.post(&self.url).json(&body);
        if let Some(key) = &self.key {
            call = call.bearer_auth(key);
        }
        let response = call.send().await.map_err(|e| ProviderError::Unreachable {
            url: self.url.clone(),
            detail: e.to_string(),
        })?;
        let status = response.status();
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
                        "function": { "name": c.name, "arguments": c.arguments } })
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
    let usage = Usage {
        input: json
            .pointer("/usage/prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output: json
            .pointer("/usage/completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    };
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
