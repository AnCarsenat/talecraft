//! Scripts with a screen of their own (SPEC §6.6): drawing, keys, time, and what the log
//! makes of it.

use serde_json::json;
use talecraft_core::game::{Game, Reply};
use talecraft_core::state::State;
use talecraft_script::LuaHost;

fn game(source: &str) -> Game {
    let files = vec![("scripts/own.lua".to_owned(), source.to_owned())];
    let mut game = Game::with_scripts(State::new(), Box::new(LuaHost), files);
    let errors = game.script_errors();
    assert!(errors.is_empty(), "{errors:?}");
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

const DUEL: &str = r#"
local function n(ctx, what, start) return ctx.get("/world/flags/" .. what) or start end
tc.screen {
  draw = function(ctx)
    ctx.set("/world/flags/drawn", true) -- drawing changes nothing
    if n(ctx, "rex", 3) <= 0 then return end
    return { "You {green}@{/}   {red}R{/} Rex", "Rex " .. n(ctx, "rex", 3) .. "  time " .. n(ctx, "time", 0) }
  end,
  keys = { { "Left", "Back" }, { "a", "Strike" } },
  key = function(ctx, key)
    if key == "left" then return ctx.fail("A wall.") end
    ctx.set("/world/flags/rex", n(ctx, "rex", 3) - 1)
    if n(ctx, "rex", 3) == 0 then return "Rex falls." end
  end,
  every = 0.5,
  tick = function(ctx) ctx.set("/world/flags/time", n(ctx, "time", 0) + 1) end,
}
"#;

#[test]
fn a_script_draws_and_takes_keys() {
    let mut g = game(DUEL);
    let canvas = g.canvas("ana").unwrap();
    assert_eq!(canvas.plain(), "You @   R Rex\nRex 3  time 0");
    assert_eq!(canvas.keys_line(), "[left] Back  [a] Strike");
    assert_eq!(canvas.every, Some(0.5));
    assert_eq!(canvas.lines[0][1].colour, "green");

    assert_eq!(g.press("ana", "left").as_deref(), Some("A wall."));
    assert_eq!(g.press("ana", "x"), None, "not one of its keys");
    assert!(g.log().is_empty());
    assert_eq!(g.press("ana", "a"), None);
    assert!(g.canvas("ana").unwrap().plain().contains("Rex 2"));
    assert_eq!(g.state().get("/world/flags/drawn"), None);
    g.press("ana", "a");
    assert_eq!(g.press("ana", "a").as_deref(), Some("Rex falls."));
    assert!(g.canvas("ana").is_none(), "it draws nothing any more");
    assert_eq!(g.press("ana", "a"), None);
}

#[test]
fn a_stretch_of_playing_is_one_small_turn() {
    let mut g = game(DUEL);
    g.record_turn("ana", "I bow", "Rex bows.", Vec::new());
    for _ in 0..200 {
        g.tick("ana");
    }
    g.press("ana", "a");
    assert_eq!(g.log().len(), 2);
    let turn = g.log().head().unwrap();
    // The flags themselves, the time, and Rex: not two hundred writes.
    assert_eq!(turn.changes.len(), 3, "{:?}", turn.changes);
    assert_eq!(g.state().get("/world/flags/time"), Some(&json!(200)));

    // Anything else in between starts a new stretch.
    g.record_turn("ana", "I taunt him", "He growls.", Vec::new());
    g.tick("ana");
    assert_eq!(g.log().len(), 4);

    let undo = |g: &mut Game| match g.submit("ana", "/undo") {
        Reply::Text(text) => text,
        other => panic!("{other:?}"),
    };
    undo(&mut g);
    undo(&mut g);
    assert_eq!(g.state().get("/world/flags/time"), Some(&json!(200)));
    undo(&mut g);
    assert_eq!(
        g.state().get("/world/flags/time"),
        None,
        "all of it at once"
    );
    assert_eq!(g.state().get("/world/flags/rex"), None);
}

#[test]
fn keys_can_be_played_where_only_lines_are_typed() {
    let mut g = game(DUEL);
    let mut say = |line: &str| match g.submit("ana", line) {
        Reply::Text(text) => text,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        say("!keys a"),
        "You @   R Rex\nRex 2  time 0\n[left] Back  [a] Strike"
    );
    assert!(say("!tick 3").contains("time 3"));
    assert!(say("/retry").contains("a command, not a story turn"));
    assert!(say("!keys a a").starts_with("Rex falls."));
    assert_eq!(say("!keys a"), "No script shows a screen now.");
}

#[test]
fn a_broken_screen_is_switched_off() {
    let g = game("tc.screen { draw = function(ctx) return ctx.nope() end }");
    assert!(g.canvas("ana").is_none());
    assert!(g.list_mechanics()[0].problem.is_some());
    let g = game("tc.screen { draw = function() return 'x' end, keys = { 'left' } }");
    assert!(g.canvas("ana").is_none());
    assert!(
        g.list_mechanics()[0]
            .problem
            .as_ref()
            .is_some_and(|p| p.contains("`keys` is a list"))
    );
    // Keys may depend on the moment, and may come as a map.
    let g = game(
        "tc.screen { draw = function() return 'x' end, keys = function() return { 'a Strike hard' } end }",
    );
    assert_eq!(g.canvas("ana").unwrap().keys_line(), "[a] Strike hard");
    let g = game("tc.screen { draw = function() return 'x' end, keys = { up = 'Jump' } }");
    assert_eq!(g.canvas("ana").unwrap().keys_line(), "[up] Jump");
}
