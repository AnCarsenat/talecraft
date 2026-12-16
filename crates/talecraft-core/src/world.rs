//! Built-in world mechanics and their commands (SPEC §6.2, §8.1).
//!
//! State conventions (seeded from docs' `data:` blocks):
//!
//! | Path | Shape |
//! |---|---|
//! | `/world/start` | the room players start in (optional if there is only one room) |
//! | `/world/rooms/<id>` | `{ name?, desc?, exits?: { <direction>: <room id> }, ways?: { <direction>: <text> }, items?: [<item id>], dark? }` |
//! | `/world/items/<id>` | `{ name?, aliases?: [..], desc?, portable? (default true), light?, lit? }` |
//! | `/players/<id>` | `{ location: <room id>, inventory: [<item id>] }` |
//!
//! Commands are deterministic: the same state and input always give the same result and
//! the same [`Change`]s, which is what undo, branches and walkthrough tests rely on.

use serde_json::{Value, json};

use crate::game::Panel;
use crate::state::{Change, State, StateError};

/// What running a command did.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandResult {
    /// It happened. `changes` undo it when reverted in reverse order.
    Done {
        /// The deterministic message to show.
        text: String,
        /// The state changes, in order.
        changes: Vec<Change>,
        /// The item the command was about, if any (what "it" means next).
        subject: Option<String>,
    },
    /// It could not happen. Nothing changed.
    Refused {
        /// Why.
        text: String,
    },
    /// The command needs a choice first (disambiguation). Nothing changed.
    Ask {
        /// The question.
        text: String,
        /// The ids to choose from.
        choices: Vec<String>,
    },
    /// No mechanic has this command.
    Unknown,
}

/// A command a mechanic provides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// Canonical name, typed as `/name`.
    pub name: String,
    /// Other names (`l` for `look`).
    pub aliases: Vec<String>,
    /// Usage, e.g. `take <item>`.
    pub syntax: String,
    /// One line of help.
    pub help: String,
}

impl CommandSpec {
    /// A spec from plain strings.
    pub fn new(name: &str, aliases: &[&str], syntax: &str, help: &str) -> Self {
        CommandSpec {
            name: name.to_owned(),
            aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
            syntax: syntax.to_owned(),
            help: help.to_owned(),
        }
    }

    fn answers_to(&self, command: &str) -> bool {
        self.name == command || self.aliases.iter().any(|a| a == command)
    }
}

/// A tool a mechanic offers the narrator (SPEC §13): name, description for the model,
/// and the JSON Schema of its arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolDef {
    /// The tool's name, e.g. `raise_alarm`.
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// JSON Schema of its arguments.
    pub parameters: Value,
}

