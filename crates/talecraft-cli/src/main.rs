//! The `talecraft` command-line tool.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, IsTerminal, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::Value;
use talecraft_ai::agent::Narrator;
use talecraft_ai::config::Config;
use talecraft_ai::provider::Provider;
use talecraft_core::game::{Game, Reply};
use talecraft_core::library::{Library, Source, data_dir, short_name};
use talecraft_core::scenario::Scenario;
use talecraft_core::state::State;
use talecraft_core::walk::{PLAYER, Walkthrough, run as run_walkthrough};
use talecraft_tui::menu::{LibraryItem, LibraryScreen, MainMenu, MenuChoice};
use talecraft_tui::{App, EntryKind, GameExit, Tui};

/// Talecraft: AI-narrated text adventures where the story is free and the rules are real.
#[derive(Debug, Parser)]
#[command(name = "talecraft", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check a scenario folder: list its docs, scripts, walkthroughs and assets, and
    /// report problems. Exits 1 if the scenario cannot be loaded.
    Check {
        /// A scenario name from `talecraft list`, or a folder.
        path: PathBuf,
    },
    /// Play a scenario in this terminal. The narrator uses the text profile from the
    /// config (see the README); without one, only `/commands` work.
    Play {
        /// A scenario name from `talecraft list` (e.g. `lamp-and-key`), or a folder.
        /// Without one, the library opens to pick one.
        path: Option<PathBuf>,
        /// The text profile to use (default: the config's default profile).
        #[arg(long)]
        profile: Option<String>,
        /// The config file (default: ~/.config/talecraft/config.toml).
        #[arg(long)]
        config: Option<PathBuf>,
        /// Show the narrator's tool calls (⚙ lines), like Claude Code shows its tool use.
        #[arg(long)]
        show_tools: bool,
        /// Plain line mode instead of the full-screen terminal UI (automatic when input
        /// or output is not a terminal).
        #[arg(long)]
        plain: bool,
    },
    /// List the scenarios in the library: the bundled examples and your own
    /// (in ~/.local/share/talecraft/scenarios).
    List,
    /// Run the walkthrough tests (`*.walk`) of a scenario, or of every scenario in a
    /// folder. Exits 1 if any fails.
    Test {
        /// A scenario folder, or a folder of scenario folders.
        path: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Check { path }) => check(path),
        Some(Command::Play {
            path,
            profile,
            config,
            show_tools,
            plain,
        }) => play(
            path,
            PlayOptions {
                profile,
                config,
                show_tools,
            },
            plain,
        ),
        Some(Command::Test { path }) => test(path),
        Some(Command::List) => list(),
        None => main_menu(PlayOptions {
            profile: None,
            config: None,
            show_tools: false,
        }),
    }
}

/// Turns a command-line scenario argument into a folder: an existing path as given,
/// otherwise a name looked up in the library (so it works from any folder).
fn resolve(arg: &Path) -> Result<PathBuf, String> {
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
    let library = Library::open(&data)?;
    library.find(&arg.to_string_lossy()).map(|entry| entry.path)
}

