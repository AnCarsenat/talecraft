//! The `claude_code` provider: each turn runs your installed Claude Code headless
//! (`claude -p --output-format json`), so Claude narrates under your Claude Code login
//! and plan. Claude Code's own tools and MCP servers are turned off; Talecraft's
//! tools go through text tool calls ([`crate::text_tools`]).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncWriteExt;

use crate::chat::{ChatRequest, ChatResponse, Role, Usage};
use crate::config::Profile;
use crate::provider::ProviderError;

/// Numbers each call's system prompt file, so concurrent calls never share one.
static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Model aliases Claude Code accepts, offered by setup. `default` passes no `--model`.
pub const MODELS: [&str; 4] = ["default", "opus", "sonnet", "haiku"];

/// Runs Claude Code for one model.
#[derive(Debug, Clone)]
pub struct ClaudeCodeClient {
    program: String,
    model: Option<String>,
    timeout: Duration,
    workdir: PathBuf,
}

impl ClaudeCodeClient {
    pub(crate) fn new(profile: &Profile) -> Result<Self, String> {
        let model = Some(profile.spec.model.trim())
            .filter(|m| !m.is_empty() && *m != "default")
            .map(str::to_owned);
        // An empty folder of its own: no project CLAUDE.md or settings are picked up.
        let workdir =
            std::env::temp_dir().join(format!("talecraft-claude-code-{}", std::process::id()));
        std::fs::create_dir_all(&workdir).map_err(|e| format!("{}: {e}", workdir.display()))?;
        Ok(ClaudeCodeClient {
            program: profile
                .spec
                .command
                .clone()
                .unwrap_or_else(|| "claude".to_owned()),
            model,
            timeout: Duration::from_secs(profile.spec.timeout_secs.unwrap_or(300)),
            workdir,
        })
    }

    pub(crate) fn label(&self) -> String {
        format!(
            "claude code · {}",
            self.model.as_deref().unwrap_or("default")
        )
    }

    fn place(&self) -> String {
        format!("Claude Code (`{}`)", self.program)
    }

    pub(crate) async fn chat(&self, request: &ChatRequest) -> Result<ChatResponse, ProviderError> {
        let request = crate::text_tools::to_text_request(request);
        let system: Vec<&str> = request
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(|m| m.content.as_str())
            .collect();
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let system_file = self.workdir.join(format!("system-prompt-{call}.md"));
        std::fs::write(&system_file, system.join("\n\n")).map_err(|e| ProviderError::BadReply {
            url: self.place(),
            detail: format!("could not write {}: {e}", system_file.display()),
        })?;
        let prompt = transcript(&request);

        let mut command = tokio::process::Command::new(&self.program);
        command
            .args(["-p", "--output-format", "json", "--tools", ""])
            .args(["--strict-mcp-config", "--setting-sources", "project"])
            .arg("--no-session-persistence")
            .arg("--system-prompt-file")
            .arg(&system_file)
            .current_dir(&self.workdir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(model) = &self.model {
            command.args(["--model", model]);
        }
        let mut child = command.spawn().map_err(|e| ProviderError::Unreachable {
            url: self.place(),
            detail: format!(
                "{e}. Is Claude Code installed (https://claude.com/claude-code) and signed in?"
            ),
        })?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(prompt.as_bytes()).await;
        }
        let output = tokio::time::timeout(self.timeout, child.wait_with_output()).await;
        let _ = std::fs::remove_file(&system_file);
        let output = output
            .map_err(|_| ProviderError::BadReply {
                url: self.place(),
                detail: format!("no answer within {} s", self.timeout.as_secs()),
            })?
            .map_err(|e| ProviderError::BadReply {
                url: self.place(),
                detail: e.to_string(),
            })?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let json: Value =
            serde_json::from_str(stdout.trim()).map_err(|_| ProviderError::BadReply {
                url: self.place(),
                detail: format!(
                    "unexpected output: {}",
                    first_line(&stdout)
                        .or(first_line(&String::from_utf8_lossy(&output.stderr)))
                        .unwrap_or("(nothing)")
                ),
            })?;
        let result = json
            .get("result")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if json.get("is_error").and_then(Value::as_bool) == Some(true) {
            return Err(ProviderError::BadReply {
                url: self.place(),
                detail: if result.is_empty() {
                    "it reported an error".to_owned()
                } else {
                    result
                },
            });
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
        let mut response = ChatResponse::text(result);
        response.usage = usage;
        Ok(crate::text_tools::parse_reply(response))
    }
}

fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|l| !l.is_empty())
}

/// The conversation after the system prompt, as one prompt: the last message alone
/// when it's the only one, else a tagged transcript ending with a request for the
/// assistant's next message.
fn transcript(request: &ChatRequest) -> String {
    let turns: Vec<_> = request
        .messages
        .iter()
        .filter(|m| m.role != Role::System)
        .collect();
    if let [only] = turns.as_slice() {
        return only.content.clone();
    }
    let mut text = String::from("The conversation so far. You are the assistant.\n\n");
    for message in turns {
        let tag = match message.role {
            Role::Assistant => "assistant",
            _ => "user",
        };
        text.push_str(&format!(
            "<{tag}>\n{}\n</{tag}>\n\n",
            message.content.trim()
        ));
    }
    text.push_str("Write the assistant's next message only, without tags around it.");
    text
}
