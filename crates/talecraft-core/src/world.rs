//! The world as the state holds it, and the mechanics that act on it (SPEC §6.2, §8.1).
//!
//! The core has **no commands of its own**: a scenario's scripts define every one. What
//! is here is what they build on: finding the item or the exit a player means, describing
//! a room, and running commands with their mixins.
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

use crate::canvas::Canvas;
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
    /// What goes after it, for completion and `/actions`.
    pub takes: Takes,
    /// Whether a turn passes even when it changes nothing (`/wait`).
    pub takes_time: bool,
    /// Words that run it with an argument: `n` for `go north`.
    pub shortcuts: Vec<(String, String)>,
}

/// What a command's argument is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Takes {
    /// Nothing in particular.
    #[default]
    Anything,
    /// A way out of the room. Mixins and the command see its full name: `/go e` and
    /// `/go to the bridge` are both `east` when the bridge lies east, so a guard on
    /// `east` holds.
    Exit,
    /// A room the player has been in.
    Place,
    /// An item lying here.
    Here,
    /// An item they carry.
    Carried,
    /// An item, here or carried.
    Item,
    /// What the mechanic lists ([`Mechanic::choices`]).
    Listed,
}

impl CommandSpec {
    /// A spec from plain strings.
    pub fn new(name: &str, aliases: &[&str], syntax: &str, help: &str) -> Self {
        CommandSpec {
            name: name.to_owned(),
            aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
            syntax: syntax.to_owned(),
            help: help.to_owned(),
            takes: Takes::Anything,
            takes_time: false,
            shortcuts: Vec::new(),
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

/// A bundle of state, rules and commands (SPEC §6): a scenario's scripts, through Lua
/// (`talecraft-script`).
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
    /// What could follow a command that [takes](Takes::Listed) something of its own.
    /// Works on a copy of the state: writes are lost.
    fn choices(&self, ctx: &mut Ctx<'_>, command: &str) -> Vec<String> {
        let _ = (ctx, command);
        Vec::new()
    }
    /// The screen it draws, if it has one to show now. Works on a copy of the state:
    /// writes are lost.
    fn canvas(&self, ctx: &mut Ctx<'_>) -> Option<Canvas> {
        let _ = ctx;
        None
    }
    /// A key was pressed on its screen.
    fn key(&self, ctx: &mut Ctx<'_>, key: &str) -> CommandResult {
        let _ = (ctx, key);
        CommandResult::Unknown
    }
    /// A moment passed on its screen.
    fn tick(&self, ctx: &mut Ctx<'_>) -> CommandResult {
        let _ = ctx;
        CommandResult::Unknown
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
    mechanics: &'a Mechanics,
    changes: Vec<Change>,
    subject: Option<String>,
}

/// Where to look for an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In the room, if there is light to see it by.
    Here,
    /// In the player's hands.
    Carried,
    /// Either.
    Around,
}

/// Why a phrase didn't name one thing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {
    /// What to tell the player.
    pub text: String,
    /// The ids it could mean, if it could mean several.
    pub choices: Vec<String>,
}

impl From<String> for NotFound {
    fn from(text: String) -> Self {
        NotFound {
            text,
            choices: Vec::new(),
        }
    }
}

impl<'a> Ctx<'a> {
    fn new(state: &'a mut State, player: &'a str, mechanics: &'a Mechanics) -> Self {
        Ctx {
            state,
            player,
            mechanics,
            changes: Vec::new(),
            subject: None,
        }
    }

    /// Runs another command for the player, mixins included. Its changes join this one's.
    pub fn run(&mut self, command: &str, args: &str) -> CommandResult {
        let result = self.mechanics.run(self.state, self.player, command, args);
        match result {
            CommandResult::Done {
                text,
                changes,
                subject,
            } => {
                self.changes.extend(changes);
                CommandResult::Done {
                    text,
                    changes: Vec::new(),
                    subject,
                }
            }
            other => other,
        }
    }

