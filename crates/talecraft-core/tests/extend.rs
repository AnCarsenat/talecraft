//! Extension points for scripts (SPEC §6): extra mechanics and command hooks (mixins).

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::state::State;
use talecraft_core::world::{CommandHooks, CommandResult, CommandSpec, Ctx, Mechanic};
use talecraft_script::{Scripts, rules};

const MAP: &str = "---\ndata:\n  start: mouth\n  rooms:\n    mouth: { name: Cave mouth, exits: { n: hall }, items: [lamp] }\n    hall: { name: The hall, exits: { s: mouth } }\n---\n";

/// A mechanic with one command, as a script would add.
struct Whistle;

impl Mechanic for Whistle {
    fn name(&self) -> &'static str {
        "whistle"
    }
    fn commands(&self) -> Vec<CommandSpec> {
        vec![CommandSpec::new(
            "whistle",
            &["wh"],
            "whistle",
            "Whistle a tune.",
        )]
    }
    fn run(&self, ctx: &mut Ctx<'_>, _command: &str, _args: &str) -> CommandResult {
        if let Err(e) = ctx.set("/world/flags/whistled", json!(true)) {
            return ctx.fail(e.to_string());
        }
        let here = ctx.location().unwrap_or_default();
        ctx.done(format!("You whistle in the {here}."))
    }
}

/// Hooks as mixins would add them.
struct Hooks;

impl CommandHooks for Hooks {
    fn before(&self, ctx: &mut Ctx<'_>, command: &str, args: &str) -> Option<CommandResult> {
        match (command, args) {
            ("go", "north") if !ctx.has("lamp") => {
                Some(ctx.fail("It's too dark to go that way without a light."))
            }
            ("look", _) if ctx.location().as_deref() == Some("hall") => {
                Some(ctx.done("A replaced description."))
            }
            _ => None,
        }
    }
    fn after(&self, _ctx: &mut Ctx<'_>, command: &str, _args: &str, text: String) -> String {
        if command == "take" {
            format!("{text} It hums faintly.")
        } else {
            text
        }
    }
}

fn game() -> Game {
    let doc = Doc::parse("map.md", MAP)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    let mechanics = Scripts::load(rules::files())
        .into_mechanics()
        .and(Box::new(Whistle))
        .hook(Box::new(Hooks));
    let mut game = Game::with_mechanics(state, mechanics);
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

fn say(game: &mut Game, line: &str) -> String {
    match game.submit("ana", line) {
        Reply::Text(t) | Reply::Ask(t) => t,
        other => format!("{other:?}"),
    }
}

#[test]
fn extra_mechanics_add_commands_with_help_and_completion() {
    let mut g = game();
    assert_eq!(say(&mut g, "/wh"), "You whistle in the mouth.");
    assert_eq!(g.state().get("/world/flags/whistled"), Some(&json!(true)));
    assert!(say(&mut g, "/help").contains("/whistle (/wh)"));
    let texts: Vec<String> = g
        .complete("ana", "/whi")
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(texts, vec!["/whistle"]);
    assert_eq!(
        say(&mut g, "/undo"),
        "Undone: /wh",
        "script commands are undoable like any other"
    );
}

#[test]
fn before_hooks_can_block_a_command() {
    let mut g = game();
    assert_eq!(
        say(&mut g, "/n"),
        "It's too dark to go that way without a light."
    );
    assert_eq!(
        g.state().get("/players/ana/location"),
        Some(&json!("mouth"))
    );
    say(&mut g, "/take lamp");
    assert!(say(&mut g, "/n").starts_with("The hall"));
}

#[test]
fn before_hooks_can_replace_and_after_hooks_can_rewrite() {
    let mut g = game();
    assert_eq!(say(&mut g, "/take lamp"), "Taken: lamp. It hums faintly.");
    say(&mut g, "/n");
    assert_eq!(say(&mut g, "/look"), "A replaced description.");
}
