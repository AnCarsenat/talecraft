//! Mechanics written while the game runs: checked, loaded, undoable, saved with the game.

use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::state::State;
use talecraft_script::{LuaHost, rules};

const MAP: &str = "---\ndata:\n  start: head\n  rooms:\n    head: { name: Bridge head, exits: { e: far } }\n    far: { name: Far side, exits: { w: head } }\n---\n";

const GUARD: &str = r#"
tc.mixin("command:go", { before = function(ctx, args)
  if ctx.location() == "head" and not ctx.get("/world/flags/odile_moved") then
    return false, "Odile steps into your way."
  end
end })
tc.command { name = "persuade", syntax = "persuade", help = "Answer her.", run = function(ctx)
  ctx.set("/world/flags/odile_moved", true)
  return "She steps aside."
end }
"#;

fn game(files: &[(&str, &str)]) -> Game {
    let doc = Doc::parse("map.md", MAP)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let state = State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"));
    let own = files.iter();
    let mut files = vec![rules::ALL[0].file()];
    files.extend(own.map(|(p, s)| ((*p).to_owned(), (*s).to_owned())));
    let mut game = Game::with_scripts(state, Box::new(LuaHost), files);
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

fn say(game: &mut Game, line: &str) -> String {
    match game.submit("ana", line) {
        Reply::Text(t) | Reply::Ask(t) => t,
        other => format!("{other:?}"),
    }
}

/// Writes a mechanic as a director's turn would: one logged turn.
fn write(game: &mut Game, name: &str, source: &str) -> Result<String, String> {
    let (summary, change) = game.write_mechanic("ana", name, source)?;
    game.record_turn("ana", "@ add it", "Done.", vec![change]);
    Ok(summary)
}

#[test]
fn a_mechanic_written_mid_game_is_enforced_and_undone() {
    let mut g = game(&[]);
    let summary = write(&mut g, "guard", GUARD).unwrap();
    assert!(summary.contains("/persuade"), "{summary}");

    assert_eq!(say(&mut g, "/go east"), "Odile steps into your way.");
    assert_eq!(say(&mut g, "/persuade"), "She steps aside.");
    assert!(say(&mut g, "/go east").starts_with("Far side"));

    for _ in 0..3 {
        say(&mut g, "/undo");
    }
    assert!(
        say(&mut g, "/persuade").contains("no /persuade command"),
        "undone with its turn"
    );
    assert!(say(&mut g, "/go east").starts_with("Far side"));
}

#[test]
fn saves_carry_the_mechanics() {
    let mut g = game(&[]);
    write(&mut g, "guard", GUARD).unwrap();
    let (state, log) = (g.state().clone(), g.log().clone());
    let mut loaded = game(&[]);
    loaded.restore(state, log);
    assert_eq!(say(&mut loaded, "/go east"), "Odile steps into your way.");
}

#[test]
fn broken_mechanics_are_refused_and_change_nothing() {
    let mut g = game(&[]);
    let before = g.state().to_json();
    for (source, expected) in [
        ("this is not lua", "scripts/bad.lua"),
        (
            r#"tc.command { name = "undo", run = function() end }"#,
            "belongs to the game",
        ),
        // Loads, but fails as soon as time passes, or when its panel is drawn.
        (
            r#"tc.on("turn", function(ctx) ctx.set("/world/flags/x", nil + 1) end)"#,
            "arithmetic",
        ),
        (
            r#"tc.panel { title = "P", lines = function(ctx) error("no lines") end }"#,
            "no lines",
        ),
    ] {
        let error = write(&mut g, "bad", source).unwrap_err();
        assert!(error.contains(expected), "{source}: {error}");
        assert_eq!(g.state().to_json(), before, "{source}");
    }
    assert!(
        write(&mut g, "../evil", GUARD)
            .unwrap_err()
            .contains("name")
    );
    assert!(say(&mut g, "/go east").starts_with("Far side"));
}

#[test]
fn rewriting_replaces_and_removing_turns_off() {
    let mut g = game(&[("scripts/guard.lua", GUARD)]);
    assert_eq!(say(&mut g, "/go east"), "Odile steps into your way.");
    assert_eq!(g.read_mechanic("guard").as_deref(), Some(GUARD));

    // A live mechanic with a scenario script's name replaces it in this game.
    write(&mut g, "guard", &GUARD.replace("Odile", "A ghost")).unwrap();
    assert_eq!(say(&mut g, "/go east"), "A ghost steps into your way.");
    let list = g.list_mechanics();
    assert_eq!(list.len(), 2, "with the rules for rooms");
    assert!(list[0].live && list[0].name == "guard", "{list:?}");

    let change = g.remove_mechanic("guard").unwrap();
    g.record_turn("ana", "@ remove it", "Done.", vec![change]);
    assert!(say(&mut g, "/go east").starts_with("Far side"));
    assert_eq!(g.list_mechanics().len(), 1);
    say(&mut g, "/undo");
    say(&mut g, "/undo");
    assert_eq!(say(&mut g, "/go east"), "A ghost steps into your way.");
    assert!(g.remove_mechanic("nope").is_err());
}

#[test]
fn a_turn_that_fails_midway_takes_its_mechanic_with_it() {
    let mut g = game(&[]);
    let (_, change) = g.write_mechanic("ana", "guard", GUARD).unwrap();
    g.revert_unlogged(&[change]);
    assert!(say(&mut g, "/go east").starts_with("Far side"));
}

#[test]
fn one_broken_scenario_script_does_not_block_new_mechanics() {
    let mut g = game(&[("scripts/old.lua", "syntax error here")]);
    assert_eq!(g.script_errors().len(), 1);
    write(&mut g, "guard", GUARD).unwrap();
    assert_eq!(say(&mut g, "/go east"), "Odile steps into your way.");
}

#[test]
fn keeping_mechanics_hands_them_over_as_files() {
    let mut g = game(&[("scripts/sub/guard.lua", "-- nothing")]);
    write(&mut g, "guard", GUARD).unwrap();
    write(&mut g, "extra", "tc.context(function() return 'x' end)").unwrap();
    let files = g.live_files();
    assert_eq!(
        files.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(),
        vec!["scripts/extra.lua", "scripts/sub/guard.lua"]
    );
    g.adopt_live("ana");
    assert!(g.live_files().is_empty());
    assert_eq!(say(&mut g, "/go east"), "Odile steps into your way.");
}

#[test]
fn the_list_tells_what_broke_while_playing() {
    let mut g = game(&[]);
    write(
        &mut g,
        "bomb",
        r#"tc.command { name = "boom", run = function() error("kaboom") end }"#,
    )
    .unwrap();
    say(&mut g, "/boom");
    let list = g.list_mechanics();
    assert!(
        list[0]
            .problem
            .as_deref()
            .is_some_and(|p| p.contains("kaboom")),
        "{list:?}"
    );
    assert!(say(&mut g, "!mechanics").contains("kaboom"));
}
