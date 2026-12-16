//! Scenario scripts in sandboxed Lua (SPEC §6): commands, mixins, the sandbox.

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::state::State;
use talecraft_script::Scripts;

const MAP: &str = "---\ndata:\n  start: mouth\n  rooms:\n    mouth: { name: Cave mouth, exits: { n: hall }, items: [lamp] }\n    hall: { name: The hall, exits: { s: mouth } }\n  flags: { coins: 2 }\n---\n";

fn game(files: &[(&str, &str)]) -> (Game, Vec<String>) {
    let doc = Doc::parse("map.md", MAP)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    let scripts = Scripts::load(
        files
            .iter()
            .map(|(p, s)| ((*p).to_owned(), (*s).to_owned()))
            .collect(),
    );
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

#[test]
fn a_script_adds_a_command_that_reads_and_writes_state() {
    let (mut g, errors) = game(&[(
        "scripts/whistle.lua",
        r#"
        local tc = require("talecraft")
        tc.command {
          name = "whistle", aliases = { "wh" }, syntax = "whistle", help = "Whistle a tune.",
          run = function(ctx, args)
            local coins = ctx.get("/world/flags/coins")
            ctx.set("/world/flags/coins", coins + 1)
            ctx.set("/world/flags/tune", { name = "sea shanty", verses = { 1, 2 } })
            return "You whistle in the " .. ctx.location() .. " and find a coin."
          end,
        }
        "#,
    )]);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(
        say(&mut g, "/wh"),
        "You whistle in the mouth and find a coin."
    );
    assert_eq!(g.state().get("/world/flags/coins"), Some(&json!(3)));
    assert_eq!(
        g.state().get("/world/flags/tune"),
        Some(&json!({ "name": "sea shanty", "verses": [1, 2] }))
    );
    assert!(say(&mut g, "/help").contains("/whistle (/wh)"));
    assert_eq!(say(&mut g, "/undo"), "Undone: /wh");
    assert_eq!(g.state().get("/world/flags/coins"), Some(&json!(2)));
}

#[test]
fn ctx_fail_refuses_and_rolls_back() {
    let (mut g, _) = game(&[(
        "scripts/pay.lua",
        r#"
        tc.command { name = "pay", syntax = "pay", help = "Pay the toll.",
          run = function(ctx)
            ctx.set("/world/flags/coins", 0)
            if not ctx.has("lamp") then return ctx.fail("The ferryman wants to see your lamp first.") end
            return "Paid."
          end }
        "#,
    )]);
    assert_eq!(
        say(&mut g, "/pay"),
        "The ferryman wants to see your lamp first."
    );
    assert_eq!(
        g.state().get("/world/flags/coins"),
        Some(&json!(2)),
        "rolled back"
    );
}

#[test]
fn mixins_block_replace_and_rewrite_commands() {
    let (mut g, errors) = game(&[(
        "scripts/dark.lua",
        r#"
        tc.mixin("command:go", { before = function(ctx, args)
          if args == "north" and not ctx.has("lamp") then return false, "It's too dark to go on without a light." end
        end })
        tc.mixin("command:look", { replace = function(ctx, args)
          if ctx.location() == "hall" then return "Your lamp throws long shadows." end
        end })
        tc.mixin("command:take", { after = function(ctx, args, text) return text .. " It hums faintly." end })
        "#,
    )]);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(say(&mut g, "/n"), "It's too dark to go on without a light.");
    assert_eq!(say(&mut g, "/take lamp"), "Taken: lamp. It hums faintly.");
    assert!(
        say(&mut g, "/look").starts_with("Cave mouth"),
        "replace returning nothing keeps the command"
    );
    say(&mut g, "/n");
    assert_eq!(
        say(&mut g, "/l"),
        "Your lamp throws long shadows.",
        "aliases reach the mixin"
    );
}

#[test]
fn the_sandbox_has_no_files_os_or_code_loading() {
    let (mut g, errors) = game(&[(
        "scripts/probe.lua",
        r#"
        tc.command { name = "probe", syntax = "probe", help = "",
          run = function()
            local found = {}
            for _, name in ipairs({ "io", "os", "load", "loadfile", "dofile", "debug", "package" }) do
              if _G[name] ~= nil then table.insert(found, name) end
            end
            local ok = pcall(require, "os")
            if ok then table.insert(found, "require(os)") end
            return #found == 0 and "sealed" or table.concat(found, ",")
          end }
        "#,
    )]);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(say(&mut g, "/probe"), "sealed");
}

#[test]
fn runaway_scripts_are_stopped_and_disabled() {
    let (mut g, _) = game(&[
        (
            "scripts/loop.lua",
            r#"tc.command { name = "spin", syntax = "spin", help = "", run = function() while true do end end }"#,
        ),
        (
            "scripts/hog.lua",
            r#"tc.command { name = "hog", syntax = "hog", help = "", run = function() local t = {} for i = 1, 1e9 do t[i] = string.rep("x", 1000) end end }"#,
        ),
        (
            "scripts/ok.lua",
            r#"tc.command { name = "hum", syntax = "hum", help = "", run = function() return "Hm." end }"#,
        ),
    ]);
    let spin = say(&mut g, "/spin");
    assert!(
        spin.contains("scripts/loop.lua") && spin.contains("too long"),
        "{spin}"
    );
    let hog = say(&mut g, "/hog");
    assert!(
        hog.contains("scripts/hog.lua") && hog.contains("memory"),
        "{hog}"
    );
    assert!(
        say(&mut g, "/spin").contains("disabled"),
        "a failed script stays off"
    );
    assert_eq!(say(&mut g, "/hum"), "Hm.", "other scripts keep working");
}

#[test]
fn load_errors_name_the_file_and_the_rest_still_loads() {
    let (mut g, errors) = game(&[
        ("scripts/broken.lua", "tc.command { name = "),
        (
            "scripts/clash.lua",
            r#"tc.command { name = "save", syntax = "save", help = "", run = function() return "x" end }"#,
        ),
        (
            "scripts/target.lua",
            r#"tc.mixin("command:fly", { before = function() end })"#,
        ),
        (
            "scripts/ok.lua",
            r#"tc.command { name = "hum", syntax = "hum", help = "", run = function() return "Hm." end }"#,
        ),
    ]);
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[0].starts_with("scripts/broken.lua:"), "{errors:?}");
    assert!(
        errors[1].contains("scripts/clash.lua") && errors[1].contains("belongs to the game"),
        "{errors:?}"
    );
    assert!(
        errors[2].contains("scripts/target.lua") && errors[2].contains("fly"),
        "{errors:?}"
    );
    assert_eq!(say(&mut g, "/hum"), "Hm.");
}

