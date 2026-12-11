//! The game engine: one entry point for every typed line (SPEC §8, §9, §10.2 steps A–B).
//!
//! [`Game::submit`] parses the prefix, runs `/` commands deterministically (logging
//! every turn that changes state), and hands everything meant for the AI back as
//! [`Reply::NeedsAgent`], for the agent layer (milestone M3/M8) to handle.

use std::collections::HashMap;

use crate::input::{Input, parse};
use crate::log::Log;
use crate::state::State;
use crate::world::{CommandResult, Mechanics, match_item, start_player};

/// What the game answers to one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// Nothing to do (blank line).
    Empty,
    /// A deterministic result to show.
    Text(String),
    /// A question the player answers with their next line ("Which do you mean...?").
    Ask(String),
    /// Out-of-character table chat to deliver to the other players.
    Chat(String),
    /// Input for the agents: in-story text, `@` directions, `?` questions, `~` narration.
    NeedsAgent(Input),
    /// The player asked to quit.
    Quit,
}

/// A side panel: a title and lines of text (UI.md §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    /// Panel title.
    pub title: String,
    /// Its lines.
    pub lines: Vec<String>,
}

/// Per-player memory between lines.
#[derive(Debug, Clone, Default)]
struct PlayerSession {
    /// The last command run (for `/again`).
    last_command: Option<(String, String)>,
    /// The item "it" refers to.
    it: Option<String>,
    /// A command waiting for "Which do you mean...?" to be answered.
    pending: Option<(String, Vec<String>)>,
}

/// Commands the engine handles itself, before the mechanics.
const GAME_COMMANDS: [(&str, &str); 5] = [
    ("/undo", "Take back the last turn."),
    ("/rewind <n>", "Take back the last n turns."),
    ("/again (/g)", "Repeat the last command."),
    ("/help", "Show this list."),
    ("/quit", "Leave the game."),
];

/// A running game.
pub struct Game {
    state: State,
    log: Log,
    mechanics: Mechanics,
    sessions: HashMap<String, PlayerSession>,
}

impl Game {
    /// A game over a starting state, with the built-in mechanics.
    pub fn new(state: State) -> Self {
        Game {
            state,
            log: Log::default(),
            mechanics: Mechanics::builtin(),
            sessions: HashMap::new(),
        }
    }

    /// The current state.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The event log.
    pub fn log(&self) -> &Log {
        &self.log
    }

    /// Adds a player (placing them in the start room the first time) and returns the
    /// description of where they are.
    pub fn join(&mut self, player: &str) -> Result<String, String> {
        if self.state.get(&format!("/players/{player}")).is_none() {
            start_player(&mut self.state, player)?;
        }
        self.sessions.entry(player.to_owned()).or_default();
        if self
            .state
            .get(&format!("/players/{player}/location"))
            .is_none()
        {
            return Ok(String::new()); // a story-only scenario: the narrator opens it
        }
        Ok(
            match self.mechanics.run(&mut self.state, player, "look", "") {
                CommandResult::Done { text, .. } | CommandResult::Refused { text } => text,
                _ => String::new(),
            },
        )
    }

    /// Moves the game to another point in the event log (`None`: before the first turn).
    pub fn switch_to(&mut self, turn: Option<usize>) -> Result<(), String> {
        self.log
            .switch_to(&mut self.state, turn)
            .map_err(|e| e.to_string())
    }

    /// Handles one typed line from a player.
    pub fn submit(&mut self, player: &str, line: &str) -> Reply {
        let input = parse(line);
        let pending = self.session(player).pending.take();

        if let (Some((command, choices)), Input::InStory { text }) = (&pending, &input)
            && let Some(id) = match_item(&self.state, choices, text)
        {
            let typed = format!("/{command} {text}");
            return self.run_command(player, &typed, command, &format!("={id}"));
        }

        match input {
            Input::Empty => Reply::Empty,
            Input::TableChat { text } => Reply::Chat(text),
            Input::Command { name, args } => self.command(player, line.trim(), &name, &args),
            other => Reply::NeedsAgent(other),
        }
    }