/// A bundle of state, rules and commands (SPEC §6). Built-in mechanics implement it
/// in Rust; scenario scripts implement it through Lua (`talecraft-script`).
pub trait Mechanic {
    /// The mechanic's name, e.g. `inventory`.
    fn name(&self) -> &'static str;
    /// The commands it provides.
    fn commands(&self) -> Vec<CommandSpec>;
    /// Runs one of its commands (by canonical name).
    fn run(&self, ctx: &mut Ctx<'_>, command: &str, args: &str) -> CommandResult;
    /// Tools it offers the narrator. None by default.
    fn tools(&self) -> Vec<ToolDef> {
        Vec::new()
    }
    /// Runs one of its tools with JSON arguments.
    fn call_tool(&self, ctx: &mut Ctx<'_>, name: &str, args: &Value) -> CommandResult {
        let _ = (ctx, name, args);
        CommandResult::Unknown
    }
    /// Runs when a turn ends (time passes): hunger, poison, clocks. Returns lines to
    /// show the player. Nothing by default.
    fn on_turn(&self, ctx: &mut Ctx<'_>) -> Vec<String> {
        let _ = ctx;
        Vec::new()
    }
    /// What broke while playing and is off now: `(file, problem)`.
    fn problems(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// Whether something happens as time passes: then `/wait` makes sense.
    fn keeps_time(&self) -> bool {
        false
    }
    /// Side panels for the player. Works on a copy of the state: writes are lost.
    fn panels(&self, ctx: &mut Ctx<'_>) -> Vec<Panel> {
        let _ = ctx;
        Vec::new()
    }
    /// Lines about the current situation for the narrator. Works on a copy of the
    /// state: writes are lost.
    fn context(&self, ctx: &mut Ctx<'_>) -> Vec<String> {
        let _ = ctx;
        Vec::new()
    }
}

/// Mixins on commands (SPEC §6.3): code that runs around every command.
pub trait CommandHooks {
    /// Runs before a command (by canonical name). `Some(result)` stops it: a refusal
    /// blocks it, a `Done` replaces it.
    fn before(&self, ctx: &mut Ctx<'_>, command: &str, args: &str) -> Option<CommandResult>;
    /// Runs after a command that happened, and may rewrite its reply.
    fn after(&self, ctx: &mut Ctx<'_>, command: &str, args: &str, text: String) -> String;
}

/// What a command may touch: the state, for one player, with every write recorded.
pub struct Ctx<'a> {
    /// The game state.
    pub state: &'a mut State,
    /// The player running the command.
    pub player: &'a str,
    changes: Vec<Change>,
    subject: Option<String>,
}

impl Ctx<'_> {
    /// Writes a value and records the change.
    pub fn set(&mut self, path: &str, value: Value) -> Result<(), StateError> {
        let change = self.state.set(path, value)?;
        self.changes.push(change);
        Ok(())
    }

    /// Removes a value and records the change. Nothing there is fine.
    pub fn remove(&mut self, path: &str) -> Result<(), StateError> {
        if self.state.get(path).is_some() {
            let change = self.state.remove(path)?;
            self.changes.push(change);
        }
        Ok(())
    }

    /// Moves an item, wherever it is, to the player (`player`), to a room (its id), or
    /// out of the world (`None`).
    pub fn move_item(&mut self, item: &str, to: Option<&str>) -> Result<(), String> {
        let target = match to {
            None => None,
            Some("player") => Some(format!("/players/{}/inventory", self.player)),
            Some(id) if room(self.state, id).is_some() => Some(format!("/world/rooms/{id}/items")),
            Some(id) => return Err(format!("there is no room `{id}` to move `{item}` to")),
        };
        let mut lists = Vec::new();
        for (root, list) in [("/world/rooms", "items"), ("/players", "inventory")] {
            if let Some(owners) = self.state.get(root).and_then(Value::as_object) {
                lists.extend(owners.keys().map(|id| format!("{root}/{id}/{list}")));
            }
        }
        for path in lists {
            let held = id_list(self.state.get(&path));
            if held.iter().any(|i| i == item) {
                let rest: Vec<String> = held.into_iter().filter(|i| i != item).collect();
                self.set(&path, json!(rest)).map_err(|e| e.to_string())?;
            }
        }
        if let Some(path) = target {
            let mut held = id_list(self.state.get(&path));
            held.push(item.to_owned());
            self.set(&path, json!(held)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// How many changes are recorded so far, for [`Ctx::roll_back`].
    pub fn mark(&self) -> usize {
        self.changes.len()
    }

    /// Undoes the changes recorded after `mark`.
    pub fn roll_back(&mut self, mark: usize) {
        while self.changes.len() > mark {
            if let Some(change) = self.changes.pop() {
                // Reverting a change this context just applied cannot fail.
                let _ = self.state.revert(&change);
            }
        }
    }

    /// Finishes successfully with a message and the recorded changes.
    pub fn done(&mut self, text: impl Into<String>) -> CommandResult {
        CommandResult::Done {
            text: text.into(),
            changes: std::mem::take(&mut self.changes),
            subject: self.subject.take(),
        }
    }

    /// Rolls a skill check (d100 against `chance` percent), recording the change.
    pub fn check(&mut self, chance: u32) -> Result<crate::dice::Check, String> {
        let (check, change) = crate::dice::check(self.state, chance)?;
        self.changes.push(change);
        Ok(check)
    }

    /// Rolls dice (e.g. `2d6+1`) with the game's seeded RNG, recording the change.
    pub fn roll(&mut self, expression: &str) -> Result<i64, String> {
        let dice = crate::dice::Dice::parse(expression)?;
        let (roll, change) = crate::dice::roll(self.state, &dice).map_err(|e| e.to_string())?;
        self.changes.push(change);
        Ok(roll.total)
    }

    /// Where the player is.
    pub fn location(&self) -> Option<String> {
        location(self.state, self.player)
    }

    /// Whether the player carries the item with this id.
    pub fn has(&self, item: &str) -> bool {
        inventory(self.state, self.player).iter().any(|i| i == item)
    }

    /// Undoes the changes made so far, then refuses with a message.
    pub fn fail(&mut self, text: impl Into<String>) -> CommandResult {
        for change in self.changes.drain(..).rev() {
            // Reverting a change this context just applied cannot fail.
            let _ = self.state.revert(&change);
        }
        CommandResult::Refused { text: text.into() }
    }
}

/// Whether any item is in a room or in someone's hands.
fn any_item_about(state: &State) -> bool {
    let some = |root: &str, list: &str| {
        let owners = state.get(root).and_then(Value::as_object);
        let mut owners = owners.into_iter().flatten();
        owners.any(|(_, owner)| !id_list(owner.get(list)).is_empty())
    };
    some("/world/rooms", "items") || some("/players", "inventory")
}

/// How many of a game's mechanics are built in: they come first.
const BUILT_IN: usize = 3;

/// The set of mechanics in a game, and command dispatch.
pub struct Mechanics {
    list: Vec<Box<dyn Mechanic>>,
    hooks: Option<Box<dyn CommandHooks>>,
}

impl Mechanics {
    /// The built-in mechanics: `rooms`, `inventory` and `flags`.
    pub fn builtin() -> Self {
        Self::with(Vec::new(), None)
    }

    /// The built-in mechanics, then `extra` ones (e.g. from scripts), with optional
    /// command hooks (mixins). Built-in commands win a name clash.
    pub fn with(extra: Vec<Box<dyn Mechanic>>, hooks: Option<Box<dyn CommandHooks>>) -> Self {
        let mut list: Vec<Box<dyn Mechanic>> =
            vec![Box::new(Rooms), Box::new(Inventory), Box::new(Flags)];
        list.extend(extra);
        Mechanics { list, hooks }
    }

    /// Every command, with the mechanic that provides it.
    pub fn commands(&self) -> Vec<(&'static str, CommandSpec)> {
        self.list
            .iter()
            .flat_map(|m| m.commands().into_iter().map(move |c| (m.name(), c)))
            .collect()
    }

    /// The scenario's own commands (from its scripts) that are on offer.
    pub fn own_commands(&self, state: &State) -> Vec<CommandSpec> {
        self.offered(state, false)
    }

    /// The built-in commands this scenario has: those its world uses, or asks for.
    pub fn built_in_commands(&self, state: &State) -> Vec<CommandSpec> {
        self.offered(state, true)
    }

    fn offered(&self, state: &State, built_in: bool) -> Vec<CommandSpec> {
        let list = self.list.iter().enumerate();
        list.filter(|(at, _)| (*at < BUILT_IN) == built_in)
            .flat_map(|(at, m)| m.commands().into_iter().map(move |spec| (at, spec)))
            // One of the scenario's own replaces the built-in one of its name.
            .filter(|(at, spec)| self.find(&spec.name).is_some_and(|(found, _)| found == *at))
            .filter(|(at, spec)| self.has_command(state, *at, &spec.name))
            .map(|(_, spec)| spec)
            .collect()
    }

    /// The mechanic that answers to a command, and the command. The scenario's own come
    /// first by name, then the built-in ones by name or alias, then its own aliases.
    fn find(&self, command: &str) -> Option<(usize, CommandSpec)> {
        let all = || {
            let list = self.list.iter().enumerate();
            list.flat_map(|(at, m)| m.commands().into_iter().map(move |spec| (at, spec)))
        };
        all()
            .find(|(at, spec)| *at >= BUILT_IN && spec.name == command)
            .or_else(|| all().find(|(at, spec)| *at < BUILT_IN && spec.name == command))
            .or_else(|| all().find(|(_, spec)| spec.answers_to(command)))
    }

    /// Whether this scenario has a command: as it says under `commands`, or else if it
    /// is its own, or its world has a use for it.
    fn has_command(&self, state: &State, mechanic: usize, name: &str) -> bool {
        if let Some(said) = flag(state.get("/world/commands"), name) {
            return said;
        }
        if mechanic >= BUILT_IN {
            return true;
        }
        let filled = |path: &str| {
            let value = state.get(path).and_then(Value::as_object);
            value.is_some_and(|object| !object.is_empty())
        };
        match name {
            "wait" => self.list.iter().any(|m| m.keeps_time()),
            "inventory" | "take" | "drop" | "examine" => {
                filled("/world/items") || any_item_about(state)
            }
            "light" | "extinguish" => {
                let items = state.get("/world/items").and_then(Value::as_object);
                let mut items = items.into_iter().flatten();
                items.any(|(_, item)| flag(Some(item), "light") == Some(true))
            }
            _ => filled("/world/rooms"),
        }
    }

    /// Every tool the mechanics offer the narrator.
    pub fn tools(&self) -> Vec<ToolDef> {
        self.list.iter().flat_map(|m| m.tools()).collect()
    }

    /// Ends a turn: every mechanic's [`Mechanic::on_turn`], in order. Returns the lines
    /// to show and the changes made.
    pub fn end_turn(&self, state: &mut State, player: &str) -> (Vec<String>, Vec<Change>) {
        let mut ctx = Ctx {
            state,
            player,
            changes: Vec::new(),
            subject: None,
        };
        let lines = self.list.iter().flat_map(|m| m.on_turn(&mut ctx)).collect();
        (lines, ctx.changes)
    }

    /// What broke while playing and is off now: `(file, problem)`.
    pub fn problems(&self) -> Vec<(String, String)> {
        self.list.iter().flat_map(|m| m.problems()).collect()
    }

    /// The mechanics' side panels. Runs on a copy of the state, so it changes nothing.
    pub fn panels(&self, state: &State, player: &str) -> Vec<Panel> {
        let mut copy = state.clone();
        let mut ctx = Ctx {
            state: &mut copy,
            player,
            changes: Vec::new(),
            subject: None,
        };
        self.list.iter().flat_map(|m| m.panels(&mut ctx)).collect()
    }

    /// What the mechanics tell the narrator about now. Runs on a copy of the state.
    pub fn context(&self, state: &State, player: &str) -> Vec<String> {
        let mut copy = state.clone();
        let mut ctx = Ctx {
            state: &mut copy,
            player,
            changes: Vec::new(),
            subject: None,
        };
        self.list.iter().flat_map(|m| m.context(&mut ctx)).collect()
    }

    /// Runs a mechanic's tool for a player, recording its changes.
    pub fn call_tool(
        &self,
        state: &mut State,
        player: &str,
        name: &str,
        args: &Value,
    ) -> CommandResult {
        for mechanic in &self.list {
            if mechanic.tools().iter().any(|t| t.name == name) {
                let mut ctx = Ctx {
                    state,
                    player,
                    changes: Vec::new(),
                    subject: None,
                };
                return mechanic.call_tool(&mut ctx, name, args);
            }
        }
        CommandResult::Unknown
    }

    /// The spec of a command, by name or alias, if the scenario has it.
    pub fn spec(&self, state: &State, command: &str) -> Option<CommandSpec> {
        let (at, spec) = self.find(command)?;
        self.has_command(state, at, &spec.name).then_some(spec)
    }

    /// Whether there is a command or alias of this name at all, in this scenario or not.
    pub fn knows(&self, command: &str) -> Option<CommandSpec> {
        self.find(command).map(|(_, spec)| spec)
    }

    /// Runs a command for a player, with the hooks around it. Direction shortcuts
    /// (`n`, `north`...) mean `go`.
    pub fn run(&self, state: &mut State, player: &str, command: &str, args: &str) -> CommandResult {
        let name = match canonical_direction(command) {
            Some(_) if args.is_empty() && self.own(command).is_none() => "go",
            _ => command,
        };
        match self.spec(state, name) {
            Some(_) => self.run_any(state, player, command, args),
            None => CommandResult::Unknown,
        }
    }

    /// The scenario's own command of exactly this name.
    fn own(&self, name: &str) -> Option<CommandSpec> {
        self.find(name)
            .filter(|(at, spec)| *at >= BUILT_IN && spec.name == name)
            .map(|(_, spec)| spec)
    }

    /// [`Mechanics::run`], also for commands this scenario doesn't have: the engine
    /// describes the room and the inventory with them.
    pub(crate) fn run_any(
        &self,
        state: &mut State,
        player: &str,
        command: &str,
        args: &str,
    ) -> CommandResult {
        let (command, args) = match canonical_direction(command) {
            Some(direction) if args.is_empty() && self.own(command).is_none() => ("go", direction),
            _ => (command, args),
        };
        let args = args.trim();
        let Some((at, spec)) = self.find(command) else {
            return CommandResult::Unknown;
        };
        let mechanic = &self.list[at];
        let built_in = at < BUILT_IN;
        // Mixins see one name per exit: `/go e`, `/e` and `/go to the bridge` are all
        // "east" when the bridge lies east, so a guard on "east" holds.
        let exit = match spec.name.as_str() {
            "go" if built_in => find_exit(state, player, args).ok(),
            _ => None,
        };
        let args = exit.as_deref().unwrap_or(args);
        if built_in && spec.name == "travel" {
            return self.travel(state, player, args);
        }
        let mut ctx = Ctx {
            state,
            player,
            changes: Vec::new(),
            subject: None,
        };
        if let Some(hooks) = &self.hooks
            && let Some(result) = hooks.before(&mut ctx, &spec.name, args)
        {
            return result;
        }
        match mechanic.run(&mut ctx, &spec.name, args) {
            CommandResult::Done {
                text,
                changes,
                subject,
            } => match &self.hooks {
                None => CommandResult::Done {
                    text,
                    changes,
                    subject,
                },
                Some(hooks) => {
                    // The hook may record more changes: keep them with the command's.
                    ctx.changes = changes;
                    let text = hooks.after(&mut ctx, &spec.name, args, text);
                    CommandResult::Done {
                        text,
                        changes: std::mem::take(&mut ctx.changes),
                        subject,
                    }
                }
            },
            other => other,
        }
    }
}

impl Mechanics {
    /// `/travel`: walks the route one `go` at a time, so whatever guards a way (mixins
    /// on `go`) guards it here too. Stops where a step is refused.
    fn travel(&self, state: &mut State, player: &str, args: &str) -> CommandResult {
        let mut ctx = Ctx {
            state,
            player,
            changes: Vec::new(),
            subject: None,
        };
        if let Some(hooks) = &self.hooks
            && let Some(result) = hooks.before(&mut ctx, "travel", args)
        {
            return result;
        }
        let steps = match plan_travel(ctx.state, player, args) {
            Ok(steps) => steps,
            Err(text) => return ctx.fail(text),
        };
        let mut walked = Vec::new();
        let mut text = String::new();
        let mut refused = None;
        for step in &steps {
            match self.run(ctx.state, player, "go", step) {
                CommandResult::Done {
                    text: here,
                    changes,
                    ..
                } => {
                    ctx.changes.extend(changes);
                    walked.push(by_way_of(step));
                    text = here;
                }
                CommandResult::Refused { text } | CommandResult::Ask { text, .. } => {
                    refused = Some(text);
                    break;
                }
                CommandResult::Unknown => break,
            }
        }
        let Some((last, rest)) = walked.split_last() else {
            return ctx.fail(refused.unwrap_or_else(|| "You can't go that way.".to_owned()));
        };
        let path = if rest.is_empty() {
            last.clone()
        } else {
            format!("{}, then {last}", rest.join(", "))
        };
        let mut text = format!("You go {path}.\n\n{text}");
        if let Some(refused) = refused {
            text.push_str(&format!("\n\n{refused}"));
        }
        if let Some(hooks) = &self.hooks {
            text = hooks.after(&mut ctx, "travel", args, text);
        }
        ctx.done(text)
    }
}

/// How a step reads in a sentence: `north`, or `to the bridge`.
fn by_way_of(exit: &str) -> String {
    match canonical_direction(exit) {
        Some(direction) => direction.to_owned(),
        None => format!("to the {}", humanize(exit)),
    }
}

/// Puts a player in the start room with nothing in hand.
///
/// A world with no rooms at all (a story-only scenario) is fine: the player just has no
/// location.
pub fn start_player(state: &mut State, player: &str) -> Result<Vec<Change>, String> {
    let rooms = state.get("/world/rooms").and_then(Value::as_object);
    let has_rooms = rooms.is_some_and(|r| !r.is_empty());
    if !has_rooms && state.get("/world/start").is_none() {
        let change = state
            .set(&format!("/players/{player}"), json!({ "inventory": [] }))
            .map_err(|e| e.to_string())?;
        return Ok(vec![change]);
    }
    let start = match state.get("/world/start").and_then(Value::as_str) {
        Some(start) => start.to_owned(),
        None => match rooms {
            Some(rooms) if rooms.len() == 1 => rooms.keys().next().cloned().unwrap_or_default(),
            _ => {
                return Err(
                    "no start room: add `start: <room id>` to the `data:` of a map doc".to_owned(),
                );
            }
        },
    };
    if state.get(&format!("/world/rooms/{start}")).is_none() {
        return Err(format!("the start room `{start}` is not in /world/rooms"));
    }
    let change = state
        .set(
            &format!("/players/{player}"),
            json!({ "location": start, "inventory": [] }),
        )
        .map_err(|e| e.to_string())?;
    Ok(vec![change])
}

// ---------------------------------------------------------------------------------
// Reading the world

const DIRECTIONS: [(&str, &str); 12] = [
    ("n", "north"),
    ("s", "south"),
    ("e", "east"),
    ("w", "west"),
    ("ne", "northeast"),
    ("nw", "northwest"),
    ("se", "southeast"),
    ("sw", "southwest"),
    ("u", "up"),
    ("d", "down"),
    ("in", "in"),
    ("out", "out"),
];

fn canonical_direction(word: &str) -> Option<&'static str> {
    let word = word.trim().to_lowercase();
    DIRECTIONS
        .iter()
        .find(|(short, long)| word == *short || word == *long)
        .map(|(_, long)| *long)
}

fn location(state: &State, player: &str) -> Option<String> {
    state
        .get(&format!("/players/{player}/location"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn room<'s>(state: &'s State, room: &str) -> Option<&'s Value> {
    state.get(&format!("/world/rooms/{room}"))
}

fn id_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn room_items(state: &State, room_id: &str) -> Vec<String> {
    id_list(room(state, room_id).and_then(|r| r.get("items")))
}

fn inventory(state: &State, player: &str) -> Vec<String> {
    id_list(state.get(&format!("/players/{player}/inventory")))
}

fn item<'s>(state: &'s State, id: &str) -> Option<&'s Value> {
    state.get(&format!("/world/items/{id}"))
}

/// What could follow a world command, for autocompletion: `(name, where)` pairs, e.g.
/// `("brass lamp", "here")` for `take`. Only what the player can see or carries.
pub fn argument_candidates(state: &State, player: &str, command: &str) -> Vec<(String, String)> {
    let here = location(state, player);
    let seen_here = || -> Vec<String> {
        match &here {
            Some(room) if can_see(state, player) => room_items(state, room),
            _ => Vec::new(),
        }
    };
    let named = |ids: Vec<String>, place: &str| -> Vec<(String, String)> {
        ids.iter()
            .map(|id| (item_name(state, id), place.to_owned()))
            .collect()
    };
    let mut out = match command {
        "take" => named(seen_here(), "here"),
        "drop" => named(inventory(state, player), "carried"),
        "examine" | "light" | "extinguish" => {
            let mut all = named(inventory(state, player), "carried");
            all.extend(named(seen_here(), "here"));
            all
        }
        "travel" => visited(state, player)
            .iter()
            .map(|id| (room_name(state, id), "visited".to_owned()))
            .collect(),
        "go" => here
            .as_deref()
            .map(|id| ways(state, id))
            .unwrap_or_default()
            .into_iter()
            .map(|way| {
                let detail = way.text.or(way.place).unwrap_or_else(|| "exit".to_owned());
                (humanize(&way.name), detail)
            })
            .collect(),
        _ => Vec::new(),
    };
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

/// The full name of a direction (`n` gives `north`); other exit names unchanged.
pub fn direction_name(word: &str) -> String {
    canonical_direction(word).map_or_else(|| word.to_owned(), str::to_owned)
}

/// What the player can do right here with the built-in commands, ready to type: one line
/// per command.
pub(crate) fn possible_here(state: &State, player: &str, has: &[String]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut offer = |command: &str, what: Vec<String>| {
        if !what.is_empty() && has.iter().any(|name| name == command) {
            lines.push(format!("/{command} {}", what.join(", ")));
        }
    };
    let carried = inventory(state, player);
    // A story without rooms still has what is in your hands.
    let here = location(state, player).filter(|_| can_see(state, player));
    let seen = if let Some(here) = here {
        let ways = ways(state, &here).into_iter().map(|way| match way.place {
            Some(place) => format!("{} ({place})", humanize(&way.name)),
            None => humanize(&way.name),
        });
        offer("go", ways.collect());
        room_items(state, &here)
    } else {
        Vec::new()
    };
    let is = |id: &String, field: &str| flag(item(state, id), field);
    let names =
        |ids: Vec<&String>| sorted_names(state, &ids.into_iter().cloned().collect::<Vec<_>>());
    let both = || carried.iter().chain(&seen);
    let visible = visible(state, player);
    let lights = visible.iter();
    offer(
        "light",
        names(
            lights
                .filter(|id| is(id, "light") == Some(true) && is(id, "lit") != Some(true))
                .collect(),
        ),
    );
    offer(
        "take",
        names(
            seen.iter()
                .filter(|id| is(id, "portable") != Some(false))
                .collect(),
        ),
    );
    offer("examine", names(both().collect()));
    offer("drop", names(carried.iter().collect()));
    lines
}

/// The exits of the player's room for the side panel: `north: The hall`, `bridge`.
pub(crate) fn exit_lines(state: &State, player: &str) -> Vec<String> {
    let Some(here) = location(state, player) else {
        return Vec::new();
    };
    ways(state, &here)
        .into_iter()
        .map(|way| match way.place {
            Some(place) if canonical_direction(&way.name).is_some() => {
                format!("{}: {place}", way.name)
            }
            _ => humanize(&way.name),
        })
        .collect()
}

/// An item's display name: its `name`, or its id made readable.
pub fn display_name(state: &State, id: &str) -> String {
    item_name(state, id)
}

/// The fields rooms and items have. Others are allowed: scripts may use them.
const ROOM_FIELDS: [&str; 6] = ["name", "desc", "exits", "ways", "items", "dark"];
const ITEM_FIELDS: [&str; 6] = ["name", "desc", "aliases", "portable", "light", "lit"];

/// Fields one slip away from a known one, which is missing: `drak` for `dark`.
fn misspelled(what: &str, value: &Value, known: &[&str]) -> Vec<String> {
    let Some(fields) = value.as_object() else {
        return vec![format!("{what} should have fields, like `name` and `desc`")];
    };
    let slip = |field: &str| {
        known
            .iter()
            .find(|k| !fields.contains_key(**k) && one_slip(field, k))
    };
    fields
        .keys()
        .filter(|field| !known.contains(&field.as_str()))
        .filter_map(|field| {
            slip(field).map(|k| format!("{what} has a field `{field}`: did you mean `{k}`?"))
        })
        .collect()
}

/// Whether two words differ by one typo: a letter added, missing or changed, or two
/// neighbours swapped.
fn one_slip(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[start..], &b[start..]);
    let end = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[..a.len() - end], &b[..b.len() - end]);
    match (a, b) {
        ([x1, x2], [y1, y2]) => x1 == y2 && x2 == y1,
        _ => a.len() + b.len() > 0 && a.len() <= 1 && b.len() <= 1,
    }
}

/// Rooms no exit leads to, and items that are nowhere. Only worth a warning when no
/// script could open a way or hand an item over.
pub fn loose_ends(world: &Value) -> Vec<String> {
    let object = |key: &str| world.get(key).and_then(Value::as_object);
    let Some(rooms) = object("rooms") else {
        return Vec::new();
    };
    let exits = |room: &Value| -> Vec<String> {
        let exits = room.get("exits").and_then(Value::as_object);
        let targets = exits.into_iter().flatten();
        targets
            .filter_map(|(_, to)| to.as_str().map(str::to_owned))
            .collect()
    };
    let mut reached: Vec<String> = match world.get("start").and_then(Value::as_str) {
        Some(start) if rooms.contains_key(start) => vec![start.to_owned()],
        None if rooms.len() == 1 => rooms.keys().cloned().collect(),
        _ => return Vec::new(), // there is no start: that is the problem to fix first
    };
    let mut next = 0;
    while let Some(room) = reached.get(next).and_then(|id| rooms.get(id)) {
        for id in exits(room) {
            if rooms.contains_key(&id) && !reached.contains(&id) {
                reached.push(id);
            }
        }
        next += 1;
    }
    let placed: Vec<String> = rooms
        .values()
        .flat_map(|room| id_list(room.get("items")))
        .collect();
    let lost_rooms = rooms
        .keys()
        .filter(|id| !reached.contains(id))
        .map(|id| format!("no way leads to room `{id}`"));
    let lost_items = object("items")
        .into_iter()
        .flatten()
        .filter(|(id, _)| !placed.contains(id))
        .map(|(id, _)| format!("item `{id}` is in no room"));
    lost_rooms.chain(lost_items).collect()
}

/// Problems in a world that won't stop play but mislead players: exits to rooms that
/// don't exist, items nobody described, misspelled fields, a description naming a compass
/// direction the room has no exit for, and `ways` text for an exit that doesn't exist. Rooms in id order.
pub fn warnings(world: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let Some(rooms) = world.get("rooms").and_then(Value::as_object) else {
        return out;
    };
    let mut ids: Vec<&String> = rooms.keys().collect();
    ids.sort();
    let said = world.get("commands").and_then(Value::as_object);
    let built_in = Mechanics::builtin();
    for (name, _) in said.into_iter().flatten() {
        let known = built_in.commands();
        let near = known.iter().find(|(_, spec)| one_slip(name, &spec.name));
        if let (None, Some((_, spec))) = (built_in.knows(name), near) {
            out.push(format!(
                "`commands` names `{name}`: did you mean `{}`?",
                spec.name
            ));
        }
    }
    let items = world.get("items").and_then(Value::as_object);
    for (id, item) in items.into_iter().flatten() {
        out.extend(misspelled(&format!("item `{id}`"), item, &ITEM_FIELDS));
    }
    for id in ids {
        let room = &rooms[id];
        out.extend(misspelled(&format!("room `{id}`"), room, &ROOM_FIELDS));
        let targets = room.get("exits").and_then(Value::as_object);
        for (name, target) in targets.into_iter().flatten() {
            let target = target.as_str().unwrap_or_default();
            if !rooms.contains_key(target) {
                out.push(format!(
                    "room `{id}` exit `{name}` leads to `{target}`, which is not a room"
                ));
            }
        }
        if let Some(items) = items {
            for item in id_list(room.get("items")) {
                if !items.contains_key(&item) {
                    out.push(format!(
                        "room `{id}` holds `{item}`, which is not described under `items`"
                    ));
                }
            }
        }
        let exits: Vec<String> = room
            .get("exits")
            .and_then(Value::as_object)
            .map(|e| e.keys().map(|k| direction_name(k)).collect())
            .unwrap_or_default();
        let desc = room
            .get("desc")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let words: Vec<&str> = desc
            .split(|c: char| !c.is_ascii_alphabetic())
            .filter(|w| !w.is_empty())
            .collect();
        for (_, direction) in DIRECTIONS.iter().take(8) {
            if words.contains(direction) && !exits.iter().any(|e| e == direction) {
                out.push(format!(
                    "room `{id}` mentions `{direction}` but has no {direction} exit"
                ));
            }
        }
        if let Some(ways) = room.get("ways").and_then(Value::as_object) {
            let mut keys: Vec<&String> = ways.keys().collect();
            keys.sort();
            for key in keys {
                if !exits.contains(&direction_name(key)) {
                    out.push(format!(
                        "room `{id}` has `ways` text for `{key}`, which is not one of its exits"
                    ));
                }
            }
        }
    }
    out
}

/// An exit, as the player is told about it.
struct Way {
    /// Its name: a direction in full (`east`) or a place (`bridge`).
    name: String,
    /// What the scenario says about it, e.g. `over the rope bridge`.
    text: Option<String>,
    /// The name of the room it leads to.
    place: Option<String>,
}

/// A room's exits: compass order first, then the named ones.
fn ways(state: &State, room_id: &str) -> Vec<Way> {
    let here = room(state, room_id);
    let exits = here.and_then(|r| r.get("exits")).and_then(Value::as_object);
    let texts = here.and_then(|r| r.get("ways")).and_then(Value::as_object);
    let order = |dir: &str| {
        DIRECTIONS
            .iter()
            .position(|(_, long)| *long == dir)
            .unwrap_or(DIRECTIONS.len())
    };
    let mut ways: Vec<Way> = exits
        .into_iter()
        .flatten()
        .map(|(key, to)| {
            let name = direction_name(key);
            let text = texts.and_then(|w| {
                w.get(key)
                    .or_else(|| w.get(&name))
                    .and_then(Value::as_str)
                    .map(|t| t.trim().trim_end_matches('.').to_owned())
                    .filter(|t| !t.is_empty())
            });
            let place = to
                .as_str()
                .filter(|id| room(state, id).is_some())
                .map(|id| room_name(state, id));
            Way { name, text, place }
        })
        .collect();
    ways.sort_by(|a, b| (order(&a.name), &a.name).cmp(&(order(&b.name), &b.name)));
    ways
}

/// The ways out of a room as a sentence, from its `exits` and their `ways` text: "You
/// can go north, into the dark hall; or east (Ledge)." Exits named after places read as
/// they are: "You can go to the field of stones; or towards the bridge."
fn ways_out(state: &State, room_id: &str) -> Option<String> {
    let ways = ways(state, room_id);
    let described = ways.iter().any(|w| w.text.is_some());
    let words: Vec<String> = ways
        .into_iter()
        .map(|way| {
            let compass = canonical_direction(&way.name).is_some();
            match (way.text, way.place) {
                (Some(text), _) if compass => format!("{}, {text}", way.name),
                (Some(text), _) => text,
                (None, Some(place)) if compass => format!("{} ({place})", way.name),
                (None, _) => by_way_of(&way.name),
            }
        })
        .collect();
    let (comma, or) = if described {
        ("; ", "; or ")
    } else {
        (", ", " or ")
    };
    let list = match words.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{}{or}{last}", rest.join(comma)),
        None => return None,
    };
    Some(format!("You can go {list}."))
}

/// Words of movement that don't say where: "back to", "over towards".
const MOVING: [&str; 12] = [
    "to", "toward", "towards", "into", "onto", "through", "over", "along", "across", "for", "via",
    "by",
];

/// The exit a player means, by direction, by its name, or by words from its description
/// or from the name of the place it leads to ("to the bridge"). `Err` says what to show.
fn find_exit(state: &State, player: &str, wanted: &str) -> Result<String, String> {
    let Some(here) = location(state, player) else {
        return Err("You are nowhere at all.".to_owned());
    };
    let ways = ways(state, &here);
    let lost = |start: &str| match ways_out(state, &here) {
        _ if !can_see(state, player) => start.to_owned(),
        Some(ways) => format!("{start} {ways}"),
        None => format!("{start} There is no way out that you can see."),
    };
    let wanted = wanted.trim().to_lowercase();
    if let Some(direction) = canonical_direction(&wanted) {
        return match ways.into_iter().find(|w| w.name == direction) {
            Some(way) => Ok(way.name),
            None => Err(lost("You can't go that way.")),
        };
    }
    if let Some(way) = ways.iter().find(|w| w.name.to_lowercase() == wanted) {
        return Ok(way.name.clone());
    }
    let words: Vec<String> = noun_words(&wanted)
        .into_iter()
        .filter(|w| !MOVING.contains(&w.as_str()))
        .collect();
    if words.is_empty() {
        return Err(lost("Which way?"));
    }
    let matches: Vec<&Way> = ways
        .iter()
        .filter(|way| {
            let known = [
                Some(humanize(&way.name)),
                way.text.clone(),
                way.place.clone(),
            ];
            let known: Vec<String> = known
                .iter()
                .flatten()
                .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
                .map(str::to_lowercase)
                .collect();
            let of = |word: &String| {
                word.split(|c: char| !c.is_alphanumeric())
                    .filter(|w| !w.is_empty())
                    .all(|w| known.iter().any(|k| k == w))
            };
            words.iter().all(of)
        })
        .collect();
    match matches.as_slice() {
        [way] => Ok(way.name.clone()),
        [] => Err(lost("You can't go there from here.")),
        many => {
            let names: Vec<&str> = many.iter().map(|w| w.name.as_str()).collect();
            Err(format!("Which way: {}?", names.join(" or ")))
        }
    }
}

fn humanize(id: &str) -> String {
    id.replace(['_', '-'], " ")
}

fn item_name(state: &State, id: &str) -> String {
    item(state, id)
        .and_then(|i| i.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| humanize(id))
}

fn flag(value: Option<&Value>, key: &str) -> Option<bool> {
    value.and_then(|v| v.get(key)).and_then(Value::as_bool)
}

fn is_lit_light(state: &State, id: &str) -> bool {
    let item = item(state, id);
    flag(item, "light") == Some(true) && flag(item, "lit") == Some(true)
}

/// Whether the player can see: the room is not dark, or a lit light is here or carried.
fn can_see(state: &State, player: &str) -> bool {
    let Some(here) = location(state, player) else {
        return false;
    };
    if flag(room(state, &here), "dark") != Some(true) {
        return true;
    }
    inventory(state, player)
        .iter()
        .chain(room_items(state, &here).iter())
        .any(|id| is_lit_light(state, id))
}

fn sorted_names(state: &State, ids: &[String]) -> Vec<String> {
    let mut names: Vec<String> = ids.iter().map(|id| item_name(state, id)).collect();
    names.sort();
    names
}

fn describe_room(state: &State, player: &str) -> String {
    if !can_see(state, player) {
        return "It is pitch black. You can't see a thing.".to_owned();
    }
    let Some(here) = location(state, player) else {
        return "You are nowhere at all.".to_owned();
    };
    let room = room(state, &here);
    let mut lines = vec![
        room.and_then(|r| r.get("name"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| humanize(&here)),
    ];
    if let Some(desc) = room.and_then(|r| r.get("desc")).and_then(Value::as_str) {
        lines.push(desc.to_owned());
    }
    if let Some(ways) = ways_out(state, &here) {
        lines.push(ways);
    }
    let items = room_items(state, &here);
    if !items.is_empty() {
        lines.push(format!(
            "You see: {}.",
            sorted_names(state, &items).join(", ")
        ));
    }
    lines.join("\n")
}

// ---------------------------------------------------------------------------------
// Nouns

const ARTICLES: [&str; 4] = ["a", "an", "the", "some"];

fn noun_words(phrase: &str) -> Vec<String> {
    phrase
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|w| !ARTICLES.contains(&w.as_str()))
        .collect()
}

/// The phrase without articles, as the player would recognise it in a message.
fn noun_phrase(phrase: &str) -> String {
    noun_words(phrase).join(" ")
}

/// The one item among `candidates` that `phrase` names, if exactly one does. Used to
/// answer "Which do you mean...?" with a word.
pub fn match_item(state: &State, candidates: &[String], phrase: &str) -> Option<String> {
    match resolve(state, candidates, phrase) {
        Match::One(id) => Some(id),
        _ => None,
    }
}

enum Match {
    None,
    One(String),
    Many(Vec<String>),
}

/// Finds the items among `candidates` that `phrase` names. An item matches when every
/// word of the phrase is in its name, aliases or id; an exact full-name match wins.
///
/// `=id` names an item by its exact id (used for disambiguation answers and pronouns).
fn resolve(state: &State, candidates: &[String], phrase: &str) -> Match {
    if let Some(id) = phrase.trim().strip_prefix('=') {
        return if candidates.iter().any(|c| c == id) {
            Match::One(id.to_owned())
        } else {
            Match::None
        };
    }
    let words = noun_words(phrase);
    if words.is_empty() {
        return Match::None;
    }
    let mut found: Vec<String> = candidates
        .iter()
        .filter(|id| {
            let mut vocabulary: Vec<String> = noun_words(&item_name(state, id));
            vocabulary.extend(noun_words(&humanize(id)));
            if let Some(aliases) = item(state, id)
                .and_then(|i| i.get("aliases"))
                .and_then(Value::as_array)
            {
                for alias in aliases.iter().filter_map(Value::as_str) {
                    vocabulary.extend(noun_words(alias));
                }
            }
            words.iter().all(|w| vocabulary.contains(w))
        })
        .cloned()
        .collect();
    found.sort();
    found.dedup();
    match found.len() {
        0 => Match::None,
        1 => Match::One(found.remove(0)),
        _ => {
            let wanted = words.join(" ");
            let exact: Vec<String> = found
                .iter()
                .filter(|id| noun_phrase(&item_name(state, id)) == wanted)
                .cloned()
                .collect();
            if exact.len() == 1 {
                Match::One(exact[0].clone())
            } else {
                Match::Many(found)
            }
        }
    }
}

fn which_one(state: &State, ids: Vec<String>) -> CommandResult {
    let names: Vec<String> = ids
        .iter()
        .map(|id| format!("the {}", item_name(state, id)))
        .collect();
    let list = match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => names.join(""),
    };
    CommandResult::Ask {
        text: format!("Which do you mean, {list}?"),
        choices: ids,
    }
}

