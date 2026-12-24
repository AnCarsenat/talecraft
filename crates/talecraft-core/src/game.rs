//! The game engine: one entry point for every typed line (SPEC §8, §9, §10.2 steps A–B).
//!
//! [`Game::submit`] parses the prefix, runs `/` commands deterministically (logging
//! every turn that changes state), and hands everything meant for the AI back as
//! [`Reply::NeedsAgent`], for the agent layer (milestone M3/M8) to handle.

use std::collections::HashMap;

use crate::input::{Input, parse};
use crate::log::Log;
use crate::state::State;
use crate::world::{CommandResult, CommandSpec, Mechanics, match_item, start_player};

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
    /// `/save [name]`: the frontend writes the save (the core has no file paths).
    Save(Option<String>),
    /// `/load [name]`: the frontend loads it, or lists the saves without a name.
    Load(Option<String>),
    /// `/retry [how]`: the narrator tells the last turn again (`Narrator::retry`).
    Retry {
        /// What to do differently, in the player's words. May be empty.
        note: String,
    },
    /// `/alt`: the game is now at another version of the last turn. The narrator's memory
    /// needs to follow (`Narrator::restore_history`).
    Version {
        /// What was told in this version.
        text: String,
        /// Which one it is, from 1.
        number: usize,
        /// How many there are.
        of: usize,
    },
    /// `/context`: the frontend shows what the narrator receives (SPEC §14).
    Context,
    /// `/recap`: the frontend has the narrator tell the story so far.
    Recap,
    /// `/transcript [md|html]`: the frontend writes the story into a file.
    Transcript(String),
    /// `/illustrate`: the frontend draws an image of this.
    Illustrate(Subject),
    /// `/images [provider | off]`: the frontend shows or changes the image provider.
    Images(Option<String>),
    /// `!name args`: a developer command for the frontend (usage, logs, folders).
    Dev {
        /// The command, lowercased.
        name: String,
        /// Its arguments.
        args: String,
    },
    /// `/model [profile | provider model]`: the frontend lists the narrator profiles, or
    /// switches the narrator, keeping the story so far.
    Model(Option<String>),
}

/// What a transcript entry is, which decides its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// The player's own line, as typed.
    Player,
    /// The narrator's prose.
    Narration,
    /// A deterministic game reply (command results, help).
    System,
    /// A tool call shown with `--show-tools` (`⚙ ...`).
    Tool,
    /// A picture; the text is its alt text.
    Image,
}

/// What `/illustrate` is to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    /// What happened in the last messages: this many, the player's and the replies.
    Last(usize),
    /// Where the player is now, as the game describes it.
    Scene,
    /// Exactly this.
    Prompt(String),
    /// `/illustrate style [what]`: shows the style of the game's pictures, or sets it
    /// (`auto`: lets it be chosen again).
    Style(Option<String>),
}

impl Subject {
    /// How many messages count as "just now".
    pub const RECENT: usize = 6;
    const MOST: usize = 60;

    /// From what follows the command: nothing, `scene`, `last 12` (or `12`), or a prompt.
    fn parse(text: &str) -> Self {
        let text = text.trim();
        let lower = text.to_lowercase();
        let count = lower.strip_prefix("last").unwrap_or(&lower).trim();
        if let Some(style) = text
            .strip_prefix("style")
            .filter(|rest| rest.is_empty() || rest.starts_with(' '))
        {
            return Subject::Style(
                Some(style.trim())
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            );
        }
        match lower.as_str() {
            "" | "last" => Subject::Last(Self::RECENT),
            "scene" => Subject::Scene,
            _ => match count.parse::<usize>() {
                Ok(n) => Subject::Last(n.clamp(1, Self::MOST)),
                Err(_) => Subject::Prompt(text.to_owned()),
            },
        }
    }
}

/// One autocompletion suggestion for the input line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    /// The whole input line after choosing it (ends with a space when more is needed).
    pub text: String,
    /// What to show, e.g. `/take <item>`.
    pub label: String,
    /// A short description, e.g. `Pick something up.` or `here`.
    pub detail: String,
}

/// Developer commands (`!`): (completion, usage, help). `state` and `history` are
/// answered by the core; the frontend answers the rest.
pub const DEV_COMMANDS: [(&str, &str, &str); 15] = [
    (
        "!changes",
        "!changes",
        "What the last reload changed in the scenario's files, line by line.",
    ),
    (
        "!claude ",
        "!claude [what to do]",
        "Open this scenario in Claude Code. Its changes are loaded and shown when it is done.",
    ),
    (
        "!tool ",
        "!tool [name] [args]",
        "Run one of the narrator's tools yourself, or list them.",
    ),
    (
        "!mechanics",
        "!mechanics",
        "The mechanics from scripts: the scenario's, and this game's.",
    ),
    (
        "!keep",
        "!keep",
        "Save the mechanics added in this game into the scenario.",
    ),
    (
        "!edit ",
        "!edit [file]",
        "Edit the scenario: list its files, or open one (new files are created).",
    ),
    (
        "!reload",
        "!reload",
        "Reload the scenario's docs and scripts, keeping the game.",
    ),
    ("!usage", "!usage", "Tokens used this session, per model."),
    (
        "!logs ",
        "!logs [n]",
        "The narrator's last turns: tools, tokens, time, errors.",
    ),
    (
        "!open ",
        "!open [scenario|saves|config|data]",
        "Open a folder (default: the scenario).",
    ),
    (
        "!paths",
        "!paths",
        "Where the scenario, saves, config and data live.",
    ),
    (
        "!state ",
        "!state [pointer]",
        "The raw game state, or the part at a JSON Pointer.",
    ),
    (
        "!keys ",
        "!keys <key...>",
        "Press keys on a script's screen, and show it. `!tick 5` lets time run.",
    ),
    (
        "!history",
        "!history",
        "The event log of this branch, oldest first.",
    ),
    ("!help", "!help", "This list."),
];

