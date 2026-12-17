//! End-to-end tests for the `talecraft` binary.

use std::fs;
use std::process::Command;

use tempfile::TempDir;

/// The binary, kept away from the real you: no keyring, no key variables, and a
/// throwaway home (tests that look at files set their own).
fn talecraft() -> Command {
    static HOME: std::sync::OnceLock<TempDir> = std::sync::OnceLock::new();
    let home = HOME
        .get_or_init(|| {
            TempDir::new_in(env!("CARGO_TARGET_TMPDIR")).unwrap_or_else(|e| panic!("{e}"))
        })
        .path();
    let mut command = Command::new(env!("CARGO_BIN_EXE_talecraft"));
    command
        .env("TALECRAFT_KEYRING", "off")
        .env("HOME", home)
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CONFIG_HOME", home.join("config"));
    for var in [
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "OPENAI_API_KEY",
        "OPENROUTER_API_KEY",
    ] {
        command.env_remove(var);
    }
    command
}

#[test]
fn version_prints_name_and_workspace_version() {
    let out = talecraft().arg("--version").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        stdout.trim(),
        format!("talecraft {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_mentions_the_project() {
    let out = talecraft().arg("--help").output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("games made of words"), "help was: {stdout}");
}

#[test]
fn check_reports_a_valid_scenario_and_exits_zero() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("lamp-and-key");
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::write(dir.join("story.md"), "You wake in a cave.").unwrap();
    fs::write(dir.join("map.md"), "# Map").unwrap();
    fs::write(dir.join("scripts/dark.lua"), "-- dark rooms").unwrap();
    fs::write(dir.join("cave.webp"), "img").unwrap();

    let out = talecraft().arg("check").arg(&dir).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success(), "stdout: {stdout}");
    assert!(stdout.contains("lamp-and-key"), "{stdout}");
    assert!(stdout.contains("docs (2)"), "{stdout}");
    assert!(
        stdout.contains("map.md  map (guessed)  \"Map\""),
        "{stdout}"
    );
    assert!(stdout.contains("scripts (1)"), "{stdout}");
    assert!(stdout.contains("cave.webp  image/webp"), "{stdout}");
    assert!(stdout.lines().last().unwrap().starts_with("ok"), "{stdout}");
}

#[test]
fn check_prints_warnings_but_still_succeeds() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("notes.txt"), "no docs here").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success());
    assert!(stdout.contains("warning: no markdown docs"), "{stdout}");
}

#[test]
fn check_fails_with_location_on_a_broken_manifest() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("story.md"), "x").unwrap();
    fs::write(tmp.path().join("scenario.toml"), "[scenario]\nrating = 5\n").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(stderr.contains("scenario.toml:2:10:"), "{stderr}");
}

#[test]
fn check_fails_on_a_missing_folder() {
    let out = talecraft()
        .args(["check", "/definitely/not/here"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(stderr.contains("no such folder"), "{stderr}");
}

#[test]
fn check_fails_with_location_on_a_broken_doc_and_reports_the_rest() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("story.md"), "# Story").unwrap();
    fs::write(tmp.path().join("map.md"), "---\nkind: mapp\n---\n").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert_eq!(out.status.code(), Some(1));
    assert!(stdout.contains("error: map.md:2:7: "), "{stdout}");
    assert!(
        stdout.contains("story.md  lore (guessed)  \"Story\""),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .last()
            .unwrap()
            .starts_with("FAILED: 1 error"),
        "{stdout}"
    );
}

#[test]
fn check_summarizes_the_starting_world() {
    let tmp = TempDir::new().unwrap();
    fs::write(
        tmp.path().join("map.md"),
        "---\ndata:\n  start: mouth\n  rooms:\n    hall: { dark: true }\n    mouth: { exits: { n: hall }, items: [lamp] }\n---\n# Map\n",
    )
    .unwrap();
    fs::write(
        tmp.path().join("items.md"),
        "---\ndata:\n  items:\n    lamp: { light: true }\n---\n",
    )
    .unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("  world: items (1), rooms (2), start"),
        "{stdout}"
    );
}

#[test]
fn check_fails_when_two_docs_clash_over_the_world() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("a.md"), "---\ndata:\n  gold: 5\n---\n").unwrap();
    fs::write(tmp.path().join("b.md"), "---\ndata:\n  gold: 6\n---\n").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.contains("error: /world/gold: set by a.md and again, differently, by b.md"),
        "{stdout}"
    );
}

fn lamp_scenario(dir: &std::path::Path, walk: &str) {
    // A helper, not a #[test]: panic with context instead of unwrapping.
    let write = |path: std::path::PathBuf, text: &str| {
        if let Some(parent) = path.parent()
            && let Err(e) = fs::create_dir_all(parent)
        {
            panic!("{}: {e}", parent.display());
        }
        if let Err(e) = fs::write(&path, text) {
            panic!("{}: {e}", path.display());
        }
    };
    write(
        dir.join("map.md"),
        "---\ndata:\n  start: mouth\n  rooms:\n    mouth: { exits: { n: hall }, items: [lamp] }\n    hall: { exits: { s: mouth } }\n---\n# Map\n",
    );
    write(dir.join("tests/main.walk"), walk);
    for rule in &talecraft_script::rules::ALL {
        write(dir.join(rule.path()), rule.source);
    }
}