fn list() -> ExitCode {
    let Some(data) = data_dir() else {
        eprintln!("error: no data folder (HOME is not set)");
        return ExitCode::FAILURE;
    };
    let library = match Library::open(&data) {
        Ok(library) => library,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    for entry in library.entries() {
        let source = match entry.source {
            Source::Mine => "yours",
            Source::Example => "example",
        };
        let mut line = format!(
            "{:<22} {:<30} {source}",
            short_name(&entry.name),
            entry.title
        );
        if let Some(length) = &entry.length {
            line.push_str(&format!(" · {length}"));
        }
        if let Some(problem) = &entry.problem {
            line.push_str(&format!("  (problem: {problem})"));
        }
        println!("{line}");
        if let Some(summary) = &entry.summary {
            println!("{:<22} {summary}", "");
        }
    }
    println!(
        "\nPlay one with `talecraft play <name>`. Your own scenarios go in {}",
        data.join("scenarios").display()
    );
    ExitCode::SUCCESS
}

/// Loads a scenario and its starting state, or explains why it can't be played.
fn load(path: &Path) -> Result<(Scenario, State), Vec<String>> {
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
    let config = Config::load(&path)?;
    if config.text.is_empty() && profile.is_none() {
        return Err(format!(
            "no narrator configured: add a [text.<name>] profile to {} (see the README)",
            path.display()
        ));
    }
    let provider = Provider::from_config(&config, profile, |var| std::env::var(var).ok())?;
    Ok(Narrator::new(provider, &scenario.title(), &scenario.docs))
}

/// Settings shared by every way of starting a game.
#[derive(Debug, Clone)]
struct PlayOptions {
    profile: Option<String>,
    config: Option<PathBuf>,
    show_tools: bool,
}

/// A loaded game, ready to play.
struct Prepared {
    title: String,
    game: Game,
    narrator: Option<Narrator>,
    /// The narrator's label, or why there is none.
    narrator_note: String,
    intro: String,
}

fn prepare(path: &Path, options: &PlayOptions) -> Result<Prepared, Vec<String>> {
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
    let mut game = Game::new(state);
    let intro = game.join(PLAYER).map_err(|e| vec![e])?;
    Ok(Prepared {
        title: scenario.title(),
        game,
        narrator,
        narrator_note,
        intro,
    })
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Runtime::new().map_err(|e| format!("could not start the async runtime: {e}"))
}

fn is_terminal() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

/// Runs a prepared game on the terminal UI until the player leaves or quits.
fn play_in_tui(
    tui: &mut Tui,
    prepared: &mut Prepared,
    runtime: &tokio::runtime::Runtime,
    show_tools: bool,
) -> io::Result<GameExit> {
    let label = match &prepared.narrator {
        Some(narrator) => narrator.label(),
        None => "no narrator: /commands only".to_owned(),
    };
    let mut app = App::new(&prepared.title, &label);
    if !prepared.intro.is_empty() {
        app.push(EntryKind::System, &prepared.intro);
    }
    if prepared.narrator.is_none() {
        app.push(
            EntryKind::System,
            &format!(
                "({}. Until then, /commands work; /help lists them.)",
                prepared.narrator_note
            ),
        );
    }
    app.set_panels(prepared.game.panels(PLAYER));
    let mut session = Session {
        game: &mut prepared.game,
        narrator: prepared.narrator.as_mut(),
        runtime,
        show_tools,
    };
    tui.game(&mut app, &mut session)
}

/// The library as the TUI shows it.
fn library_items(library: &Library) -> Vec<LibraryItem> {
    library
        .entries()
        .into_iter()
        .map(|entry| {
            let mut facts = entry.tags.clone();
            facts.extend(entry.length.clone());
            if let Some(rating) = entry.rating {
                facts.push(format!("{rating:?}").to_lowercase());
            }
            facts.push(match entry.source {
                Source::Mine => "yours".to_owned(),
                Source::Example => "example".to_owned(),
            });
            LibraryItem {
                name: short_name(&entry.name).to_owned(),
                title: entry.title,
                summary: entry.summary,
                facts: facts.join(" · "),
                problem: entry.problem,
            }
        })
        .collect()
}

fn open_library() -> Result<Library, String> {
    let data = data_dir().ok_or("no data folder (HOME is not set)")?;
    Library::open(&data)
}

fn play(path: Option<PathBuf>, options: PlayOptions, plain: bool) -> ExitCode {
    let runtime = match runtime() {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let Some(path) = path else {
        // No scenario named: pick one in the library.
        if !is_terminal() {
            eprintln!("error: name a scenario to play; `talecraft list` shows them");
            return ExitCode::FAILURE;
        }
        let library = match open_library() {
            Ok(library) => library,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        };
        let mut tui = Tui::start();
        let mut screen = LibraryScreen::new(library_items(&library));
        let Ok(Some(name)) = tui.library(&mut screen) else {
            return ExitCode::SUCCESS;
        };
        let prepared = library
            .find(&name)
            .map_err(|e| vec![e])
            .and_then(|entry| prepare(&entry.path, &options));
        let mut prepared = match prepared {
            Ok(prepared) => prepared,
            Err(errors) => {
                drop(tui);
                for e in errors {
                    eprintln!("error: {e}");
                }
                return ExitCode::FAILURE;
            }
        };
        let result = play_in_tui(&mut tui, &mut prepared, &runtime, options.show_tools);
        drop(tui);
        if let Err(e) = result {
            eprintln!("error: the terminal UI failed: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    };

    let mut prepared = match prepare(&path, &options) {
        Ok(prepared) => prepared,
        Err(errors) => {
            for e in errors {
                eprintln!("error: {e}");
            }
            eprintln!("Run `talecraft check {}` for details.", path.display());
            return ExitCode::FAILURE;
        }
    };

    if !plain && is_terminal() {
        let mut tui = Tui::start();
        let result = play_in_tui(&mut tui, &mut prepared, &runtime, options.show_tools);
        drop(tui);
        if let Err(e) = result {
            eprintln!("error: the terminal UI failed: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    match &prepared.narrator {
        Some(_) => println!("(narrator: {})", prepared.narrator_note),
        None => println!(
            "({}. Until then, /commands work; /help lists them.)",
            prepared.narrator_note
        ),
    }
    println!("{}\n", prepared.title);
    if !prepared.intro.is_empty() {
        println!("{}\n", prepared.intro);
    }
    let mut session = Session {
        game: &mut prepared.game,
        narrator: prepared.narrator.as_mut(),
        runtime: &runtime,
        show_tools: options.show_tools,
    };
    let interactive = io::stdin().is_terminal();
    let mut line = String::new();
    loop {
        if interactive {
            print!("> ");
            let _ = io::stdout().flush();
        }
        line.clear();
        match io::stdin().read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let Some(entries) = session.handle(&line) else {
            break;
        };
        for (_, text) in entries {
            println!("{text}\n");
        }
    }
    ExitCode::SUCCESS
}

/// The label for the menu's status: the default profile's model, or why there is none.
fn profile_label(options: &PlayOptions) -> String {
    let config = options
        .config
        .clone()
        .or_else(Config::default_path)
        .map(|path| Config::load(&path))
        .and_then(Result::ok)
        .unwrap_or_default();
    if config.text.is_empty() && options.profile.is_none() {
        return "no narrator configured".to_owned();
    }
    Provider::from_config(&config, options.profile.as_deref(), |var| {
        std::env::var(var).ok()
    })
    .map(|p| p.label())
    .unwrap_or_else(|_| "narrator not ready (see /help)".to_owned())
}

/// `talecraft` with no command: the main menu (UI.md §4.2).
fn main_menu(options: PlayOptions) -> ExitCode {
    if !is_terminal() {
        println!("talecraft {}", env!("CARGO_PKG_VERSION"));
        println!("Run `talecraft` in a terminal for the menu, or `talecraft play <name>`.");
        println!("`talecraft list` shows the scenarios; `talecraft --help` shows everything.");
        return ExitCode::SUCCESS;
    }
    let (library, runtime) = match open_library().and_then(|l| runtime().map(|r| (l, r))) {
        Ok(both) => both,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let names = library_items(&library)
        .into_iter()
        .map(|i| i.name)
        .collect();
    let mut tui = Tui::start();
    let mut menu = MainMenu::new(env!("CARGO_PKG_VERSION"), &profile_label(&options), names);
    loop {
        let choice = match tui.menu(&mut menu) {
            Ok(choice) => choice,
            Err(e) => {
                drop(tui);
                eprintln!("error: the terminal UI failed: {e}");
                return ExitCode::FAILURE;
            }
        };
        let query = match choice {
            MenuChoice::Quit => return ExitCode::SUCCESS,
            MenuChoice::NewGame(Some(query)) => query,
            MenuChoice::NewGame(None) => {
                let mut screen = LibraryScreen::new(library_items(&library));
                match tui.library(&mut screen) {
                    Ok(Some(name)) => name,
                    Ok(None) => continue,
                    Err(e) => {
                        drop(tui);
                        eprintln!("error: the terminal UI failed: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
        };
        let prepared = library
            .find(&query)
            .map_err(|e| vec![e])
            .and_then(|entry| prepare(&entry.path, &options));
        let mut prepared = match prepared {
            Ok(prepared) => prepared,
            Err(errors) => {
                menu.set_message(&errors.join("; "));
                continue;
            }
        };
        match play_in_tui(&mut tui, &mut prepared, &runtime, options.show_tools) {
            Ok(GameExit::Left) => continue,
            Ok(GameExit::Quit) => return ExitCode::SUCCESS,
            Err(e) => {
                drop(tui);
                eprintln!("error: the terminal UI failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
}

impl talecraft_tui::Driver for Session<'_> {
    fn submit(&mut self, app: &mut App, line: String) -> bool {
        app.push(EntryKind::Player, &line);
        let Some(entries) = self.handle(&line) else {
            return false;
        };
        for (kind, text) in entries {
            app.push(kind, &text);
        }
        app.set_panels(self.game.panels(PLAYER));
        true
    }

    fn complete(&mut self, input: &str) -> Vec<talecraft_core::game::Completion> {
        self.game.complete(PLAYER, input)
    }
}

/// One player's game, narrator and settings, shared by the TUI and line mode.
struct Session<'a> {
    game: &'a mut Game,
    narrator: Option<&'a mut Narrator>,
    runtime: &'a tokio::runtime::Runtime,
    show_tools: bool,
}

impl Session<'_> {
    /// Handles one typed line. `None` means quit; otherwise the entries to show.
    fn handle(&mut self, line: &str) -> Option<Vec<(EntryKind, String)>> {
        Some(match self.game.submit(PLAYER, line) {
            Reply::Empty => Vec::new(),
            Reply::Quit => return None,
            Reply::Text(text) | Reply::Ask(text) => vec![(EntryKind::System, text)],
            Reply::Chat(text) => vec![(EntryKind::System, format!("(table chat) {text}"))],
            Reply::NeedsAgent(input) => match self.narrator.as_deref_mut() {
                None => vec![(
                    EntryKind::System,
                    "(No narrator configured: only /commands work. /help lists them.)".to_owned(),
                )],
                Some(narrator) => match self
                    .runtime
                    .block_on(narrator.turn(self.game, PLAYER, &input))
                {
                    Ok(turn) => {
                        let mut entries = Vec::new();
                        if self.show_tools {
                            entries
                                .extend(turn.tool_lines.into_iter().map(|l| (EntryKind::Tool, l)));
                        }
                        entries.push((EntryKind::Narration, turn.narration));
                        entries
                    }
                    Err(e) => vec![(EntryKind::System, format!("(narrator error: {e})"))],
                },
            },
        })
    }
}

/// A folder is a scenario when it directly holds a doc or a manifest.
fn is_scenario(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name == "scenario.toml" || (name.ends_with(".md") && e.path().is_file())
        })
    })
}

fn test(path: PathBuf) -> ExitCode {
    let mut scenarios: Vec<(String, PathBuf)> = Vec::new();
    if is_scenario(&path) {
        let name = path
            .canonicalize()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| path.display().to_string());
        scenarios.push((name, path.clone()));
    } else if let Ok(entries) = fs::read_dir(&path) {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && is_scenario(p))
            .collect();
        dirs.sort();
        for dir in dirs {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            scenarios.push((name, dir));
        }
    } else {
        eprintln!("error: {}: no such folder", path.display());
        return ExitCode::FAILURE;
    }

    let (mut walks, mut failed, mut steps, mut checks) = (0, 0, 0, 0);
    for (name, dir) in &scenarios {
        let (scenario, state) = match load(dir) {
            Ok(loaded) => loaded,
            Err(errors) => {
                for e in errors {
                    println!("{name}: error: {e}");
                }
                failed += 1;
                continue;
            }
        };
        for walk_path in &scenario.walkthroughs {
            walks += 1;
            let label = format!("{name}/{walk_path}");
            let result = fs::read_to_string(dir.join(walk_path))
                .map_err(|e| format!("{label}: {e}"))
                .and_then(|text| Walkthrough::parse(&label, &text));
            let walk = match result {
                Ok(walk) => walk,
                Err(e) => {
                    println!("{e}");
                    failed += 1;
                    continue;
                }
            };
            let report = run_walkthrough(&walk, state.clone());
            steps += report.steps;
            checks += report.checks;
            if report.failures.is_empty() {
                println!(
                    "{label}: ok ({} steps, {} checks)",
                    report.steps, report.checks
                );
            } else {
                failed += 1;
                for failure in &report.failures {
                    println!("{failure}");
                }
            }
        }
    }

    if walks == 0 && failed == 0 {
        println!("no walkthroughs (*.walk) found under {}", path.display());
        return ExitCode::SUCCESS;
    }
    if failed > 0 {
        println!("FAILED: {failed} of {walks} walkthroughs");
        ExitCode::FAILURE
    } else {
        println!("ok: {walks} walkthrough(s), {steps} steps, {checks} checks");
        ExitCode::SUCCESS
    }
}

fn check(path: PathBuf) -> ExitCode {
    let path = match resolve(&path) {
        Ok(path) => path,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    match Scenario::discover(&path) {
        Ok(scenario) => {
            let mut errors = scenario.errors.clone();
            let world = match State::seed(&scenario.docs) {
                Ok(state) => Some(state),
                Err(seed_errors) => {
                    errors.extend(seed_errors.iter().map(ToString::to_string));
                    None
                }
            };
            print!("{}", report(&scenario, world.as_ref(), &errors));
            if errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The human-readable report printed by `talecraft check`. `errors` holds the
/// scenario's own errors plus any from building the starting world.
fn report(s: &Scenario, world: Option<&State>, errors: &[String]) -> String {
    let mut out = String::new();
    // Writing to a String cannot fail, so the results of `writeln!` are ignored.
    let _ = writeln!(out, "{}  ({})", s.title(), s.root.display());
    if let Some(summary) = s
        .manifest
        .as_ref()
        .and_then(|m| m.scenario.summary.as_ref())
    {
        let _ = writeln!(out, "  {summary}");
    }
    let _ = writeln!(
        out,
        "  manifest: {}",
        if s.manifest.is_some() {
            "scenario.toml"
        } else {
            "none (defaults)"
        }
    );
    let _ = writeln!(out, "  cover: {}", s.cover.as_deref().unwrap_or("none"));

    let mut section = |name: &str, items: Vec<String>| {
        let _ = writeln!(out, "  {name} ({})", items.len());
        for item in items {
            let _ = writeln!(out, "    {item}");
        }
    };
    section(
        "docs",
        s.docs
            .iter()
            .map(|d| {
                let guessed = if d.kind_guessed { " (guessed)" } else { "" };
                let mut line = format!("{}  {}{guessed}  \"{}\"", d.path, d.kind, d.title);
                if d.load != talecraft_core::doc::Load::Auto {
                    let _ = write!(line, "  load: {}", d.load);
                }
                if !d.keys.is_empty() {
                    let _ = write!(line, "  keys: {}", d.keys.join(", "));
                }
                if d.data.is_some() {
                    line.push_str("  +data");
                }
                line
            })
            .collect(),
    );
    section("scripts", s.scripts.clone());
    section("walkthroughs", s.walkthroughs.clone());
    section(
        "assets",
        s.assets
            .iter()
            .map(|a| format!("{}  {}  {}", a.path, a.mime, human_size(a.size)))
            .collect(),
    );

    if let Some(world) = world {
        let _ = writeln!(out, "  world: {}", world_summary(world));
    }

    for warning in &s.warnings {
        let _ = writeln!(out, "warning: {warning}");
    }
    for error in errors {
        let _ = writeln!(out, "error: {error}");
    }
    if !errors.is_empty() {
        let n = errors.len();
        let _ = writeln!(
            out,
            "FAILED: {n} error{}, the scenario is not playable until fixed",
            if n == 1 { "" } else { "s" }
        );
        return out;
    }
    let _ = writeln!(
        out,
        "ok: {} docs, {} scripts, {} walkthroughs, {} assets, {} warnings",
        s.docs.len(),
        s.scripts.len(),
        s.walkthroughs.len(),
        s.assets.len(),
        s.warnings.len()
    );
    out
}

/// `items (1), rooms (2)`: each top-level world key, with its entry count when it is
/// a map or a list.
fn world_summary(state: &State) -> String {
    let Some(Value::Object(world)) = state.get("/world") else {
        return "empty".to_owned();
    };
    if world.is_empty() {
        return "empty (no `data:` in any doc)".to_owned();
    }
    world
        .iter()
        .map(|(key, value)| match value {
            Value::Object(map) => format!("{key} ({})", map.len()),
            Value::Array(list) => format!("{key} ({})", list.len()),
            _ => key.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::human_size;

    #[test]
    fn sizes_are_human_readable() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
