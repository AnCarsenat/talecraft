//! The standard rules: scripts for places, things, light and time that a scenario can have.
//!
//! The game never adds them by itself. A scenario that wants `/take` has its own copy of
//! `inventory.lua` in its `scripts/` folder, to read, change or delete. These are the
//! originals that get copied: by `talecraft rules add`, by Improvise, and by the
//! narrator's `mechanic` tool.

use serde_json::Value;

use crate::Scripts;

/// A standard rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    /// Its name; its file is `scripts/<name>.lua`.
    pub name: &'static str,
    /// What it brings, in a line.
    pub about: &'static str,
    /// The commands it defines.
    pub commands: &'static [&'static str],
    /// The Lua script.
    pub source: &'static str,
}

/// Every standard rule.
pub const ALL: [Rule; 4] = [
    Rule {
        name: "rooms",
        about: "Places and the ways between them: /look, /exits, /go (and /n, /s...), /travel.",
        commands: &["look", "exits", "go", "travel"],
        source: include_str!("../rules/rooms.lua"),
    },
    Rule {
        name: "inventory",
        about: "Things and carrying them: /inventory, /take, /drop, /examine.",
        commands: &["inventory", "take", "drop", "examine"],
        source: include_str!("../rules/inventory.lua"),
    },
    Rule {
        name: "light",
        about: "Lamps and torches for dark rooms: /light, /extinguish.",
        commands: &["light", "extinguish"],
        source: include_str!("../rules/light.lua"),
    },
    Rule {
        name: "time",
        about: "Waiting, for when things happen as time passes: /wait.",
        commands: &["wait"],
        source: include_str!("../rules/time.lua"),
    },
];

impl Rule {
    /// Where it goes in a scenario.
    pub fn path(&self) -> String {
        format!("scripts/{}.lua", self.name)
    }

    /// As a script file: `(path, source)`.
    pub fn file(&self) -> (String, String) {
        (self.path(), self.source.to_owned())
    }
}

/// The rule of this name.
pub fn find(name: &str) -> Option<&'static Rule> {
    ALL.iter().find(|rule| rule.name == name)
}

/// The rule that brings this command.
pub fn with_command(command: &str) -> Option<&'static Rule> {
    ALL.iter().find(|rule| rule.commands.contains(&command))
}

/// All of them, as script files.
pub fn files() -> Vec<(String, String)> {
    ALL.iter().map(Rule::file).collect()
}

/// Rules for what a world has (rooms, items, lights, scripts that count time) while no
/// script brings any of their commands. Something to tell the author about; the game
/// doesn't act on it.
pub fn missing(world: &Value, files: &[(String, String)]) -> Vec<&'static Rule> {
    let scripts = Scripts::load(files.to_vec());
    let has = |rule: &Rule| {
        let mut commands = scripts.inner.commands.iter();
        commands.any(|c| rule.commands.contains(&c.spec.name.as_str()))
    };
    let some = |key: &str| {
        let map = world.get(key).and_then(Value::as_object);
        map.into_iter().flatten()
    };
    let held = |(_, room): (&String, &Value)| {
        let items = room.get("items").and_then(Value::as_array);
        items.is_some_and(|items| !items.is_empty())
    };
    let useful = |rule: &Rule| match rule.name {
        "rooms" => some("rooms").next().is_some(),
        "inventory" => some("items").next().is_some() || some("rooms").any(held),
        "light" => some("items").any(|(_, item)| item["light"] == Value::Bool(true)),
        _ => !scripts.inner.turns.is_empty(),
    };
    ALL.iter()
        .filter(|rule| useful(rule) && !has(rule))
        .collect()
}