#[test]
fn test_runs_walkthroughs_and_exits_zero_when_they_pass() {
    let tmp = TempDir::new().unwrap();
    lamp_scenario(
        &tmp.path().join("lamp"),
        "> /take lamp\nexpect inventory has lamp\n",
    );

    let out = talecraft().arg("test").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("lamp/tests/main.walk: ok (1 steps, 1 checks)"),
        "{stdout}"
    );
    assert!(
        stdout
            .lines()
            .last()
            .unwrap()
            .starts_with("ok: 1 walkthrough"),
        "{stdout}"
    );
}

#[test]
fn test_fails_with_the_failing_line() {
    let tmp = TempDir::new().unwrap();
    lamp_scenario(tmp.path(), "> /n\nexpect inventory has lamp\n");

    let out = talecraft().arg("test").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("main.walk:2: "), "{stdout}");
}

#[test]
fn play_reads_lines_and_prints_replies() {
    use std::io::Write;
    let tmp = TempDir::new().unwrap();
    lamp_scenario(tmp.path(), "");

    let home = TempDir::new().unwrap();
    let mut child = talecraft()
        .arg("play")
        .arg(tmp.path())
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"/take lamp\nI hum\n/quit\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("You can go north (hall)."),
        "the intro describes the start room: {stdout}"
    );
    assert!(stdout.contains("Taken: lamp."), "{stdout}");
    assert!(stdout.contains("no narrator configured"), "{stdout}");
    assert!(stdout.contains("only /commands work"), "{stdout}");
}

#[test]
fn play_with_a_narrator_profile_narrates_plain_text() {
    use std::io::Write;
    let tmp = TempDir::new().unwrap();
    lamp_scenario(tmp.path(), "");
    let config = tmp.path().join("config.toml");
    fs::write(
        &config,
        "[text.demo]\nprovider = \"mock\"\nmodel = \"none\"\n",
    )
    .unwrap();

    let mut child = talecraft()
        .args(["play", "--show-tools", "--config"])
        .arg(&config)
        .arg(tmp.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"I hum a tune\n/retry louder\n/alt\n/quit\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("(narrator: mock)"), "{stdout}");
    assert!(stdout.matches("(mock narrator)").count() >= 3, "{stdout}");
    assert!(stdout.contains("(Version 1 of 2."), "{stdout}");
}

#[test]
fn scenarios_are_played_by_name_from_any_folder() {
    use std::io::Write;
    let home = TempDir::new().unwrap();
    let elsewhere = TempDir::new().unwrap();
    let mut child = talecraft()
        .args(["play", "--plain", "lamp-and-key"])
        .current_dir(elsewhere.path())
        .env("HOME", home.path())
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"/take lamp\n/quit\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();

    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("The Lamp and the Key"), "{stdout}");
    assert!(stdout.contains("Taken: brass lamp."), "{stdout}");
}

#[test]
fn list_shows_the_library() {
    let home = TempDir::new().unwrap();
    let out = talecraft()
        .arg("list")
        .env("HOME", home.path())
        .env_remove("XDG_DATA_HOME")
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("lamp-and-key"), "{stdout}");
    assert!(stdout.contains("The Lamp and the Key"), "{stdout}");
    assert!(stdout.contains("example"), "{stdout}");
}

fn play_lines(home: &std::path::Path, lines: &str) -> String {
    use std::io::Write;
    let mut child = talecraft()
        .args(["play", "--plain", "lamp-and-key"])
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(lines.as_bytes())
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let out = child.wait_with_output().unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn save_and_load_across_runs_and_autosave() {
    let home = TempDir::new().unwrap();
    let first = play_lines(home.path(), "/take lamp\n/save before-the-hall\n/quit\n");
    assert!(first.contains("Saved: before-the-hall"), "{first}");
    let saves = home
        .path()
        .join(".local/share/talecraft/saves/lamp-and-key");
    assert!(saves.join("before-the-hall.json").is_file());
    assert!(
        saves.join("autosave.json").is_file(),
        "turns that change something are autosaved"
    );

    let second = play_lines(home.path(), "/load\n/load before-the-hall\n/i\n/quit\n");
    assert!(
        second.contains("before-the-hall"),
        "/load lists the saves: {second}"
    );
    assert!(second.contains("Loaded: before-the-hall"), "{second}");
    assert!(second.contains("You are carrying: brass lamp."), "{second}");
}

fn play_named(home: &std::path::Path, name: &str, lines: &str) -> String {
    use std::io::Write;
    let mut child = talecraft()
        .args(["play", "--plain", name])
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(lines.as_bytes())
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let out = child.wait_with_output().unwrap_or_else(|e| panic!("{e}"));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn scenario_scripts_run_and_survive_a_load() {
    let home = TempDir::new().unwrap();
    let first = play_named(
        home.path(),
        "locked-tower",
        "/e\n/pull rope\n/save got-key\n/quit\n",
    );
    assert!(
        first.contains("The bucket comes up with an iron key"),
        "{first}"
    );

    let second = play_named(
        home.path(),
        "locked-tower",
        "/load got-key\n/w\n/n\n/unlock door\n/u\n/quit\n",
    );
    assert!(
        second.contains("The iron key turns"),
        "the script's command still works after /load: {second}"
    );
    assert!(
        second.contains("You have won"),
        "and its mixin too: {second}"
    );
}

#[test]
fn check_reports_broken_scripts() {
    let tmp = TempDir::new().unwrap();
    fs::create_dir_all(tmp.path().join("scripts")).unwrap();
    fs::write(tmp.path().join("story.md"), "# Story").unwrap();
    fs::write(tmp.path().join("scripts/bad.lua"), "tc.command { name = ").unwrap();

    let out = talecraft().arg("check").arg(tmp.path()).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("error: scripts/bad.lua:"), "{stdout}");
}

#[test]
fn key_status_says_where_keys_come_from_without_showing_them() {
    let out = talecraft()
        .args(["key", "status"])
        .env("OPENAI_API_KEY", "sk-secret-value")
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("OPENAI_API_KEY") && stdout.contains("environment"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("sk-secret-value"),
        "never print a key: {stdout}"
    );
}

#[cfg(unix)]
#[test]
fn mcp_add_checks_the_server_then_list_and_remove() {
    let home = tempfile::tempdir().unwrap();
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../talecraft-mcp/tests/fixtures/dice_server.py"
    );
    let run = |args: &[&str]| {
        let out = talecraft()
            .args(args)
            .env("XDG_CONFIG_HOME", home.path())
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), text)
    };

    let (ok, text) = run(&["mcp", "add", "dice", "python3", fixture]);
    assert!(ok, "{text}");
    assert!(
        text.contains("2 tools") && text.contains("roll_d6"),
        "{text}"
    );

    let (ok, text) = run(&["mcp", "list"]);
    assert!(
        ok && text.contains("dice") && text.contains("python3"),
        "{text}"
    );

    let (ok, text) = run(&["mcp", "add", "Bad Name", "python3"]);
    assert!(!ok && text.contains("letters"), "{text}");

    let (ok, text) = run(&["mcp", "remove", "dice"]);
    assert!(ok, "{text}");
    let (_, text) = run(&["mcp", "list"]);
    assert!(text.contains("No MCP servers"), "{text}");
}