/// Engine commands offered by autocompletion: (name, usage, help).
const GAME_COMPLETIONS: [(&str, &str, &str); 23] = [
    (
        "transcript",
        "transcript [md|html]",
        "Write the story so far into a file, as text or a web page.",
    ),
    (
        "continue",
        "continue [how]",
        "The story goes on without you doing anything.",
    ),
    (
        "steer",
        "steer [note|off]",
        "A note the narrator keeps in mind every turn.",
    ),
    (
        "actions",
        "actions",
        "What you can do here, and this scenario's own commands.",
    ),
    (
        "illustrate",
        "illustrate [last n | scene | ...]",
        "Draw what just happened, the last n messages, where you are, or what you say.",
    ),
    (
        "images",
        "images [pollinations|automatic1111|inline|box|off]",
        "Turn scene images on or off.",
    ),
    (
        "choices",
        "choices [on|off]",
        "Directed story: numbered choices every turn.",
    ),
    (
        "model",
        "model [profile]",
        "Switch the narrator's model, keeping the story.",
    ),
    (
        "roll",
        "roll [dice]",
        "Roll dice, e.g. 2d6+1 (default 1d20).",
    ),
    ("hint", "hint [puzzle]", "Get a hint, gentle first."),
    ("recap", "recap", "What happened so far, in short."),
    (
        "context",
        "context",
        "Show exactly what the narrator receives.",
    ),
    (
        "oops",
        "oops <word>",
        "Fix the last word of your last command.",
    ),
    (
        "save",
        "save [name]",
        "Save the game (also saved automatically every turn).",
    ),
    (
        "load",
        "load [name]",
        "Load a saved game; without a name, list them.",
    ),
    ("undo", "undo", "Take back the last turn."),
    (
        "retry",
        "retry [how]",
        "Have the last turn told again, e.g. /retry shorter.",
    ),
    (
        "alt",
        "alt [n]",
        "Switch between the versions of the last turn.",
    ),
    ("rewind", "rewind <n>", "Take back the last n turns."),
    ("again", "again", "Repeat the last command."),
    ("help", "help", "Show the commands."),
    ("menu", "menu", "Leave the game, back to the main menu."),
    ("quit", "quit", "Leave the game."),
];

/// At most this many suggestions are offered; frontends show a scrolling window of them.
const MAX_COMPLETIONS: usize = 50;

/// A side panel: a title and lines of text (UI.md §5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    /// Panel title.
    pub title: String,
    /// Its lines.
    pub lines: Vec<String>,
}

/// A command that has something to work on here and now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Possible {
    /// Its name.
    pub command: String,
    /// One line of help.
    pub help: String,
    /// Whether it goes somewhere.
    pub moves: bool,
    /// What it can take, with a detail: where a way leads, or where a thing is.
    pub what: Vec<(String, String)>,
}

/// What the log shows as typed for a stretch of playing on a script's screen.
pub const PLAYED: &str = "!keys";

/// Commands of the game itself, with their aliases: a scenario can't take their names.
const ENGINE_COMMANDS: [&str; 30] = [
    "transcript",
    "continue",
    "steer",
    "quit",
    "menu",
    "recap",
    "context",
    "actions",
    "commands",
    "model",
    "narrator",
    "save",
    "load",
    "help",
    "undo",
    "rewind",
    "retry",
    "alt",
    "hint",
    "hints",
    "choices",
    "directed",
    "roll",
    "oops",
    "again",
    "g",
    "illustrate",
    "draw",
    "picture",
    "images",
];

