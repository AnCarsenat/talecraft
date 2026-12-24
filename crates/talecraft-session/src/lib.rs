//! A game as a player has it, for any frontend: the scenario library, preparing and
//! loading games, and a [`Session`] that takes typed lines and returns what to show. The
//! terminal and the Godot client only draw it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use talecraft_ai::agent::Narrator;
use talecraft_ai::config::Config;
use talecraft_ai::provider::Provider;
use talecraft_core::game::{EntryKind, Game, PLAYED};
use talecraft_core::library::{Library, Source, data_dir, short_name};
use talecraft_core::save::{self, AUTOSAVE, SaveInfo, saves_root};
use talecraft_core::scenario::Scenario;
use talecraft_core::state::State;
use talecraft_core::walk::PLAYER;
use talecraft_mcp::Hub;
use talecraft_script::{LuaHost, Scripts, rules};

pub mod changes;
pub mod claude;
mod made;
mod session;
pub mod transcript;
pub mod worker;

pub use session::{Follow, Session};

/// What [`profile_label`] says before any narrator was set up.
pub const NO_NARRATOR: &str = "no narrator configured";

/// The tag of a scenario that is still being made: the library shows it once it is saved.
pub const OPEN_TAG: &str = "open";

/// Whether `program` is on the PATH.
pub fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            let file = dir.join(program);
            file.is_file() || (cfg!(windows) && file.with_extension("exe").is_file())
        })
    })
}

/// Starts a new scenario: an open game with nothing in it, where the player says what it
/// should be. `line` is what they said already, if anything. It gets a folder like any
/// scenario.
pub fn open_game(line: &str, options: &PlayOptions) -> Result<Prepared, Vec<String>> {
    let fail = |e: String| vec![e];
    if profile_label(options) == NO_NARRATOR {
        return Err(fail(
            "This needs a narrator: choose one first, in Settings or with `talecraft setup`."
                .to_owned(),
        ));
    }
    let data = data_dir().ok_or_else(|| fail("no data folder (HOME is not set)".to_owned()))?;
    open_library_in(&data).map_err(fail)?;
    let words: Vec<&str> = line.split_whitespace().take(6).collect();
    let title = match words.join(" ") {
        title if title.is_empty() => "New scenario".to_owned(),
        title => title.chars().take(48).collect(),
    };
    let write = || -> io::Result<PathBuf> {
        let folder = new_folder(&data.join("scenarios"), &title)?;
        let mut scenario = toml::Table::new();
        scenario.insert("title".to_owned(), title.clone().into());
        scenario.insert("tags".to_owned(), vec![OPEN_TAG].into());
        let mut manifest = toml::Table::new();
        manifest.insert("scenario".to_owned(), scenario.into());
        fs::write(folder.join("scenario.toml"), manifest.to_string())?;
        fs::write(folder.join("story.md"), OPEN_STORY)?;
        Ok(folder)
    };
    let folder = write().map_err(|e| fail(format!("could not make a folder for it: {e}")))?;
    let mut prepared = prepare(&folder, options)?;
    if line.trim().is_empty() {
        prepared.intro = NEW_SCENARIO.to_owned();
    }
    Ok(prepared)
}

/// What an empty one opens with.
const NEW_SCENARIO: &str = "What should it be? Say as much or as little as you like: a sentence, a \
     whole design, one word. It can be any kind of game. You can change anything as it takes shape.";

/// The doc an open game starts with.
const OPEN_STORY: &str = "---
data: { open: true }
---
# Notes

(This scenario is made while it is played. Write here what the narrator should always know.)
";

