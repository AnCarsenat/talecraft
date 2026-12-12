//! Dice (SPEC §11.5). The random number generator lives in the state: `/world/seed`
//! (set once per game) and `/world/rng` (how many numbers were drawn). Every roll is a
//! state change, so walkthroughs are reproducible and `/undo` rewinds the dice too.

use serde_json::{Value, json};

use crate::state::{Change, State, StateError};

/// A dice expression like `2d6+1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dice {
    /// How many dice (1 to 100).
    pub count: u32,
    /// Sides per die (2 to 1000).
    pub sides: u32,
    /// Added to the total.
    pub bonus: i64,
}

/// One roll's outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roll {
    /// Each die.
    pub dice: Vec<u32>,
    /// Sum plus bonus.
    pub total: i64,
}

impl Dice {
    /// Parses `NdM`, `dM`, `NdM+K` or `NdM-K` (case and spaces ignored).
    pub fn parse(text: &str) -> Result<Dice, String> {
        let text: String = text
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        let bad = || format!("`{text}` is not a dice expression (try 1d20 or 2d6+1)");
        let (count, rest) = text.split_once('d').ok_or_else(bad)?;
        let count: u32 = if count.is_empty() {
            1
        } else {
            count.parse().map_err(|_| bad())?
        };
        let (sides, bonus) = match rest.find(['+', '-']) {
            Some(i) => (&rest[..i], rest[i..].parse::<i64>().map_err(|_| bad())?),
            None => (rest, 0),
        };
        let sides: u32 = sides.parse().map_err(|_| bad())?;
        if !(1..=100).contains(&count) || !(2..=1000).contains(&sides) {
            return Err(format!("`{text}`: use 1 to 100 dice of 2 to 1000 sides"));
        }
        Ok(Dice {
            count,
            sides,
            bonus,
        })
    }
}

impl std::fmt::Display for Dice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}d{}", self.count, self.sides)?;
        match self.bonus {
            0 => Ok(()),
            b if b > 0 => write!(f, "+{b}"),
            b => write!(f, "{b}"),
        }
    }
}

/// SplitMix64: small, fast, and good enough for games.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Rolls the dice, advancing the RNG in the state. Returns the roll and the change.
pub fn roll(state: &mut State, dice: &Dice) -> Result<(Roll, Change), StateError> {
    let seed = state
        .get("/world/seed")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let mut drawn = state.get("/world/rng").and_then(Value::as_u64).unwrap_or(0);
    let mut faces = Vec::new();
    for _ in 0..dice.count {
        drawn += 1;
        let n = mix(seed ^ mix(drawn));
        faces.push((n % u64::from(dice.sides)) as u32 + 1);
    }
    let change = state.set("/world/rng", json!(drawn))?;
    let total = faces.iter().map(|&f| i64::from(f)).sum::<i64>() + dice.bonus;
    Ok((Roll { dice: faces, total }, change))
}

/// A skill check's outcome: a d100 roll against a chance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Check {
    /// The chance of success, in percent (1 to 99).
    pub chance: u32,
    /// The d100 roll.
    pub roll: u32,
    /// `roll <= chance`.
    pub success: bool,
}

/// Rolls a skill check (SPEC §11.5): d100, success when the roll is at most `chance`.
pub fn check(state: &mut State, chance: u32) -> Result<(Check, Change), String> {
    if !(1..=99).contains(&chance) {
        return Err(format!(
            "a check's chance must be 1 to 99 percent (got {chance})"
        ));
    }
    let dice = Dice {
        count: 1,
        sides: 100,
        bonus: 0,
    };
    let (roll, change) = self::roll(state, &dice).map_err(|e| e.to_string())?;
    let value = roll.dice[0];
    Ok((
        Check {
            chance,
            roll: value,
            success: value <= chance,
        },
        change,
    ))
}

impl Check {
    /// `🎲 Sneak 65%: rolled 41 → success`.
    pub fn describe(&self, skill: &str) -> String {
        let outcome = if self.success { "success" } else { "failure" };
        format!(
            "🎲 {skill} {}%: rolled {} → {outcome}",
            self.chance, self.roll
        )
    }
}
