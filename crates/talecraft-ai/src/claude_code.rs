//! The `claude_code` provider: your installed Claude Code, headless, so Claude narrates
//! under your Claude Code login and plan. Claude Code's own tools and MCP servers are
//! turned off; Talecraft's tools go through text tool calls ([`crate::text_tools`]).
//!
//! **One session per game.** The first turn starts `claude -p` with `stream-json` input
//! and output and keeps it running. Each turn then sends only what is new: the
//! transcript stays in the session (and in the prompt cache), so turns cost less, answer
//! faster, and the narrator remembers the whole game. The session starts over, from the
//! recent transcript, when it no longer matches the story: after an undo, a load, a
//! change of the scenario, or a crash. Requests outside a conversation (sub-agents,
//! building a scenario) run `claude -p` once.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::chat::{ChatRequest, ChatResponse, Conversation, Message, Role, ToolSpec, Usage};
use crate::config::Profile;
use crate::live::Live;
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
    /// The running session, if the narrator has one.
    session: Arc<tokio::sync::Mutex<Option<Session>>>,
}

/// A system prompt on disk, removed when it's no longer needed.
#[derive(Debug)]
struct PromptFile(PathBuf);

impl Drop for PromptFile {
    fn drop(&mut self) {
        // Failing is fine: it's in the temporary folder.
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A running Claude Code, and what it has been told.
#[derive(Debug)]
struct Session {
    child: Child,
    _prompt_file: PromptFile,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    /// The last thing it wrote to stderr: why it stopped, usually.
    complaint: Arc<std::sync::Mutex<String>>,
    /// Reads stderr until it closes.
    listener: tokio::task::JoinHandle<()>,
    /// The scenario's part of the system prompt. It can't change while it runs.
    system: String,
    /// Tools it knows how to use.
    known_tools: Vec<ToolSpec>,
    /// Tools it was last told it may use.
    offered: Vec<String>,
    /// Turns of the story it has seen that are part of the history.
    turns: Vec<u64>,
    /// The turn being played, and how many of its messages it has seen or written.
    current: (Conversation, usize),
}

impl Session {
    /// Whether the session's story is still the game's. Turns it has seen may have
    /// been undone since, or belong to a save that was replaced.
    fn matches(&self, conversation: &Conversation, system: &str) -> bool {
        if self.system != system {
            return false;
        }
        let (current, _) = &self.current;
        if current.turn == conversation.turn {
            return true;
        }
        let last = (!current.aside).then_some(current.turn);
        let mut seen: Vec<u64> = self.turns.iter().copied().chain(last).collect();
        seen.sort_unstable();
        let history = &conversation.history;
        match (seen.last(), history.first()) {
            (None, None) => true,
            // The last turn it knows must still be there (it isn't after an undo or a
            // load), and so must the ones before, as far back as the history goes.
            (Some(last), Some(oldest)) => {
                history.contains(last)
                    && seen
                        .iter()
                        .filter(|turn| *turn >= oldest)
                        .all(|turn| history.contains(turn))
            }
            // Nothing in common to check: a fresh start is always right.
            _ => false,
        }
    }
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
            session: Arc::default(),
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

    pub(crate) async fn chat(
        &self,
        request: &ChatRequest,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        match &request.conversation {
            Some(conversation) => self.converse(request, conversation, live).await,
            None => self.ask_once(request).await,
        }
    }

    /// One request in the game's conversation, on its session.
    async fn converse(
        &self,
        request: &ChatRequest,
        conversation: &Conversation,
        live: &Live,
    ) -> Result<ChatResponse, ProviderError> {
        let mut slot = self.session.lock().await;
        let system = system_text(request);
        let mut resumed = false;
        let (mut session, prompt) = match slot.take() {
            Some(mut session) if session.matches(conversation, &system) => {
                resumed = true;
                let prompt = session.news(request, conversation);
                (session, prompt)
            }
            _ => self.start(request, conversation, system.clone(), live)?,
        };
        let mut answer = self.exchange(&mut session, &prompt, live).await;
        if resumed && matches!(answer, Err(Trouble::Gone(_))) {
            // It stopped between turns: go on with a new one, from the transcript.
            let (fresh, prompt) = self.start(request, conversation, system, live)?;
            session = fresh;
            answer = self.exchange(&mut session, &prompt, live).await;
        }
        // After an error the session is not kept: it may have half a turn in it.
        let response = answer.map_err(|trouble| ProviderError::BadReply {
            url: self.place(),
            detail: match trouble {
                Trouble::Gone(why) | Trouble::Refused(why) => why,
            },
        })?;
        *slot = Some(session);
        Ok(response)
    }

    /// Starts a session, and returns it with its first prompt: everything so far.
    fn start(
        &self,
        request: &ChatRequest,
        conversation: &Conversation,
        system: String,
        live: &Live,
    ) -> Result<(Session, String), ProviderError> {
        let text = crate::text_tools::to_text_request(request);
        let (mut command, prompt_file) = self.command(&system_text(&text))?;
        command.args(["--input-format", "stream-json"]);
        command.args(["--output-format", "stream-json", "--verbose"]);
        if live.followed() {
            command.arg("--include-partial-messages");
        }
        let mut child = self.spawn(&mut command)?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(input), Some(output), Some(errors)) = pipes else {
            return Err(self.bad_reply("its input and output could not be opened"));
        };
        let complaint = Arc::new(std::sync::Mutex::new(String::new()));
        let last = Arc::clone(&complaint);
        let listener = tokio::spawn(async move {
            let mut lines = BufReader::new(errors).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if let (false, Ok(mut last)) = (line.trim().is_empty(), last.lock()) {
                    *last = line;
                }
            }
        });
        let mut turns = conversation.history.clone();
        turns.dedup();
        let messages = text.messages.iter().filter(|m| m.role != Role::System);
        let now = messages.count() - conversation.history.len();
        let session = Session {
            child,
            _prompt_file: prompt_file,
            input,
            output: BufReader::new(output).lines(),
            complaint,
            listener,
            system,
            known_tools: request.tools.clone(),
            offered: request.tools.iter().map(|t| t.name.clone()).collect(),
            turns,
            // One more: the reply it is about to write.
            current: (conversation.clone(), now + 1),
        };
        Ok((session, transcript(&text)))
    }

