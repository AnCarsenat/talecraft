//! Walkthrough tests (SPEC §5.5): replay typed lines and check the state, so a
//! scenario's puzzles stay solvable as it changes.
//!
//! ```text
//! # comments start with #
//! > /take lamp                  a line, typed exactly as a player would
//! expect inventory has lamp
//! expect inventory lacks sword
//! expect room is hall
//! expect flag escaped is false  (any JSON value)
//! expect state /world/rooms/hall/items is []
//! expect output contains "Taken"
//! ```
//!
//! `> !raise_alarm smoke` runs one of the scenario's narrator tools, as the narrator would.
//! Lines meant for the AI go to a mock narrator that changes nothing, so walkthroughs
//! are deterministic. They play as the player `player`.

use serde_json::Value;

use crate::game::{Game, Reply};
use crate::state::State;

/// The player id walkthroughs play as.
pub const PLAYER: &str = "player";

const CHECKS_HELP: &str = "inventory has <item>, inventory lacks <item>, room is <room>, \
flag <name> is <value>, state <path> is <value>, output contains \"<text>\"";

/// A parsed walkthrough file.
#[derive(Debug, Clone, PartialEq)]
pub struct Walkthrough {
    file: String,
    lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Input {
        text: String,
    },
    Expect {
        number: usize,
        source: String,
        check: Check,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum Check {
    InventoryHas(String),
    InventoryLacks(String),
    RoomIs(String),
    State { path: String, value: Value },
    OutputContains(String),
}

/// The result of running a walkthrough.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Input lines played.
    pub steps: usize,
    /// Checks evaluated.
    pub checks: usize,
    /// One message per failed check (`file:line: ...`).
    pub failures: Vec<String>,
}

impl Walkthrough {
    /// Parses a walkthrough. `file` is used in messages.
    pub fn parse(file: &str, text: &str) -> Result<Walkthrough, String> {
        let mut lines = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let number = i + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(input) = line.strip_prefix("> ").or_else(|| line.strip_prefix('>')) {
                lines.push(Line::Input {
                    text: input.trim().to_owned(),
                });
            } else if let Some(rest) = line.strip_prefix("expect ") {
                let check =
                    parse_check(rest.trim()).map_err(|e| format!("{file}:{number}: {e}"))?;
                lines.push(Line::Expect {
                    number,
                    source: rest.trim().to_owned(),
                    check,
                });
            } else {
                return Err(format!(
                    "{file}:{number}: lines are `> ` followed by input, `expect ...`, or `# comment`"
                ));
            }
        }
        Ok(Walkthrough {
            file: file.to_owned(),
            lines,
        })
    }
}

fn parse_check(text: &str) -> Result<Check, String> {
    let json = |raw: &str| {
        serde_json::from_str::<Value>(raw.trim())
            .map_err(|_| format!("`{}` is not a JSON value (strings need quotes)", raw.trim()))
    };
    if let Some(item) = text.strip_prefix("inventory has ") {
        return Ok(Check::InventoryHas(item.trim().to_owned()));
    }
    if let Some(item) = text.strip_prefix("inventory lacks ") {
        return Ok(Check::InventoryLacks(item.trim().to_owned()));
    }
    if let Some(room) = text.strip_prefix("room is ") {
        return Ok(Check::RoomIs(room.trim().to_owned()));
    }
    if let Some(rest) = text.strip_prefix("flag ")
        && let Some((name, value)) = rest.split_once(" is ")
    {
        return Ok(Check::State {
            path: format!("/world/flags/{}", name.trim()),
            value: json(value)?,
        });
    }
    if let Some(rest) = text.strip_prefix("state ")
        && let Some((path, value)) = rest.split_once(" is ")
    {
        return Ok(Check::State {
            path: path.trim().to_owned(),
            value: json(value)?,
        });
    }
    if let Some(rest) = text.strip_prefix("output contains ") {
        return match json(rest)? {
            Value::String(s) => Ok(Check::OutputContains(s)),
            _ => Err("`output contains` needs a quoted string".to_owned()),
        };
    }
    Err(format!("unknown check `{text}` (checks: {CHECKS_HELP})"))
}