/// Whether `/name` belongs to the game (`/undo`, `/save`...) and not to its world.
pub fn is_engine_command(name: &str) -> bool {
    ENGINE_COMMANDS.contains(&name)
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
const GAME_COMMANDS: [(&str, &str); 23] = [
    (
        "/transcript [md|html]",
        "Write the story so far into a file, as text or a web page.",
    ),
    (
        "/continue [how]",
        "The story goes on without you doing anything.",
    ),
    (
        "/steer [note|off]",
        "A note the narrator keeps in mind every turn.",
    ),
    ("/recap", "What happened so far, in short."),
    (
        "/actions",
        "What you can do here, and this scenario's own commands.",
    ),
    (
        "/illustrate [last n | scene | ...]",
        "Draw what just happened, the last n messages, where you are, or what you say.",
    ),
    (
        "/images [provider|off]",
        "Images: pollinations (free, online) or automatic1111 (free, local), off; inline or box.",
    ),
    (
        "/choices [on|off]",
        "Directed story: the narrator offers numbered choices every turn (type the number).",
    ),
    (
        "/model [profile]",
        "List narrator profiles, or switch to one (or `/model <provider> <model>`).",
    ),
    ("/roll [dice]", "Roll dice, e.g. 2d6+1 (default 1d20)."),
    ("/hint [puzzle]", "Get a hint, gentle first."),
    ("/context", "Show exactly what the narrator receives."),
    ("/oops <word>", "Fix the last word of your last command."),
    (
        "/save [name]",
        "Save the game (also saved automatically every turn).",
    ),
    (
        "/load [name]",
        "Load a saved game; without a name, list them.",
    ),
    ("/undo", "Take back the last turn."),
    (
        "/retry [how]",
        "Have the last turn told again, e.g. /retry shorter.",
    ),
    ("/alt [n]", "Switch between the versions of the last turn."),
    ("/rewind <n>", "Take back the last n turns."),
    ("/again (/g)", "Repeat the last command."),
    ("/help", "Show this list."),
    ("/menu", "Leave the game, back to the main menu."),
    ("/quit", "Leave the game."),
];

/// A running game.
pub struct Game {
    pub(crate) state: State,
    log: Log,
    pub(crate) mechanics: Mechanics,
    pub(crate) scripting: Option<crate::live::Scripting>,
    puzzles: Vec<crate::hints::Puzzle>,
    sessions: HashMap<String, PlayerSession>,
}

impl Game {
    /// A game resumed from a saved state and log (see [`crate::save`]).
    pub fn from_parts(state: State, log: Log) -> Self {
        Game {
            log,
            ..Game::new(state)
        }
    }

    /// The scenario's puzzles and hints, for `/hint` (from [`crate::hints::parse`]).
    pub fn set_puzzles(&mut self, puzzles: Vec<crate::hints::Puzzle>) {
        self.puzzles = puzzles;
    }

    /// Replaces the state and log (loading a save) while keeping this game's mechanics,
    /// so a scenario's scripts stay loaded. Per-player memory (pronouns, `/again`) resets.
    pub fn restore(&mut self, state: State, log: Log) {
        self.state = state;
        self.log = log;
        self.sessions.clear();
        self.sync_scripts();
    }

    /// A game over a starting state with the given mechanics: the scenario's
    /// scripts and their mixins.
    pub fn with_mechanics(state: State, mechanics: Mechanics) -> Self {
        Game {
            mechanics,
            ..Game::new(state)
        }
    }

    /// A game over a starting state without any mechanics: it has no commands but the
    /// game's own. A scenario's scripts bring the rest ([`Game::with_scripts`]).
    pub fn new(state: State) -> Self {
        Game {
            state,
            log: Log::default(),
            mechanics: Mechanics::default(),
            scripting: None,
            puzzles: Vec::new(),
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
        Ok(self.look(player))
    }

    /// Where the player is: what `/look` says, if the scenario has one. Changes nothing.
    fn look(&self, player: &str) -> String {
        self.answer(player, "look")
            .unwrap_or_else(|| crate::world::describe_room(&self.state, player))
    }

    /// What a command would reply, tried on a copy of the game.
    fn answer(&self, player: &str, command: &str) -> Option<String> {
        let mut copy = self.state.clone();
        match self.mechanics.run(&mut copy, player, command, "") {
            CommandResult::Done { text, .. } | CommandResult::Refused { text } => Some(text),
            _ => None,
        }
    }

    /// Moves the game to another point in the event log (`None`: before the first turn).
    pub fn switch_to(&mut self, turn: Option<usize>) -> Result<(), String> {
        let moved = self.log.switch_to(&mut self.state, turn);
        self.sync_scripts();
        moved.map_err(|e| e.to_string())
    }

    /// Handles one typed line from a player.
    pub fn submit(&mut self, player: &str, line: &str) -> Reply {
        let reply = self.submit_line(player, line);
        self.sync_scripts(); // undo and rewind can bring mechanics back, or take them
        reply
    }

    fn submit_line(&mut self, player: &str, line: &str) -> Reply {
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
            Input::Dev { name, args } => self.dev(player, &name, &args),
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
            "quit" | "menu" => Reply::Quit,
            "context" => Reply::Context,
            "recap" => Reply::Recap,
            "transcript" => Reply::Transcript(args.trim().to_owned()),
            "continue" => Reply::NeedsAgent(Input::Continue {
                text: args.trim().to_owned(),
            }),
            "steer" => self.steer(player, typed, args),
            "illustrate" | "draw" | "picture" => Reply::Illustrate(Subject::parse(args)),
            "images" => Reply::Images((!args.trim().is_empty()).then(|| args.trim().to_owned())),
            "actions" | "commands" => Reply::Text(self.actions(player)),
            "model" | "narrator" => {
                Reply::Model((!args.trim().is_empty()).then(|| args.trim().to_owned()))
            }
            "save" => Reply::Save((!args.trim().is_empty()).then(|| args.trim().to_owned())),
            "load" => Reply::Load((!args.trim().is_empty()).then(|| args.trim().to_owned())),
            "help" => Reply::Text(self.help()),
            "undo" => Reply::Text(match self.log.undo(&mut self.state) {
                Ok(Some(input)) => format!("Undone: {input}"),
                Ok(None) => "Nothing to undo.".to_owned(),
                Err(e) => format!("Could not undo: {e}"),
            }),
            "rewind" => Reply::Text(self.rewind(args)),
            "retry" => match self.story_turn() {
                Ok(_) => Reply::Retry {
                    note: args.trim().to_owned(),
                },
                Err(why) => Reply::Text(why),
            },
            "alt" => self.alternative(args),
            "hint" | "hints" => self.hint(player, typed, args),
            "choices" | "directed" => self.choices(player, typed, args),
            "roll" => {
                let expression = if args.trim().is_empty() {
                    "1d20"
                } else {
                    args.trim()
                };
                let Ok(dice) = crate::dice::Dice::parse(expression) else {
                    return Reply::Text(
                        "Usage: /roll [dice], e.g. /roll 2d6+1 (default 1d20).".to_owned(),
                    );
                };
                match crate::dice::roll(&mut self.state, &dice) {
                    Ok((roll, change)) => {
                        let faces: Vec<String> = roll.dice.iter().map(u32::to_string).collect();
                        let text = if roll.dice.len() == 1 && dice.bonus == 0 {
                            format!("🎲 {dice}: {}", roll.total)
                        } else {
                            format!("🎲 {dice}: {} ({})", roll.total, faces.join(" + "))
                        };
                        self.log.record(player, typed, &text, vec![change]);
                        Reply::Text(text)
                    }
                    Err(e) => Reply::Text(format!("Could not roll: {e}")),
                }
            }
            "oops" => {
                let word = args.trim();
                match (word.is_empty(), self.session(player).last_command.clone()) {
                    (true, _) => Reply::Text(
                        "Usage: /oops <word> fixes the last word of your last command.".to_owned(),
                    ),
                    (false, None) => Reply::Text("There is nothing to correct yet.".to_owned()),
                    (false, Some((name, args))) => {
                        let mut words: Vec<&str> = args.split_whitespace().collect();
                        words.pop();
                        words.push(word);
                        let args = words.join(" ");
                        let typed = format!("/{name} {args}");
                        self.run_command(player, &typed, &name, &args)
                    }
                }
            }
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

    /// `/hint`: list the puzzles; `/hint <number or words>`: the next hint for one.
    /// Hints seen are kept in `/players/<id>/hints`, so they are saved and undoable.
    fn hint(&mut self, player: &str, typed: &str, args: &str) -> Reply {
        if self.puzzles.is_empty() {
            return Reply::Text(
                "This scenario has no hints. (Its author can add a hints.md.)".to_owned(),
            );
        }
        let seen = |game: &Game, title: &str| {
            game.state
                .get(&format!("/players/{player}/hints/{}", escape(title)))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize
        };
        let query = args.trim().to_lowercase();
        if query.is_empty() {
            let mut lines = vec!["Hints for:".to_owned()];
            for (i, puzzle) in self.puzzles.iter().enumerate() {
                lines.push(format!(
                    "  {}. {} ({} of {} seen)",
                    i + 1,
                    puzzle.title,
                    seen(self, &puzzle.title),
                    puzzle.tiers.len()
                ));
            }
            lines.push("Type /hint <number or words> for the next hint, gentle first.".to_owned());
            return Reply::Text(lines.join("\n"));
        }
        let found = match query.parse::<usize>() {
            Ok(n) => self.puzzles.get(n.wrapping_sub(1)),
            Err(_) => self.puzzles.iter().find(|p| {
                query
                    .split_whitespace()
                    .all(|w| p.title.to_lowercase().contains(w))
            }),
        };
        let Some(puzzle) = found.cloned() else {
            return Reply::Text(format!(
                "No puzzle matches `{}`. /hint lists them.",
                args.trim()
            ));
        };
        let count = seen(self, &puzzle.title);
        if count >= puzzle.tiers.len() {
            return Reply::Text(format!(
                "No more hints for this one. The last was: {}",
                puzzle.tiers[puzzle.tiers.len() - 1]
            ));
        }
        let path = format!("/players/{player}/hints/{}", escape(&puzzle.title));
        let text = format!(
            "Hint {} of {} ({}): {}",
            count + 1,
            puzzle.tiers.len(),
            puzzle.title,
            puzzle.tiers[count]
        );
        match self.state.set(&path, serde_json::json!(count + 1)) {
            Ok(change) => {
                self.log.record(player, typed, &text, vec![change]);
                Reply::Text(text)
            }
            Err(e) => Reply::Text(format!("Could not record the hint: {e}")),
        }
    }

    /// The last turn's id and what was typed, if the narrator told it.
    pub fn story_turn(&self) -> Result<(usize, Input), String> {
        let Some(turn) = self.log.head() else {
            return Err("There is no story turn to retry yet.".to_owned());
        };
        match parse(&turn.input) {
            input @ (Input::InStory { .. } | Input::Direct { .. } | Input::Narrate { .. }) => {
                Ok((turn.id, input))
            }
            Input::Command { name, args } if name == "continue" => {
                Ok((turn.id, Input::Continue { text: args }))
            }
            _ => Err(format!(
                "The last turn ({}) was a command, not a story turn: it would come out the same. \
                 /undo takes it back.",
                turn.input
            )),
        }
    }

    /// `/alt [n]`: the next version of the last turn, or the n-th.
    fn alternative(&mut self, args: &str) -> Reply {
        let Some(head) = self.log.head() else {
            return Reply::Text("Nothing has happened yet.".to_owned());
        };
        let siblings = self.log.children(head.parent).into_iter();
        let versions: Vec<usize> = siblings
            .filter(|turn| turn.input == head.input && turn.player == head.player)
            .map(|turn| turn.id)
            .collect();
        let of = versions.len();
        if of < 2 {
            return Reply::Text(
                "There is only one version of the last turn. /retry tells it again.".to_owned(),
            );
        }
        let now = versions.iter().position(|id| *id == head.id).unwrap_or(0);
        let next = match args.trim() {
            "" => (now + 1) % of,
            n => match n.parse::<usize>() {
                Ok(n) if (1..=of).contains(&n) => n - 1,
                _ => {
                    return Reply::Text(format!(
                        "There are {of} versions of the last turn: /alt 1 to /alt {of}."
                    ));
                }
            },
        };
        if let Err(e) = self.log.switch_to(&mut self.state, Some(versions[next])) {
            return Reply::Text(format!("Could not switch: {e}"));
        }
        Reply::Version {
            text: self
                .log
                .head()
                .map(|turn| turn.output.clone())
                .unwrap_or_default(),
            number: next + 1,
            of,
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
                // Time passes when something happened (or the player waits for it to):
                // looking around is free.
                let waits = self.mechanics.spec(name).is_some_and(|s| s.takes_time);
                if changes.is_empty() && !waits {
                    return Reply::Text(text);
                }
                let (events, more) = self.end_turn(player);
                let mut changes = changes;
                changes.extend(more);
                let mut text = text;
                for event in events {
                    text.push_str("\n\n");
                    text.push_str(&event);
                }
                self.log.record(player, typed, &text, changes);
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

    /// The scenario's commands, one per line, for the main agent's instructions.
    pub fn world_help(&self) -> String {
        let lines = command_lines(&self.mechanics.commands());
        if lines.is_empty() {
            return "(none: this is a story without commands)".to_owned();
        }
        lines.join("\n")
    }

    /// The names of the scenario's commands (from its scripts and from mechanics added
    /// while playing).
    pub fn commands(&self) -> Vec<String> {
        let commands = self.mechanics.commands().into_iter();
        commands.map(|spec| spec.name).collect()
    }

    /// The scenario's commands as they are typed, each with what it does.
    pub fn command_help(&self) -> Vec<(String, String)> {
        let commands = self.mechanics.commands().into_iter();
        commands
            .map(|spec| (format!("/{}", spec.syntax), spec.help))
            .collect()
    }

    /// What can be done here and now, for frontends with buttons: say `/command name`.
    pub fn possible(&self, player: &str) -> Vec<Possible> {
        let here = self
            .mechanics
            .possible_here(&self.state, player)
            .into_iter();
        here.map(|(spec, what)| Possible {
            command: spec.name,
            help: spec.help,
            moves: spec.takes == crate::world::Takes::Exit,
            what,
        })
        .collect()
    }

    /// `/actions`: the scenario's commands, and what can be done here and now.
    fn actions(&self, player: &str) -> String {
        let commands = command_lines(&self.mechanics.commands());
        let mut parts = vec![if commands.is_empty() {
            "This scenario has no commands.".to_owned()
        } else {
            format!("{COMMANDS}\n{}", commands.join("\n"))
        }];
        let here: Vec<String> = self
            .possible(player)
            .into_iter()
            .map(|action| {
                let what: Vec<String> = action
                    .what
                    .into_iter()
                    .map(|(name, detail)| match detail.as_str() {
                        // A way says where it leads; that a thing is here goes without saying.
                        place if action.moves && !place.is_empty() => format!("{name} ({place})"),
                        _ => name,
                    })
                    .collect();
                format!("/{} {}", action.command, what.join(", "))
            })
            .collect();
        if !here.is_empty() {
            parts.push(format!("Here and now:\n  {}", here.join("\n  ")));
        }
        parts.push("Or say what you do in your own words. /help lists every command.".to_owned());
        parts.join("\n\n")
    }

    /// Where the player is and what they carry, as the commands would describe it.
    /// Changes nothing.
    pub fn situation(&self, player: &str) -> String {
        let mut parts = Vec::new();
        let at = self.state.get(&format!("/players/{player}/location"));
        if at.is_some() {
            parts.push(self.look(player));
        }
        parts.extend(self.answer(player, "inventory"));
        parts.extend(self.mechanics.context(&self.state, player));
        parts.join("\n")
    }

    /// Autocompletion for the input line, like Claude Code's: command names after `/`,
    /// then their arguments (items here or carried, exits), and agents after `@`.
    pub fn complete(&self, player: &str, input: &str) -> Vec<Completion> {
        let text = input.trim_start();
        let mut out = if let Some(rest) = text.strip_prefix('/') {
            match rest.split_once(' ') {
                None => self.complete_command(&rest.to_lowercase()),
                Some((command, partial)) => self.complete_argument(player, command, partial),
            }
        } else if text.starts_with('!') && !text.contains(' ') {
            let typed = text.to_lowercase();
            // The scenario's own tools too: `!raise_alarm` runs one.
            let tools = self.tools().into_iter().map(|tool| Completion {
                text: format!("!{} ", tool.name),
                label: format!("!{}", tool.name),
                detail: tool.description,
            });
            let tools = tools.filter(|c| c.label.starts_with(typed.as_str()));
            DEV_COMMANDS
                .iter()
                .filter(|(name, _, _)| name.trim_end().starts_with(typed.as_str()))
                .map(|(name, usage, help)| Completion {
                    text: (*name).to_owned(),
                    label: (*usage).to_owned(),
                    detail: (*help).to_owned(),
                })
                .chain(tools)
                .collect()
        } else if text.starts_with('@') && !text.contains(' ') {
            vec![Completion {
                text: "@ ".to_owned(),
                label: "@".to_owned(),
                detail: "talk to the narrator (the main agent) about the story".to_owned(),
            }]
        } else {
            Vec::new()
        };
        out.truncate(MAX_COMPLETIONS);
        out
    }

    fn complete_command(&self, typed: &str) -> Vec<Completion> {
        // (name, aliases, usage, help) for every mechanic command and engine command.
        let mut entries: Vec<(String, Vec<String>, String, String)> = self
            .mechanics
            .commands()
            .into_iter()
            .map(|spec| (spec.name, spec.aliases, spec.syntax, spec.help))
            .collect();
        entries.extend(GAME_COMPLETIONS.iter().map(|(name, usage, help)| {
            (
                (*name).to_owned(),
                Vec::new(),
                (*usage).to_owned(),
                (*help).to_owned(),
            )
        }));
        let rank = |name: &str, aliases: &[String]| {
            if name.starts_with(typed) {
                Some(0)
            } else if aliases.iter().any(|a| a.starts_with(typed)) {
                Some(1)
            } else if name.contains(typed) {
                Some(2)
            } else {
                None
            }
        };
        let mut ranked: Vec<(usize, Completion)> = entries
            .into_iter()
            .filter_map(|(name, aliases, syntax, help)| {
                rank(&name, &aliases).map(|r| {
                    let needs_more = syntax.contains('<');
                    (
                        r,
                        Completion {
                            text: format!("/{name}{}", if needs_more { " " } else { "" }),
                            label: format!("/{syntax}"),
                            detail: help,
                        },
                    )
                })
            })
            .collect();
        ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.text.cmp(&b.1.text)));
        ranked.into_iter().map(|(_, c)| c).collect()
    }

    fn complete_argument(&self, player: &str, command: &str, partial: &str) -> Vec<Completion> {
        let partial = partial.trim_start().to_lowercase();
        let candidates: Vec<(String, String)> = if matches!(command, "illustrate" | "draw") {
            vec![
                (
                    "last 6".to_owned(),
                    "what happened in the last 6 messages".to_owned(),
                ),
                ("scene".to_owned(), "where you are".to_owned()),
                (
                    "style ".to_owned(),
                    "how the pictures look; `style auto` chooses again".to_owned(),
                ),
            ]
        } else if command == "hint" || command == "hints" {
            self.puzzles
                .iter()
                .map(|p| (p.title.clone(), format!("{} hints", p.tiers.len())))
                .collect()
        } else if command == "help" {
            self.complete_command("")
                .into_iter()
                .map(|c| {
                    (
                        c.text.trim_start_matches('/').trim_end().to_owned(),
                        c.detail,
                    )
                })
                .collect()
        } else {
            self.mechanics.candidates(&self.state, player, command)
        };
        candidates
            .into_iter()
            .filter(|(name, _)| {
                let lower = name.to_lowercase();
                lower.starts_with(&partial)
                    || lower.split_whitespace().any(|w| w.starts_with(&partial))
            })
            .map(|(name, detail)| Completion {
                text: format!("/{command} {name}"),
                label: name,
                detail,
            })
            .collect()
    }

    /// The side panels for a player (UI.md §5), from the scenario's scripts. Frontends
    /// only draw these.
    pub fn panels(&self, player: &str) -> Vec<Panel> {
        self.mechanics.panels(&self.state, player)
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
        self.sync_scripts();
    }

    /// The tools the scenario's mechanics offer the narrator (e.g. from scripts).
    pub fn tools(&self) -> Vec<crate::world::ToolDef> {
        self.mechanics.tools()
    }

    /// Runs a mechanic's tool for the narrator. Like [`Game::tool_command`], nothing is
    /// logged: the agent layer logs the whole story turn.
    pub fn tool_call(
        &mut self,
        player: &str,
        name: &str,
        args: &serde_json::Value,
    ) -> Result<(String, Vec<crate::state::Change>), String> {
        match self
            .mechanics
            .call_tool(&mut self.state, player, name, args)
        {
            CommandResult::Done { text, changes, .. } => Ok((text, changes)),
            CommandResult::Refused { text } | CommandResult::Ask { text, .. } => {
                Ok((text, Vec::new()))
            }
            CommandResult::Unknown => Err(format!("unknown tool `{name}`")),
        }
    }

    /// One edit from the director (`@`, the narrator's `edit_state` tool), under
    /// `/world` or `/players` only: `set` (create or replace), `append` (to an array,
    /// created if missing) or `remove`. Not logged on its own: it belongs to the
    /// turn, so `/undo` takes it back with the rest.
    pub fn tool_edit(
        &mut self,
        op: &str,
        path: &str,
        value: Option<serde_json::Value>,
    ) -> Result<crate::state::Change, String> {
        let allowed = ["/world/", "/players/"]
            .iter()
            .any(|root| path.starts_with(root) && path.len() > root.len());
        if !allowed {
            return Err(format!(
                "`{path}`: the director can edit paths under /world/ or /players/ only"
            ));
        }
        if path.starts_with(crate::live::PATH) {
            return Err("write mechanics with the `mechanic` tool, which checks them".to_owned());
        }
        // `/world/items`, `/world/rooms`, `/players/<id>`: replacing or removing a whole
        // collection would wipe everything in it; edit one entry instead.
        let depth = path.split('/').count() - 1;
        let collection = matches!(self.state.get(path), Some(serde_json::Value::Object(_)))
            && (depth <= 2 || (path.starts_with("/players/") && depth == 2));
        if collection && matches!(op, "set" | "remove") {
            return Err(format!(
                "`{path}` is a whole collection: {op} one entry instead, e.g. \
                 /world/items/<id>, /world/rooms/<id> or /players/<id>/inventory"
            ));
        }
        match (op, value) {
            ("set", Some(value)) => self.state.set(path, value).map_err(|e| e.to_string()),
            ("append", Some(value)) => {
                let mut list = match self.state.get(path) {
                    None => Vec::new(),
                    Some(serde_json::Value::Array(items)) => items.clone(),
                    Some(_) => return Err(format!("`{path}` is not a list")),
                };
                list.push(value);
                self.state
                    .set(path, serde_json::Value::Array(list))
                    .map_err(|e| e.to_string())
            }
            ("remove", _) => self.state.remove(path).map_err(|e| e.to_string()),
            ("set" | "append", None) => Err(format!("`{op}` needs a value")),
            (other, _) => Err(format!("unknown op `{other}`: use set, append or remove")),
        }
    }

    /// A skill check for the narrator's `skill_check` tool: not logged on its own (it
    /// belongs to the story turn). Returns the check and its change.
    pub fn tool_check(
        &mut self,
        chance: u32,
    ) -> Result<(crate::dice::Check, crate::state::Change), String> {
        crate::dice::check(&mut self.state, chance)
    }

    /// Merges a freshly loaded world (`/world` from the scenario's docs) into the game,
    /// as one undoable turn. New rooms and items are added. For existing ones, what the
    /// docs describe (name, desc, exits, aliases, ...) is updated, but what play changed
    /// stays: room `items`, item `lit`, and everything outside rooms and items.
    /// Returns a summary.
    pub fn reload_world(&mut self, player: &str, fresh: &serde_json::Value) -> String {
        const PLAYED: [&str; 2] = ["items", "lit"];
        let mut changes = Vec::new();
        let mut added = [0usize; 2];
        let mut updated = 0usize;
        for (index, kind) in ["rooms", "items"].into_iter().enumerate() {
            let Some(entries) = fresh.get(kind).and_then(serde_json::Value::as_object) else {
                continue;
            };
            for (id, value) in entries {
                let path = format!("/world/{kind}/{id}");
                match self.state.get(&path).cloned() {
                    None => {
                        if let Ok(change) = self.state.set(&path, value.clone()) {
                            changes.push(change);
                            added[index] += 1;
                        }
                    }
                    Some(current) => {
                        let Some(fields) = value.as_object() else {
                            continue;
                        };
                        let mut touched = false;
                        for (field, new) in fields {
                            if PLAYED.contains(&field.as_str()) || current.get(field) == Some(new) {
                                continue;
                            }
                            if let Ok(change) =
                                self.state.set(&format!("{path}/{field}"), new.clone())
                            {
                                changes.push(change);
                                touched = true;
                            }
                        }
                        updated += usize::from(touched);
                    }
                }
            }
        }
        let plural =
            |n: usize, word: &str| format!("{n} new {word}{}", if n == 1 { "" } else { "s" });
        let summary = format!(
            "{}, {}, {updated} updated",
            plural(added[0], "room"),
            plural(added[1], "item")
        );
        if !changes.is_empty() {
            self.log.record(player, "!reload", &summary, changes);
        }
        summary
    }

    /// `!state` and `!history` here; other developer commands go to the frontend.
    fn dev(&mut self, player: &str, name: &str, args: &str) -> Reply {
        match name {
            "state" => {
                let pointer = args.trim();
                let whole = self.state.to_json();
                let value = if pointer.is_empty() {
                    Some(&whole)
                } else {
                    self.state.get(pointer)
                };
                Reply::Text(match value {
                    Some(value) => serde_json::to_string_pretty(value)
                        .unwrap_or_else(|e| format!("(could not show it: {e})")),
                    None => format!("Nothing at {pointer}."),
                })
            }
            "mechanics" => Reply::Text(self.mechanics_text()),
            // For walkthroughs and line mode, where no keys arrive one by one.
            "keys" | "key" | "tick" => {
                let mut said = Vec::new();
                if name == "tick" {
                    let times = args.trim().parse().unwrap_or(1).min(10_000);
                    said.extend((0..times).filter_map(|_| self.tick(player)));
                } else {
                    said.extend(
                        args.split_whitespace()
                            .filter_map(|k| self.press(player, k)),
                    );
                }
                if let Some(canvas) = self.canvas(player) {
                    said.push(canvas.plain());
                    said.push(canvas.keys_line());
                }
                said.retain(|text| !text.is_empty());
                Reply::Text(if said.is_empty() {
                    "No script shows a screen now.".to_owned()
                } else {
                    said.join("\n")
                })
            }
            "history" => {
                let turns = self.log.current_branch();
                if turns.is_empty() {
                    return Reply::Text("No turns yet.".to_owned());
                }
                Reply::Text(
                    turns
                        .iter()
                        .map(|t| {
                            format!(
                                "#{} {}: {} ({} change{})",
                                t.id,
                                t.player,
                                t.input,
                                t.changes.len(),
                                if t.changes.len() == 1 { "" } else { "s" }
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            }
            _ => Reply::Dev {
                name: name.to_owned(),
                args: args.to_owned(),
            },
        }
    }

    /// Whether the story is directed: the narrator offers numbered choices every turn
    /// (`/world/settings/choices`, so scenarios can start directed and saves keep it).
    pub fn directed(&self) -> bool {
        self.state
            .get("/world/settings/choices")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    }

    /// What the player wants the narrator to keep in mind every turn (`/steer`), if
    /// anything. It is in the state like `/choices`, so saves keep it and undo works.
    pub fn steering(&self) -> Option<&str> {
        let note = self.state.get("/world/settings/steer")?.as_str()?;
        (!note.is_empty()).then_some(note)
    }

    /// The screen a script shows now, if any.
    pub fn canvas(&self, player: &str) -> Option<crate::canvas::Canvas> {
        self.mechanics.canvas(&self.state, player)
    }

    /// Presses a key on that screen. Returns what it has to say, if anything.
    pub fn press(&mut self, player: &str, key: &str) -> Option<String> {
        let result = self.mechanics.key(&mut self.state, player, key);
        self.played(player, result)
    }

    /// Lets a moment pass on that screen. Returns what it has to say, if anything.
    pub fn tick(&mut self, player: &str) -> Option<String> {
        let result = self.mechanics.tick(&mut self.state, player);
        self.played(player, result)
    }

    /// Logs playing on a screen. One stretch of it is one turn, until the screen says
    /// something or anything else happens: `/undo` takes back the stretch.
    fn played(&mut self, player: &str, result: CommandResult) -> Option<String> {
        let (text, changes) = match result {
            CommandResult::Done { text, changes, .. } => (text, changes),
            CommandResult::Refused { text } | CommandResult::Ask { text, .. } => {
                return Some(text);
            }
            CommandResult::Unknown => return None,
        };
        if changes.is_empty() {
            return (!text.is_empty()).then_some(text);
        }
        let goes_on = self.log.head().is_some_and(|turn| {
            turn.input == PLAYED && turn.player == player && turn.output.is_empty()
        });
        if goes_on {
            self.log.extend_head(&text, changes);
        } else {
            self.log.record(player, PLAYED, &text, changes);
        }
        (!text.is_empty()).then_some(text)
    }

    /// Keeps notes of the story up to and including a turn (see [`Log::summary`]).
    pub fn summarize(&mut self, turn: usize, notes: String) {
        self.log.summarize(turn, notes);
    }

    /// How the game's pictures look (see [`crate::log::Art`]).
    pub fn art(&self) -> &crate::log::Art {
        self.log.art()
    }

    /// How the game's pictures look, to change it.
    pub fn art_mut(&mut self) -> &mut crate::log::Art {
        self.log.art_mut()
    }

    /// The last `n` messages of the conversation, oldest first: what was typed, and what
    /// came back. `!` lines are not part of it.
    pub fn last_messages(&self, n: usize) -> Vec<String> {
        let turns = self.log.current_branch().into_iter();
        let mut messages: Vec<String> = turns
            .filter(|turn| !turn.input.starts_with('!'))
            .flat_map(|turn| {
                [
                    format!("{}: {}", turn.player, turn.input),
                    turn.output.clone(),
                ]
            })
            .filter(|message| !message.trim().is_empty())
            .collect();
        messages.drain(..messages.len().saturating_sub(n));
        messages
    }

    /// Whether this game is open: nothing is given, the player makes it up with the
    /// narrator as they go (`/world/open`, so any scenario can be).
    pub fn open(&self) -> bool {
        let open = self.state.get("/world/open");
        open.and_then(serde_json::Value::as_bool).unwrap_or(false)
    }

    /// What the game is called, if it was named while playing (`/world/title`).
    pub fn title(&self) -> Option<&str> {
        let title = self.state.get("/world/title")?.as_str()?.trim();
        (!title.is_empty()).then_some(title)
    }

    fn choices(&mut self, player: &str, typed: &str, args: &str) -> Reply {
        let on = match args.trim() {
            "" => {
                return Reply::Text(format!(
                    "Directed story is {}. Use /choices on or /choices off.",
                    if self.directed() { "on" } else { "off" }
                ));
            }
            "on" | "yes" => true,
            "off" | "no" => false,
            _ => return Reply::Text("Usage: /choices [on|off]".to_owned()),
        };
        let text = if on {
            "Directed story on: the narrator ends each turn with numbered choices. Type a \
             number to pick one, or anything else to go your own way."
        } else {
            "Directed story off: free play."
        };
        match self
            .state
            .set("/world/settings/choices", serde_json::Value::Bool(on))
        {
            Ok(change) => {
                self.log.record(player, typed, text, vec![change]);
                Reply::Text(text.to_owned())
            }
            Err(e) => Reply::Text(format!("Could not change it: {e}")),
        }
    }

    /// `/steer`: shows the note; `/steer <note>`: sets it; `/steer off`: drops it.
    fn steer(&mut self, player: &str, typed: &str, args: &str) -> Reply {
        let note = match args.trim() {
            "" => {
                return Reply::Text(match self.steering() {
                    Some(note) => {
                        format!("The narrator keeps in mind: {note}\n/steer off ends it.")
                    }
                    None => "Nothing in particular. /steer <note> tells the narrator what to keep \
                             in mind from now on, e.g. /steer slower, and more about the weather."
                        .to_owned(),
                });
            }
            "off" | "none" => "",
            note => note,
        };
        let text = if note.is_empty() {
            "The narrator goes its own way again.".to_owned()
        } else {
            format!("The narrator keeps in mind from now on: {note}")
        };
        match self.state.set("/world/settings/steer", note.into()) {
            Ok(change) => {
                self.log.record(player, typed, &text, vec![change]);
                Reply::Text(text)
            }
            Err(e) => Reply::Text(format!("Could not change it: {e}")),
        }
    }

    /// Lets time pass at the end of a story turn: the mechanics' turn hooks. Returns
    /// what happened, to show the player, and the changes, which belong to the turn
    /// (pass them to [`Game::record_turn`]). Commands do this on their own.
    pub fn end_turn(&mut self, player: &str) -> (Vec<String>, Vec<crate::state::Change>) {
        self.mechanics.end_turn(&mut self.state, player)
    }

    /// Logs a story turn (all its changes as one undo step). Returns its id in the log.
    pub fn record_turn(
        &mut self,
        player: &str,
        input: &str,
        output: &str,
        changes: Vec<crate::state::Change>,
    ) -> usize {
        self.log.record(player, input, output, changes)
    }

    fn help(&self) -> String {
        let mut lines = Vec::new();
        let commands = command_lines(&self.mechanics.commands());
        if !commands.is_empty() {
            lines.push(COMMANDS.to_owned());
            lines.extend(commands);
        }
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

/// The heading over a scenario's commands.
const COMMANDS: &str = "In this scenario:";

/// Commands as help shows them: usage, aliases, what it does.
fn command_lines(commands: &[CommandSpec]) -> Vec<String> {
    let line = |spec: &CommandSpec| {
        let mut usage = format!("/{}", spec.syntax);
        if !spec.aliases.is_empty() {
            let aliases: Vec<String> = spec.aliases.iter().map(|a| format!("/{a}")).collect();
            usage.push_str(&format!(" ({})", aliases.join(", ")));
        }
        format!("  {usage:<34} {}", spec.help)
    };
    commands.iter().map(line).collect()
}

/// A JSON Pointer segment: `~` and `/` escaped.
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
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