#[test]
fn scripts_give_the_narrator_tools() {
    let (mut g, errors) = game(&[(
        "scripts/alarm.lua",
        r#"
        tc.tool {
          name = "raise_alarm",
          description = "Raise the vault alarm when the player is caught.",
          params = { reason = "string", loud = "boolean" },
          run = function(ctx, p)
            ctx.set("/world/flags/alarm", p.reason)
            if p.loud then return "Bells ring all over the tower." end
            return "A quiet alarm goes off."
          end,
        }
        tc.tool { name = "run_command", description = "clash", run = function() end }
        "#,
    )]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("run_command"), "{errors:?}");

    let tools = g.tools();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "raise_alarm");
    assert_eq!(
        tools[0].parameters["properties"]["reason"]["type"],
        "string"
    );
    assert_eq!(tools[0].parameters["properties"]["loud"]["type"], "boolean");

    let (text, changes) = g
        .tool_call(
            "ana",
            "raise_alarm",
            &json!({ "reason": "seen", "loud": true }),
        )
        .unwrap();
    assert_eq!(text, "Bells ring all over the tower.");
    assert_eq!(changes.len(), 1);
    assert_eq!(g.state().get("/world/flags/alarm"), Some(&json!("seen")));
    assert!(
        g.tool_call("ana", "fly", &json!({}))
            .unwrap_err()
            .contains("unknown tool")
    );
}

#[test]
fn scripts_roll_dice_through_ctx() {
    let (mut g, errors) = game(&[(
        "scripts/luck.lua",
        r#"tc.command { name = "luck", syntax = "luck", help = "",
          run = function(ctx) local n = ctx.roll("1d6"); return "rolled " .. n end }"#,
    )]);
    assert!(errors.is_empty(), "{errors:?}");
    let out = say(&mut g, "/luck");
    let n: i64 = out
        .trim_start_matches("rolled ")
        .parse()
        .unwrap_or_else(|_| panic!("{out}"));
    assert!((1..=6).contains(&n));
}

#[test]
fn scripts_make_checks() {
    let (mut g, errors) = game(&[(
        "scripts/pick.lua",
        r#"tc.command { name = "jimmy", syntax = "jimmy", help = "",
          run = function(ctx)
            local ok, roll = ctx.check("Lockpicking", 50)
            return (ok and "success " or "failure ") .. roll
          end }"#,
    )]);
    assert!(errors.is_empty(), "{errors:?}");
    let out = say(&mut g, "/jimmy");
    assert!(
        out.starts_with("success ") || out.starts_with("failure "),
        "{out}"
    );
}

const ROPE: &str = r#"tc.command { name = "pull", aliases = { "tug" }, syntax = "pull <thing>", help = "Pull something, like a rope.", run = function() return "Creak." end }"#;

#[test]
fn actions_show_the_scenarios_own_commands_and_what_is_here() {
    let (mut g, _) = game(&[("scripts/rope.lua", ROPE)]);
    let text = say(&mut g, "/actions");
    let (own, here) = text.split_once("\n\n").unwrap_or_else(|| panic!("{text}"));
    assert_eq!(
        own,
        "Only in this scenario:\n  /pull <thing> (/tug)               Pull something, like a rope."
    );
    assert!(
        here.starts_with("Here and now:\n  /go north (The hall)\n"),
        "{here}"
    );
    assert!(
        here.contains("\n  /take lamp") && here.contains("\n  /examine lamp"),
        "{here}"
    );
    assert!(!here.contains("/drop"), "{here}");
    say(&mut g, "/take lamp");
    let text = say(&mut g, "/actions");
    assert!(
        text.contains("/drop lamp") && !text.contains("/take lamp"),
        "{text}"
    );
    assert_eq!(g.log().len(), 1, "asking takes no time");

    let help = say(&mut g, "/help");
    let first = help.lines().next().unwrap_or_default();
    assert_eq!(first, "Only in this scenario:");
    assert_eq!(help.matches("/pull <thing>").count(), 1, "{help}");
    assert_eq!(g.own_commands(), vec!["pull"]);
}

#[test]
fn actions_without_commands_of_its_own_say_so() {
    let (mut g, _) = game(&[]);
    let text = say(&mut g, "/actions");
    assert!(
        text.starts_with("This scenario has no commands of its own."),
        "{text}"
    );
    assert!(g.own_commands().is_empty());
}