#[test]
fn key_set_with_an_unknown_key_explains_without_echoing_it() {
    let out = talecraft()
        .args(["key", "set", "zz-not-a-real-key-0123456789"])
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(!out.status.success());
    assert!(stderr.contains("can't tell which provider"), "{stderr}");
    assert!(
        !stderr.contains("not-a-real-key"),
        "never echo a key: {stderr}"
    );
}

#[test]
fn key_set_help_has_examples_and_fits_80_columns() {
    let out = talecraft().args(["key", "set", "--help"]).output().unwrap();
    let help = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    for needed in [
        "Examples:",
        "talecraft key set sk-ant-api03-...",
        "ANTHROPIC_AUTH_TOKEN",
        "shell history",
    ] {
        assert!(help.contains(needed), "missing {needed:?}:\n{help}");
    }
    for line in help.lines() {
        assert!(
            line.chars().count() <= 80,
            "too wide ({}): {line}",
            line.chars().count()
        );
    }
}

#[test]
fn models_needs_a_known_provider_and_says_where_to_get_a_key() {
    let out = talecraft().args(["models", "nope"]).output().unwrap();
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(
        !out.status.success() && err.contains("unknown provider") && err.contains("openrouter"),
        "{err}"
    );

    let out = talecraft().args(["models", "groq"]).output().unwrap();
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(!out.status.success(), "{err}");
    assert!(
        err.contains("console.groq.com") && err.contains("talecraft key set GROQ_API_KEY"),
        "{err}"
    );
}

/// A mock OpenAI-compatible server listing two models, on its own runtime.
fn model_server(status: u16) -> (tokio::runtime::Runtime, wiremock::MockServer) {
    use wiremock::matchers::{method, path};
    let runtime = tokio::runtime::Runtime::new().unwrap_or_else(|e| panic!("{e}"));
    let server = runtime.block_on(async {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(wiremock::ResponseTemplate::new(status).set_body_json(
                serde_json::json!({
                    "data": [{ "id": "zeta-model" }, { "id": "alpha-model" }],
                    "error": { "message": "Invalid API key" }
                }),
            ))
            .mount(&server)
            .await;
        server
    });
    (runtime, server)
}

fn setup_with(home: &std::path::Path, base: &str, typed: &str) -> (bool, String) {
    use std::io::Write as _;
    let mut child = talecraft()
        .args(["setup", "openai", "--base-url", base])
        .env("XDG_CONFIG_HOME", home)
        .env("OPENAI_API_KEY", "sk-test")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    child
        .stdin
        .take()
        .unwrap_or_else(|| panic!("no stdin"))
        .write_all(typed.as_bytes())
        .unwrap_or_else(|e| panic!("{e}"));
    let out = child.wait_with_output().unwrap_or_else(|e| panic!("{e}"));
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn setup_picks_a_model_from_the_live_list_and_writes_the_default_profile() {
    let (_runtime, server) = model_server(200);
    let home = tempfile::tempdir().unwrap();
    let (ok, text) = setup_with(home.path(), &format!("{}/v1", server.uri()), "2\n");
    assert!(ok, "{text}");
    assert!(
        text.contains(" 1. alpha-model") && text.contains("Narrator set: OpenAI · zeta-model"),
        "{text}"
    );
    let config = std::fs::read_to_string(home.path().join("talecraft/config.toml")).unwrap();
    assert!(config.contains("default = \"openai\""), "{config}");
    assert!(
        config.contains("model = \"zeta-model\"") && config.contains(&server.uri()),
        "{config}"
    );
    assert!(
        !config.contains("sk-test"),
        "the key never goes in the config"
    );
}

#[test]
fn setup_saves_nothing_when_the_provider_refuses() {
    let (_runtime, server) = model_server(401);
    let home = tempfile::tempdir().unwrap();
    let (ok, text) = setup_with(home.path(), &format!("{}/v1", server.uri()), "1\n");
    assert!(
        !ok && text.contains("Invalid API key") && text.contains("Nothing was saved"),
        "{text}"
    );
    assert!(!home.path().join("talecraft/config.toml").exists());
}

#[test]
fn model_lists_profiles_and_switches_in_the_middle_of_a_game() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "default = \"first\"\n[text.first]\nprovider = \"mock\"\nmodel = \"one\"\n[text.second]\nprovider = \"mock\"\nmodel = \"two\"\n",
    )
    .unwrap();
    let mut child = talecraft()
        .args([
            "play",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios/00-hello-cave"),
            "--plain",
            "--config",
        ])
        .arg(&config)
        .env("XDG_DATA_HOME", dir.path().join("data"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"/model\n/model second\n/model nope\n/model\n/quit\n")
        .unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("* first") && out.contains("  second"), "{out}");
    assert!(out.contains("Now narrating with profile `second`"), "{out}");
    assert!(out.contains("no profile or provider `nope`"), "{out}");
    assert!(
        out.contains("* second"),
        "the list marks the new one: {out}"
    );
}

