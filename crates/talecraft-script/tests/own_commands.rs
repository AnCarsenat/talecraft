//! Commands belong to the scenario (SPEC §8.1): it has the built-in ones its world uses,
//! the ones it asks for, and its own, under any name.

use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::state::State;
use talecraft_script::LuaHost;

fn game(data: &str, script: &str) -> Game {
    let doc = Doc::parse("map.md", &format!("---\n{data}\n---\n"))
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    let files = match script {
        "" => Vec::new(),
        source => vec![("scripts/own.lua".to_owned(), source.to_owned())],
    };
    let mut game = Game::with_scripts(state, Box::new(LuaHost), files);
    assert!(
        game.script_errors().is_empty(),
        "{:?}",
        game.script_errors()
    );
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

fn say(game: &mut Game, line: &str) -> String {
    match game.submit("ana", line) {
        Reply::Text(t) | Reply::Ask(t) => t,
        other => format!("{other:?}"),
    }
}

/// The world commands on offer, as completion shows them.
fn offered(game: &Game) -> Vec<String> {
    let world = [
        "look",
        "exits",
        "go",
        "travel",
        "wait",
        "inventory",
        "take",
        "drop",
        "examine",
        "light",
        "extinguish",
        "dance",
    ];
    let complete = |name: &str| {
        let typed = format!("/{name}");
        let found = game.complete("ana", &typed);
        found.iter().any(|c| c.text.trim_end() == typed)
    };
    world
        .iter()
        .filter(|name| complete(name))
        .map(|n| (*n).to_owned())
        .collect()
}

const ROOMS: &str =
    "data:\n  start: a\n  rooms: { a: { name: Attic, exits: { n: b } }, b: { name: Balcony } }";

#[test]
fn a_scenario_has_the_commands_its_world_uses() {
    let mut story = game("kind: lore", "");
    assert!(offered(&story).is_empty(), "{:?}", offered(&story));
    assert!(say(&mut story, "/take lamp").contains("no /take command"));
    assert!(say(&mut story, "/n").contains("no /n command"));
    let help = say(&mut story, "/help");
    assert!(!help.contains("/take") && !help.contains("/n /s"), "{help}");
    assert!(say(&mut story, "/actions").contains("no commands"));

    let rooms = ["look", "exits", "go", "travel"];
    assert_eq!(offered(&game(ROOMS, "")), rooms);
    let items = format!("{ROOMS}\n  items: {{ cup: {{ name: cup }} }}");
    let hands = ["inventory", "take", "drop", "examine"];
    assert_eq!(offered(&game(&items, "")), [&rooms[..], &hands].concat());
    let lamp = format!("{ROOMS}\n  items: {{ lamp: {{ light: true }} }}");
    let light = ["light", "extinguish"];
    assert_eq!(
        offered(&game(&lamp, "")),
        [&rooms[..], &hands, &light].concat()
    );
    let clock = "tc.on('turn', function() end)";
    assert_eq!(
        offered(&game(ROOMS, clock)),
        ["look", "exits", "go", "travel", "wait"]
    );
}

#[test]
fn the_scenario_can_say_which_commands_it_has() {
    let data = format!(
        "{ROOMS}\n  items: {{ cup: {{ name: cup }} }}\n  commands: {{ travel: false, drop: false, light: true, dance: false }}"
    );
    let mut g = game(
        &data,
        "tc.command { name = 'dance', run = function() return 'Whee.' end }",
    );
    assert_eq!(
        offered(&g),
        [
            "look",
            "exits",
            "go",
            "inventory",
            "take",
            "examine",
            "light"
        ]
    );
    assert!(
        say(&mut g, "/dance").contains("no /dance command"),
        "its own too"
    );
    assert!(say(&mut g, "/drop cup").contains("no /drop command"));
    assert!(
        g.tool_command("ana", "/drop cup").is_err(),
        "for the narrator as well"
    );
    assert!(!g.world_help().contains("/drop") && g.world_help().contains("/light"));
}

#[test]
fn commands_appear_when_the_world_grows() {
    let mut g = game(ROOMS, "");
    assert!(!offered(&g).contains(&"take".to_owned()));
    let cup = serde_json::json!({ "name": "cup" });
    g.tool_edit("set", "/world/items/cup", Some(cup)).unwrap();
    assert!(offered(&g).contains(&"take".to_owned()));
}

#[test]
fn a_scenarios_own_command_replaces_the_built_in_one() {
    let script = r#"
      tc.command { name = "take", syntax = "take <card>", help = "Draw a card.", run = function(ctx, args) return "You draw the " .. args .. "." end }
      tc.command { name = "pick", syntax = "pick <lock>", help = "Pick a lock.", run = function() return "Click." end }
      tc.mixin("command:take", { after = function(ctx, args, text) return text .. " It's marked." end })
    "#;
    let data = format!("{ROOMS}\n  items: {{ cup: {{ name: cup }} }}");
    let mut g = game(&data, script);
    assert_eq!(say(&mut g, "/take ace"), "You draw the ace. It's marked.");
    assert_eq!(
        say(&mut g, "/pick door"),
        "Click.",
        "an alias of the built-in take"
    );
    let help = say(&mut g, "/help");
    assert_eq!(help.matches("/take").count(), 1, "{help}");
    assert!(help.contains("Draw a card."));
}

#[test]
fn even_go_can_be_the_scenarios_own() {
    let mut g = game(
        ROOMS,
        "tc.command { name = 'go', run = function(ctx, args) return 'You fly ' .. args .. '.' end }",
    );
    assert_eq!(say(&mut g, "/go north"), "You fly north.");
    assert_eq!(say(&mut g, "/n"), "You fly north.");
}

#[test]
fn the_games_own_commands_cannot_be_taken() {
    let host = LuaHost;
    use talecraft_core::live::ScriptHost as _;
    for name in ["undo", "save", "help", "actions", "g"] {
        let source = format!("tc.command {{ name = '{name}', run = function() end }}");
        let (_, errors) = host.load(vec![("a.lua".to_owned(), source)]);
        assert!(
            errors[0].contains("belongs to the game"),
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn actions_show_what_is_in_your_hands_without_any_rooms() {
    let mut g = game("kind: lore", "");
    let lamp = serde_json::json!({ "name": "brass lamp", "light": true });
    g.tool_edit("set", "/world/items/lamp", Some(lamp)).unwrap();
    let path = "/players/ana/inventory";
    g.tool_edit("append", path, Some("lamp".into())).unwrap();
    let text = say(&mut g, "/actions");
    assert!(
        text.contains("Here and now:\n  /light brass lamp\n"),
        "{text}"
    );
    assert!(text.contains("/drop brass lamp"), "{text}");
}