fn write_list(ctx: &mut Ctx<'_>, path: &str, ids: &[String]) -> Result<(), StateError> {
    ctx.set(path, json!(ids))
}

// ---------------------------------------------------------------------------------
// Mechanics

struct Rooms;

fn room_commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("look", &["l"], "look", "Describe where you are."),
        CommandSpec::new(
            "exits",
            &["ways"],
            "exits",
            "Say which ways lead out of here.",
        ),
        CommandSpec::new(
            "go",
            &["walk"],
            "go <where>",
            "Move: a direction (north, or n) or a place you can see from here.",
        ),
        CommandSpec::new(
            "travel",
            &[],
            "travel <place>",
            "Walk a known route to a place you have visited.",
        ),
        CommandSpec::new("wait", &["z"], "wait", "Let time pass."),
    ]
}

impl Mechanic for Rooms {
    fn name(&self) -> &'static str {
        "rooms"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        room_commands()
    }

    fn run(&self, ctx: &mut Ctx<'_>, command: &str, args: &str) -> CommandResult {
        match command {
            "look" => ctx.done(describe_room(ctx.state, ctx.player)),
            "exits" => {
                let here = location(ctx.state, ctx.player);
                let text = here
                    .as_deref()
                    .and_then(|h| ways_out(ctx.state, h))
                    .unwrap_or_else(|| "There is no way out that you can see.".to_owned());
                ctx.done(text)
            }
            "go" => go(ctx, args),
            // `travel` is walked by [`Mechanics::travel`], one `go` at a time.
            "wait" => ctx.done("Time passes."),
            _ => CommandResult::Unknown,
        }
    }
}