#[cfg(unix)]
#[test]
fn bang_commands_show_usage_logs_paths_state_and_open_folders() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "[text.demo]\nprovider = \"mock\"\nmodel = \"stand-in\"\n",
    )
    .unwrap();
    let mut child = talecraft()
        .args([
            "play",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios/00-hello-cave"),
            "--plain",
            "--config",
        ])
        .arg(&config)
        .env("XDG_DATA_HOME", dir.path().join("data"))
        .env("TALECRAFT_OPEN", "true")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"!usage\nhello cave\n!usage\n!logs\n!paths\n!state /world/start\n!open saves\n!nope\n!help\n/quit\n")
        .unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("No narrator turns yet"), "{out}");
    assert!(out.contains("mock: 1 turns"), "{out}");
    assert!(
        out.contains("mock · ") && out.contains("tokens"),
        "logs: {out}"
    );
    assert!(
        out.contains("saves")
            && out.contains("config")
            && out.contains(&dir.path().display().to_string()),
        "paths: {out}"
    );
    assert!(
        out.contains("Opening") && out.contains("(with true)"),
        "{out}"
    );
    assert!(out.contains("Unknown developer command `!nope`"), "{out}");
    assert!(
        out.contains("!open [scenario|saves|config|data]"),
        "help: {out}"
    );
}

#[cfg(unix)]
#[test]
fn examples_play_from_your_copy_which_you_can_edit_and_reload_mid_game() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mut child = talecraft()
        .args(["play", "hello-cave", "--plain"])
        .env("XDG_DATA_HOME", &data)
        .env("XDG_CONFIG_HOME", dir.path().join("config"))
        .env("TALECRAFT_OPEN", "true")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let copy = data.join("talecraft/scenarios/00-hello-cave");
    stdin.write_all(b"!edit\n!edit rooms/attic.md\n").unwrap();
    stdin.flush().unwrap();
    // `!edit` creates the file, which proves the game has loaded the scenario: only
    // then write the new room, so that `!reload` is what brings it in.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::fs::read_to_string(copy.join("rooms/attic.md")).map_or(true, |s| s.is_empty()) {
        assert!(
            std::time::Instant::now() < deadline,
            "`!edit` never created the file"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::fs::create_dir_all(copy.join("rooms")).unwrap();
    std::fs::write(
        copy.join("rooms/attic.md"),
        "---\ndata:\n  rooms:\n    attic:\n      name: Attic\n      desc: Dusty beams.\n---\n# Attic\n",
    )
    .unwrap();
    stdin
        .write_all(b"!reload\n!state /world/rooms/attic/name\n/quit\n")
        .unwrap();
    drop(stdin);
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(
        copy.is_dir(),
        "the example was copied into your scenarios: {out}"
    );
    assert!(out.contains(".md"), "!edit lists the files: {out}");
    assert!(out.contains("Opening") && out.contains("attic.md"), "{out}");
    assert!(
        out.contains("Reloaded") && out.contains("1 new room"),
        "{out}"
    );
    assert!(out.contains("\"Attic\""), "{out}");
}

#[cfg(target_os = "linux")]
#[test]
fn menu_adds_a_valid_start_menu_entry_and_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("share");
    let run = |args: &[&str]| {
        let out = talecraft()
            .args(args)
            .env("XDG_DATA_HOME", &data)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    };
    let (ok, text) = run(&["menu"]);
    assert!(ok, "{text}");
    let entry = data.join("applications/talecraft-terminal.desktop");
    let icon = data.join("icons/hicolor/scalable/apps/talecraft-terminal.svg");
    let desktop = std::fs::read_to_string(&entry).unwrap();
    assert!(
        desktop.contains("Name=Talecraft (terminal)") && desktop.contains("Terminal=true"),
        "{desktop}"
    );
    assert!(
        desktop.contains("Icon=talecraft-terminal") && desktop.contains("Exec=\""),
        "{desktop}"
    );
    assert!(icon.is_file() && std::fs::read_to_string(&icon).unwrap().contains("<svg"));
    let check = std::process::Command::new("desktop-file-validate")
        .arg(&entry)
        .output()
        .unwrap();
    let complaints = format!(
        "{}{}",
        String::from_utf8_lossy(&check.stdout),
        String::from_utf8_lossy(&check.stderr)
    );
    assert!(
        check.status.success() && complaints.trim().is_empty(),
        "{complaints}"
    );

    let (ok, text) = run(&["menu", "--remove"]);
    assert!(ok && text.contains("Removed"), "{text}");
    assert!(!entry.exists() && !icon.exists());
}

