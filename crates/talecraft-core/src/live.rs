//! Mechanics written while the game runs (SPEC §6.5).
//!
//! A live mechanic's source is part of the game state, at `/world/scripts/<name>`. The
//! game rebuilds its mechanics whenever that changes, so undo, branches and saves carry
//! live mechanics without any extra work. A live mechanic named like one of the
//! scenario's script files (`guard` for `scripts/guard.lua`) replaces it in this game;
//! an empty source turns it off. The files themselves are never touched.

use serde_json::{Value, json};

use crate::game::Game;
use crate::state::{Change, State};
use crate::world::Mechanics;

/// Where live sources are kept.
pub(crate) const PATH: &str = "/world/scripts";
/// The longest source accepted: far more than a mechanic needs.
const MAX_SOURCE: usize = 64 * 1024;

/// Turns script files into mechanics. The core knows no script language; the frontend
/// brings one (`talecraft-script`'s `LuaHost`).
pub trait ScriptHost {
    /// Loads `(path, source)` files, in order. The errors name their file; the other
    /// files still load.
    fn load(&self, files: Vec<(String, String)>) -> (Mechanics, Vec<String>);
}

/// A mechanic from a script, as `!mechanics` and the narrator list it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptInfo {
    /// Its name: the file name without `.lua`.
    pub name: String,
    /// Its file (for a live one, the file it would be kept as).
    pub path: String,
    /// Written in this game, not (or not only) in the scenario.
    pub live: bool,
    /// Why it is off, if it broke.
    pub problem: Option<String>,
}

/// The game's scripts: the scenario's files, and the live sources last loaded.
pub(crate) struct Scripting {
    host: Box<dyn ScriptHost>,
    files: Vec<(String, String)>,
    loaded: Value,
    errors: Vec<String>,
}

fn stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".lua").unwrap_or(file)
}

impl Scripting {
    /// The file a script is, or would be kept as.
    fn path_of(&self, name: &str) -> String {
        self.files
            .iter()
            .find(|(path, _)| stem(path) == name)
            .map_or_else(|| format!("scripts/{name}.lua"), |(path, _)| path.clone())
    }

    /// The scenario's files with the live sources over them, in path order.
    fn merged(&self, live: &Value) -> Vec<(String, String)> {
        let mut files = self.files.clone();
        for (name, source) in live.as_object().into_iter().flatten() {
            let source = source.as_str().unwrap_or_default().to_owned();
            match files.iter_mut().find(|(path, _)| stem(path) == name) {
                Some(file) => file.1 = source,
                None => files.push((self.path_of(name), source)),
            }
        }
        files.retain(|(_, source)| !source.is_empty());
        files.sort();
        files
    }
}

fn live_sources(state: &State) -> Value {
    state.get(PATH).cloned().unwrap_or_else(|| json!({}))
}

impl Game {
    /// A game whose mechanics come from scripts: the scenario's `(path, source)` files,
    /// and any written while playing.
    pub fn with_scripts(
        state: State,
        host: Box<dyn ScriptHost>,
        files: Vec<(String, String)>,
    ) -> Self {
        let mut game = Game::new(state);
        game.scripting = Some(Scripting {
            host,
            files,
            loaded: Value::Null, // anything but the state's, so the first sync loads
            errors: Vec::new(),
        });
        game.sync_scripts();
        game
    }

    /// Replaces the scenario's script files (after editing them) and loads them.
    pub fn set_script_files(&mut self, files: Vec<(String, String)>) {
        if let Some(scripting) = &mut self.scripting {
            scripting.files = files;
            scripting.loaded = Value::Null;
        }
        self.sync_scripts();
    }

    /// Whether mechanics can be written while playing.
    pub fn can_script(&self) -> bool {
        self.scripting.is_some()
    }

    /// Problems found while loading the scripts, each naming its file.
    pub fn script_errors(&self) -> &[String] {
        self.scripting.as_ref().map_or(&[], |s| &s.errors)
    }

    /// Rebuilds the mechanics if the live sources changed: written, undone, loaded...
    pub(crate) fn sync_scripts(&mut self) {
        let live = live_sources(&self.state);
        if let Some(scripting) = &mut self.scripting
            && scripting.loaded != live
        {
            let (mechanics, errors) = scripting.host.load(scripting.merged(&live));
            scripting.loaded = live;
            scripting.errors = errors;
            self.mechanics = mechanics;
        }
    }