fn go(ctx: &mut Ctx<'_>, args: &str) -> CommandResult {
    let exit = match find_exit(ctx.state, ctx.player, args) {
        Ok(exit) => exit,
        Err(text) => return ctx.fail(text),
    };
    let here = location(ctx.state, ctx.player).unwrap_or_default();
    let target = room(ctx.state, &here)
        .and_then(|r| r.get("exits"))
        .and_then(Value::as_object)
        .and_then(|exits| exits.iter().find(|(key, _)| direction_name(key) == exit))
        .and_then(|(_, target)| target.as_str().map(str::to_owned))
        .unwrap_or_default();
    if room(ctx.state, &target).is_none() {
        return ctx.fail(format!(
            "That way leads nowhere: the exit points at a missing room `{target}`."
        ));
    }
    if let Err(e) = move_to(ctx, &here, &target) {
        return ctx.fail(e.to_string());
    }
    let description = describe_room(ctx.state, ctx.player);
    ctx.done(description)
}

/// Moves the player and remembers both rooms as visited (for `/travel`).
fn move_to(ctx: &mut Ctx<'_>, from: &str, to: &str) -> Result<(), StateError> {
    let mut seen = visited(ctx.state, ctx.player);
    let before = seen.len();
    for room in [from, to] {
        if !seen.iter().any(|r| r == room) {
            seen.push(room.to_owned());
        }
    }
    if seen.len() != before {
        let path = format!("/players/{}/visited", ctx.player);
        ctx.set(&path, json!(seen))?;
    }
    let path = format!("/players/{}/location", ctx.player);
    ctx.set(&path, json!(to))
}

