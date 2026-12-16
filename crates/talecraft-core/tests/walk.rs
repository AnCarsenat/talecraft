//! Walkthrough tests (SPEC §5.5): replay input lines and check the state.

use talecraft_core::doc::Doc;
use talecraft_core::game::Game;
use talecraft_core::state::State;
use talecraft_core::walk::{Report, Walkthrough, run_game};
use talecraft_script::{Scripts, rules};

const MAP: &str = r#"---
data:
  start: mouth
  rooms:
    mouth: { exits: { n: hall }, items: [lamp] }
    hall: { exits: { s: mouth }, items: [key], dark: true }
  items:
    lamp: { light: true }
  flags: { escaped: false }
---
"#;

/// Plays it with the standard rules.
fn run(walk: &Walkthrough, state: State) -> Report {
    let rules = Scripts::load(rules::files()).into_mechanics();
    run_game(walk, Game::with_mechanics(state, rules))
}

fn state() -> State {
    let doc = Doc::parse("map.md", MAP)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}"))
}

#[test]
fn a_passing_walkthrough_counts_its_checks() {
    let walk = Walkthrough::parse(
        "main.walk",
        "# The lamp puzzle\n> /take lamp\nexpect inventory has lamp\n> /light lamp\n> /n\nexpect room is hall\n> /take key\nexpect inventory has key\nexpect inventory lacks sword\nexpect flag escaped is false\nexpect output contains \"Taken\"\nexpect state /world/rooms/hall/items is []\n",
    )
    .unwrap();

    let report = run(&walk, state());

    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.steps, 4);
    assert_eq!(report.checks, 7);
}

#[test]
fn a_failing_check_reports_the_line_and_what_differed() {
    let walk =
        Walkthrough::parse("main.walk", "> /n\n> /take key\nexpect inventory has key\n").unwrap();

    let report = run(&walk, state());

    assert_eq!(report.failures.len(), 1, "{:?}", report.failures);
    let failure = &report.failures[0];
    assert!(failure.starts_with("main.walk:3: "), "{failure}");
    assert!(failure.contains("inventory has key"), "{failure}");
    assert!(
        failure.contains("last output: It's too dark to see."),
        "{failure}"
    );
}

#[test]
fn in_story_lines_go_to_a_mock_narrator_that_changes_nothing() {
    let walk = Walkthrough::parse(
        "w.walk",
        "> I hum a tune\nexpect room is mouth\nexpect output contains \"narrator\"\n",
    )
    .unwrap();
    let report = run(&walk, state());
    assert!(report.failures.is_empty(), "{:?}", report.failures);
}

#[test]
fn bad_lines_are_parse_errors_with_their_line() {
    let err = Walkthrough::parse("w.walk", "> /look\nexpect weather is sunny\n").unwrap_err();
    assert!(err.starts_with("w.walk:2: "), "{err}");

    let err = Walkthrough::parse("w.walk", "expect flag x is not-json\n").unwrap_err();
    assert!(err.starts_with("w.walk:1: "), "{err}");

    let err = Walkthrough::parse("w.walk", "take lamp\n").unwrap_err();
    assert!(err.contains("`> `"), "{err}");
}

#[test]
fn a_world_without_rooms_still_starts() {
    let walk = Walkthrough::parse(
        "w.walk",
        "> /actions\nexpect output contains \"has no commands\"\n",
    )
    .unwrap();
    let report = run_game(&walk, Game::new(State::new()));
    assert!(report.failures.is_empty(), "{:?}", report.failures);
}
