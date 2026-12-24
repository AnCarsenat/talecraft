//! Tool calling written as text (SPEC §10.3), for models without native tool calls:
//! the tools are described in the system prompt, the model writes
//! `<tool_call>{"name": ..., "arguments": {...}}</tool_call>`, and results come back as
//! `<tool_result name="...">...</tool_result>` user messages.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::chat::{ChatRequest, ChatResponse, Message, Role, ToolCall, ToolSpec};

/// Rewrites a request for a model without tool calling: no native tools, the tools
/// described in the system prompt, earlier calls and results replayed as text.
pub fn to_text_request(request: &ChatRequest) -> ChatRequest {
    let mut names: HashMap<&str, &str> = HashMap::new();
    for message in &request.messages {
        for call in &message.tool_calls {
            names.insert(&call.id, &call.name);
        }
    }
    let mut messages: Vec<Message> = request
        .messages
        .iter()
        .map(|message| match message.role {
            Role::Assistant if !message.tool_calls.is_empty() => {
                let mut content = message.content.trim().to_owned();
                for call in &message.tool_calls {
                    if call.name == ToolCall::UNREADABLE {
                        let written = &call.arguments;
                        content.push_str(&format!("\n<tool_call>{written}</tool_call>"));
                        continue;
                    }
                    let arguments: Value =
                        serde_json::from_str(&call.arguments).unwrap_or_else(|_| json!({}));
                    // `name` first, as in the instructions (a JSON map would sort it).
                    let block =
                        format!(r#"{{"name":{},"arguments":{arguments}}}"#, json!(call.name));
                    if !content.is_empty() {
                        content.push('\n');
                    }
                    content.push_str(&format!("<tool_call>{block}</tool_call>"));
                }
                Message::assistant(content)
            }
            Role::Tool => {
                let name = message
                    .tool_call_id
                    .as_deref()
                    .and_then(|id| names.get(id).copied())
                    .unwrap_or("tool");
                let tag = if message.is_error {
                    "tool_error"
                } else {
                    "tool_result"
                };
                Message::user(format!(
                    "<{tag} name=\"{name}\">\n{}\n</{tag}>",
                    message.content.trim()
                ))
            }
            _ => Message {
                raw: None,
                ..message.clone()
            },
        })
        .collect();
    if !request.tools.is_empty() {
        let instructions = instructions(request);
        match messages.iter_mut().find(|m| m.role == Role::System) {
            Some(system) => {
                system.content.push_str("\n\n");
                system.content.push_str(&instructions);
            }
            None => messages.insert(0, Message::system(instructions)),
        }
    }
    ChatRequest {
        messages,
        tools: Vec::new(),
        max_tokens: request.max_tokens,
        temperature: request.temperature,
        conversation: request.conversation.clone(),
    }
}

fn instructions(request: &ChatRequest) -> String {
    let mut text = String::from(
        "# Tools\n\
         You can use the tools below. To call one, write on its own line exactly:\n\
         <tool_call>{\"name\": \"TOOL_NAME\", \"arguments\": {...}}</tool_call>\n\
         The arguments must be JSON matching the tool's schema. You may call several \
         tools in one reply. After calling tools, stop writing: the results come back in \
         the next message as <tool_result name=\"...\">...</tool_result>. Only call \
         the tools listed here, and never write a <tool_result> yourself.\n",
    );
    for tool in &request.tools {
        text.push_str(&describe(tool));
    }
    text
}

/// One tool, as the instructions describe it.
pub(crate) fn describe(tool: &ToolSpec) -> String {
    format!(
        "\n## {}\n{}\nArguments (JSON Schema): {}\n",
        tool.name, tool.description, tool.parameters
    )
}

/// Takes `<tool_call>` blocks out of a reply's text and makes them tool calls. Blocks
/// that can't be read become [`ToolCall::UNREADABLE`] ones: the player must not see them,
/// and the model is asked to write them again.
pub fn parse_reply(mut response: ChatResponse) -> ChatResponse {
    if made_up(&response.text) {
        response.text = without_made_up(&response.text);
    }
    const OPEN: &str = "<tool_call>";
    const CLOSE: &str = "</tool_call>";
    let mut text = String::new();
    let mut rest = response.text.as_str();
    let mut calls = Vec::new();
    while let Some(start) = rest.find(OPEN) {
        text.push_str(&rest[..start]);
        let block = &rest[start + OPEN.len()..];
        // Without an end it was the last thing written.
        let (inner, after) = block.split_once(CLOSE).unwrap_or((block, ""));
        let (name, arguments) = parse_call(inner)
            .unwrap_or_else(|| (ToolCall::UNREADABLE.to_owned(), inner.trim().to_owned()));
        calls.push(ToolCall {
            id: format!("text_call_{}", response.tool_calls.len() + calls.len() + 1),
            name,
            arguments,
        });
        rest = after;
    }
    text.push_str(rest);
    if !calls.is_empty() {
        response.text = text.trim().to_owned();
        response.tool_calls.extend(calls);
    }
    response
}

/// The tags of what only the game writes. A model that writes one made it up: it isn't
/// what happened, and the player must not see it.
const GAME_TAGS: [&str; 2] = ["tool_result", "tool_error"];

fn made_up(text: &str) -> bool {
    GAME_TAGS
        .iter()
        .any(|tag| text.contains(&format!("<{tag}")))
}

/// The text without results the model wrote itself. One without its end was the last
/// thing written, and goes to the end.
pub(crate) fn without_made_up(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        let first = GAME_TAGS
            .iter()
            .filter_map(|tag| rest.find(&format!("<{tag}")).map(|at| (at, *tag)))
            .min();
        let Some((at, tag)) = first else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..at]);
        let end = format!("</{tag}>");
        match rest[at..].find(&end) {
            Some(close) => rest = &rest[at + close + end.len()..],
            None => break,
        }
    }
    let out = out.trim();
    // What was around it may now be blank lines in a row.
    let mut tidy = String::new();
    for paragraph in out.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        if !tidy.is_empty() {
            tidy.push_str("\n\n");
        }
        tidy.push_str(paragraph);
    }
    tidy
}