    /// The ids of the items in a place. None of those here when it's too dark to see.
    pub fn items(&self, place: Place) -> Vec<String> {
        let mut ids = Vec::new();
        if place != Place::Here {
            ids.extend(inventory(self.state, self.player));
        }
        if place != Place::Carried
            && let Some(here) = location(self.state, self.player)
            && can_see(self.state, self.player)
        {
            ids.extend(room_items(self.state, &here));
        }
        ids
    }

    /// The item a phrase names. "It" means this item from now on, if the command works.
    pub fn find_item(&mut self, phrase: &str, place: Place) -> Result<String, NotFound> {
        let dark = location(self.state, self.player).is_some() && !self.can_see();
        if place == Place::Here && dark {
            return Err("It's too dark to see.".to_owned().into());
        }
        match resolve(self.state, &self.items(place), phrase) {
            Match::One(id) => {
                self.subject = Some(id.clone());
                Ok(id)
            }
            Match::Many(ids) => Err(which_one(self.state, ids)),
            Match::None if noun_words(phrase).is_empty() => {
                Err("You'll have to say which one.".to_owned().into())
            }
            Match::None => {
                let what = noun_phrase(phrase);
                Err(match place {
                    Place::Carried => format!("You aren't carrying any {what}."),
                    _ => format!("You see no {what} here."),
                }
                .into())
            }
        }
    }

    /// The items a phrase names, and whether it was "all" (or "all except ..."), which
    /// may well be none. Sorted by name.
    pub fn find_items(
        &mut self,
        phrase: &str,
        place: Place,
    ) -> Result<(Vec<String>, bool), NotFound> {
        let Some(excluded) = all_except(phrase) else {
            return Ok((vec![self.find_item(phrase, place)?], false));
        };
        let dark = location(self.state, self.player).is_some() && !self.can_see();
        if place == Place::Here && dark {
            return Err("It's too dark to see.".to_owned().into());
        }
        let mut ids = without(self.state, &self.items(place), &excluded);
        ids.sort_by_key(|id| item_name(self.state, id));
        Ok((ids, true))
    }

    /// The exits of the player's room, as they are told about them.
    pub fn exits(&self) -> Vec<Way> {
        location(self.state, self.player)
            .map(|here| ways(self.state, &here))
            .unwrap_or_default()
    }

    /// The ways out as a sentence: "You can go north, into the dark hall; or east."
    pub fn ways_out(&self) -> Option<String> {
        ways_out(self.state, &location(self.state, self.player)?)
    }

    /// The exit a phrase names: a direction, its name, or words from its description.
    pub fn find_exit(&self, phrase: &str) -> Result<Way, String> {
        let name = find_exit(self.state, self.player, phrase)?;
        let way = self.exits().into_iter().find(|way| way.name == name);
        let way = way.ok_or_else(|| "You can't go that way.".to_owned())?;
        if way.place.is_none() {
            return Err(format!(
                "That way leads nowhere: the exit points at a missing room `{}`.",
                way.to
            ));
        }
        Ok(way)
    }

    /// The exits to take, one by one, to a visited place: the shortest known route.
    pub fn find_route(&self, phrase: &str) -> Result<Vec<Way>, String> {
        plan_route(self.state, self.player, phrase)
    }

    /// Moves the player to a room, and remembers both rooms as visited.
    pub fn move_player(&mut self, to: &str) -> Result<(), String> {
        if room(self.state, to).is_none() {
            return Err(format!("there is no room `{to}` to move the player to"));
        }
        let mut seen = visited(self.state, self.player);
        let before = seen.len();
        if !seen.iter().any(|r| r == to) {
            seen.push(to.to_owned());
        }
        let known = id_list(self.state.get(&format!("/players/{}/visited", self.player)));
        if seen.len() != before || known.len() != before {
            let path = format!("/players/{}/visited", self.player);
            self.set(&path, json!(seen)).map_err(|e| e.to_string())?;
        }
        let path = format!("/players/{}/location", self.player);
        self.set(&path, json!(to)).map_err(|e| e.to_string())
    }

