//! Provider-neutral chat types: messages, tools, tool calls, responses.

use serde_json::Value;

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Instructions for the model.
    System,
    /// Input (the player, or the engine on the player's behalf).
    User,
    /// The model.
    Assistant,
    /// A tool's result, answering one tool call.
    Tool,
}

/// One message in a conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Who wrote it.
    pub role: Role,
    /// Its text.
    pub content: String,
    /// Tool calls the assistant made in this message.
    pub tool_calls: Vec<ToolCall>,
    /// For [`Role::Tool`]: the call this answers.
    pub tool_call_id: Option<String>,
    /// For [`Role::Tool`]: the call failed.
    pub is_error: bool,
    /// For [`Role::Assistant`]: the provider's own content blocks, replayed unchanged
    /// (some providers require their reasoning blocks back within a tool loop).
    pub raw: Option<Value>,
}

impl Message {
    fn new(role: Role, content: impl Into<String>) -> Self {
        Message {
            role,
            content: content.into(),
            tool_calls: Vec::new(),
            tool_call_id: None,
            is_error: false,
            raw: None,
        }
    }

    /// A system message.
    pub fn system(content: impl Into<String>) -> Self {
        Self::new(Role::System, content)
    }

    /// A user message.
    pub fn user(content: impl Into<String>) -> Self {
        Self::new(Role::User, content)
    }

    /// An assistant message.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new(Role::Assistant, content)
    }

    /// An assistant message that called tools.
    pub fn assistant_with_tools(content: impl Into<String>, calls: Vec<ToolCall>) -> Self {
        Message {
            tool_calls: calls,
            ..Self::new(Role::Assistant, content)
        }
    }

    /// The result of one tool call.
    pub fn tool_result(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Message {
            tool_call_id: Some(call_id.into()),
            ..Self::new(Role::Tool, content)
        }
    }

    /// A failed tool call's result.
    pub fn tool_error(call_id: impl Into<String>, content: impl Into<String>) -> Self {
        Message {
            is_error: true,
            ..Self::tool_result(call_id, content)
        }
    }

    /// The assistant message for a model reply, keeping its raw blocks for replay.
    pub fn from_response(response: &ChatResponse) -> Self {
        Message {
            tool_calls: response.tool_calls.clone(),
            raw: response.raw.clone(),
            ..Self::new(Role::Assistant, response.text.clone())
        }
    }
}

/// A tool the model may call.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    /// Name, e.g. `run_command`.
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// JSON Schema of its arguments.
    pub parameters: Value,
}

/// A tool call made by the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// Provider-assigned id, echoed back with the result.
    pub id: String,
    /// The tool's name.
    pub name: String,
    /// The arguments as the model wrote them (JSON text, not yet validated).
    pub arguments: String,
}

impl ToolCall {
    /// The name of a call written as text that could not be read. Its `arguments` are
    /// what was written.
    pub const UNREADABLE: &str = "tool_call";

    /// What to tell the model when the call can't be read, so that it writes it again.
    pub fn unreadable(&self) -> Option<String> {
        // Some servers send nothing for a tool without arguments.
        if self.name != Self::UNREADABLE && self.arguments.trim().is_empty() {
            return None;
        }
        let error = serde_json::from_str::<Value>(&self.arguments).err();
        let written = if self.name == Self::UNREADABLE {
            "The tool call".to_owned()
        } else if error.is_some() {
            format!("The arguments of `{}`", self.name)
        } else {
            return None;
        };
        let why = error.map_or("it has no \"name\"".to_owned(), |e| {
            format!("not valid JSON: {e}")
        });
        Some(format!(
            "error: nothing was done. {written} could not be read ({why}). Inside strings, \
             write \\n for a new line and \\\" for a quote. Make the call again, corrected, and \
             don't mention this to the player."
        ))
    }
}

/// What to send.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChatRequest {
    /// The conversation so far.
    pub messages: Vec<Message>,
    /// Tools the model may call.
    pub tools: Vec<ToolSpec>,
    /// Reply length limit.
    pub max_tokens: Option<u32>,
    /// Sampling temperature.
    pub temperature: Option<f32>,
    /// Which conversation this belongs to, for providers that keep one open and only
    /// need what is new. The messages are complete either way.
    pub conversation: Option<Conversation>,
}

/// Places a request in a game's conversation. `messages` is then: the system prompt,
/// one message per entry of `history`, and the current turn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conversation {
    /// The turn being played. Numbers only grow, and are never used twice by a narrator.
    pub turn: u64,
    /// The turn each history message comes from. Turns that were undone are gone from
    /// it; the oldest may be missing because the history is limited.
    pub history: Vec<u64>,
    /// A question on the side: it will not be part of the history.
    pub aside: bool,
    /// What happened as the last turn of the history ended, after the model's reply.
    /// (It is in that history message too.)
    pub aftermath: Vec<String>,
}

/// Token counts for one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Usage {
    /// Tokens sent.
    pub input: u64,
    /// Tokens generated.
    pub output: u64,
}

/// What the model answered.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChatResponse {
    /// Its text (may be empty when it only calls tools).
    pub text: String,
    /// Tools it wants to call, in order.
    pub tool_calls: Vec<ToolCall>,
    /// Token usage, when the provider reports it.
    pub usage: Usage,
    /// The provider's own content blocks, to replay unchanged (see [`Message::raw`]).
    pub raw: Option<Value>,
}

impl ChatResponse {
    /// A plain text reply.
    pub fn text(text: impl Into<String>) -> Self {
        ChatResponse {
            text: text.into(),
            ..Default::default()
        }
    }

    /// A reply that calls one tool.
    pub fn tool_call(id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        ChatResponse {
            tool_calls: vec![ToolCall {
                id: id.into(),
                name: name.into(),
                arguments: arguments.to_string(),
            }],
            ..Default::default()
        }
    }
}