/// Rooms the player has been in (the current one included).
fn visited(state: &State, player: &str) -> Vec<String> {
    let mut rooms = id_list(state.get(&format!("/players/{player}/visited")));
    if let Some(here) = location(state, player)
        && !rooms.contains(&here)
    {
        rooms.push(here);
    }
    rooms
}

fn room_name(state: &State, id: &str) -> String {
    room(state, id)
        .and_then(|r| r.get("name"))
        .and_then(Value::as_str)
        .map_or_else(|| humanize(id), str::to_owned)
}

/// `/travel <place>`: the shortest route through visited rooms, walked in one go.
fn plan_travel(state: &State, player: &str, args: &str) -> Result<Vec<String>, String> {
    let wanted = noun_words(args);
    if wanted.is_empty() {
        return Err("Travel where? You can go to places you have visited.".to_owned());
    }
    let Some(here) = location(state, player) else {
        return Err("You are nowhere at all.".to_owned());
    };
    let known = visited(state, player);
    let matches: Vec<&String> = known
        .iter()
        .filter(|id| {
            let mut words = noun_words(&room_name(state, id));
            words.extend(noun_words(&humanize(id)));
            wanted.iter().all(|w| words.contains(w))
        })
        .collect();
    let target = match matches.as_slice() {
        [] => {
            return Err(format!(
                "You haven't been anywhere called {}.",
                noun_phrase(args)
            ));
        }
        [one] => (*one).clone(),
        many => {
            let names: Vec<String> = many.iter().map(|id| room_name(state, id)).collect();
            return Err(format!("Which place: {}?", names.join(" or ")));
        }
    };
    if target == here {
        return Err("You are already there.".to_owned());
    }
    let Some(route) = route(state, &known, &here, &target) else {
        return Err(format!(
            "You don't know a way to {} from here.",
            room_name(state, &target)
        ));
    };
    Ok(route)
}