#[test]
fn a_new_scenario_is_made_in_the_game_and_saved_whole() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    let run = |args: &[&str], lines: &str| {
        use std::io::Write as _;
        let mut child = talecraft()
            .args(args)
            .args(["--plain", "--config"])
            .arg(&config)
            .env("XDG_DATA_HOME", dir.path())
            .env("TALECRAFT_KEYRING", "off")
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("ANTHROPIC_AUTH_TOKEN")
            .env_remove("OPENAI_API_KEY")
            .env_remove("OPENROUTER_API_KEY")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let _ = stdin.write_all(lines.as_bytes());
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        String::from_utf8([out.stdout, out.stderr].concat()).unwrap()
    };
    let text = run(&["new", "chess"], "");
    assert!(text.contains("needs a narrator"), "{text}");

    fs::write(
        &config,
        "[text.demo]\nprovider = \"mock\"\nmodel = \"none\"\n",
    )
    .unwrap();
    let state = r#"!edit_state {"ops":[{"op":"set","path":"/world/title","value":"Rude Chess"},{"op":"set","path":"/world/flags/insults","value":{"queen":"Amateur."}}]}"#;
    let text = run(
        &["new", "chess,", "but", "rude"],
        &format!("/look\n{state}\n/quit\n"),
    );
    assert!(
        text.contains("> chess, but rude\n(mock narrator)"),
        "{text}"
    );
    assert!(
        text.contains("There is no /look"),
        "nothing is given: {text}"
    );
    let folder = dir.path().join("talecraft/scenarios/chess-but-rude");
    assert!(folder.join("story.md").is_file());

    // It goes on like any game, under the name it got.
    let text = run(&["continue"], "/quit\n");
    assert!(text.contains("> chess, but rude"), "{text}");
    let save = fs::read_to_string(
        dir.path()
            .join("talecraft/saves/chess-but-rude/autosave.json"),
    );
    assert!(save.unwrap().contains("Rude Chess"));

    // Still being made, it isn't in the library. Saved, it is, with its world.
    let list = |dir: &std::path::Path| {
        let out = talecraft()
            .arg("list")
            .env("XDG_DATA_HOME", dir)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run(&["continue"], "!keep\n/quit\n").contains("Saved as a scenario: Rude Chess"));
    assert!(list(dir.path()).contains("Rude Chess"));
    let text = run(
        &["play", "chess-but-rude"],
        "!state /world/flags/insults\n!history\n/quit\n",
    );
    assert!(text.contains("\"queen\": \"Amateur.\""), "{text}");
    assert!(text.contains("No turns yet."), "a new game of it: {text}");
}

#[cfg(unix)]
#[test]
fn a_scenario_opens_in_claude_code() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    fs::create_dir(&bin).unwrap();
    // A stand-in that notes where it is and what it is told.
    let script = "#!/bin/sh\npwd > \"$LOG\"; for a in \"$@\"; do echo \"$a\" >> \"$LOG\"; done\n";
    fs::write(bin.join("claude"), script).unwrap();
    fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
    let log = dir.path().join("log");
    let run = |path: &std::path::Path| {
        talecraft()
            .args(["claude", "lamp-and-key", "add", "a", "dragon"])
            .env("XDG_DATA_HOME", dir.path())
            .env("PATH", path)
            .env("LOG", &log)
            .output()
            .unwrap()
    };
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let out = run(std::path::Path::new(&path));
    assert!(out.status.success(), "{out:?}");
    let told = fs::read_to_string(&log).unwrap();
    let here = told.lines().next().unwrap();
    assert!(here.ends_with("scenarios/01-lamp-and-key"), "{told}");
    assert!(told.contains("talecraft docs scripting"), "{told}");
    assert!(told.ends_with("--\nadd a dragon\n"), "{told}");

    let out = run(dir.path());
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(
        !out.status.success() && error.contains("not installed"),
        "{error}"
    );
}