    /// Sends a prompt and waits for the reply.
    async fn exchange(
        &self,
        session: &mut Session,
        prompt: &str,
        live: &Live,
    ) -> Result<ChatResponse, Trouble> {
        let message = serde_json::json!({
            "type": "user",
            "message": { "role": "user", "content": prompt },
        });
        let line = format!("{message}\n");
        if session.input.write_all(line.as_bytes()).await.is_err()
            || session.input.flush().await.is_err()
        {
            return Err(session.last_words().await);
        }
        let reply = async {
            loop {
                let Ok(Some(line)) = session.output.next_line().await else {
                    return None;
                };
                let event: Option<Value> = serde_json::from_str(&line).ok();
                let Some(event) = event else { continue };
                match event.get("type").and_then(Value::as_str) {
                    Some("result") => return Some(event),
                    // `--include-partial-messages`: the reply as it is written.
                    Some("stream_event") if event["event"]["delta"]["type"] == "text_delta" => {
                        let text = event.pointer("/event/delta/text");
                        live.push(text.and_then(Value::as_str).unwrap_or_default());
                    }
                    _ => {}
                }
            }
        };
        match tokio::time::timeout(self.timeout, reply).await {
            Err(_) => Err(Trouble::Refused(format!(
                "no answer within {} s",
                self.timeout.as_secs()
            ))),
            Ok(None) => Err(session.last_words().await),
            Ok(Some(event)) => read_result(&event).map_err(Trouble::Refused),
        }
    }

    /// One request on its own.
    async fn ask_once(&self, request: &ChatRequest) -> Result<ChatResponse, ProviderError> {
        let request = crate::text_tools::to_text_request(request);
        let (mut command, _prompt_file) = self.command(&system_text(&request))?;
        command.args(["--output-format", "json"]);
        let mut child = self.spawn(&mut command)?;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(transcript(&request).as_bytes()).await;
        }
        let output = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| self.bad_reply(&format!("no answer within {} s", self.timeout.as_secs())))?
            .map_err(|e| self.bad_reply(&e.to_string()))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let json: Value = serde_json::from_str(stdout.trim()).map_err(|_| {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let said = first_line(&stdout).or(first_line(&stderr));
            self.bad_reply(&format!(
                "unexpected output: {}",
                said.unwrap_or("(nothing)")
            ))
        })?;
        read_result(&json).map_err(|why| self.bad_reply(&why))
    }

    /// `claude -p` with everything of its own turned off, and this system prompt.
    /// The prompt's file must outlive the process.
    fn command(&self, system: &str) -> Result<(Command, PromptFile), ProviderError> {
        // In a file: a scenario can be longer than an argument may be.
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = PromptFile(self.workdir.join(format!("system-prompt-{call}.md")));
        std::fs::write(&file.0, system)
            .map_err(|e| self.bad_reply(&format!("could not write {}: {e}", file.0.display())))?;
        let mut command = Command::new(&self.program);
        command
            .args(["-p", "--tools", ""])
            .args(["--strict-mcp-config", "--setting-sources", "project"])
            .arg("--no-session-persistence")
            .arg("--system-prompt-file")
            .arg(&file.0)
            .current_dir(&self.workdir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(model) = &self.model {
            command.args(["--model", model]);
        }
        Ok((command, file))
    }

    fn spawn(&self, command: &mut Command) -> Result<Child, ProviderError> {
        command.spawn().map_err(|e| ProviderError::Unreachable {
            url: self.place(),
            detail: format!(
                "{e}. Is Claude Code installed (https://claude.com/claude-code) and signed in?"
            ),
        })
    }

    fn bad_reply(&self, detail: &str) -> ProviderError {
        ProviderError::BadReply {
            url: self.place(),
            detail: detail.to_owned(),
        }
    }
}