    fn session(&mut self, player: &str) -> &mut PlayerSession {
        self.sessions.entry(player.to_owned()).or_default()
    }

    fn command(&mut self, player: &str, typed: &str, name: &str, args: &str) -> Reply {
        match name {
            "" => Reply::Text("Type /help to see the commands.".to_owned()),
            "quit" => Reply::Quit,
            "help" => Reply::Text(self.help()),
            "undo" => Reply::Text(match self.log.undo(&mut self.state) {
                Ok(Some(input)) => format!("Undone: {input}"),
                Ok(None) => "Nothing to undo.".to_owned(),
                Err(e) => format!("Could not undo: {e}"),
            }),
            "rewind" => Reply::Text(self.rewind(args)),
            "again" | "g" => match self.session(player).last_command.clone() {
                Some((name, args)) => {
                    let typed = format!("/{name} {args}");
                    self.run_command(player, typed.trim_end(), &name, &args)
                }
                None => Reply::Text("There is nothing to repeat yet.".to_owned()),
            },
            _ => self.run_command(player, typed, name, args),
        }
    }

    fn rewind(&mut self, args: &str) -> String {
        let Ok(turns) = args.trim().parse::<usize>() else {
            return "Usage: /rewind <number of turns>".to_owned();
        };
        let mut done = 0;
        while done < turns {
            match self.log.undo(&mut self.state) {
                Ok(Some(_)) => done += 1,
                Ok(None) => break,
                Err(e) => return format!("Rewound {done} turns, then failed: {e}"),
            }
        }
        if done == 0 {
            "Rewound 0 turns: there is nothing earlier.".to_owned()
        } else {
            format!("Rewound {done} turns.")
        }
    }

    fn run_command(&mut self, player: &str, typed: &str, name: &str, args: &str) -> Reply {
        let it = self.session(player).it.clone();
        let args = with_pronouns(args, it.as_deref());
        self.session(player).last_command = Some((name.to_owned(), args.clone()));

        match self.mechanics.run(&mut self.state, player, name, &args) {
            CommandResult::Done {
                text,
                changes,
                subject,
            } => {
                if subject.is_some() {
                    self.session(player).it = subject;
                }
                if !changes.is_empty() {
                    self.log.record(player, typed, &text, changes);
                }
                Reply::Text(text)
            }
            CommandResult::Refused { text } => Reply::Text(text),
            CommandResult::Ask { text, choices } => {
                self.session(player).pending = Some((name.to_owned(), choices));
                Reply::Ask(text)
            }
            CommandResult::Unknown => Reply::Text(format!(
                "There is no /{name} command here. Type /help to see the commands."
            )),
        }
    }

    /// The world commands (from the mechanics), one per line, for help and for the
    /// main agent's instructions.
    pub fn world_help(&self) -> String {
        let mut lines = Vec::new();
        for (_, spec) in self.mechanics.commands() {
            let mut usage = format!("/{}", spec.syntax);
            if !spec.aliases.is_empty() {
                let aliases: Vec<String> = spec.aliases.iter().map(|a| format!("/{a}")).collect();
                usage.push_str(&format!(" ({})", aliases.join(", ")));
            }
            lines.push(format!("  {usage:<34} {}", spec.help));
        }
        lines.push("  /n /s /e /w /u /d /in /out          Move in a direction.".to_owned());
        lines.join("\n")
    }

    /// Where the player is and what they carry, as the commands would describe it.
    /// Changes nothing.
    pub fn situation(&mut self, player: &str) -> String {
        let mut parts = Vec::new();
        if self
            .state
            .get(&format!("/players/{player}/location"))
            .is_some()
            && let CommandResult::Done { text, .. } =
                self.mechanics.run(&mut self.state, player, "look", "")
        {
            parts.push(text);
        }
        if let CommandResult::Done { text, .. } =
            self.mechanics.run(&mut self.state, player, "inventory", "")
        {
            parts.push(text);
        }
        parts.join("\n")
    }