#[test]
fn images_are_opt_in_and_saved_in_the_config() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    std::fs::write(
        &config,
        "[text.demo]\nprovider = \"mock\"\nmodel = \"stand-in\"\n",
    )
    .unwrap();
    let play = |input: &[u8]| {
        let mut child = talecraft()
            .args([
                "play",
                concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios/00-hello-cave"),
                "--plain",
                "--config",
            ])
            .arg(&config)
            .env("XDG_DATA_HOME", dir.path().join("data"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    let out = play(b"/illustrate\n/images\n/images automatic1111\n/quit\n");
    assert!(
        out.contains("Images are off") && out.contains("/images pollinations"),
        "{out}"
    );
    assert!(out.contains("Images on: automatic1111"), "{out}");
    assert!(
        std::fs::read_to_string(&config)
            .unwrap()
            .contains("provider = \"automatic1111\"")
    );

    // The next game starts with images on; nothing listens locally, so drawing fails cleanly.
    let out = play(b"/images\n/illustrate a red door\n/images off\n/quit\n");
    assert!(out.contains("Images: automatic1111"), "{out}");
    assert!(
        out.contains("Could not draw it") && out.contains("--api"),
        "{out}"
    );
    assert!(out.contains("Images are off."), "{out}");
    assert!(
        !std::fs::read_to_string(&config)
            .unwrap()
            .contains("[image]")
    );
}

fn continue_lines(home: &std::path::Path, lines: &str) -> String {
    use std::io::Write;
    let mut child = talecraft()
        .args(["continue", "--plain"])
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    if let Some(mut stdin) = child.stdin.take() {
        // A failed start closes its end early.
        let _ = stdin.write_all(lines.as_bytes());
    }
    let out = child.wait_with_output().unwrap_or_else(|e| panic!("{e}"));
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn saves_dir(home: &std::path::Path) -> std::path::PathBuf {
    home.join(".local/share/talecraft/saves/lamp-and-key")
}

#[test]
fn continue_picks_up_the_last_game_with_its_story_and_undo() {
    let home = TempDir::new().unwrap();
    assert!(continue_lines(home.path(), "").contains("no saved game yet"));

    play_lines(home.path(), "/take lamp\n/light lamp\n/undo\n/quit\n");
    let out = continue_lines(home.path(), "/i\n/undo\n/i\n/quit\n");
    assert!(
        out.contains("> /take lamp") && out.contains("Taken: brass lamp."),
        "{out}"
    );
    assert!(
        !out.contains("> /light lamp"),
        "the undo was saved too: {out}"
    );
    assert!(out.contains("(Loaded: turn 1.)"), "{out}");
    assert!(out.contains("You are carrying: brass lamp."), "{out}");
    assert!(out.contains("Undone: /take lamp"), "{out}");
}

#[test]
fn continue_skips_saves_that_cannot_be_played() {
    let home = TempDir::new().unwrap();
    play_lines(home.path(), "/take lamp\n/quit\n");
    // A newer save of a scenario that no longer exists, and one in a hidden folder.
    let good = fs::read_to_string(saves_dir(home.path()).join("autosave.json")).unwrap();
    let mut gone: serde_json::Value = serde_json::from_str(&good).unwrap();
    gone["scenario"] = "gone".into();
    gone["scenario_path"] = "/nowhere/gone".into();
    gone["saved_at"] = 99_999_999_999_u64.into();
    for folder in ["gone", ".tmp1234"] {
        let dir = home
            .path()
            .join(".local/share/talecraft/saves")
            .join(folder);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("autosave.json"), gone.to_string()).unwrap();
    }
    let out = continue_lines(home.path(), "/i\n/quit\n");
    assert!(out.contains("You are carrying: brass lamp."), "{out}");
}

#[test]
fn a_new_game_or_a_load_never_destroys_the_last_autosave() {
    let home = TempDir::new().unwrap();
    let carrying = |name: &str| {
        let text = fs::read_to_string(saves_dir(home.path()).join(name)).unwrap();
        let save: serde_json::Value = serde_json::from_str(&text).unwrap();
        save["turns"].as_u64().unwrap()
    };
    play_lines(
        home.path(),
        "/take lamp\n/save start\n/light lamp\n/n\n/quit\n",
    );
    assert_eq!(carrying("autosave.json"), 3);

    // Loading an older save writes nothing by itself...
    play_lines(home.path(), "/load start\n/i\n/quit\n");
    assert_eq!(carrying("autosave.json"), 3);
    // ...and playing on from it keeps the longer game.
    play_lines(home.path(), "/load start\n/drop lamp\n/quit\n");
    assert_eq!(carrying("autosave.json"), 2);
    assert_eq!(carrying("previous.json"), 3);

    // So does starting over.
    play_lines(home.path(), "/take lamp\n/quit\n");
    assert_eq!(carrying("autosave.json"), 1);
    assert_eq!(carrying("previous.json"), 2);
    assert_eq!(carrying("previous-2.json"), 3, "the longest is still there");
}

#[test]
fn choices_survive_a_save_and_other_commands() {
    let home = TempDir::new().unwrap();
    play_lines(home.path(), "/take lamp\n/save a\n/quit\n");
    let file = saves_dir(home.path()).join("a.json");
    let mut save: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    save["choices"] = serde_json::json!(["/drop lamp", "/light lamp"]);
    fs::write(&file, save.to_string()).unwrap();

    let out = play_lines(home.path(), "/load a\n/look\n/save b\n1\n2\n/quit\n");
    assert!(
        out.contains("  2. /light lamp"),
        "shown again after loading: {out}"
    );
    assert!(
        out.contains("> /drop lamp") && out.contains("Dropped"),
        "{out}"
    );
    assert!(
        !out.contains("> /light lamp"),
        "gone once the story moves on: {out}"
    );
    let b = fs::read_to_string(saves_dir(home.path()).join("b.json")).unwrap();
    assert!(b.contains("/light lamp"), "saved with the game");
}

#[test]
fn mechanics_in_a_save_load_with_it_and_can_be_kept_in_the_scenario() {
    let home = TempDir::new().unwrap();
    play_lines(home.path(), "/take lamp\n/save a\n/quit\n");
    let data = home.path().join(".local/share/talecraft");
    let file = data.join("saves/lamp-and-key/a.json");
    let mut save: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    // What the narrator's `mechanic` tool leaves in the state.
    save["state"]["world"]["scripts"] = serde_json::json!({
        "dance": "tc.command { name = 'dance', run = function() return 'You dance.' end }"
    });
    fs::write(&file, save.to_string()).unwrap();

    let out = play_lines(
        home.path(),
        "/dance\n!keep\n/load a\n/dance\n!mechanics\n!keep\n/dance\n/quit\n",
    );
    assert!(out.contains("There is no /dance command"), "{out}");
    assert!(out.contains("no mechanics of its own to keep"), "{out}");
    assert_eq!(out.matches("You dance.").count(), 2, "{out}");
    assert!(out.contains("this game"), "{out}");
    let script = data.join("scenarios/01-lamp-and-key/scripts/dance.lua");
    assert!(script.is_file(), "{out}");

    let out = play_lines(home.path(), "/dance\n/quit\n");
    assert!(out.contains("You dance."), "new games have it: {out}");
}

#[test]
fn narrator_tools_run_from_the_input_line() {
    let home = TempDir::new().unwrap();
    let out = play_named(
        home.path(),
        "night-heist",
        "!tool\n!raise_alarm a dropped glass\n!tool get_state /world/flags/alarm\n!tool raise_alarm\n/undo\n!tool get_state /world/flags/alarm\n!tool nope\n/quit\n",
    );
    assert!(out.contains("!raise_alarm reason=<string>"), "{out}");
    assert!(
        out.contains("⚙ raise_alarm → Bells start ringing in the townhouse (a dropped glass)."),
        "{out}"
    );
    assert!(out.contains("⚙ get_state → true"), "{out}");
    assert!(out.contains("⚙ raise_alarm ✗ It needs `reason`"), "{out}");
    assert!(
        out.contains("Undone: !raise_alarm a dropped glass"),
        "{out}"
    );
    assert!(out.contains("⚙ get_state → false"), "undone: {out}");
    assert!(out.contains("There is no tool `nope`"), "{out}");
}

#[test]
fn where_images_go_is_remembered() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config.toml");
    fs::write(
        &config,
        "[text.demo]\nprovider = \"mock\"\nmodel = \"stand-in\"\n",
    )
    .unwrap();
    let play = |input: &str| {
        let mut child = talecraft()
            .args(["play", "hello-cave", "--plain", "--config"])
            .arg(&config)
            .env("XDG_DATA_HOME", dir.path().join("data"))
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    assert!(
        play("/images inline\n/quit\n").contains("Images are off"),
        "nothing to place yet"
    );
    let out = play("/images automatic1111\n/images inline\n/quit\n");
    assert!(out.contains("Images now appear in the story."), "{out}");
    let out = play("/images\n/images pollinations\n/images\n/images box\n/quit\n");
    assert_eq!(
        out.matches("in the story. `/images off`").count(),
        2,
        "kept for the next game, and across providers: {out}"
    );
    assert!(out.contains("in a box above the story"), "{out}");
}

#[test]
fn check_finds_worlds_that_cannot_be_played_as_written() {
    let check = |map: &str, script: bool| {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("map.md"),
            format!("---\ndata:\n{map}\n---\n"),
        )
        .unwrap();
        fs::write(
            dir.path().join("rooms.lua"),
            talecraft_script::rules::ALL[0].source,
        )
        .unwrap();
        if script {
            fs::write(dir.path().join("a.lua"), "-- opens the way").unwrap();
        }
        let out = talecraft().arg("check").arg(dir.path()).output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    let (ok, text) = check("  start: typo\n  rooms: { a: { name: A } }", false);
    assert!(
        !ok && text.contains("start room `typo` is not in /world/rooms"),
        "{text}"
    );
    let (ok, text) = check("  rooms: { a: { name: A }, b: { name: B } }", false);
    assert!(!ok && text.contains("no start room"), "{text}");

    let lost = "  start: a\n  rooms: { a: { exits: { n: c } }, b: { name: B } }";
    let (ok, text) = check(lost, false);
    assert!(
        ok && text.contains("leads to `c`") && text.contains("no way leads to room `b`"),
        "{text}"
    );
    assert!(text.contains("2 warnings"), "{text}");
    let (_, text) = check(lost, true);
    assert!(
        !text.contains("no way leads"),
        "a script may open one: {text}"
    );
}

#[test]
fn a_game_tells_you_about_the_scenarios_own_commands() {
    let home = TempDir::new().unwrap();
    let out = play_named(home.path(), "locked-tower", "/actions\n/quit\n");
    assert!(
        out.contains("(Special commands here: /unlock, /pull. /actions says what you can do.)"),
        "{out}"
    );
    assert!(
        out.contains("In this scenario:\n") && out.contains("Here and now:\n  /go north"),
        "{out}"
    );
    let out = play_named(home.path(), "lamp-and-key", "/quit\n");
    assert!(!out.contains("Special commands"), "{out}");
}

#[test]
fn docs_prints_the_guides() {
    let docs = |args: &[&str]| {
        let out = talecraft().arg("docs").args(args).output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap())
    };
    assert!(docs(&[]).1.starts_with("# How Talecraft works"));
    assert!(docs(&["scripting"]).1.contains("tc.mixin"));
    assert!(!docs(&["nope"]).0);
}

const OLD: &str = "---\ndata:\n  start: a\n  rooms: { a: { name: A, exits: { n: b }, items: [cup] }, b: { name: B, exits: { s: a } } }\n  items: { cup: { name: cup } }\n---\n";

#[test]
fn a_scenario_without_scripts_has_no_commands_and_rules_can_be_added() {
    let dir = TempDir::new().unwrap();
    let folder = dir.path().join("old");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("map.md"), OLD).unwrap();
    let run = |args: &[&str]| {
        let out = talecraft()
            .args(args)
            .env("HOME", dir.path())
            .env_remove("XDG_DATA_HOME")
            .output()
            .unwrap();
        let text = [out.stdout, out.stderr].concat();
        (out.status.success(), String::from_utf8(text).unwrap())
    };
    let path = folder.to_str().unwrap();
    let out = play_named(dir.path(), path, "/take cup\n/quit\n");
    assert!(out.contains("There is no /take command here."), "{out}");
    assert!(
        out.contains("(No script of this scenario defines /look,") && out.contains("rules add"),
        "{out}"
    );
    let (ok, text) = run(&["check", path]);
    assert!(
        ok && text.contains("no script defines /inventory, /take"),
        "{text}"
    );
    assert!(
        !folder.join("scripts").exists(),
        "nothing is added by itself"
    );

    let (_, text) = run(&["rules"]);
    assert!(text.contains("  inventory    Things"), "{text}");
    let (ok, text) = run(&["rules", "add", path, "nope"]);
    assert!(
        !ok && text.contains("rooms, inventory, light, time"),
        "{text}"
    );
    let (ok, text) = run(&["rules", "add", path]);
    assert!(ok && text.matches("Added ").count() == 2, "{text}");
    let (ok, _) = run(&["rules", "add", path, "rooms"]);
    assert!(!ok, "a file is never overwritten");
    let (ok, text) = run(&["check", path]);
    assert!(ok && text.contains("0 warnings"), "{text}");
    let out = play_named(dir.path(), path, "/take cup\n/n\n/quit\n");
    assert!(
        out.contains("Taken: cup.") && out.contains("\nB\n"),
        "{out}"
    );
}

