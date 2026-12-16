//! Commands belong to the scenario (SPEC §8.1): its scripts define every one, and the game
//! has none of its own.

use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::live::ScriptHost as _;
use talecraft_core::state::State;
use talecraft_script::{LuaHost, Scripts, rules};

const WORLD: &str = "data:\n  start: attic\n  rooms:\n    attic: { name: Attic, exits: { n: roof, hatch: cellar }, items: [lamp, chest] }\n    roof: { name: Roof, exits: { s: attic } }\n    cellar: { name: Cellar, exits: { up: attic }, dark: true }\n  items:\n    lamp: { name: brass lamp, light: true }\n    chest: { name: oak chest, portable: false }";

fn game(files: Vec<(String, String)>) -> Game {
    let doc = Doc::parse("map.md", &format!("---\n{WORLD}\n---\n"))
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    let mut game = Game::with_scripts(state, Box::new(LuaHost), files);
    let errors = game.script_errors();
    assert!(errors.is_empty(), "{errors:?}");
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

fn own(source: &str) -> Vec<(String, String)> {
    vec![("scripts/own.lua".to_owned(), source.to_owned())]
}

fn say(game: &mut Game, line: &str) -> String {
    match game.submit("ana", line) {
        Reply::Text(t) | Reply::Ask(t) => t,
        other => format!("{other:?}"),
    }
}

#[test]
fn a_world_full_of_things_has_no_commands_until_a_script_defines_them() {
    let mut g = game(Vec::new());
    for line in [
        "/look",
        "/take lamp",
        "/go north",
        "/n",
        "/light lamp",
        "/wait",
    ] {
        let reply = say(&mut g, line);
        assert!(reply.starts_with("There is no /"), "{line}: {reply}");
    }
    assert!(g.commands().is_empty() && g.panels("ana").is_empty());
    assert!(say(&mut g, "/actions").starts_with("This scenario has no commands."));
    assert!(g.world_help().contains("without commands"));
    assert!(
        g.tool_command("ana", "/take lamp").is_err(),
        "nor for the narrator"
    );
    assert!(
        g.situation("ana").starts_with("Attic\n"),
        "the narrator still knows where the player is"
    );
}

#[test]
fn each_standard_rule_brings_the_commands_it_says() {
    for rule in &rules::ALL {
        let mut named: Vec<&str> = rule.commands.to_vec();
        named.sort_unstable();
        let mut found = game(vec![rule.file()]).commands();
        found.sort_unstable();
        assert_eq!(found, named, "{}", rule.name);
    }
}

#[test]
fn a_script_decides_how_take_works() {
    let source = r#"
      tc.command { name = "take", syntax = "take <card>", help = "Draw a card.", run = function(ctx, args) return "You draw the " .. args .. "." end }
      tc.mixin("command:take", { after = function(ctx, args, text) return text .. " It's marked." end })
    "#;
    let mut g = game(own(source));
    assert_eq!(say(&mut g, "/take ace"), "You draw the ace. It's marked.");
    let help = say(&mut g, "/help");
    assert!(
        help.contains("Draw a card.") && !help.contains("/drop"),
        "{help}"
    );
}

#[test]
fn a_command_says_what_it_takes() {
    let source = r#"
      tc.command { name = "climb", syntax = "climb <where>", takes = "exit", shortcuts = { u = "hatch" },
        run = function(ctx, args)
          local exit, why = ctx.find_exit(args)
          if not exit then return why end
          return exit.name .. " to " .. exit.to .. " (" .. exit.place .. "), " .. exit.way .. ", " .. tostring(exit.compass)
        end }
      tc.command { name = "sing", syntax = "sing <song>", takes = function() return { "a shanty", "a hymn" } end,
        run = function(ctx, args) return "You sing " .. args .. "." end }
      tc.command { name = "rub", takes = "item", run = function(ctx, args)
        local id, why = ctx.find_item(args, "here")
        if not id then return why end
        ctx.set("/world/items/" .. id .. "/shiny", true)
        return "Shiny " .. ctx.name(id) .. "."
      end }
      tc.mixin("command:climb", { before = function(ctx, args) if args == "north" then return false, "Too steep." end end })
    "#;
    let mut g = game(own(source));
    for north in ["north", "n", "to the roof"] {
        assert_eq!(say(&mut g, &format!("/climb {north}")), "Too steep.");
    }
    let hatch = "hatch to cellar (Cellar), to the hatch, false";
    assert_eq!(say(&mut g, "/climb cellar"), hatch);
    assert_eq!(say(&mut g, "/u"), hatch, "a shortcut brings its argument");
    assert!(say(&mut g, "/u again").contains("no /u command"));

    let songs: Vec<String> = g
        .complete("ana", "/sing ")
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(songs, ["/sing a hymn", "/sing a shanty"]);
    let actions = say(&mut g, "/actions");
    assert!(actions.contains("\n  /sing a hymn, a shanty"), "{actions}");
    assert!(
        actions.contains("\n  /climb north (Roof), hatch (Cellar)"),
        "{actions}"
    );

    assert_eq!(say(&mut g, "/rub lamp"), "Shiny brass lamp.");
    assert_eq!(
        say(&mut g, "/rub it"),
        "Shiny brass lamp.",
        "found items are `it`"
    );
    assert_eq!(say(&mut g, "/rub moon"), "You see no moon here.");
}

#[test]
fn an_unclear_item_is_asked_about_in_any_command() {
    let source = r#"tc.command { name = "kick", run = function(ctx, args)
      local id, why = ctx.find_item(args)
      if not id then return why end
      return "You kick the " .. ctx.name(id) .. "."
    end }"#;
    let mut g = game(own(source));
    let box_ = serde_json::json!({ "name": "oak box" });
    g.tool_edit("set", "/world/items/box", Some(box_)).unwrap();
    g.tool_edit("append", "/world/rooms/attic/items", Some("box".into()))
        .unwrap();
    assert_eq!(
        say(&mut g, "/kick oak"),
        "Which do you mean, the oak box or the oak chest?"
    );
    assert_eq!(say(&mut g, "box"), "You kick the oak box.");
}

