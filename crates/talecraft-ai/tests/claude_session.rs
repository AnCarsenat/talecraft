//! One Claude Code session per game (a fake `claude` here; no real calls). The fake
//! notes each start and each line it is sent, and answers from a list.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use talecraft_ai::agent::Narrator;
use talecraft_ai::by_hand;
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::provider::Provider;
use talecraft_core::doc::Doc;
use talecraft_core::game::Game;
use talecraft_core::input::Input;
use talecraft_core::state::State;
use talecraft_script::LuaHost;

struct Fake {
    dir: tempfile::TempDir,
}

impl Fake {
    /// Answers `replies` in order, over all its runs. `!die` ends the process instead.
    fn new(replies: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let at = |name: &str| dir.path().join(name);
        for (i, reply) in replies.iter().enumerate() {
            let event = json!({ "type": "result", "is_error": false, "result": reply,
                "usage": { "input_tokens": 2, "cache_read_input_tokens": 100, "output_tokens": 5 } });
            let text = if *reply == "!die" {
                (*reply).to_owned()
            } else {
                event.to_string()
            };
            std::fs::write(at(&format!("reply{}", i + 1)), text).unwrap_or_else(|e| panic!("{e}"));
        }
        let d = dir.path().display();
        let script = format!(
            r#"#!/bin/sh
prev=; for a in "$@"; do [ "$prev" = --system-prompt-file ] && cp "$a" "{d}/system"; prev=$a; done
case "$*" in *--input-format*) ;; *) cat >> "{d}/aside"
  echo '{{"type":"result","is_error":false,"result":"Notes."}}'; exit;; esac
echo "$*" >> "{d}/starts"
echo '{{"type":"system","subtype":"init"}}'
while read -r line; do
  printf '%s\n' "$line" >> "{d}/sent"
  n=$(wc -l < "{d}/sent" | tr -d ' ')
  if [ "$(cat "{d}/reply$n")" = '!die' ]; then echo "out of coffee" >&2; exit 1; fi
  cat "{d}/reply$n"; echo
done
"#
        );
        std::fs::write(at("claude"), script).unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(at("claude"), std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        Fake { dir }
    }

    fn lines(&self, name: &str) -> Vec<String> {
        let path: PathBuf = self.dir.path().join(name);
        let text = std::fs::read_to_string(path).unwrap_or_default();
        text.lines().map(str::to_owned).collect()
    }

    fn starts(&self) -> usize {
        self.lines("starts").len()
    }

    /// The prompts it was sent.
    fn sent(&self) -> Vec<String> {
        let read = |line: &String| {
            let json: Value = serde_json::from_str(line).unwrap_or_else(|e| panic!("{e}: {line}"));
            json["message"]["content"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        };
        self.lines("sent").iter().map(read).collect()
    }
}

fn provider(program: &Path) -> Provider {
    let mut spec = ProfileSpec::new(Kind::ClaudeCode, "default");
    spec.command = Some(program.display().to_string());
    let mut config = Config::default();
    config.text.insert("cc".into(), spec);
    Provider::from_config(&config, Some("cc"), |_| None).unwrap_or_else(|e| panic!("{e}"))
}

