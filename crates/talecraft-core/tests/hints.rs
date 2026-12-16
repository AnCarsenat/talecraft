//! Tiered hints (SPEC §11.3): `kind: hints` docs and `/hint`.

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::hints::parse;
use talecraft_core::state::State;
use talecraft_core::world::Mechanics;
use talecraft_script::Scripts;

/// The standard rules, as a scenario has them in its `scripts/`.
fn rules() -> Mechanics {
    Scripts::load(talecraft_script::rules::files()).into_mechanics()
}

const HINTS: &str = "# Hints\n\n## It's too dark in the hall\n1. You saw something at the cave mouth.\n2. Take the lamp.\n3. `/take lamp`, then `/light lamp`.\n\n## Where is the key?\n1. The hall is not the end.\n2. It's in the alcove.\n";

fn game(with_hints: bool) -> Game {
    let map = Doc::parse(
        "map.md",
        "---\ndata:\n  start: a\n  rooms:\n    a: { name: A }\n---\n",
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .0;
    let mut game = Game::with_mechanics(
        State::seed(&[map]).unwrap_or_else(|e| panic!("{e:?}")),
        rules(),
    );
    if with_hints {
        let doc = Doc::parse("hints.md", HINTS)
            .unwrap_or_else(|e| panic!("{e}"))
            .0;
        game.set_puzzles(parse(&[doc]));
    }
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
fn hints_docs_parse_into_puzzles_with_tiers() {
    let doc = Doc::parse("hints.md", HINTS).unwrap().0;
    let puzzles = parse(&[doc]);
    assert_eq!(puzzles.len(), 2);
    assert_eq!(puzzles[0].title, "It's too dark in the hall");
    assert_eq!(
        puzzles[0].tiers,
        vec![
            "You saw something at the cave mouth.",
            "Take the lamp.",
            "`/take lamp`, then `/light lamp`."
        ]
    );
    let other = Doc::parse("story.md", HINTS).unwrap().0;
    assert!(parse(&[other]).is_empty(), "only kind: hints docs");
}

#[test]
fn hint_lists_the_puzzles_then_reveals_tier_by_tier() {
    let mut g = game(true);
    let list = say(&mut g, "/hint");
    assert!(
        list.contains("1. It's too dark in the hall (0 of 3 seen)"),
        "{list}"
    );
    assert!(
        list.contains("2. Where is the key? (0 of 2 seen)"),
        "{list}"
    );

    assert_eq!(
        say(&mut g, "/hint 1"),
        "Hint 1 of 3 (It's too dark in the hall): You saw something at the cave mouth."
    );
    assert_eq!(
        say(&mut g, "/hint dark"),
        "Hint 2 of 3 (It's too dark in the hall): Take the lamp."
    );
    say(&mut g, "/hint 1");
    assert!(say(&mut g, "/hint 1").starts_with("No more hints for this one."));
    assert!(say(&mut g, "/hint").contains("(3 of 3 seen)"));
}

#[test]
fn hints_seen_are_state_so_they_save_and_undo() {
    let mut g = game(true);
    say(&mut g, "/hint key");
    assert_eq!(
        g.state().get("/players/ana/hints"),
        Some(&json!({ "Where is the key?": 1 }))
    );
    say(&mut g, "/undo");
    assert_eq!(g.state().get("/players/ana/hints/Where is the key?"), None);
}

#[test]
fn unknown_puzzles_and_scenarios_without_hints() {
    let mut g = game(true);
    assert!(say(&mut g, "/hint dragon").starts_with("No puzzle matches `dragon`."));
    let mut g = game(false);
    assert_eq!(
        say(&mut g, "/hint"),
        "This scenario has no hints. (Its author can add a hints.md.)"
    );
}

#[test]
fn hint_completes_puzzle_titles() {
    let g = game(true);
    let texts: Vec<String> = g
        .complete("ana", "/hint wh")
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(texts, vec!["/hint Where is the key?"]);
}