/// A new folder named after a title: `A date in Lisbon` becomes `a-date-in-lisbon`.
fn new_folder(scenarios: &Path, title: &str) -> io::Result<PathBuf> {
    let mut name = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_alphanumeric() {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = match name.trim_end_matches('-') {
        "" => "untitled",
        name => name,
    };
    let mut folder = scenarios.join(name);
    let mut n = 2;
    while folder.exists() {
        folder = scenarios.join(format!("{name}-{n}"));
        n += 1;
    }
    fs::create_dir_all(&folder)?;
    Ok(folder)
}

impl Prepared {
    /// What a game screen shows first: the story so far, the opening, the choices on
    /// offer, and notes (why there is no narrator, what is off).
    pub fn opening(&self, notes: impl IntoIterator<Item = String>) -> Vec<(EntryKind, String)> {
        let mut entries = self.story.clone();
        let mut add = |text: String| entries.push((EntryKind::System, text));
        if !self.intro.is_empty() {
            add(self.intro.clone());
        }
        if !self.choices.is_empty() {
            add(choice_list(&self.choices));
        }
        if self.narrator.is_none() {
            add(format!(
                "({}. Until then, /commands work; /help lists them.)",
                self.narrator_note
            ));
        }
        notes.into_iter().for_each(add);
        entries
    }
}

/// Turns a command-line scenario argument into a folder: an existing path as given,
/// otherwise a name looked up in the library (so it works from any folder).
pub fn resolve(arg: &Path) -> Result<PathBuf, String> {
    // Anything that looks like a path is one: names never contain a separator.
    let text = arg.to_string_lossy();
    if arg.exists()
        || text.contains(std::path::MAIN_SEPARATOR)
        || text.contains('/')
        || text.starts_with('.')
    {
        return Ok(arg.to_path_buf());
    }
    let data = data_dir().ok_or("no data folder (HOME is not set)")?;
    let mut library = open_library_in(&data)?;
    library
        .playable(&arg.to_string_lossy())
        .map(|entry| entry.path)
}

/// Copies rules into a scenario: the named ones, or else those its world has a use for and
/// no script covers. Never overwrites a file.
pub fn add_rules(folder: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    let chosen = if names.is_empty() {
        let (scenario, state) = load(folder).map_err(|errors| errors.join("; "))?;
        let world = state.get("/world").cloned().unwrap_or_default();
        rules::missing(&world, &script_files(&scenario))
    } else {
        let find = |name: &String| {
            rules::find(name).ok_or_else(|| {
                let known: Vec<&str> = rules::ALL.iter().map(|rule| rule.name).collect();
                format!("there is no rule `{name}`: {}", known.join(", "))
            })
        };
        names.iter().map(find).collect::<Result<_, _>>()?
    };
    let mut added = Vec::new();
    for rule in chosen {
        let path = folder.join(rule.path());
        if path.exists() {
            return Err(format!("{} is already there", path.display()));
        }
        let write = || -> io::Result<()> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, rule.source)
        };
        write().map_err(|e| format!("{}: {e}", path.display()))?;
        added.push(path);
    }
    Ok(added)
}

/// Opens the library. Scenarios from before commands were scripts get, once, the rules
/// they were played with; from then on nothing is ever added to a scenario by itself.
pub fn open_library_in(data: &Path) -> Result<Library, String> {
    let library = Library::open(data)?;
    let marker = data.join(".rules-are-scripts");
    if !marker.exists() {
        for entry in library.entries() {
            // One that can't be loaded stays as it is: `talecraft check` says why.
            if entry.source == Source::Mine {
                let _ = add_rules(&entry.path, &[]);
            }
        }
        let note = "Your scenarios were given their rules as scripts. Leave this file here.\n";
        fs::write(&marker, note).map_err(|e| format!("{}: {e}", marker.display()))?;
    }
    Ok(library)
}

/// The scenario's scripts, loaded into a sandbox. Problems are in `errors()`.
pub fn scripts_for(scenario: &Scenario) -> Scripts {
    Scripts::load(script_files(scenario))
}

/// The scenario's script files: path and source.
pub fn script_files(scenario: &Scenario) -> Vec<(String, String)> {
    scenario
        .scripts
        .iter()
        .map(|path| {
            let source = fs::read_to_string(scenario.root.join(path)).unwrap_or_else(|e| {
                // An unreadable file loads as a script that reports why.
                format!("error({:?})", format!("could not read the file: {e}"))
            });
            (path.clone(), source)
        })
        .collect()
}

/// Loads a scenario and its starting state, or explains why it can't be played.
pub fn load(path: &Path) -> Result<(Scenario, State), Vec<String>> {
    let path = resolve(path).map_err(|e| vec![e])?;
    let scenario = Scenario::discover(&path).map_err(|e| vec![e.to_string()])?;
    if !scenario.errors.is_empty() {
        return Err(scenario.errors.clone());
    }
    let state = State::seed(&scenario.docs)
        .map_err(|errors| errors.iter().map(ToString::to_string).collect::<Vec<_>>())?;
    Ok((scenario, state))
}