    /// The side panels for a player (UI.md §5): where they are, and what they carry.
    /// Frontends only draw these.
    pub fn panels(&self, player: &str) -> Vec<Panel> {
        let mut panels = Vec::new();
        let get = |path: String| self.state.get(&path);
        if let Some(here) = get(format!("/players/{player}/location")).and_then(|v| v.as_str()) {
            let room = get(format!("/world/rooms/{here}"));
            let name = room
                .and_then(|r| r.get("name"))
                .and_then(|n| n.as_str())
                .map_or_else(|| here.replace(['_', '-'], " "), str::to_owned);
            let mut exits: Vec<String> = room
                .and_then(|r| r.get("exits"))
                .and_then(|e| e.as_object())
                .map(|e| e.keys().map(|k| crate::world::direction_name(k)).collect())
                .unwrap_or_default();
            exits.sort();
            let mut lines = vec![name];
            if !exits.is_empty() {
                lines.push(format!("Exits: {}", exits.join(", ")));
            }
            panels.push(Panel {
                title: "Location".to_owned(),
                lines,
            });
        }
        let mut items: Vec<String> = get(format!("/players/{player}/inventory"))
            .and_then(|v| v.as_array())
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str())
                    .map(|id| crate::world::display_name(&self.state, id))
                    .collect()
            })
            .unwrap_or_default();
        items.sort();
        if items.is_empty() {
            items.push("(empty-handed)".to_owned());
        }
        panels.push(Panel {
            title: "Inventory".to_owned(),
            lines: items,
        });
        panels
    }

    /// Runs one `/` command for the main agent's `run_command` tool. Nothing is logged:
    /// the agent layer logs the whole story turn with [`Game::record_turn`]. Meta
    /// commands (undo, rewind...) are not available. Returns the reply and the changes.
    pub fn tool_command(
        &mut self,
        player: &str,
        line: &str,
    ) -> Result<(String, Vec<crate::state::Change>), String> {
        let Input::Command { name, args } = parse(line) else {
            return Err(format!(
                "commands must start with / (got `{}`)",
                line.trim()
            ));
        };
        if matches!(
            name.as_str(),
            "undo" | "rewind" | "again" | "g" | "quit" | "help" | ""
        ) {
            return Err(format!("`/{name}` is not available to the narrator"));
        }
        match self.mechanics.run(&mut self.state, player, &name, &args) {
            CommandResult::Done {
                text,
                changes,
                subject,
            } => {
                if subject.is_some() {
                    self.session(player).it = subject;
                }
                Ok((text, changes))
            }
            CommandResult::Refused { text } | CommandResult::Ask { text, .. } => {
                Ok((text, Vec::new()))
            }
            CommandResult::Unknown => Err(format!("there is no /{name} command")),
        }
    }

    /// Reverts changes made through [`Game::tool_command`] that were never logged (a
    /// story turn that failed midway, e.g. the model became unreachable).
    pub fn revert_unlogged(&mut self, changes: &[crate::state::Change]) {
        for change in changes.iter().rev() {
            // These changes were just applied, in order, so reverting them cannot fail.
            let _ = self.state.revert(change);
        }
    }

    /// Logs a story turn (all its changes as one undo step).
    pub fn record_turn(
        &mut self,
        player: &str,
        input: &str,
        output: &str,
        changes: Vec<crate::state::Change>,
    ) {
        self.log.record(player, input, output, changes);
    }

    fn help(&self) -> String {
        let mut lines = vec!["World:".to_owned(), self.world_help()];
        lines.push("Game:".to_owned());
        for (usage, help) in GAME_COMMANDS {
            lines.push(format!("  {usage:<34} {help}"));
        }
        lines.push(
            "Plain text says or does something in the story. @ talks to the narrator, ? asks a question, ~ narrates, # chats with players."
                .to_owned(),
        );
        lines.join("\n")
    }
}

/// Replaces the words "it" and "them" with the remembered item (`=id`).
fn with_pronouns(args: &str, it: Option<&str>) -> String {
    let Some(it) = it else {
        return args.to_owned();
    };
    let words: Vec<&str> = args.split_whitespace().collect();
    if words.len() == 1 && matches!(words[0].to_lowercase().as_str(), "it" | "them") {
        format!("={it}")
    } else {
        args.to_owned()
    }
}