/// Runs one of the scenario's narrator tools, as a turn of its own.
fn run_tool(game: &mut Game, typed: &str, name: &str, args: &str) -> String {
    let Some(tool) = game.tools().into_iter().find(|t| t.name == name) else {
        return format!("there is no tool `{name}`");
    };
    let args = match crate::tool_args::parse(&tool, args) {
        Ok(args) => args,
        Err(e) => return e,
    };
    match game.tool_call(PLAYER, name, &args) {
        Ok((text, changes)) => {
            if !changes.is_empty() {
                game.record_turn(PLAYER, typed, &text, changes);
            }
            text
        }
        Err(e) => e,
    }
}

/// Plays a walkthrough on a prepared game (e.g. one with scenario scripts loaded).
pub fn run_game(walk: &Walkthrough, game: Game) -> Report {
    let mut report = Report::default();
    let mut game = game;
    let mut output = match game.join(PLAYER) {
        Ok(intro) => intro,
        Err(e) => {
            report
                .failures
                .push(format!("{}: could not start: {e}", walk.file));
            return report;
        }
    };

    for line in &walk.lines {
        match line {
            Line::Input { text } => {
                report.steps += 1;
                output = match game.submit(PLAYER, text) {
                    Reply::Text(t) | Reply::Ask(t) | Reply::Chat(t) => t,
                    Reply::Version { text, .. } => text,
                    Reply::NeedsAgent(_) | Reply::Retry { .. } => {
                        "(mock narrator: nothing happens)".to_owned()
                    }
                    Reply::Quit => "(quit)".to_owned(),
                    // `> !raise_alarm smoke`: what the narrator would do.
                    Reply::Dev { name, args } if game.tools().iter().any(|t| t.name == name) => {
                        run_tool(&mut game, text, &name, &args)
                    }
                    Reply::Save(_)
                    | Reply::Load(_)
                    | Reply::Context
                    | Reply::Recap
                    | Reply::Transcript(_)
                    | Reply::Model(_)
                    | Reply::Dev { .. }
                    | Reply::Illustrate(_)
                    | Reply::Images(_) => "(not available in walkthroughs)".to_owned(),
                    Reply::Empty => String::new(),
                };
            }
            Line::Expect {
                number,
                source,
                check,
            } => {
                report.checks += 1;
                if let Some(problem) = evaluate(game.state(), check, &output) {
                    report.failures.push(format!(
                        "{}:{number}: expect {source}: {problem} (last output: {output})",
                        walk.file
                    ));
                }
            }
        }
    }
    report
}

/// `None` when the check holds, otherwise what was found instead.
fn evaluate(state: &State, check: &Check, output: &str) -> Option<String> {
    let player = |key: &str| state.get(&format!("/players/{PLAYER}/{key}"));
    let carried = || -> Vec<String> {
        player("inventory")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    match check {
        Check::InventoryHas(item) | Check::InventoryLacks(item) => {
            let has = carried().contains(item);
            let wanted = matches!(check, Check::InventoryHas(_));
            (has != wanted).then(|| format!("the inventory is [{}]", carried().join(", ")))
        }
        Check::RoomIs(room) => {
            let here = player("location")
                .and_then(Value::as_str)
                .unwrap_or("nowhere");
            (here != room).then(|| format!("the player is in `{here}`"))
        }
        Check::State { path, value } => {
            let actual = state.get(path);
            (actual != Some(value)).then(|| match actual {
                Some(actual) => format!("{path} is {actual}"),
                None => format!("{path} does not exist"),
            })
        }
        Check::OutputContains(text) => (!output.contains(text.as_str()))
            .then(|| format!("the output does not contain {text:?}")),
    }
}