/// The narrator for `play`, or why there is none (printed once, then commands only).
fn narrator_for(
    scenario: &Scenario,
    profile: Option<&str>,
    config: Option<PathBuf>,
) -> Result<Narrator, String> {
    let path = config
        .or_else(Config::default_path)
        .ok_or("no config location (HOME is not set)")?;
    let config = Config::load(&path)?.with_key_fallback(has_key);
    if config.text.is_empty() && profile.is_none() {
        return Err(format!(
            "no narrator configured: run `talecraft setup` to choose one (a provider, its \
             key and a model), or add a [text.<name>] profile to {} (see the README)",
            path.display()
        ));
    }
    let provider = Provider::from_config(&config, profile, talecraft_ai::keys::lookup)?;
    Ok(Narrator::new(provider, &scenario.title(), &scenario.docs))
}

/// The image generator from the config's `[image]` section, if images are on.
fn images_from(
    config_path: Option<PathBuf>,
) -> Option<Result<talecraft_ai::images::Images, String>> {
    let config = config_path
        .or_else(Config::default_path)
        .and_then(|path| Config::load(&path).ok())?;
    let spec = config.image?;
    let cache = data_dir()?.join("images");
    let key = talecraft_ai::keys::lookup(talecraft_ai::images::POLLINATIONS_KEY);
    Some(talecraft_ai::images::Images::new(&spec, &cache).map(|images| images.with_key(key)))
}

/// Whether the config puts images into the story.
pub fn inline_images(options: &PlayOptions) -> bool {
    let path = options.config.clone().or_else(Config::default_path);
    path.and_then(|path| Config::load(&path).ok())
        .and_then(|config| config.image)
        .is_some_and(|spec| spec.inline())
}

/// Turns on the narrator's images when the config has `[image]`. Returns a note when
/// the settings are wrong.
pub fn attach_images(prepared: &mut Prepared, options: &PlayOptions) -> Option<String> {
    let narrator = prepared.narrator.as_mut()?;
    match images_from(options.config.clone())? {
        Ok(images) => {
            narrator.set_images(Some(images));
            None
        }
        Err(e) => Some(format!("(Images are off: {e})")),
    }
}

/// Starts the MCP servers from the config and gives their tools to the narrator.
/// Returns a note for the player when some could not start.
pub fn attach_mcp(
    prepared: &mut Prepared,
    runtime: &tokio::runtime::Runtime,
    options: &PlayOptions,
) -> Option<String> {
    let narrator = prepared.narrator.take()?;
    let config = options
        .config
        .clone()
        .or_else(Config::default_path)
        .and_then(|path| Config::load(&path).ok())
        .unwrap_or_default();
    if config.mcp.is_empty() {
        prepared.narrator = Some(narrator);
        return None;
    }
    let (hub, errors) = runtime.block_on(Hub::connect(config.mcp.into_iter().collect()));
    prepared.narrator = Some(narrator.with_mcp(hub));
    (!errors.is_empty()).then(|| format!("(Some MCP servers are off: {})", errors.join("; ")))
}

/// Settings shared by every way of starting a game.
#[derive(Debug, Clone)]
pub struct PlayOptions {
    /// The text profile to use (default: the config's default).
    pub profile: Option<String>,
    /// The config file (default: [`Config::default_path`]).
    pub config: Option<PathBuf>,
    /// Show the narrator's tool calls.
    pub show_tools: bool,
}

/// Where a game's saves go.
#[derive(Debug, Clone)]
pub struct SaveTarget {
    /// `<data>/saves/<scenario>`.
    pub dir: PathBuf,
    /// The scenario's library name.
    pub scenario: String,
    /// The scenario folder.
    pub path: PathBuf,
    /// The scenario's title.
    pub title: String,
}

/// A loaded game, ready to play.
pub struct Prepared {
    /// The scenario's title.
    pub title: String,
    /// Where it is saved, if anywhere.
    pub saves: Option<SaveTarget>,
    /// The game.
    pub game: Game,
    /// Its narrator, if one is set up.
    pub narrator: Option<Narrator>,
    /// The narrator's label, or why there is none.
    pub narrator_note: String,
    /// What to show before the first line is typed.
    pub intro: String,
    /// The story so far, when the game comes from a save.
    pub story: Vec<(EntryKind, String)>,
    /// The choices on offer when it was saved.
    pub choices: Vec<String>,
    /// Whether the autosave on disk is another playthrough's (see `Session::keep_last`).
    pub keep_last: bool,
}