    /// The room as the player sees it: its name, description, ways out and items.
    pub fn describe(&self) -> String {
        describe_room(self.state, self.player)
    }

    /// Whether there is light enough to see.
    pub fn can_see(&self) -> bool {
        can_see(self.state, self.player)
    }

    /// The name people know an item or a room by.
    pub fn name(&self, id: &str) -> String {
        if item(self.state, id).is_none() && room(self.state, id).is_some() {
            room_name(self.state, id)
        } else {
            item_name(self.state, id)
        }
    }

    /// Asks the player which of several things they mean, after undoing what was done.
    pub fn ask(&mut self, text: impl Into<String>, choices: Vec<String>) -> CommandResult {
        self.roll_back(0);
        CommandResult::Ask {
            text: text.into(),
            choices,
        }
    }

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

/// The set of mechanics in a game, and command dispatch. By default there are none: a
/// scenario's scripts bring every command.
#[derive(Default)]
pub struct Mechanics {
    list: Vec<Box<dyn Mechanic>>,
    hooks: Vec<Box<dyn CommandHooks>>,
}

impl Mechanics {
    /// These mechanics (from scripts), with optional command hooks (mixins). The first
    /// one wins a name clash.
    pub fn with(list: Vec<Box<dyn Mechanic>>, hooks: Option<Box<dyn CommandHooks>>) -> Self {
        Mechanics {
            list,
            hooks: hooks.into_iter().collect(),
        }
    }

    /// Adds a mechanic after the others.
    pub fn and(mut self, mechanic: Box<dyn Mechanic>) -> Self {
        self.list.push(mechanic);
        self
    }

    /// Adds command hooks after the others.
    pub fn hook(mut self, hooks: Box<dyn CommandHooks>) -> Self {
        self.hooks.push(hooks);
        self
    }

    /// Every command.
    pub fn commands(&self) -> Vec<CommandSpec> {
        self.list.iter().flat_map(|m| m.commands()).collect()
    }

    /// The mechanic that answers to a command, and the command: by name, or else by
    /// alias, or else by shortcut.
    fn find(&self, command: &str) -> Option<(&dyn Mechanic, CommandSpec)> {
        let all = || {
            let list = self.list.iter();
            list.flat_map(|m| m.commands().into_iter().map(move |spec| (m.as_ref(), spec)))
        };
        all()
            .find(|(_, spec)| spec.name == command)
            .or_else(|| all().find(|(_, spec)| spec.answers_to(command)))
            .or_else(|| all().find(|(_, spec)| spec.shortcuts.iter().any(|(s, _)| s == command)))
    }

    /// Every tool the mechanics offer the narrator.
    pub fn tools(&self) -> Vec<ToolDef> {
        self.list.iter().flat_map(|m| m.tools()).collect()
    }

    /// Ends a turn: every mechanic's [`Mechanic::on_turn`], in order. Returns the lines
    /// to show and the changes made.
    pub fn end_turn(&self, state: &mut State, player: &str) -> (Vec<String>, Vec<Change>) {
        let mut ctx = Ctx::new(state, player, self);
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
        let mut ctx = Ctx::new(&mut copy, player, self);
        self.list.iter().flat_map(|m| m.panels(&mut ctx)).collect()
    }

    /// The screen to show now: the first mechanic's that has one.
    pub fn canvas(&self, state: &State, player: &str) -> Option<Canvas> {
        self.screen(state, player).map(|(_, canvas)| canvas)
    }

    fn screen(&self, state: &State, player: &str) -> Option<(&dyn Mechanic, Canvas)> {
        let mut copy = state.clone();
        let mut ctx = Ctx::new(&mut copy, player, self);
        let mut list = self.list.iter();
        list.find_map(|m| m.canvas(&mut ctx).map(|canvas| (m.as_ref(), canvas)))
    }

