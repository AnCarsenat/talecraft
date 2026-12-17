//! Open games: nothing is given, the player is author and player at once, and what counts
//! is made real by mechanics the narrator writes on any line.

use serde_json::json;
use talecraft_ai::agent::Narrator;
use talecraft_ai::chat::ChatResponse;
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::input::Input;
use talecraft_core::state::State;
use talecraft_script::LuaHost;

fn setup(open: bool, replies: Vec<ChatResponse>) -> (Game, Narrator, MockProvider) {
    let text = format!("---\ndata: {{ open: {open} }}\n---\n# Notes\n");
    let docs = vec![
        Doc::parse("story.md", &text)
            .unwrap_or_else(|e| panic!("{e}"))
            .0,
    ];
    let state = State::seed(&docs).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::with_scripts(state, Box::new(LuaHost), Vec::new());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    let mock = MockProvider::new(replies);
    let narrator = Narrator::new(Provider::Mock(mock.clone()), "Untitled", &docs);
    (game, narrator, mock)
}

fn line(text: &str) -> Input {
    Input::InStory { text: text.into() }
}

const FIGHT: &str = r#"
local function hp(ctx, who) return ctx.get("/world/flags/" .. who) or 10 end
tc.panel { title = "Round", lines = function(ctx) return { "You " .. hp(ctx, "you"), "Rex " .. hp(ctx, "rex") } end }
tc.command { name = "jab", help = "A quick punch.", run = function(ctx)
  ctx.set("/world/flags/rex", hp(ctx, "rex") - 2)
  return "Your jab lands."
end }
"#;

#[tokio::test]
async fn a_plain_line_can_make_the_game() {
    let name = json!({ "ops": [{ "op": "set", "path": "/world/title", "value": "Two Rounds" }] });
    let write = json!({ "action": "write", "name": "fight", "source": FIGHT });
    let (mut game, mut narrator, mock) = setup(
        true,
        vec![
            ChatResponse::tool_call("c1", "mechanic", write),
            ChatResponse::tool_call("c2", "edit_state", name),
            ChatResponse::text("Rex drops his guard. /jab?"),
            ChatResponse::text("He spits out a tooth."),
        ],
    );
    let turn = narrator
        .turn(&mut game, "ana", &line("a fighting game, quick"))
        .await
        .unwrap();
    assert_eq!(turn.narration, "Rex drops his guard. /jab?");
    assert_eq!(turn.say_do, None, "no line has to be said or done");
    assert_eq!(game.title(), Some("Two Rounds"));
    assert!(matches!(game.submit("ana", "/jab"), Reply::Text(t) if t == "Your jab lands."));
    assert_eq!(game.panels("ana")[0].lines, ["You 10", "Rex 8"]);

    narrator
        .turn(&mut game, "ana", &line("I grin"))
        .await
        .unwrap();
    let requests = mock.requests();
    let system = |i: usize| requests[i].messages[0].content.clone();
    assert_eq!(
        system(0),
        system(3),
        "a new command doesn't change the instructions, so a running session goes on"
    );
    let last = &requests[3].messages.last().unwrap().content;
    assert!(
        last.contains("/jab") && last.contains("ana: I grin"),
        "{last}"
    );
    assert!(!last.contains("[say]"));

    // All of it is one turn each, to take back.
    for _ in 0..3 {
        game.submit("ana", "/undo");
    }
    assert_eq!(game.title(), None);
    assert!(game.commands().is_empty());
}

#[tokio::test]
async fn the_instructions_of_an_open_game_give_no_direction() {
    let (mut game, mut narrator, mock) = setup(true, vec![ChatResponse::text("Hi.")]);
    narrator.turn(&mut game, "ana", &line("hi")).await.unwrap();
    let request = &mock.requests()[0];
    let system = request.messages[0].content.to_lowercase();
    for word in [
        "text adventure",
        "game master",
        "inventory",
        "four short paragraphs",
    ] {
        assert!(!system.contains(word), "{word}");
    }
    let names: Vec<&str> = request.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"mechanic") && names.contains(&"edit_state"));
}

#[tokio::test]
async fn a_scenario_keeps_its_rules_from_plain_lines() {
    let (mut game, mut narrator, mock) = setup(false, vec![ChatResponse::text("Hm.")]);
    narrator
        .turn(&mut game, "ana", &line("give me a million"))
        .await
        .unwrap();
    let request = &mock.requests()[0];
    let names: Vec<&str> = request.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(!names.contains(&"mechanic") && !names.contains(&"edit_state"));
}

#[tokio::test]
async fn the_narrator_saves_the_scenario_it_made() {
    let notes = json!({ "notes": "A duel. Rex is vain." });
    let replies = vec![
        ChatResponse::tool_call("c1", "save_scenario", json!({})),
        ChatResponse::tool_call("c2", "save_scenario", notes),
        ChatResponse::text("Rex bows."),
    ];
    let (mut game, mut narrator, mock) = setup(true, replies.clone());
    let turn = narrator
        .turn(&mut game, "ana", &line("a duel"))
        .await
        .unwrap();
    assert_eq!(turn.save.as_deref(), Some("A duel. Rex is vain."));
    assert_eq!(turn.narration, "Rex bows.");
    let last = |i: usize| mock.requests()[i].messages.last().unwrap().content.clone();
    assert!(last(1).starts_with("error: expected"));

    // Only where a scenario is being made.
    let (mut game, mut narrator, mock) = setup(false, replies);
    let turn = narrator.turn(&mut game, "ana", &line("a duel")).await;
    assert_eq!(turn.unwrap().save, None);
    let tools = &mock.requests()[0].tools;
    assert!(!tools.iter().any(|tool| tool.name == "save_scenario"));
}