    /// Every script in play, by name.
    pub fn list_mechanics(&self) -> Vec<ScriptInfo> {
        let Some(scripting) = &self.scripting else {
            return Vec::new();
        };
        let broken = self.mechanics.problems();
        let mut list: Vec<ScriptInfo> = scripting
            .merged(&scripting.loaded)
            .into_iter()
            .map(|(path, _)| {
                let name = stem(&path).to_owned();
                ScriptInfo {
                    live: scripting.loaded.get(&name).is_some(),
                    problem: broken
                        .iter()
                        .find(|(file, _)| *file == path)
                        .map(|(_, problem)| problem.clone())
                        .or_else(|| {
                            scripting
                                .errors
                                .iter()
                                .find(|e| e.starts_with(&format!("{path}:")))
                                .cloned()
                        }),
                    name,
                    path,
                }
            })
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    /// A script's source, as it is in play.
    pub fn read_mechanic(&self, name: &str) -> Option<String> {
        let scripting = self.scripting.as_ref()?;
        scripting
            .merged(&scripting.loaded)
            .into_iter()
            .find(|(path, _)| stem(path) == name)
            .map(|(_, source)| source)
    }

    /// Adds or replaces a live mechanic. It must load without errors, and its turn
    /// hooks, panels and context must run on a copy of the game as it is now; if not,
    /// nothing changes and the error says why. Returns what it adds, and the change,
    /// which belongs to the turn (pass it to [`Game::record_turn`]).
    pub fn write_mechanic(
        &mut self,
        player: &str,
        name: &str,
        source: &str,
    ) -> Result<(String, Change), String> {
        let Some(scripting) = &self.scripting else {
            return Err("this game can't run scripts".to_owned());
        };
        let name_ok = !name.is_empty()
            && name.len() <= 40
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
        if !name_ok {
            return Err(format!(
                "`{name}` can't be a mechanic's name: use lowercase letters, digits, - and _"
            ));
        }
        if source.trim().is_empty() || source.len() > MAX_SOURCE {
            return Err(format!(
                "the source must be 1 to {MAX_SOURCE} bytes (remove a mechanic to turn it off)"
            ));
        }
        let path = scripting.path_of(name);
        let errors_before = scripting.errors.clone();
        let names = |mechanics: &Mechanics| -> Vec<String> {
            let commands = mechanics.commands().into_iter();
            let commands = commands.map(|c| format!("/{}", c.syntax));
            commands
                .chain(
                    mechanics
                        .tools()
                        .into_iter()
                        .map(|t| format!("tool {}", t.name)),
                )
                .collect()
        };
        let names_before = names(&self.mechanics);

        let change = self.set_live(name, Some(source))?;
        let mut problems: Vec<String> = self
            .script_errors()
            .iter()
            .filter(|e| !errors_before.contains(e))
            .cloned()
            .collect();
        if problems.is_empty() {
            let mut copy = self.state.clone();
            self.mechanics.end_turn(&mut copy, player);
            self.mechanics.panels(&copy, player);
            self.mechanics.canvas(&copy, player);
            self.mechanics.tick(&mut copy, player);
            self.mechanics.context(&copy, player);
            let broken = self.mechanics.problems().into_iter();
            problems.extend(broken.filter(|(f, _)| *f == path).map(|(_, p)| p));
        }
        if !problems.is_empty() {
            self.revert_unlogged(&[change]);
            return Err(problems.join("; "));
        }
        let added: Vec<String> = names(&self.mechanics)
            .into_iter()
            .filter(|n| !names_before.contains(n))
            .collect();
        let summary = if added.is_empty() {
            format!("`{name}` is in play")
        } else {
            format!("`{name}` is in play; new: {}", added.join(", "))
        };
        Ok((summary, change))
    }

    /// Turns a mechanic off in this game: a live one is removed, one of the scenario's
    /// is overridden with nothing. Returns the change, which belongs to the turn.
    pub fn remove_mechanic(&mut self, name: &str) -> Result<Change, String> {
        if !self.list_mechanics().iter().any(|m| m.name == name) {
            return Err(format!("there is no mechanic `{name}`"));
        }
        let in_scenario = self
            .scripting
            .as_ref()
            .is_some_and(|s| s.files.iter().any(|(path, _)| stem(path) == name));
        self.set_live(name, in_scenario.then_some(""))
    }

    fn set_live(&mut self, name: &str, source: Option<&str>) -> Result<Change, String> {
        let path = format!("{PATH}/{name}");
        let change = match source {
            Some(source) => self.state.set(&path, json!(source)),
            None => self.state.remove(&path),
        }
        .map_err(|e| e.to_string())?;
        self.sync_scripts();
        Ok(change)
    }

    /// The live sources as scenario files, to keep them for good: `(path, source)`.
    /// An empty source means the file was turned off.
    pub fn live_files(&self) -> Vec<(String, String)> {
        let Some(scripting) = &self.scripting else {
            return Vec::new();
        };
        let mut files: Vec<(String, String)> = scripting
            .loaded
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, source)| {
                let source = source.as_str().unwrap_or_default().to_owned();
                (scripting.path_of(name), source)
            })
            .collect();
        files.sort();
        files
    }

    /// Takes the live mechanics as the scenario's own, after their files were written:
    /// they leave the game state, as one logged turn.
    pub fn adopt_live(&mut self, player: &str) {
        if let Some(scripting) = &mut self.scripting {
            scripting.files = scripting.merged(&scripting.loaded);
        }
        if self.state.get(PATH).is_some()
            && let Ok(change) = self.state.remove(PATH)
        {
            self.record_turn(player, "!keep", "Kept the mechanics.", vec![change]);
        }
        self.sync_scripts();
    }

    /// `!mechanics`: the list for people.
    pub(crate) fn mechanics_text(&self) -> String {
        let list = self.list_mechanics();
        if list.is_empty() {
            return "No mechanics from scripts yet. Ask for one: `@ add a hunger mechanic`."
                .to_owned();
        }
        let mut lines: Vec<String> = list
            .iter()
            .map(|m| {
                let origin = if m.live { "this game" } else { "scenario" };
                let mut line = format!("{:<20} {origin:<10} {}", m.name, m.path);
                if let Some(problem) = &m.problem {
                    line.push_str(&format!("\n    off: {problem}"));
                }
                line
            })
            .collect();
        if list.iter().any(|m| m.live) {
            lines.push("`!keep` saves this game's mechanics into the scenario.".to_owned());
        }
        lines.join("\n")
    }
}