fn setup(fake: &Fake, scripts: &[(&str, &str)]) -> (Game, Narrator) {
    let map = "---\ndata:\n  start: cave\n  rooms:\n    cave: { name: Cave, items: [lamp] }\n  items:\n    lamp: { name: lamp }\n---\nThe cave hums.\n";
    let docs = vec![
        Doc::parse("map.md", map)
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let files = scripts
        .iter()
        .map(|(p, s)| ((*p).to_owned(), (*s).to_owned()))
        .chain(talecraft_script::rules::files());
    let mut game = Game::with_scripts(state, Box::new(LuaHost), files.collect());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let narrator = Narrator::new(provider(&fake.dir.path().join("claude")), "Cave", &docs);
    (game, narrator)
}

fn story(text: &str) -> Input {
    Input::InStory { text: text.into() }
}

#[tokio::test]
async fn each_turn_sends_only_what_is_new() {
    let fake = Fake::new(&[
        "<tool_call>{\"name\":\"run_command\",\"arguments\":{\"command\":\"/take lamp\"}}</tool_call>",
        "You have the lamp.",
        "You hum. The cave hums back.",
    ]);
    let (mut game, mut narrator) = setup(&fake, &[]);
    let turn = narrator
        .turn(&mut game, "ana", &story("I take the lamp"))
        .await
        .unwrap();
    assert_eq!(turn.narration, "You have the lamp.");
    assert_eq!(
        (turn.usage.input, turn.usage.output),
        (204, 10),
        "cached input counts"
    );
    let turn = narrator
        .turn(&mut game, "ana", &story("I hum"))
        .await
        .unwrap();
    assert_eq!(turn.narration, "You hum. The cave hums back.");

    assert_eq!(fake.starts(), 1, "one process for the game");
    let args = &fake.lines("starts")[0];
    assert!(
        args.contains("--input-format stream-json") && !args.contains("--resume"),
        "{args}"
    );
    assert!(
        std::fs::read_to_string(fake.dir.path().join("system"))
            .unwrap()
            .contains("The cave hums.")
    );
    let sent = fake.sent();
    assert!(sent[0].contains("I take the lamp"));
    assert_eq!(
        sent[1],
        "<tool_result name=\"run_command\">\nTaken: lamp.\n</tool_result>"
    );
    assert!(
        sent[2].contains("I hum") && !sent[2].contains("I take the lamp"),
        "{}",
        sent[2]
    );
    assert!(!sent[2].contains("conversation so far"), "{}", sent[2]);
}

#[tokio::test]
async fn what_is_undone_is_forgotten() {
    let fake = Fake::new(&["One.", "Two.", "Three.", "Four."]);
    let (mut game, mut narrator) = setup(&fake, &[]);
    for text in ["I wake", "I shout at the bats"] {
        narrator.turn(&mut game, "ana", &story(text)).await.unwrap();
    }
    game.submit("ana", "/undo");
    narrator
        .turn(&mut game, "ana", &story("I keep quiet"))
        .await
        .unwrap();
    assert_eq!(fake.starts(), 2, "the old session knows of the bats");
    let sent = fake.sent();
    assert!(
        sent[2].contains("I wake") && sent[2].contains("One."),
        "{}",
        sent[2]
    );
    assert!(
        !sent[2].contains("bats") && !sent[2].contains("Two."),
        "{}",
        sent[2]
    );
    narrator
        .turn(&mut game, "ana", &story("I listen"))
        .await
        .unwrap();
    assert_eq!(fake.starts(), 2, "and then it goes on");
}

#[tokio::test]
async fn it_remembers_past_the_history_limit() {
    let replies: Vec<String> = (0..20).map(|i| format!("Reply {i}.")).collect();
    let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
    let fake = Fake::new(&replies);
    let (mut game, mut narrator) = setup(&fake, &[]);
    for i in 0..20 {
        narrator
            .turn(&mut game, "ana", &story(&format!("step {i}")))
            .await
            .unwrap();
    }
    assert_eq!(fake.starts(), 1);
}

#[tokio::test]
async fn questions_directions_and_new_tools_stay_in_the_session() {
    let fake = Fake::new(&["One.", "It is a cave.", "As you wish.", "Two."]);
    let (mut game, mut narrator) = setup(&fake, &[]);
    narrator
        .turn(&mut game, "ana", &story("I wake"))
        .await
        .unwrap();
    let ask = Input::Ask {
        text: "where am I".into(),
    };
    narrator.turn(&mut game, "ana", &ask).await.unwrap();
    let direct = Input::Direct {
        agent: None,
        text: "more bats".into(),
    };
    narrator.turn(&mut game, "ana", &direct).await.unwrap();
    narrator
        .turn(&mut game, "ana", &story("I look up"))
        .await
        .unwrap();
    assert_eq!(fake.starts(), 1);
    let sent = fake.sent();
    assert!(
        sent[1].contains("Your tools now: get_state, doc_search, doc_read. No others."),
        "{}",
        sent[1]
    );
    assert!(
        sent[2].contains("## edit_state") && sent[2].contains("## mechanic"),
        "explained once"
    );
    assert!(
        sent[3].contains("Your tools now: run_command") && !sent[3].contains("## "),
        "{}",
        sent[3]
    );
}

#[tokio::test]
async fn what_happens_between_turns_is_told() {
    let hooks = "tc.on('turn', function() return 'Your stomach growls.' end)\ntc.tool { name = 'quake', run = function(ctx) ctx.set('/world/flags/q', 1); return 'The ground shakes.' end }";
    let fake = Fake::new(&["One.", "Two."]);
    let (mut game, mut narrator) = setup(&fake, &[("scripts/h.lua", hooks)]);
    narrator
        .turn(&mut game, "ana", &story("I wake"))
        .await
        .unwrap();
    by_hand::run(&mut game, Some(&mut narrator), "ana", "quake", "")
        .await
        .unwrap();
    narrator
        .turn(&mut game, "ana", &story("I run"))
        .await
        .unwrap();
    assert_eq!(fake.starts(), 1);
    let second = &fake.sent()[1];
    assert!(
        second.contains("Meanwhile, in the story") && second.contains("The ground shakes."),
        "{second}"
    );
    assert!(!second.contains("I wake"), "{second}");
}

#[tokio::test]
async fn events_after_a_reply_are_told_with_the_next_turn() {
    let hook = "tc.on('turn', function() return 'Your stomach growls.' end)";
    let fake = Fake::new(&["One.", "Two."]);
    let (mut game, mut narrator) = setup(&fake, &[("scripts/h.lua", hook)]);
    narrator
        .turn(&mut game, "ana", &story("I wake"))
        .await
        .unwrap();
    narrator
        .turn(&mut game, "ana", &story("I run"))
        .await
        .unwrap();
    let second = &fake.sent()[1];
    assert!(
        second.starts_with("(Then, as that turn ended: Your stomach growls.)"),
        "{second}"
    );
}

#[tokio::test]
async fn a_session_that_dies_is_replaced_and_a_second_failure_is_reported() {
    let fake = Fake::new(&["One.", "!die", "Two.", "!die", "!die", "Three."]);
    let (mut game, mut narrator) = setup(&fake, &[]);
    narrator
        .turn(&mut game, "ana", &story("I wake"))
        .await
        .unwrap();
    let turn = narrator
        .turn(&mut game, "ana", &story("I sing"))
        .await
        .unwrap();
    assert_eq!(turn.narration, "Two.");
    assert_eq!(fake.starts(), 2);
    let sent = fake.sent();
    assert!(
        sent[2].contains("I wake") && sent[2].contains("I sing"),
        "from the transcript"
    );

    let error = narrator
        .turn(&mut game, "ana", &story("I stop"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("out of coffee"), "{error}");
    assert_eq!(
        narrator
            .turn(&mut game, "ana", &story("I go on"))
            .await
            .unwrap()
            .narration,
        "Three."
    );
    assert!(
        !fake.sent()[5].contains("I stop"),
        "the failed turn never happened"
    );
}

#[tokio::test]
async fn a_changed_scenario_or_a_loaded_game_starts_over() {
    let fake = Fake::new(&["One.", "Two.", "Three."]);
    let (mut game, mut narrator) = setup(&fake, &[]);
    narrator
        .turn(&mut game, "ana", &story("I wake"))
        .await
        .unwrap();
    let docs = vec![
        Doc::parse("map.md", "# Now a tower\n")
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
    ];
    narrator.reload("Tower", &docs);
    narrator
        .turn(&mut game, "ana", &story("I climb"))
        .await
        .unwrap();
    assert_eq!(fake.starts(), 2);
    narrator.restore_history(&game, "ana");
    narrator
        .turn(&mut game, "ana", &story("I rest"))
        .await
        .unwrap();
    assert_eq!(fake.starts(), 3);
    assert!(fake.sent()[2].contains("I climb"));
}

#[tokio::test]
async fn the_reply_can_be_followed_while_it_is_written() {
    let fake = Fake::new(&["[do] You hum."]);
    let part = |text: &str| {
        let delta = json!({ "type": "text_delta", "text": text });
        json!({ "type": "stream_event", "event":
            { "type": "content_block_delta", "index": 0, "delta": delta } })
    };
    let reply = fake.dir.path().join("reply1");
    let result = std::fs::read_to_string(&reply).unwrap();
    let parts = format!("{}\n{}\n{result}", part("[do] You "), part("hum."));
    std::fs::write(&reply, parts).unwrap();

    let (mut game, mut narrator) = setup(&fake, &[]);
    let live = narrator.live();
    let turn = narrator.turn(&mut game, "ana", &story("I hum")).await;
    assert_eq!(turn.unwrap().narration, "You hum.");
    assert_eq!(live.text(), "You hum.");
    assert!(fake.lines("starts")[0].contains("--include-partial-messages"));
}

#[tokio::test]
async fn taking_notes_of_older_turns_leaves_the_session_running() {
    let replies: Vec<String> = (0..30).map(|i| format!("Reply {i}.")).collect();
    let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
    let fake = Fake::new(&replies);
    let (mut game, mut narrator) = setup(&fake, &[]);
    for i in 0..26 {
        let line = story(&format!("step {i}"));
        narrator.turn(&mut game, "ana", &line).await.unwrap();
    }
    assert_eq!(game.log().summary().unwrap().1, "Notes.");
    let read = fake.lines("aside").join("\n");
    assert!(
        read.contains("step 11") && !read.contains("step 12"),
        "{read}"
    );
    assert_eq!(fake.starts(), 1, "the notes are made beside the session");
    let sent = fake.sent();
    let last = &sent[sent.len() - 1];
    assert!(last.contains("step 25"), "{last}");
    assert!(
        !last.contains("step 24") && !last.contains("Notes."),
        "it has seen the rest: {last}"
    );
}