#[test]
fn scenarios_from_before_get_their_rules_once() {
    let home = TempDir::new().unwrap();
    let mine = home.path().join(".local/share/talecraft/scenarios");
    for name in ["old", "deliberate"] {
        fs::create_dir_all(mine.join(name)).unwrap();
        fs::write(mine.join(name).join("map.md"), OLD).unwrap();
    }
    let out = play_named(home.path(), "old", "/take cup\n/quit\n");
    assert!(out.contains("Taken: cup."), "{out}");
    assert!(mine.join("old/scripts/rooms.lua").is_file());
    assert!(
        !mine.join("old/scripts/light.lua").exists(),
        "nothing shines"
    );

    // From then on they are the author's: what is deleted stays deleted.
    fs::remove_dir_all(mine.join("deliberate/scripts")).unwrap();
    let out = play_named(home.path(), "deliberate", "/take cup\n/quit\n");
    assert!(out.contains("There is no /take command here."), "{out}");
    assert!(!mine.join("deliberate/scripts").exists());
}

/// A server that plays narrator (first it draws, then it tells) and image generator.
fn drawing_server() -> String {
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("no port: {e}"));
    let address = match listener.local_addr() {
        Ok(address) => format!("http://{address}"),
        Err(e) => panic!("{e}"),
    };
    std::thread::spawn(move || {
        let call = r#"{"choices":[{"message":{"content":"","tool_calls":[{"id":"c","type":"function","function":{"name":"illustrate","arguments":"{\"prompt\":\"a red door\"}"}}]}}]}"#;
        let told = r#"{"choices":[{"message":{"content":"A red door."}}]}"#;
        let mut asked = 0;
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let (mut first, mut length) = (String::new(), 0);
            let _ = reader.read_line(&mut first);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap_or(0);
                }
            }
            let _ = reader.read_exact(&mut vec![0; length]);
            let body: &[u8] = if first.starts_with("POST") {
                asked += 1;
                if asked == 1 {
                    call.as_bytes()
                } else {
                    told.as_bytes()
                }
            } else {
                &[0xFF, 0xD8, 0xFF, 0xE0]
            };
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let mut stream = reader.into_inner();
            let _ = stream.write_all(&[head.as_bytes(), body].concat());
        }
    });
    address
}

