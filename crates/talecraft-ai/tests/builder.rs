//! Improvise: the narrator builds a scenario from a premise (mock provider).

use serde_json::json;
use talecraft_ai::builder::build_scenario;
use talecraft_ai::chat::ChatResponse;
use talecraft_ai::mock::MockProvider;
use talecraft_ai::provider::Provider;
use talecraft_core::scenario::Scenario;
use talecraft_core::state::State;

fn lua() -> Box<dyn talecraft_core::live::ScriptHost> {
    Box::new(talecraft_script::LuaHost)
}

fn world(exit_to: &str) -> serde_json::Value {
    json!({
        "title": "The Drowned Lighthouse",
        "summary": "A keeper's last log, a broken lamp, and a tide that won't go out.",
        "story": "Tone: salt, rust and dread. 1920s Maine.\n\nThe keeper vanished a week ago.",
        "start": "shore",
        "rooms": {
            "shore": { "name": "Rocky shore", "desc": "Waves slap the rocks.", "exits": { "north": exit_to }, "ways": { "north": "up the path to the lighthouse" }, "items": ["log"] },
            "tower": { "name": "Lighthouse base", "desc": "A spiral stair climbs into the dark.", "exits": { "south": "shore" }, "ways": { "south": "down to the shore" } }
        },
        "items": { "log": { "name": "keeper's log", "desc": "Water-stained. The last entry is unfinished." } },
        "rules": ["rooms", "inventory"]
    })
}

#[tokio::test]
async fn the_narrator_builds_a_checked_scenario_and_fixes_mistakes() {
    let mock = MockProvider::new(vec![
        ChatResponse::tool_call("c1", "create_scenario", world("attic")),
        ChatResponse::tool_call("c2", "create_scenario", world("tower")),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let built = build_scenario(
        &Provider::Mock(mock.clone()),
        "a haunted lighthouse, 1920s",
        dir.path(),
        lua,
    )
    .await
    .unwrap();
    assert_eq!(built.title, "The Drowned Lighthouse");
    assert_eq!(built.path, dir.path().join("the-drowned-lighthouse"));

    let requests = mock.requests();
    assert!(
        requests[0]
            .messages
            .iter()
            .any(|m| m.content.contains("haunted lighthouse"))
    );
    let feedback = &requests[1].messages.last().unwrap().content;
    assert!(
        feedback.contains("attic"),
        "the bad exit is reported back: {feedback}"
    );

    let scenario = Scenario::discover(&built.path).unwrap();
    assert!(scenario.errors.is_empty(), "{:?}", scenario.errors);
    assert_eq!(scenario.title(), "The Drowned Lighthouse");
    let state = State::seed(&scenario.docs).unwrap();
    assert_eq!(state.get("/world/start").unwrap(), "shore");
    assert_eq!(state.get("/world/items/log/name").unwrap(), "keeper's log");
    assert!(
        std::fs::read_to_string(built.path.join("story.md"))
            .unwrap()
            .contains("salt, rust and dread")
    );
}

#[tokio::test]
async fn a_name_that_exists_gets_a_number_and_giving_up_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("the-drowned-lighthouse")).unwrap();
    let mock = MockProvider::new(vec![ChatResponse::tool_call(
        "c1",
        "create_scenario",
        world("tower"),
    )]);
    let built = build_scenario(&Provider::Mock(mock), "", dir.path(), lua)
        .await
        .unwrap();
    assert_eq!(built.path, dir.path().join("the-drowned-lighthouse-2"));

    let lazy = MockProvider::new(vec![ChatResponse::text("Once upon a time...")]);
    let err = build_scenario(&Provider::Mock(lazy), "anything", dir.path(), lua)
        .await
        .unwrap_err();
    assert!(err.contains("didn't build"), "{err}");
}

#[tokio::test]
async fn exits_need_words_and_descriptions_must_match_them() {
    let mut sloppy = world("tower");
    sloppy["rooms"]["shore"]["desc"] = json!("Waves slap the rocks. To the east, a sea cave.");
    sloppy["rooms"]["tower"]["ways"] = json!({});
    let mock = MockProvider::new(vec![
        ChatResponse::tool_call("c1", "create_scenario", sloppy),
        ChatResponse::tool_call("c2", "create_scenario", world("tower")),
    ]);
    let dir = tempfile::tempdir().unwrap();
    build_scenario(&Provider::Mock(mock.clone()), "lighthouse", dir.path(), lua)
        .await
        .unwrap();
    let feedback = mock.requests()[1].messages.last().unwrap().content.clone();
    assert!(feedback.contains("mentions `east`"), "{feedback}");
    assert!(
        feedback.contains("`tower` exit `south` has no `ways` text"),
        "{feedback}"
    );
}

#[tokio::test]
async fn mechanics_are_tried_before_the_scenario_is_written() {
    let mut none = world("tower");
    none["rules"] = json!([]);
    let mut bad = world("tower");
    bad["mechanics"] = json!({ "guard": "tc.on('turn', function(ctx) ctx.nope() end)" });
    let mut good = world("tower");
    good["story"] = json!("# The Drowned Lighthouse\n\nTone: salt.");
    good["mechanics"] = json!({
        "guard": "tc.mixin('command:go', { before = function(ctx) if not ctx.get('/world/flags/ok') then return false, 'The keeper shakes his head.' end end })\ntc.tool { name = 'convince_keeper', run = function(ctx) ctx.set('/world/flags/ok', true) end }",
        "unused": ""
    });
    let mock = MockProvider::new(vec![
        ChatResponse::tool_call("c0", "create_scenario", none),
        ChatResponse::tool_call("c1", "create_scenario", bad),
        ChatResponse::tool_call("c2", "create_scenario", good),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let built = build_scenario(&Provider::Mock(mock.clone()), "lighthouse", dir.path(), lua)
        .await
        .unwrap();
    let requests = mock.requests();
    assert!(
        requests[0].messages[0].content.contains("tc.mixin"),
        "the reference is there"
    );
    let feedback = &requests[1].messages.last().unwrap().content;
    assert!(
        feedback.contains("nothing defines /look") && feedback.contains("add `rooms`"),
        "the model decides the rules; none are assumed: {feedback}"
    );
    let feedback = &requests[2].messages.last().unwrap().content;
    assert!(
        feedback.contains("mechanic `guard`") && feedback.contains("nope"),
        "{feedback}"
    );

    let scenario = Scenario::discover(&built.path).unwrap();
    assert_eq!(
        scenario.scripts,
        vec![
            "scripts/guard.lua",
            "scripts/inventory.lua",
            "scripts/rooms.lua"
        ]
    );
    let story = std::fs::read_to_string(built.path.join("story.md")).unwrap();
    assert_eq!(
        story.matches("# The Drowned Lighthouse").count(),
        1,
        "{story}"
    );
}
