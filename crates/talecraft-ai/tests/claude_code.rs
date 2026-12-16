//! The Claude Code provider: runs `claude -p` (a fake script here; no real calls).
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use serde_json::json;
use talecraft_ai::chat::{ChatRequest, Message, ToolSpec};
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::provider::{Provider, ProviderError};

/// A fake `claude` that records its arguments and stdin, then prints `reply` as JSON.
fn fake_claude(dir: &std::path::Path, reply: &serde_json::Value) -> std::path::PathBuf {
    let path = dir.join("claude");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{args}'\n\
         prev=\nfor a in \"$@\"; do [ \"$prev\" = --system-prompt-file ] && cp \"$a\" '{system}'; prev=$a; done\n\
         cat > '{stdin}'\npwd > '{cwd}'\ncat <<'JSON'\n{reply}\nJSON\n",
        system = dir.join("system").display(),
        args = dir.join("args").display(),
        stdin = dir.join("stdin").display(),
        cwd = dir.join("cwd").display(),
    );
    std::fs::write(&path, script).unwrap_or_else(|e| panic!("{e}"));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    path
}

fn provider(program: &std::path::Path, model: &str) -> Provider {
    let mut spec = ProfileSpec::new(Kind::ClaudeCode, model);
    spec.command = Some(program.display().to_string());
    let mut config = Config::default();
    config.text.insert("cc".into(), spec);
    Provider::from_config(&config, Some("cc"), |_| None).unwrap_or_else(|e| panic!("{e}"))
}

fn request() -> ChatRequest {
    ChatRequest {
        messages: vec![
            Message::system("You narrate a cave."),
            Message::user("I light the lamp"),
        ],
        tools: vec![ToolSpec {
            name: "run_command".into(),
            description: "Run a game command.".into(),
            parameters: json!({ "type": "object", "properties": { "command": { "type": "string" } } }),
        }],
        max_tokens: None,
        temperature: None,
        conversation: None,
    }
}

#[tokio::test]
async fn runs_claude_headless_without_its_own_tools_and_parses_tool_calls() {
    let dir = tempfile::tempdir().unwrap();
    let program = fake_claude(
        dir.path(),
        &json!({
            "type": "result", "subtype": "success", "is_error": false,
            "result": "The wick catches.\n<tool_call>{\"name\":\"run_command\",\"arguments\":{\"command\":\"light lamp\"}}</tool_call>",
            "usage": { "input_tokens": 120, "output_tokens": 30 }
        }),
    );
    let reply = provider(&program, "sonnet").chat(&request()).await.unwrap();
    assert_eq!(reply.text, "The wick catches.");
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].name, "run_command");
    assert_eq!((reply.usage.input, reply.usage.output), (120, 30));

    let args: Vec<String> = std::fs::read_to_string(dir.path().join("args"))
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    assert!(args.contains(&"-p".to_owned()), "{args:?}");
    assert_eq!(after("--output-format").as_deref(), Some("json"));
    assert_eq!(
        after("--tools").as_deref(),
        Some(""),
        "Claude Code's own tools are off"
    );
    assert_eq!(after("--model").as_deref(), Some("sonnet"));
    assert!(
        args.contains(&"--strict-mcp-config".to_owned())
            && args.contains(&"--no-session-persistence".to_owned())
    );
    assert!(after("--system-prompt-file").is_some(), "{args:?}");
    let system = std::fs::read_to_string(dir.path().join("system")).unwrap();
    assert!(
        system.contains("You narrate a cave.") && system.contains("<tool_call>"),
        "{system}"
    );

    let stdin = std::fs::read_to_string(dir.path().join("stdin")).unwrap();
    assert!(stdin.contains("I light the lamp"), "{stdin}");
    let prompt_file = after("--system-prompt-file").unwrap_or_default();
    assert!(
        !std::path::Path::new(&prompt_file).exists(),
        "the prompt file is removed after the call"
    );
    let cwd = std::fs::read_to_string(dir.path().join("cwd")).unwrap();
    assert!(
        !cwd.trim().is_empty()
            && cwd.trim() != std::env::current_dir().unwrap().display().to_string(),
        "runs in its own empty folder"
    );
}

#[tokio::test]
async fn the_default_model_passes_no_model_flag() {
    let dir = tempfile::tempdir().unwrap();
    let program = fake_claude(
        dir.path(),
        &json!({ "type": "result", "is_error": false, "result": "ok" }),
    );
    provider(&program, "default")
        .chat(&request())
        .await
        .unwrap();
    let args = std::fs::read_to_string(dir.path().join("args")).unwrap();
    assert!(!args.lines().any(|a| a == "--model"), "{args}");
}

#[tokio::test]
async fn errors_from_claude_code_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let program = fake_claude(
        dir.path(),
        &json!({ "type": "result", "subtype": "error", "is_error": true, "result": "Claude usage limit reached" }),
    );
    let err = provider(&program, "default")
        .chat(&request())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("usage limit"), "{err}");

    let missing = provider(std::path::Path::new("/no/such/claude"), "default")
        .chat(&request())
        .await
        .unwrap_err();
    assert!(
        matches!(missing, ProviderError::Unreachable { .. }),
        "{missing}"
    );
    assert!(missing.to_string().contains("Claude Code"), "{missing}");
}