/// Directions of the shortest path from `from` to `to` through `known` rooms.
fn route(state: &State, known: &[String], from: &str, to: &str) -> Option<Vec<String>> {
    use std::collections::{HashMap, VecDeque};
    let mut came_from: HashMap<String, (String, String)> = HashMap::new();
    let mut queue = VecDeque::from([from.to_owned()]);
    while let Some(current) = queue.pop_front() {
        if current == to {
            let mut steps = Vec::new();
            let mut at = current;
            while let Some((previous, direction)) = came_from.get(&at) {
                steps.push(direction.clone());
                at = previous.clone();
            }
            steps.reverse();
            return Some(steps);
        }
        let exits = room(state, &current)
            .and_then(|r| r.get("exits"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut exits: Vec<(String, String)> = exits
            .iter()
            .filter_map(|(dir, target)| Some((direction_name(dir), target.as_str()?.to_owned())))
            .collect();
        exits.sort();
        for (direction, next) in exits {
            if known.contains(&next) && next != from && !came_from.contains_key(&next) {
                came_from.insert(next.clone(), (current.clone(), direction));
                queue.push_back(next);
            }
        }
    }
    None
}

struct Inventory;

fn inventory_commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(
            "inventory",
            &["i", "inv"],
            "inventory",
            "List what you carry.",
        ),
        CommandSpec::new(
            "take",
            &["get", "pick"],
            "take <item>",
            "Pick something up.",
        ),
        CommandSpec::new("drop", &[], "drop <item>", "Put something down."),
        CommandSpec::new(
            "examine",
            &["x"],
            "examine <item>",
            "Look closely at something.",
        ),
        CommandSpec::new(
            "light",
            &[],
            "light <item>",
            "Light a lamp, torch or candle.",
        ),
        CommandSpec::new(
            "extinguish",
            &["douse"],
            "extinguish <item>",
            "Put a light out.",
        ),
    ]
}