/// Prepares a new game of the scenario in a folder (or of this name in the library), or
/// says why it can't be played.
pub fn prepare(path: &Path, options: &PlayOptions) -> Result<Prepared, Vec<String>> {
    let (scenario, state) = load(path)?;
    let (narrator, narrator_note) = match narrator_for(
        &scenario,
        options.profile.as_deref(),
        options.config.clone(),
    ) {
        Ok(narrator) => {
            let label = narrator.label();
            (Some(narrator), label)
        }
        Err(why) => (None, why),
    };
    let mut state = state;
    if state.get("/world/seed").is_none() {
        // A fresh seed per new game; a scenario can fix its own in data.
        let _ = state.set(
            "/world/seed",
            serde_json::json!(save::now() ^ u64::from(std::process::id())),
        );
    }
    let mut game = Game::with_scripts(state, Box::new(LuaHost), script_files(&scenario));
    let script_errors = game.script_errors().to_vec();
    game.set_puzzles(talecraft_core::hints::parse(&scenario.docs));
    let art = scenario.manifest.as_ref().and_then(|m| m.style.as_ref());
    let art = art
        .and_then(|style| style.get("art"))
        .and_then(toml::Value::as_str);
    art.map(str::trim)
        .unwrap_or_default()
        .clone_into(&mut game.art_mut().style);
    let mut intro = game.join(PLAYER).map_err(|e| vec![e])?;
    let commands = game.commands();
    let unusual = commands
        .iter()
        .filter(|name| rules::with_command(name).is_none());
    let unusual: Vec<&str> = unusual.map(String::as_str).collect();
    if !unusual.is_empty() {
        intro.push_str(&format!(
            "\n\n(Special commands here: /{}. /actions says what you can do.)",
            unusual.join(", /")
        ));
    }
    let world = game.state().get("/world").cloned().unwrap_or_default();
    let missing = rules::missing(&world, &script_files(&scenario)).into_iter();
    let missing: Vec<String> = missing
        .flat_map(|rule| rule.commands)
        .map(|c| format!("/{c}"))
        .collect();
    if !missing.is_empty() {
        intro.push_str(&format!(
            "\n\n(No script of this scenario defines {}. To add them: talecraft rules add {})",
            missing.join(", "),
            path.display()
        ));
    }
    if !script_errors.is_empty() {
        intro.push_str(&format!(
            "\n\n(Some scripts could not load and are off: {})",
            script_errors.join("; ")
        ));
    }
    let folder = scenario
        .root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let saves = data_dir().map(|data| {
        let name = short_name(&folder).to_owned();
        SaveTarget {
            dir: saves_root(&data).join(&name),
            scenario: name,
            path: scenario.root.clone(),
            title: scenario.title(),
        }
    });
    Ok(Prepared {
        title: scenario.title(),
        saves,
        game,
        narrator,
        narrator_note,
        intro,
        story: Vec::new(),
        choices: Vec::new(),
        keep_last: true,
    })
}

/// The async runtime narrator turns run on.
pub fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Runtime::new().map_err(|e| format!("could not start the async runtime: {e}"))
}

/// Opens the player's library (see [`open_library_in`]).
pub fn open_library() -> Result<Library, String> {
    let data = data_dir().ok_or("no data folder (HOME is not set)")?;
    open_library_in(&data)
}

/// The last `limit` turns of the current branch, as the screen showed them.
fn story_so_far(game: &Game, limit: usize) -> Vec<(EntryKind, String)> {
    let turns = game.log().current_branch();
    let skip = turns.len().saturating_sub(limit);
    let mut entries = Vec::new();
    for turn in turns.into_iter().skip(skip) {
        let command = turn.input.starts_with(['/', '!']);
        if turn.input != PLAYED {
            entries.push((EntryKind::Player, turn.input.clone()));
        } else if turn.output.is_empty() {
            continue; // keys on a screen that had nothing to say
        }
        entries.push((
            if command {
                EntryKind::System
            } else {
                EntryKind::Narration
            },
            turn.output.clone(),
        ));
    }
    entries
}

