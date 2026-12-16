//! Dice (SPEC §11.5): a seeded RNG kept in the state, so rolls are reproducible and undo
//! rewinds them.

use serde_json::json;
use talecraft_core::dice::{Dice, roll};
use talecraft_core::game::{Game, Reply};
use talecraft_core::state::State;
use talecraft_core::world::Mechanics;
use talecraft_script::Scripts;

/// The standard rules, as a scenario has them in its `scripts/`.
fn rules() -> Mechanics {
    Scripts::load(talecraft_script::rules::files()).into_mechanics()
}

fn game(seed: u64) -> Game {
    let mut state = State::new();
    state
        .set("/world/seed", json!(seed))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut g = Game::with_mechanics(state, rules());
    g.join("ana").unwrap_or_else(|e| panic!("{e}"));
    g
}

fn say(g: &mut Game, line: &str) -> String {
    match g.submit("ana", line) {
        Reply::Text(t) | Reply::Ask(t) => t,
        other => format!("{other:?}"),
    }
}

#[test]
fn dice_expressions_parse() {
    assert_eq!(
        Dice::parse("2d6+1"),
        Ok(Dice {
            count: 2,
            sides: 6,
            bonus: 1
        })
    );
    assert_eq!(
        Dice::parse("d20"),
        Ok(Dice {
            count: 1,
            sides: 20,
            bonus: 0
        })
    );
    assert_eq!(
        Dice::parse(" 3D8-2 "),
        Ok(Dice {
            count: 3,
            sides: 8,
            bonus: -2
        })
    );
    assert!(Dice::parse("banana").is_err());
    assert!(Dice::parse("0d6").is_err());
    assert!(Dice::parse("1000d6").is_err(), "at most 100 dice");
}

#[test]
fn rolls_are_in_range_and_reproducible_from_the_seed() {
    let dice = Dice::parse("3d6").unwrap();
    let mut a = State::new();
    a.set("/world/seed", json!(42)).unwrap();
    let mut b = a.clone();
    for _ in 0..50 {
        let (ra, _) = roll(&mut a, &dice).unwrap();
        let (rb, _) = roll(&mut b, &dice).unwrap();
        assert_eq!(ra, rb);
        assert!((3..=18).contains(&ra.total), "{ra:?}");
    }
}

#[test]
fn roll_command_shows_the_dice_and_undo_rewinds_the_rng() {
    let mut g = game(7);
    let first = say(&mut g, "/roll 2d6+1");
    assert!(first.starts_with("🎲 2d6+1: "), "{first}");
    say(&mut g, "/undo");
    assert_eq!(
        say(&mut g, "/roll 2d6+1"),
        first,
        "same seed, same position: same roll"
    );
    assert!(
        say(&mut g, "/roll").starts_with("🎲 1d20: "),
        "default is 1d20"
    );
    assert!(say(&mut g, "/roll fish").starts_with("Usage: /roll"));
}

#[test]
fn checks_roll_d100_against_the_chance() {
    let mut state = State::new();
    state.set("/world/seed", json!(3)).unwrap();
    let mut successes = 0;
    for _ in 0..400 {
        let (check, _) = talecraft_core::dice::check(&mut state, 70).unwrap();
        assert!((1..=100).contains(&check.roll));
        assert_eq!(check.success, check.roll <= 70);
        successes += usize::from(check.success);
    }
    assert!(
        (240..=320).contains(&successes),
        "about 70% succeed: {successes}"
    );
    assert!(
        talecraft_core::dice::check(&mut state, 0).is_err()
            && talecraft_core::dice::check(&mut state, 100).is_err(),
        "1 to 99 only"
    );
}