/// Why an exchange failed.
enum Trouble {
    /// The process is gone: another one may do better.
    Gone(String),
    /// It answered with an error, or not in time.
    Refused(String),
}

impl Session {
    /// Why it stopped, once it has: what it last wrote to stderr.
    async fn last_words(&mut self) -> Trouble {
        let _ = self.child.wait().await;
        // The process can be gone before its last line was read. Something it started may
        // still hold stderr open, so don't wait for ever.
        let heard = tokio::time::timeout(Duration::from_secs(2), &mut self.listener);
        let _ = heard.await;
        let why = self.complaint.lock().map(|c| c.clone());
        let why = why.unwrap_or_default();
        Trouble::Gone(if why.is_empty() {
            "it stopped".to_owned()
        } else {
            format!("it stopped: {why}")
        })
    }

    /// The prompt for the next request: only what the session has not seen. Updates
    /// what it has.
    fn news(&mut self, request: &ChatRequest, conversation: &Conversation) -> String {
        let text = crate::text_tools::to_text_request(request);
        let messages: Vec<&Message> = text
            .messages
            .iter()
            .filter(|m| m.role != Role::System)
            .collect();
        let (past, now) = messages.split_at(conversation.history.len());
        let mut parts = Vec::new();

        let (current, seen) = &self.current;
        let seen = if current.turn == conversation.turn {
            *seen
        } else {
            if !current.aside {
                self.turns.push(current.turn);
            }
            // Turns played without it (another model, a tool run by hand).
            let last = self.turns.last().copied().unwrap_or(0);
            if conversation.history.last() == Some(&last) && !conversation.aftermath.is_empty() {
                let events = conversation.aftermath.join("\n");
                parts.push(format!("(Then, as that turn ended: {events})"));
            }
            let missed = past.iter().zip(&conversation.history);
            let missed: String = missed
                .filter(|(_, turn)| **turn > last)
                .map(|(message, _)| tagged(message))
                .collect();
            if !missed.is_empty() {
                parts.push(format!("Meanwhile, in the story:\n\n{}", missed.trim_end()));
            }
            self.turns.extend(&conversation.history);
            self.turns.sort_unstable();
            self.turns.dedup();
            0
        };
        parts.extend(now.iter().skip(seen).map(|m| m.content.clone()));
        self.current = (conversation.clone(), now.len() + 1);

        let offered: Vec<String> = request.tools.iter().map(|t| t.name.clone()).collect();
        if offered != self.offered {
            let mut note = match offered.as_slice() {
                [] => "(You have no tools now.)".to_owned(),
                names => format!("(Your tools now: {}. No others.)", names.join(", ")),
            };
            for tool in &request.tools {
                if !self.known_tools.contains(tool) {
                    note.push('\n');
                    note.push_str(&crate::text_tools::describe(tool));
                    self.known_tools.retain(|known| known.name != tool.name);
                    self.known_tools.push(tool.clone());
                }
            }
            parts.push(note);
            self.offered = offered;
        }
        parts.join("\n\n")
    }
}

fn system_text(request: &ChatRequest) -> String {
    let system = request.messages.iter().filter(|m| m.role == Role::System);
    let parts: Vec<&str> = system.map(|m| m.content.as_str()).collect();
    parts.join("\n\n")
}

/// The reply in a `result` event (or the whole `--output-format json` output).
fn read_result(json: &Value) -> Result<ChatResponse, String> {
    let text = json.get("result").and_then(Value::as_str);
    let text = text.unwrap_or_default().to_owned();
    if json.get("is_error").and_then(Value::as_bool) == Some(true) {
        return Err(if text.is_empty() {
            "it reported an error".to_owned()
        } else {
            text
        });
    }
    let count = |name: &str| {
        let value = json.pointer(&format!("/usage/{name}"));
        value.and_then(Value::as_u64).unwrap_or(0)
    };
    let mut response = ChatResponse::text(text);
    response.usage = Usage {
        // What was read from the cache counts as read too.
        input: count("input_tokens")
            + count("cache_creation_input_tokens")
            + count("cache_read_input_tokens"),
        output: count("output_tokens"),
    };
    Ok(crate::text_tools::parse_reply(response))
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
        text.push_str(&tagged(message));
    }
    text.push_str("Write the assistant's next message only, without tags around it.");
    text
}

fn tagged(message: &Message) -> String {
    let tag = match message.role {
        Role::Assistant => "assistant",
        _ => "user",
    };
    format!("<{tag}>\n{}\n</{tag}>\n\n", message.content.trim())
}