impl Mechanic for Inventory {
    fn name(&self) -> &'static str {
        "inventory"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        inventory_commands()
    }

    fn run(&self, ctx: &mut Ctx<'_>, command: &str, args: &str) -> CommandResult {
        match command {
            "inventory" => {
                let carried = inventory(ctx.state, ctx.player);
                if carried.is_empty() {
                    ctx.done("You are empty-handed.")
                } else {
                    let names = sorted_names(ctx.state, &carried).join(", ");
                    ctx.done(format!("You are carrying: {names}."))
                }
            }
            "take" => take(ctx, args),
            "drop" => drop_item(ctx, args),
            "examine" => examine(ctx, args),
            "light" => set_lit(ctx, args, true),
            "extinguish" => set_lit(ctx, args, false),
            _ => CommandResult::Unknown,
        }
    }
}

fn capitalized(verb: &str) -> String {
    let mut chars = verb.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Items the player can see: what they carry, plus the room's items if it isn't dark.
fn visible(state: &State, player: &str) -> Vec<String> {
    let mut ids = inventory(state, player);
    if can_see(state, player)
        && let Some(here) = location(state, player)
    {
        ids.extend(room_items(state, &here));
    }
    ids
}

/// `all` and `all except a and b`: the excluded phrases, or `None` if not "all".
fn all_except(args: &str) -> Option<Vec<String>> {
    let words = noun_words(args);
    if words.first().map(String::as_str) != Some("all") {
        return None;
    }
    let rest: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    let rest = match rest.first() {
        Some(&"except" | &"but") => &rest[1..],
        _ => &rest[..],
    };
    Some(
        rest.join(" ")
            .split([',', ' '])
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .split(" and ")
            .map(str::to_owned)
            .filter(|p| !p.trim().is_empty())
            .collect(),
    )
}

/// Ids from `candidates` that none of the `excluded` phrases name.
fn without(state: &State, candidates: &[String], excluded: &[String]) -> Vec<String> {
    candidates
        .iter()
        .filter(|id| {
            !excluded.iter().any(|phrase| {
                phrase
                    .split_whitespace()
                    .any(|word| matches!(resolve(state, &[(*id).clone()], word), Match::One(_)))
            })
        })
        .cloned()
        .collect()
}

/// Runs `one` for each item, one line per item, as in Inform: `brass key: Taken.`
fn for_each_item(
    ctx: &mut Ctx<'_>,
    mut ids: Vec<String>,
    one: fn(&mut Ctx<'_>, &str) -> CommandResult,
) -> CommandResult {
    ids.sort_by_key(|id| item_name(ctx.state, id));
    let mut lines = Vec::new();
    // Kept aside while each item runs: a refusal inside `one` reverts only its own
    // changes, never the items handled before it.
    let mut kept = std::mem::take(&mut ctx.changes);
    for id in ids {
        let name = item_name(ctx.state, &id);
        let text = match one(ctx, &format!("={id}")) {
            CommandResult::Done { text, changes, .. } => {
                kept.extend(changes);
                text.split(':').next().unwrap_or_default().trim().to_owned() + "."
            }
            CommandResult::Refused { text } | CommandResult::Ask { text, .. } => text,
            CommandResult::Unknown => String::new(),
        };
        lines.push(format!("{name}: {text}"));
    }
    ctx.changes = kept;
    ctx.subject = None;
    ctx.done(lines.join("\n"))
}

fn take(ctx: &mut Ctx<'_>, args: &str) -> CommandResult {
    if noun_words(args).is_empty() {
        return ctx.fail("Take what?");
    }
    if let Some(excluded) = all_except(args) {
        if !can_see(ctx.state, ctx.player) {
            return ctx.fail("It's too dark to see.");
        }
        let here = location(ctx.state, ctx.player).unwrap_or_default();
        let ids = without(ctx.state, &room_items(ctx.state, &here), &excluded);
        if ids.is_empty() {
            return ctx.fail("There is nothing here to take.");
        }
        return for_each_item(ctx, ids, take);
    }
    if !can_see(ctx.state, ctx.player) {
        return ctx.fail("It's too dark to see.");
    }
    let Some(here) = location(ctx.state, ctx.player) else {
        return ctx.fail("You are nowhere at all.");
    };
    let mut items = room_items(ctx.state, &here);
    let id = match resolve(ctx.state, &items, args) {
        Match::One(id) => id,
        Match::Many(ids) => return which_one(ctx.state, ids),
        Match::None => {
            let carried = inventory(ctx.state, ctx.player);
            return match resolve(ctx.state, &carried, args) {
                Match::One(id) => {
                    let name = item_name(ctx.state, &id);
                    ctx.fail(format!("You already have the {name}."))
                }
                _ => ctx.fail(format!("You see no {} here.", noun_phrase(args))),
            };
        }
    };
    let name = item_name(ctx.state, &id);
    if flag(item(ctx.state, &id), "portable") == Some(false) {
        return ctx.fail(format!("The {name} won't budge."));
    }
    items.retain(|i| *i != id);
    let mut carried = inventory(ctx.state, ctx.player);
    carried.push(id.clone());
    ctx.subject = Some(id);
    let room_path = format!("/world/rooms/{here}/items");
    let inventory_path = format!("/players/{}/inventory", ctx.player);
    if let Err(e) = write_list(ctx, &room_path, &items)
        .and_then(|()| write_list(ctx, &inventory_path, &carried))
    {
        return ctx.fail(e.to_string());
    }
    ctx.done(format!("Taken: {name}."))
}

fn drop_item(ctx: &mut Ctx<'_>, args: &str) -> CommandResult {
    if noun_words(args).is_empty() {
        return ctx.fail("Drop what?");
    }
    if let Some(excluded) = all_except(args) {
        let ids = without(ctx.state, &inventory(ctx.state, ctx.player), &excluded);
        if ids.is_empty() {
            return ctx.fail("You aren't carrying anything.");
        }
        return for_each_item(ctx, ids, drop_item);
    }
    let Some(here) = location(ctx.state, ctx.player) else {
        return ctx.fail("You are nowhere at all.");
    };
    let mut carried = inventory(ctx.state, ctx.player);
    let id = match resolve(ctx.state, &carried, args) {
        Match::One(id) => id,
        Match::Many(ids) => return which_one(ctx.state, ids),
        Match::None => {
            return ctx.fail(format!("You aren't carrying any {}.", noun_phrase(args)));
        }
    };
    let name = item_name(ctx.state, &id);
    carried.retain(|i| *i != id);
    let mut items = room_items(ctx.state, &here);
    items.push(id.clone());
    ctx.subject = Some(id);
    let inventory_path = format!("/players/{}/inventory", ctx.player);
    let room_path = format!("/world/rooms/{here}/items");
    if let Err(e) = write_list(ctx, &inventory_path, &carried)
        .and_then(|()| write_list(ctx, &room_path, &items))
    {
        return ctx.fail(e.to_string());
    }
    ctx.done(format!("Dropped: {name}."))
}

fn examine(ctx: &mut Ctx<'_>, args: &str) -> CommandResult {
    if noun_words(args).is_empty() {
        return ctx.fail("Examine what?");
    }
    let seen = visible(ctx.state, ctx.player);
    match resolve(ctx.state, &seen, args) {
        Match::One(id) => {
            let name = item_name(ctx.state, &id);
            ctx.subject = Some(id.clone());
            let text = item(ctx.state, &id)
                .and_then(|i| i.get("desc"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("You see nothing special about the {name}."));
            ctx.done(text)
        }
        Match::Many(ids) => which_one(ctx.state, ids),
        Match::None => ctx.fail(format!("You see no {} here.", noun_phrase(args))),
    }
}

fn set_lit(ctx: &mut Ctx<'_>, args: &str, lit: bool) -> CommandResult {
    let verb = if lit { "light" } else { "extinguish" };
    if noun_words(args).is_empty() {
        return ctx.fail(format!("{} what?", capitalized(verb)));
    }
    let seen = visible(ctx.state, ctx.player);
    let id = match resolve(ctx.state, &seen, args) {
        Match::One(id) => id,
        Match::Many(ids) => return which_one(ctx.state, ids),
        Match::None => return ctx.fail(format!("You see no {} here.", noun_phrase(args))),
    };
    let name = item_name(ctx.state, &id);
    if flag(item(ctx.state, &id), "light") != Some(true) {
        return ctx.fail(format!("You can't {verb} the {name}."));
    }
    if flag(item(ctx.state, &id), "lit") == Some(lit) {
        let already = if lit { "already lit" } else { "not lit" };
        return ctx.fail(format!("The {name} is {already}."));
    }
    if let Err(e) = ctx.set(&format!("/world/items/{id}/lit"), json!(lit)) {
        return ctx.fail(e.to_string());
    }
    ctx.subject = Some(id);
    let now = if lit { "now lit" } else { "now dark" };
    ctx.done(format!("The {name} is {now}."))
}

/// Flags: named values under `/world/flags`, set by scripts and tools. No commands.
struct Flags;

impl Mechanic for Flags {
    fn name(&self) -> &'static str {
        "flags"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        Vec::new()
    }

    fn run(&self, _ctx: &mut Ctx<'_>, _command: &str, _args: &str) -> CommandResult {
        CommandResult::Unknown
    }
}