    /// Presses a key on the screen shown now, if it takes that key.
    pub fn key(&self, state: &mut State, player: &str, key: &str) -> CommandResult {
        match self.screen(state, player) {
            Some((mechanic, canvas)) if canvas.keys.iter().any(|(k, _)| k == key) => {
                mechanic.key(&mut Ctx::new(state, player, self), key)
            }
            _ => CommandResult::Unknown,
        }
    }

    /// Lets a moment pass on the screen shown now, if its time runs by itself.
    pub fn tick(&self, state: &mut State, player: &str) -> CommandResult {
        match self.screen(state, player) {
            Some((mechanic, canvas)) if canvas.every.is_some() => {
                mechanic.tick(&mut Ctx::new(state, player, self))
            }
            _ => CommandResult::Unknown,
        }
    }

    /// What the mechanics tell the narrator about now. Runs on a copy of the state.
    pub fn context(&self, state: &State, player: &str) -> Vec<String> {
        let mut copy = state.clone();
        let mut ctx = Ctx::new(&mut copy, player, self);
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
                let mut ctx = Ctx::new(state, player, self);
                return mechanic.call_tool(&mut ctx, name, args);
            }
        }
        CommandResult::Unknown
    }

    /// The spec of a command, by name, alias or shortcut.
    pub fn spec(&self, command: &str) -> Option<CommandSpec> {
        self.find(command).map(|(_, spec)| spec)
    }

    /// Runs a command for a player, with the hooks around it.
    pub fn run(&self, state: &mut State, player: &str, command: &str, args: &str) -> CommandResult {
        let Some((mechanic, spec)) = self.find(command) else {
            return CommandResult::Unknown;
        };
        let mut args = args.trim();
        if !spec.answers_to(command) {
            // A shortcut brings its own argument: `/n` is all there is to say.
            if !args.is_empty() {
                return CommandResult::Unknown;
            }
            let shortcut = spec.shortcuts.iter().find(|(s, _)| s == command);
            args = shortcut.map_or("", |(_, full)| full);
        }
        let exit = match spec.takes {
            Takes::Exit => find_exit(state, player, args).ok(),
            _ => None,
        };
        let args = exit.as_deref().unwrap_or(args);
        let mut ctx = Ctx::new(state, player, self);
        for hooks in &self.hooks {
            if let Some(result) = hooks.before(&mut ctx, &spec.name, args) {
                return result;
            }
        }
        match mechanic.run(&mut ctx, &spec.name, args) {
            CommandResult::Done {
                mut text,
                changes,
                subject,
            } => {
                // The hooks may record more changes: keep them with the command's.
                ctx.changes = changes;
                for hooks in &self.hooks {
                    text = hooks.after(&mut ctx, &spec.name, args, text);
                }
                CommandResult::Done {
                    text,
                    changes: std::mem::take(&mut ctx.changes),
                    subject,
                }
            }
            other => other,
        }
    }