#[test]
fn pictures_the_narrator_draws_are_shown() {
    let home = TempDir::new().unwrap();
    let url = drawing_server();
    let config = home.path().join("config.toml");
    let text = format!(
        "[text.t]\nprovider = \"openai_compat\"\nmodel = \"m\"\nbase_url = \"{url}\"\n\n[image]\nprovider = \"pollinations\"\nbase_url = \"{url}\"\n"
    );
    fs::write(&config, text).unwrap();
    let mut child = talecraft()
        .args(["play", "--plain", "lamp-and-key", "--config"])
        .arg(&config)
        .env("HOME", home.path())
        .env("XDG_DATA_HOME", home.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write as _;
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"I look around\n/quit\n").unwrap();
    drop(stdin);
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("A red door."), "{out}");
    assert!(
        out.contains("🖼 a red door\n") && out.contains(".jpg"),
        "{out}"
    );
}

#[test]
fn transcript_writes_the_story_into_the_data_folder() {
    let home = TempDir::new().unwrap();
    let out = play_lines(
        home.path(),
        "/transcript\n/take lamp\n/transcript html\n/transcript pdf\n/quit\n",
    );
    assert!(out.contains("Nothing has happened yet."), "{out}");
    assert!(out.contains("Usage: /transcript"), "{out}");
    // Piece by piece: Windows shows the path with its own separators.
    let file = [".local", "share", "talecraft", "transcripts"]
        .iter()
        .fold(home.path().to_owned(), |path, part| path.join(part))
        .join("lamp-and-key.html");
    assert!(out.contains(&file.display().to_string()), "{out}");
    let text = fs::read_to_string(file).unwrap();
    assert!(text.contains("<h1>The Lamp and the Key</h1>") && text.contains("Taken: brass lamp."));
}
