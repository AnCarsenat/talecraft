//! Scripts that live beside the commands (SPEC §6.3.1): every turn, in the side panels,
//! and in what the narrator knows. Together they make whole mechanics: hunger, poison,
//! clocks, health.

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::state::State;
use talecraft_script::{Scripts, rules};

const MAP: &str = "---\ndata:\n  start: mouth\n  rooms:\n    mouth: { name: Cave mouth, exits: { n: hall }, items: [lamp] }\n    hall: { name: The hall, exits: { s: mouth } }\n  items:\n    lamp: { name: brass lamp }\n---\n";

const HUNGER: &str = r#"
local tc = require("talecraft")
local function path(ctx) return "/players/" .. ctx.player .. "/hunger" end

tc.on("turn", function(ctx)
  local hunger = (ctx.get(path(ctx)) or 0) + 1
  ctx.set(path(ctx), hunger)
  if hunger == 2 then return "Your stomach growls." end
end)

tc.panel { title = "Body", lines = function(ctx)
  return { "Hunger " .. (ctx.get(path(ctx)) or 0) .. "/5" }
end }

tc.context(function(ctx)
  if (ctx.get(path(ctx)) or 0) >= 2 then return "The player is hungry." end
end)
"#;

fn game(source: &str) -> (Game, Vec<String>) {
    let doc = Doc::parse("map.md", MAP)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    let mut files = rules::files();
    files.push(("scripts/test.lua".to_owned(), source.to_owned()));
    let scripts = Scripts::load(files);
    let errors = scripts.errors().to_vec();
    let mut game = Game::with_mechanics(state, scripts.into_mechanics());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    (game, errors)
}

fn say(game: &mut Game, line: &str) -> String {
    match game.submit("ana", line) {
        Reply::Text(t) | Reply::Ask(t) => t,
        other => format!("{other:?}"),
    }
}

fn body(game: &Game) -> Vec<String> {
    game.panels("ana")
        .into_iter()
        .find(|p| p.title == "Body")
        .map(|p| p.lines)
        .unwrap_or_default()
}

#[test]
fn a_turn_hook_a_panel_and_context_make_a_hunger_mechanic() {
    let (mut g, errors) = game(HUNGER);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(body(&g), vec!["Hunger 0/5"]);

    let first = say(&mut g, "/take lamp");
    assert!(!first.contains("stomach"), "{first}");
    say(&mut g, "/look");
    say(&mut g, "/inventory");
    assert_eq!(body(&g), vec!["Hunger 1/5"], "looking takes no time");
    assert!(!g.situation("ana").contains("hungry"));

    let second = say(&mut g, "/go north");
    assert!(second.ends_with("Your stomach growls."), "{second}");
    assert!(g.situation("ana").contains("The player is hungry."));
    assert_eq!(body(&g), vec!["Hunger 2/5"], "asking changes nothing");

    say(&mut g, "/undo");
    assert_eq!(body(&g), vec!["Hunger 1/5"], "time undoes with its turn");
    assert!(say(&mut g, "/look").contains("Cave mouth"));
}

#[test]
fn waiting_lets_time_pass() {
    let (mut g, _) = game(HUNGER);
    assert_eq!(say(&mut g, "/wait"), "Time passes.");
    assert_eq!(say(&mut g, "/z"), "Time passes.\n\nYour stomach growls.");
    say(&mut g, "/undo");
    assert_eq!(body(&g), vec!["Hunger 1/5"]);
}

#[test]
fn a_story_turn_ends_with_the_hooks_once() {
    let (mut g, _) = game(HUNGER);
    say(&mut g, "/wait");
    // What the narrator does inside its turn takes no extra time.
    let (_, mut changes) = g.tool_command("ana", "/take lamp").unwrap();
    assert_eq!(body(&g), vec!["Hunger 1/5"]);
    let (events, more) = g.end_turn("ana");
    assert_eq!(events, vec!["Your stomach growls."]);
    changes.extend(more);
    g.record_turn("ana", "I grab the lamp", "You do.", changes);
    say(&mut g, "/undo");
    assert_eq!(body(&g), vec!["Hunger 1/5"]);
}

#[test]
fn panels_and_context_cannot_change_the_game() {
    let (g, _) = game(
        r#"
        tc.panel { title = "Body", lines = function(ctx) ctx.set("/world/flags/x", 1); return "one line" end }
        tc.context(function(ctx) ctx.set("/world/flags/y", 1); return "note" end)
        "#,
    );
    assert_eq!(body(&g), vec!["one line"]);
    assert!(g.situation("ana").contains("note"));
    assert_eq!(g.state().get("/world/flags/x"), None);
    assert_eq!(g.state().get("/world/flags/y"), None);
}

#[test]
fn a_crashing_hook_is_disabled_and_the_game_goes_on() {
    let (mut g, _) =
        game(r#"tc.on("turn", function(ctx) ctx.set("/world/flags/x", 1); error("oops") end)"#);
    let first = say(&mut g, "/take lamp");
    assert!(
        first.contains("Taken") && first.contains("scripts/test.lua") && first.contains("oops"),
        "{first}"
    );
    assert_eq!(
        g.state().get("/world/flags/x"),
        None,
        "its changes are rolled back"
    );
    assert_eq!(say(&mut g, "/wait"), "Time passes.");
}

#[test]
fn scripts_move_items_and_remove_values() {
    let (mut g, errors) = game(
        r#"
        tc.command { name = "thief", run = function(ctx) ctx.move_item("lamp", "hall"); return "Gone!" end }
        tc.command { name = "gift", run = function(ctx) ctx.move_item("lamp", "player"); return "Yours." end }
        tc.command { name = "burn", run = function(ctx) ctx.move_item("lamp"); return "Ash." end }
        tc.command { name = "mark", run = function(ctx) ctx.set("/world/flags/a", 1); ctx.set("/world/flags/a", nil); return "." end }
        tc.command { name = "empty", run = function(ctx) ctx.set("/players/ana/inventory", {}); return "." end }
        "#,
    );
    assert!(errors.is_empty(), "{errors:?}");
    say(&mut g, "/take lamp");
    say(&mut g, "/thief");
    assert_eq!(g.state().get("/players/ana/inventory"), Some(&json!([])));
    assert_eq!(
        g.state().get("/world/rooms/hall/items"),
        Some(&json!(["lamp"]))
    );
    say(&mut g, "/gift");
    assert_eq!(
        g.state().get("/players/ana/inventory"),
        Some(&json!(["lamp"]))
    );
    say(&mut g, "/empty");
    assert_eq!(
        g.state().get("/players/ana/inventory"),
        Some(&json!([])),
        "an empty Lua table stays a list where a list was"
    );
    say(&mut g, "/undo");
    say(&mut g, "/burn");
    assert_eq!(g.state().get("/players/ana/inventory"), Some(&json!([])));
    say(&mut g, "/mark");
    assert_eq!(g.state().get("/world/flags/a"), None);
}

#[test]
fn unknown_events_and_reserved_tools_are_load_errors() {
    let (_, errors) = game(r#"tc.on("explosion", function() end)"#);
    assert!(
        errors[0].contains("explosion") && errors[0].contains("turn"),
        "{errors:?}"
    );
    for name in [
        "skill_check",
        "edit_state",
        "offer_choices",
        "agent_run",
        "illustrate",
    ] {
        let (_, errors) = game(&format!(
            r#"tc.tool {{ name = "{name}", run = function() end }}"#
        ));
        assert!(
            errors.iter().any(|e| e.contains("own tools")),
            "{name}: {errors:?}"
        );
    }
}