/// The narrator's choices as a numbered list.
pub fn choice_list(choices: &[String]) -> String {
    let list: Vec<String> = choices
        .iter()
        .enumerate()
        .map(|(i, c)| format!("  {}. {c}", i + 1))
        .collect();
    format!("{}\n(type a number, or anything else)", list.join("\n"))
}

/// "just now", "14 min ago", "3 h ago", "2 days ago".
pub fn ago(saved_at: u64) -> String {
    let seconds = save::now().saturating_sub(saved_at);
    match seconds {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86400),
    }
}

/// Whether a key is available (environment or keyring), for the built-in profile.
pub fn has_key(name: &str) -> bool {
    talecraft_ai::keys::lookup(name).is_some()
}

/// The label for the menu's status: the default profile's model, or why there is none.
pub fn profile_label(options: &PlayOptions) -> String {
    let config = options
        .config
        .clone()
        .or_else(Config::default_path)
        .map(|path| Config::load(&path))
        .and_then(Result::ok)
        .unwrap_or_default()
        .with_key_fallback(has_key);
    if config.text.is_empty() && options.profile.is_none() {
        return NO_NARRATOR.to_owned();
    }
    Provider::from_config(
        &config,
        options.profile.as_deref(),
        talecraft_ai::keys::lookup,
    )
    .map(|p| p.label())
    .unwrap_or_else(|_| "narrator not ready (see /help)".to_owned())
}

/// Prepares a game from a save: its scenario (by library name, or the saved folder),
/// then the saved state and log, with the narrator's memory rebuilt.
pub fn prepare_from_save(
    library: &mut Library,
    path: &Path,
    options: &PlayOptions,
) -> Result<Prepared, Vec<String>> {
    let saved = save::read(path).map_err(|e| vec![e])?;
    let scenario_path = match library.playable(&saved.scenario) {
        Ok(entry) => entry.path,
        Err(_) if saved.scenario_path.is_dir() => saved.scenario_path.clone(),
        Err(_) => {
            return Err(vec![format!(
                "the scenario `{}` of this save is no longer in the library",
                saved.scenario
            )]);
        }
    };
    let mut prepared = prepare(&scenario_path, options)?;
    let style = prepared.game.art().style.clone();
    saved.restore_into(&mut prepared.game);
    // An old save has no style of its own yet: the scenario's, if it has one.
    if prepared.game.art().style.is_empty() {
        prepared.game.art_mut().style = style;
    }
    prepared.game.join(PLAYER).map_err(|e| vec![e])?;
    if let Some(narrator) = prepared.narrator.as_mut() {
        narrator.restore_history(&prepared.game, PLAYER);
    }
    prepared.story = story_so_far(&prepared.game, usize::MAX);
    prepared.intro = if saved.turns == 0 {
        prepared.intro // nothing happened yet: start with the opening
    } else {
        format!("(Loaded: turn {}.)", saved.turns)
    };
    prepared.choices = saved.choices;
    prepared.keep_last = path.file_stem().is_none_or(|name| name != AUTOSAVE);
    Ok(prepared)
}

/// Whether a save's scenario is still there to play.
pub fn scenario_exists(info: &SaveInfo, library: &Library) -> bool {
    library.find(&info.scenario).is_ok()
        || save::read(&info.path).is_ok_and(|save| save.scenario_path.is_dir())
}

/// The save to continue: the newest one that can still be played. `saves` is newest
/// first.
pub fn latest_playable<'a>(saves: &'a [SaveInfo], library: &Library) -> Option<&'a SaveInfo> {
    saves.iter().find(|info| scenario_exists(info, library))
}

/// Opens a folder in the system's file manager (`TALECRAFT_OPEN` overrides the
/// program). Returns the program used.
pub fn open_folder(path: &Path) -> io::Result<String> {
    let program = std::env::var("TALECRAFT_OPEN").unwrap_or_else(|_| {
        if cfg!(target_os = "macos") {
            "open".to_owned()
        } else if cfg!(windows) {
            "explorer".to_owned()
        } else {
            "xdg-open".to_owned()
        }
    });
    std::process::Command::new(&program)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(program)
}

/// The choice a typed number picks (`2` is the second), if it is one.
pub fn chosen<'a>(choices: &'a [String], line: &str) -> Option<&'a str> {
    let n: usize = line.trim().parse().ok()?;
    choices.get(n.checked_sub(1)?).map(String::as_str)
}