fn parse_call(inner: &str) -> Option<(String, String)> {
    let inner = inner.trim();
    let inner = inner
        .strip_prefix("```json")
        .or_else(|| inner.strip_prefix("```"))
        .map(|s| s.trim_end().trim_end_matches("```"))
        .unwrap_or(inner)
        .trim();
    let value = read_json(inner)?;
    let name = value.get("name")?.as_str()?.to_owned();
    let arguments = value.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let arguments = match arguments {
        Value::String(s) => s,
        other => other.to_string(),
    };
    Some((name, arguments))
}

/// JSON as models write it: new lines and tabs inside strings (a whole script, often), and
/// a bracket too many at the end, are understood.
pub(crate) fn read_json(text: &str) -> Option<Value> {
    let mut clean = String::with_capacity(text.len());
    let (mut in_string, mut escaped) = (false, false);
    for c in text.chars() {
        match c {
            '\n' if in_string => clean.push_str("\\n"),
            '\r' if in_string => {}
            '\t' if in_string => clean.push_str("\\t"),
            _ => clean.push(c),
        }
        if c == '"' && !escaped {
            in_string = !in_string;
        }
        escaped = in_string && c == '\\' && !escaped;
    }
    let mut values = serde_json::Deserializer::from_str(&clean).into_iter::<Value>();
    let value = values.next()?.ok()?;
    let rest = clean[values.byte_offset()..].trim();
    rest.chars()
        .all(|c| matches!(c, '}' | ']'))
        .then_some(value)
}

/// Whether an error from the server means the model doesn't do native tool calls.
pub fn means_no_tool_support(status: u16, body: &str) -> bool {
    let body = body.to_lowercase();
    matches!(status, 400 | 404 | 422 | 501)
        && body.contains("tool")
        && ["support", "not available", "unsupported", "does not"]
            .iter()
            .any(|phrase| body.contains(phrase))
}