    /// What could follow a command, for autocompletion: `(name, detail)` pairs, e.g.
    /// `("brass lamp", "here")`. Only what the player can see, carries or knows.
    pub fn candidates(&self, state: &State, player: &str, command: &str) -> Vec<(String, String)> {
        let Some((mechanic, spec)) = self.find(command) else {
            return Vec::new();
        };
        let mut copy = state.clone();
        let mut ctx = Ctx::new(&mut copy, player, self);
        let named = |ctx: &Ctx<'_>, place: Place, detail: &str| -> Vec<(String, String)> {
            let ids = ctx.items(place).into_iter();
            ids.map(|id| (item_name(ctx.state, &id), detail.to_owned()))
                .collect()
        };
        let mut out: Vec<(String, String)> = match spec.takes {
            Takes::Anything => Vec::new(),
            Takes::Here => named(&ctx, Place::Here, "here"),
            Takes::Carried => named(&ctx, Place::Carried, "carried"),
            Takes::Item => {
                let mut all = named(&ctx, Place::Carried, "carried");
                all.extend(named(&ctx, Place::Here, "here"));
                all
            }
            Takes::Place => {
                let here = location(state, player);
                let known = visited(state, player).into_iter();
                known
                    .filter(|id| Some(id) != here.as_ref())
                    .map(|id| (room_name(state, &id), "visited".to_owned()))
                    .collect()
            }
            Takes::Exit => {
                let exits = ctx.exits().into_iter();
                exits
                    .map(|way| {
                        let detail = way.text.or(way.place).unwrap_or_else(|| "exit".to_owned());
                        (humanize(&way.name), detail)
                    })
                    .collect()
            }
            Takes::Listed => {
                let mut around = named(&ctx, Place::Carried, "carried");
                around.extend(named(&ctx, Place::Here, "here"));
                let listed = mechanic.choices(&mut ctx, &spec.name).into_iter();
                listed
                    .map(|name| {
                        let known = around.iter().find(|(item, _)| *item == name);
                        let detail = known.map(|(_, at)| at.clone()).unwrap_or_default();
                        (name, detail)
                    })
                    .collect()
            }
        };
        out.sort();
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }

    /// What the player can do right here: each command that takes something there is, with
    /// what it can take, as `(name, detail)`.
    pub(crate) fn possible_here(
        &self,
        state: &State,
        player: &str,
    ) -> Vec<(CommandSpec, Vec<(String, String)>)> {
        // In the dark, the way you feel along isn't listed.
        let dark = location(state, player).is_some() && !can_see(state, player);
        let commands = self.commands().into_iter();
        commands
            .filter(|spec| !(dark && spec.takes == Takes::Exit))
            .filter_map(|spec| {
                let what = if spec.takes == Takes::Exit {
                    let here = location(state, player)?;
                    let exits = ways(state, &here).into_iter();
                    exits
                        .map(|way| (humanize(&way.name), way.place.unwrap_or_default()))
                        .collect()
                } else {
                    self.candidates(state, player, &spec.name)
                };
                (!what.is_empty()).then_some((spec, what))
            })
            .collect()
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

/// The full name of a direction (`n` gives `north`); other exit names unchanged.
pub fn direction_name(word: &str) -> String {
    canonical_direction(word).map_or_else(|| word.to_owned(), str::to_owned)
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    /// Its name: a direction in full (`east`) or a place (`bridge`).
    pub name: String,
    /// The id of the room it leads to.
    pub to: String,
    /// What the scenario says about it, e.g. `over the rope bridge`.
    pub text: Option<String>,
    /// The name of the room it leads to, if there is such a room.
    pub place: Option<String>,
}

impl Way {
    /// Whether it is a direction rather than a place.
    pub fn is_compass(&self) -> bool {
        canonical_direction(&self.name).is_some()
    }

    /// How it reads in a sentence: `north`, or `to the bridge`.
    pub fn spoken(&self) -> String {
        by_way_of(&self.name)
    }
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
            Way {
                name,
                to: to.as_str().unwrap_or_default().to_owned(),
                text,
                place,
            }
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
            let compass = way.is_compass();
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

pub(crate) fn describe_room(state: &State, player: &str) -> String {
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

fn which_one(state: &State, ids: Vec<String>) -> NotFound {
    let names: Vec<String> = ids
        .iter()
        .map(|id| format!("the {}", item_name(state, id)))
        .collect();
    let list = match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => names.join(""),
    };
    NotFound {
        text: format!("Which do you mean, {list}?"),
        choices: ids,
    }
}

// ---------------------------------------------------------------------------------
// Routes, and "all"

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

/// The shortest route through visited rooms to the place a phrase names.
fn plan_route(state: &State, player: &str, args: &str) -> Result<Vec<Way>, String> {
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
    let mut at = here;
    let mut steps = Vec::new();
    for name in route {
        let Some(way) = ways(state, &at).into_iter().find(|way| way.name == name) else {
            break;
        };
        at = way.to.clone();
        steps.push(way);
    }
    Ok(steps)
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