#[test]
fn commands_run_others_but_not_in_circles() {
    let source = r#"
      tc.command { name = "grab", run = function(ctx, args)
        local ok, reply = ctx.run("/take " .. args)
        if not ok then return ctx.fail("No luck: " .. reply) end
        return "Grabbed. " .. reply
      end }
      tc.command { name = "loop", run = function(ctx) local _, reply = ctx.run("loop"); return reply end }
      tc.command { name = "outer", run = function(ctx) ctx.run("take lamp"); return ctx.fail("Changed my mind.") end }
    "#;
    let mut files = vec![rules::ALL[1].file()];
    files.extend(own(source));
    let mut g = game(files);
    assert_eq!(
        say(&mut g, "/grab chest"),
        "No luck: The oak chest won't budge."
    );
    let carried = |g: &Game| g.state().get("/players/ana/inventory").cloned();
    say(&mut g, "/outer");
    assert_eq!(carried(&g), Some(serde_json::json!([])), "undone as one");
    assert_eq!(say(&mut g, "/grab lamp"), "Grabbed. Taken: brass lamp.");
    say(&mut g, "/undo");
    assert_eq!(carried(&g), Some(serde_json::json!([])));
    assert!(say(&mut g, "/loop").contains("in a circle"));
}

#[test]
fn the_games_own_commands_cannot_be_taken() {
    for name in ["undo", "save", "help", "actions", "g"] {
        let source = format!("tc.command {{ name = '{name}', run = function() end }}");
        let (_, errors) = LuaHost.load(own(&source));
        assert!(
            errors[0].contains("belongs to the game"),
            "{name}: {errors:?}"
        );
    }
}

#[test]
fn mistakes_in_scripts_are_explained() {
    let errors = |source: &str| Scripts::load(own(source)).errors().join("\n");
    let found = errors("tc.mixin('command:take', { before = function() end })");
    assert!(
        found.contains("the standard rule `inventory` does"),
        "{found}"
    );
    let found = errors("tc.command { name = 'a', takes = 'itme', run = function() end }");
    assert!(found.contains("`takes` is \"exit\""), "{found}");
}

#[test]
fn rules_a_world_could_use_are_pointed_out_not_added() {
    let g = game(Vec::new());
    let world = g.state().get("/world").unwrap();
    let names = |files: &[(String, String)]| -> Vec<&str> {
        let missing = rules::missing(world, files).into_iter();
        missing.map(|rule| rule.name).collect()
    };
    assert_eq!(names(&[]), ["rooms", "inventory", "light"]);
    assert_eq!(
        names(&own("tc.on('turn', function() end)")).last(),
        Some(&"time")
    );
    let mine = "tc.command { name = 'go', run = function() end }";
    assert_eq!(
        names(&own(mine)),
        ["inventory", "light"],
        "it has its own /go"
    );
    assert!(names(&rules::files()).is_empty());
}

/// The examples start with the rules as they are: a fix there must reach them too.
#[test]
fn the_examples_have_the_current_rules() {
    let scenarios = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios");
    let mut copies = 0;
    for scenario in std::fs::read_dir(scenarios).unwrap().flatten() {
        for rule in &rules::ALL {
            if let Ok(copy) = std::fs::read_to_string(scenario.path().join(rule.path())) {
                assert!(copy == rule.source, "{:?}: {}", scenario.path(), rule.name);
                copies += 1;
            }
        }
    }
    assert!(copies >= 7, "{copies}");
}
