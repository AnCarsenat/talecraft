//! The `talecraft` command-line tool.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, IsTerminal, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod setup;
use serde_json::Value;
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::detect::{detect, local_candidates};
use talecraft_core::game::Game;
use talecraft_core::library::{Library, Source, data_dir, short_name};
use talecraft_core::save::{self, SaveInfo, saves_root};
use talecraft_core::scenario::Scenario;
use talecraft_core::state::State;
use talecraft_core::walk::{PLAYER, Walkthrough, run_game};
use talecraft_core::world::start_player;
use talecraft_mcp::Hub;
use talecraft_script::rules;
use talecraft_session::{
    NO_NARRATOR, OPEN_TAG, PlayOptions, Prepared, Session, add_rules, ago, attach_images,
    attach_mcp, choice_list, chosen, claude, has_key, latest_playable, load, open_game,
    open_library, open_library_in, prepare, prepare_from_save, profile_label, resolve, runtime,
    scenario_exists, script_files, scripts_for,
};
use talecraft_tui::menu::{LibraryItem, LibraryScreen, MainMenu, MenuChoice, NEW_ITEM};
use talecraft_tui::{App, EntryKind, GameExit, Tui};

/// Talecraft: games made of words, narrated by an AI. The story is free and the rules are
/// real.
#[derive(Debug, Parser)]
#[command(name = "talecraft", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum McpAction {
    /// Add a stdio MCP server and check that it starts, e.g.
    /// `talecraft mcp add fs npx -y @modelcontextprotocol/server-filesystem ~/notes`.
    Add {
        /// A short name: lowercase letters, digits, `-` and `_`.
        name: String,
        /// The program to start.
        command: String,
        /// Its arguments.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// List the configured servers.
    List,
    /// Remove a server.
    Remove {
        /// Its name.
        name: String,
    },
}

/// Details for `talecraft setup --help`.
const SETUP_HELP: &str = "\
Examples:
  talecraft setup
      Asks everything: provider, key (if missing), model.
  talecraft setup openrouter
      OpenRouter; free models are listed first.
  talecraft setup anthropic --model claude-opus-5-5
      No questions, if your key is already stored.

The key is checked with the provider before it's stored in your system keyring.
The choice is saved as the default profile in ~/.config/talecraft/config.toml.";

/// Details for `talecraft models --help`.
const MODELS_HELP: &str = "\
Examples:
  talecraft models anthropic
  talecraft models openrouter --free

Uses the provider's key (`talecraft key set ...`). To narrate with a model, run
`talecraft setup`.";

fn models(provider: Option<String>, free: bool) -> ExitCode {
    let kind = match provider.as_deref() {
        Some(name) => match Kind::parse(name) {
            Some(kind) => kind,
            None => {
                let known: Vec<&str> = Kind::hosted().iter().map(|k| k.as_str()).collect();
                eprintln!(
                    "error: unknown provider `{name}` (try {}, ollama, lmstudio)",
                    known.join(", ")
                );
                return ExitCode::FAILURE;
            }
        },
        None => match Config::default_path()
            .and_then(|p| Config::load(&p).ok())
            .map(|c| c.with_key_fallback(has_key))
            .and_then(|c| c.profile(None).ok())
        {
            Some(profile) => profile.spec.provider,
            None => {
                eprintln!("error: name a provider, e.g. `talecraft models openrouter`");
                return ExitCode::FAILURE;
            }
        },
    };
    let Some(base) = kind.default_base_url() else {
        eprintln!("error: {} has no preset URL", kind.label());
        return ExitCode::FAILURE;
    };
    let key = kind
        .default_key_env()
        .and_then(talecraft_ai::keys::lookup)
        .or_else(|| {
            (kind == Kind::Anthropic)
                .then(|| talecraft_ai::keys::lookup("ANTHROPIC_AUTH_TOKEN"))
                .flatten()
        });
    if key.is_none()
        && let Some(var) = kind.default_key_env()
    {
        eprintln!(
            "error: no key for {}. Get one at {} and run `talecraft key set {var}`.",
            kind.label(),
            kind.key_url().unwrap_or("the provider's site")
        );
        return ExitCode::FAILURE;
    }
    let result = runtime().and_then(|rt| {
        rt.block_on(talecraft_ai::models::list_models(
            kind,
            base,
            key.as_deref(),
        ))
    });
    match result {
        Ok(list) => {
            let shown: Vec<_> = list.into_iter().filter(|m| !free || m.free).collect();
            if shown.is_empty() {
                println!("No models{}.", if free { " that are free" } else { "" });
            }
            for model in &shown {
                let mut notes = Vec::new();
                if model.free {
                    notes.push("free".to_owned());
                }
                if let Some(context) = model.context {
                    notes.push(format!("{}k context", context / 1000));
                }
                let line = format!("{:<48} {}", model.id, notes.join(" · "));
                println!("{}", line.trim_end());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Examples and details for `talecraft key set --help`.
const KEY_SET_HELP: &str = "\
Examples:
  talecraft key set ANTHROPIC_API_KEY
      Asks for the key. Nothing shows as you type or paste, like sudo.
  talecraft key set sk-ant-api03-...
      Stores the key directly; its name comes from how the key starts.
  talecraft key set OPENAI_API_KEY sk-...
      Stores the key directly under the name you give.
  echo \"$KEY\" | talecraft key set OPENAI_API_KEY
      Reads the key from a pipe.

Names guessed from the key:
  sk-ant-api...   ANTHROPIC_API_KEY      (Claude Console API key)
  sk-ant-oat...   ANTHROPIC_AUTH_TOKEN   (Claude account login token)
  sk-or-...       OPENROUTER_API_KEY
  AIza...         GEMINI_API_KEY
  gsk_...         GROQ_API_KEY
  sk-...          OPENAI_API_KEY

Keys go into your system keyring (Secret Service on Linux, Keychain on
macOS, Credential Manager on Windows), encrypted and unlocked with your
login; never a file. An environment variable with the same name wins.

A key typed on the command line stays in your shell history. To keep it
out, start the command with a space (bash: HISTCONTROL=ignorespace,
zsh: setopt HIST_IGNORE_SPACE).

Check with `talecraft key status`; delete with `talecraft key remove NAME`.";

#[derive(Debug, Subcommand)]
enum KeyAction {
    /// Store an API key in your system's encrypted keyring.
    #[command(after_help = KEY_SET_HELP)]
    Set {
        /// A variable name like ANTHROPIC_API_KEY, or the key itself.
        #[arg(value_name = "NAME|KEY")]
        name: String,
        /// The key, after a NAME. Left out, you're asked for it (hidden).
        #[arg(value_name = "KEY")]
        value: Option<String>,
    },
    /// Delete a stored key.
    Remove {
        /// The variable name.
        name: String,
    },
    /// Show where each known key comes from (never the key itself).
    Status,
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
    /// Make a new scenario: say what it should be, and it is made as you talk, in the
    /// same screen you play it in.
    New {
        /// What it should be, e.g. `a dating sim set in Lisbon`. Left out: say it there.
        premise: Vec<String>,
        /// The text profile to use (default: the config's default profile).
        #[arg(long)]
        profile: Option<String>,
        /// The config file (default: ~/.config/talecraft/config.toml).
        #[arg(long)]
        config: Option<PathBuf>,
        /// Show the narrator's tool calls.
        #[arg(long)]
        show_tools: bool,
        /// Plain line mode instead of the full-screen terminal UI.
        #[arg(long)]
        plain: bool,
    },
    /// Go on with your last game, where you left it.
    Continue {
        /// The text profile to use (default: the config's default profile).
        #[arg(long)]
        profile: Option<String>,
        /// The config file (default: ~/.config/talecraft/config.toml).
        #[arg(long)]
        config: Option<PathBuf>,
        /// Show the narrator's tool calls.
        #[arg(long)]
        show_tools: bool,
        /// Plain line mode instead of the full-screen terminal UI.
        #[arg(long)]
        plain: bool,
    },
    /// The standard rules (/take, /go, /light...): Lua scripts a scenario can have. Lists
    /// them, or adds copies to a scenario.
    Rules {
        #[command(subcommand)]
        action: Option<RulesAction>,
    },
    /// Open a scenario in Claude Code, to work on its files.
    Claude {
        /// The scenario: its name in the library, or its folder.
        scenario: PathBuf,
        /// What Claude Code should start with.
        ask: Vec<String>,
    },
    /// How Talecraft works, and how to write rules in Lua.
    Docs {
        /// `guide` (how it works) or `scripting` (the Lua library).
        #[arg(default_value = "guide")]
        which: String,
    },
    /// List the scenarios in the library: the bundled examples and your own
    /// (in ~/.local/share/talecraft/scenarios).
    List,
    /// Choose who narrates: a provider, its key (asked for hidden) and a model.
    /// Makes it your default narrator.
    #[command(after_help = SETUP_HELP)]
    Setup {
        /// anthropic, openrouter, openai, gemini, groq, ollama, ... Left out: asked.
        provider: Option<String>,
        /// The model id. Left out: picked from the provider's live list.
        #[arg(long)]
        model: Option<String>,
        /// A server URL, for `openai_compat` or a local server on another port.
        #[arg(long)]
        base_url: Option<String>,
    },
    /// List the models a provider offers (e.g. `talecraft models openrouter --free`).
    #[command(after_help = MODELS_HELP)]
    Models {
        /// anthropic, openrouter, openai, gemini, groq, ollama, ... Left out: the
        /// provider of your default narrator.
        provider: Option<String>,
        /// Only models that cost nothing (OpenRouter marks them).
        #[arg(long)]
        free: bool,
    },
    /// Add Talecraft to your start menu (Linux): an entry that opens it in a terminal.
    Menu {
        /// Remove the entry instead.
        #[arg(long)]
        remove: bool,
    },
    /// Add, list or remove MCP servers whose tools the narrator may use.
    Mcp {
        #[command(subcommand)]
        action: McpAction,
    },
    /// Manage API keys in your system's encrypted keyring (never in a file).
    Key {
        #[command(subcommand)]
        action: KeyAction,
    },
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
        Some(Command::New {
            premise,
            profile,
            config,
            show_tools,
            plain,
        }) => {
            let options = PlayOptions {
                profile,
                config,
                show_tools,
            };
            let line = premise.join(" ");
            let game = runtime()
                .map_err(|e| vec![e])
                .and_then(|runtime| open_game(&line, &options).map(|prepared| (prepared, runtime)));
            match game {
                Ok((prepared, runtime)) => {
                    let first = (!line.trim().is_empty()).then_some(line);
                    play_prepared(prepared, first, &options, &runtime, plain)
                }
                Err(errors) => {
                    eprintln!("error: {}", errors.join("; "));
                    ExitCode::FAILURE
                }
            }
        }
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
        Some(Command::Continue {
            profile,
            config,
            show_tools,
            plain,
        }) => continue_last(
            PlayOptions {
                profile,
                config,
                show_tools,
            },
            plain,
        ),
        Some(Command::Test { path }) => test(path),
        Some(Command::List) => list(),
        Some(Command::Docs { which }) => docs(&which),
        Some(Command::Claude { scenario, ask }) => {
            let opened = resolve(&scenario).and_then(|folder| {
                let status = claude::command(&folder, &ask.join(" "), None).status();
                status.map_err(|e| claude::trouble(&e))
            });
            match opened {
                Ok(status) if status.success() => ExitCode::SUCCESS,
                Ok(_) => ExitCode::FAILURE,
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(Command::Rules { action }) => rules_command(action),
        Some(Command::Key { action }) => key(action),
        Some(Command::Mcp { action }) => mcp(action),
        Some(Command::Menu { remove }) => menu_entry(remove),
        Some(Command::Models { provider, free }) => models(provider, free),
        Some(Command::Setup {
            provider,
            model,
            base_url,
        }) => match Config::default_path() {
            Some(path) => setup::run(&path, provider, model, base_url),
            None => {
                eprintln!("error: no config location (HOME is not set)");
                ExitCode::FAILURE
            }
        },
        None => main_menu(PlayOptions {
            profile: None,
            config: None,
            show_tools: false,
        }),
    }
}

/// Reads a line without echoing it, when stdin is a terminal.
pub(crate) fn read_secret(prompt: &str) -> io::Result<String> {
    use ratatui::crossterm::event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind, KeyModifiers,
        read,
    };
    use ratatui::crossterm::execute;
    use ratatui::crossterm::terminal::{disable_raw_mode, enable_raw_mode};
    if !io::stdin().is_terminal() {
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        return Ok(line.trim().to_owned());
    }
    print!("{prompt}");
    io::stdout().flush()?;
    enable_raw_mode()?;
    // Terminals send a paste as one event when bracketed paste is on (and some turn it
    // on regardless), so pastes must be read too, not only key presses.
    let _ = execute!(io::stdout(), EnableBracketedPaste);
    let mut secret = String::new();
    // Like sudo: nothing is shown while typing or pasting.
    let result = loop {
        match read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::Enter => break Ok(()),
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                    secret.clear();
                    break Ok(());
                }
                KeyCode::Char(c) => secret.push(c),
                KeyCode::Backspace => {
                    secret.pop();
                }
                _ => {}
            },
            Ok(Event::Paste(text)) => secret.push_str(text.trim()),
            Ok(_) => {}
            Err(e) => break Err(e),
        }
    };
    let _ = execute!(io::stdout(), DisableBracketedPaste);
    disable_raw_mode()?;
    println!();
    result.map(|()| secret.trim().to_owned())
}

fn mcp(action: McpAction) -> ExitCode {
    let Some(path) = Config::default_path() else {
        eprintln!("error: no config location (HOME is not set)");
        return ExitCode::FAILURE;
    };
    let result = match action {
        McpAction::Add {
            name,
            command,
            args,
        } => mcp_add(&path, name, command, args),
        McpAction::List => Config::load(&path).map(|config| {
            if config.mcp.is_empty() {
                println!(
                    "No MCP servers. Add one with `talecraft mcp add <name> <command> [args...]`."
                );
            }
            for (name, spec) in config.mcp {
                let target = match (&spec.command, &spec.url) {
                    (Some(command), _) => std::iter::once(command.as_str())
                        .chain(spec.args.iter().map(String::as_str))
                        .collect::<Vec<_>>()
                        .join(" "),
                    (None, Some(url)) => url.clone(),
                    (None, None) => "(no command)".to_owned(),
                };
                println!("{name:<16} {target}");
            }
        }),
        McpAction::Remove { name } => {
            Config::write_mcp(&path, &name, None).map(|()| println!("Removed MCP server {name}."))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn mcp_add(path: &Path, name: String, command: String, args: Vec<String>) -> Result<(), String> {
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !valid {
        return Err(format!(
            "`{name}` is not a valid server name: use lowercase letters, digits, `-` and `_`"
        ));
    }
    let spec = talecraft_mcp::ServerSpec {
        command: Some(command),
        args,
        url: None,
    };
    println!("Starting {name} to check it...");
    let (hub, errors) = runtime()?.block_on(Hub::connect(vec![(name.clone(), spec.clone())]));
    if let Some(error) = errors.first() {
        return Err(format!(
            "{error}\nNothing was added. Check the command and try again."
        ));
    }
    let tools: Vec<String> = hub
        .tools()
        .into_iter()
        .map(|t| {
            t.name
                .trim_start_matches(&format!("mcp_{name}_"))
                .to_owned()
        })
        .collect();
    Config::write_mcp(path, &name, Some(&spec))?;
    println!(
        "Added MCP server {name}: {} tools ({}). The narrator can use them in your next game.",
        tools.len(),
        tools.join(", ")
    );
    Ok(())
}

/// `ANTHROPIC_API_KEY`-style: capitals, digits and `_`.
fn valid_key_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The variable a key belongs to, from its prefix.
fn guess_key_name(key: &str) -> Option<&'static str> {
    if key.starts_with("sk-ant-oat") {
        Some("ANTHROPIC_AUTH_TOKEN")
    } else if key.starts_with("sk-ant-") {
        Some("ANTHROPIC_API_KEY")
    } else if key.starts_with("sk-or-") {
        Some("OPENROUTER_API_KEY")
    } else if key.starts_with("AIza") {
        Some("GEMINI_API_KEY")
    } else if key.starts_with("gsk_") {
        Some("GROQ_API_KEY")
    } else if key.starts_with("sk-") {
        Some("OPENAI_API_KEY")
    } else {
        None
    }
}

/// `key set` arguments to (variable name, key if given). Errors never contain the key.
fn key_target(first: String, second: Option<String>) -> Result<(String, Option<String>), String> {
    let first = first.trim().to_owned();
    if valid_key_name(&first) {
        return Ok((first, second.map(|v| v.trim().to_owned())));
    }
    if second.is_some() {
        return Err("the first argument should be a name like ANTHROPIC_API_KEY".to_owned());
    }
    match guess_key_name(&first) {
        Some(name) => Ok((name.to_owned(), Some(first))),
        None if first.len() > 20 => Err(
            "can't tell which provider this key is for: use `talecraft key set NAME KEY`, \
             e.g. `talecraft key set ANTHROPIC_API_KEY <key>`"
                .to_owned(),
        ),
        None => Err(format!(
            "`{first}` should look like ANTHROPIC_API_KEY (capitals, digits, _)"
        )),
    }
}

fn key(action: KeyAction) -> ExitCode {
    use talecraft_ai::keys::{KeyStore, OsKeyring};
    match action {
        KeyAction::Set { name, value } => {
            let (name, given) = match key_target(name, value) {
                Ok(target) => target,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            if given.is_some() {
                eprintln!(
                    "(The key is in your shell history now. Tip: start the command with a \
                     space to keep it out, with HISTCONTROL=ignorespace in bash or \
                     setopt HIST_IGNORE_SPACE in zsh.)"
                );
            }
            let secret = match given
                .map(Ok)
                .unwrap_or_else(|| read_secret(&format!("[talecraft] key for {name}: ")))
            {
                Ok(secret) if !secret.is_empty() => secret,
                Ok(_) => {
                    eprintln!("Nothing stored.");
                    return ExitCode::FAILURE;
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            match OsKeyring.set(&name, &secret) {
                Ok(()) => {
                    println!(
                        "Stored {name} in your system keyring (encrypted, unlocked with your login)."
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {e}. You can still set {name} as an environment variable.");
                    ExitCode::FAILURE
                }
            }
        }
        KeyAction::Remove { name } if !valid_key_name(&name) => {
            eprintln!("error: `{name}` should look like ANTHROPIC_API_KEY (capitals, digits, _)");
            ExitCode::FAILURE
        }
        KeyAction::Remove { name } => match OsKeyring.remove(&name) {
            Ok(()) => {
                println!("Removed {name} from your system keyring.");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        },
        KeyAction::Status => {
            let mut names = vec![
                "ANTHROPIC_API_KEY".to_owned(),
                "ANTHROPIC_AUTH_TOKEN".to_owned(),
            ];
            for kind in Kind::hosted() {
                if let Some(var) = kind.default_key_env()
                    && !names.iter().any(|n| n == var)
                {
                    names.push(var.to_owned());
                }
            }
            if let Some(config) = Config::default_path().and_then(|p| Config::load(&p).ok()) {
                for spec in config.text.values() {
                    if let Some(var) = &spec.api_key_env
                        && !names.contains(var)
                    {
                        names.push(var.clone());
                    }
                }
            }
            for name in names {
                let from_env = std::env::var(&name).is_ok_and(|v| !v.trim().is_empty());
                let place = if from_env {
                    "set (environment)"
                } else if OsKeyring.get(&name).is_some() {
                    "set (system keyring)"
                } else {
                    "not set"
                };
                println!("{name:<22} {place}");
            }
            println!(
                "\nStore one with `talecraft key set <NAME>`. Keys are never written to a file."
            );
            ExitCode::SUCCESS
        }
    }
}

/// What `talecraft rules` can do besides listing.
#[derive(Subcommand, Debug)]
enum RulesAction {
    /// Copy rules into a scenario's `scripts/` folder, where they are yours to change.
    Add {
        /// The scenario: its name in the library, or its folder.
        scenario: PathBuf,
        /// Which ones, e.g. `rooms inventory`. Without any: those its world has a use for.
        names: Vec<String>,
    },
}

/// `talecraft rules`: lists the standard rules, or copies some into a scenario.
fn rules_command(action: Option<RulesAction>) -> ExitCode {
    let Some(RulesAction::Add { scenario, names }) = action else {
        println!("Standard rules, to copy into a scenario and change as you like:\n");
        for rule in &rules::ALL {
            println!("  {:<12} {}", rule.name, rule.about);
        }
        println!("\nA scenario has no commands but those its scripts define.");
        println!("Add some: talecraft rules add <scenario> rooms inventory");
        return ExitCode::SUCCESS;
    };
    match resolve(&scenario).and_then(|folder| add_rules(&folder, &names)) {
        Ok(added) if added.is_empty() => {
            println!("Nothing to add: its scripts cover what its world has.");
            ExitCode::SUCCESS
        }
        Ok(added) => {
            for path in added {
                println!("Added {}", path.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `talecraft docs`: prints a guide, as it was when this build was made.
fn docs(which: &str) -> ExitCode {
    let text = match which {
        "guide" | "how-it-works" => include_str!("../../../docs/HOW-IT-WORKS.md"),
        "scripting" | "lua" => include_str!("../../../docs/SCRIPTING.md"),
        other => {
            eprintln!("error: there is no guide `{other}`: guide or scripting");
            return ExitCode::FAILURE;
        }
    };
    // Piping it into `head` closes the output early: not an error.
    let _ = io::stdout().write_all(text.as_bytes());
    ExitCode::SUCCESS
}

fn list() -> ExitCode {
    let Some(data) = data_dir() else {
        eprintln!("error: no data folder (HOME is not set)");
        return ExitCode::FAILURE;
    };
    let library = match open_library_in(&data) {
        Ok(library) => library,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    for entry in library.entries() {
        let source = match entry.source {
            Source::Mine => "yours",
            Source::Example => "example (copied to your folder on play)",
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

fn is_terminal() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

/// Runs a prepared game on the terminal UI until the player leaves or quits.
fn play_in_tui(
    tui: &mut Tui,
    prepared: &mut Prepared,
    first: Option<&str>,
    runtime: &tokio::runtime::Runtime,
    options: &PlayOptions,
) -> io::Result<GameExit> {
    let notes = [
        attach_mcp(prepared, runtime, options),
        attach_images(prepared, options),
    ];
    let label = match &prepared.narrator {
        Some(narrator) => narrator.label(),
        None => "no narrator: /commands only".to_owned(),
    };
    let mut app = App::new(&prepared.title, &label);
    for (kind, text) in prepared.opening(notes.into_iter().flatten()) {
        app.push(kind, &text);
    }
    let mut session = OnScreen(prepared.session(runtime, options, usize::MAX));
    session.0.draw_later(true);
    app.set_panels(session.0.panels());
    app.set_canvas(session.0.canvas());
    app.set_inline_pictures(session.0.inline_pictures());
    if let Some(line) = first {
        app.say_first(line);
    }
    let exit = tui.game(&mut app, &mut session);
    session.0.finish();
    exit
}

/// The New game list: a new scenario first, then the library.
fn new_game_items(library: &Library) -> Vec<LibraryItem> {
    let mut items = vec![LibraryItem {
        name: NEW_ITEM.to_owned(),
        title: "+ New scenario".to_owned(),
        summary: Some(
            "Say what it should be, and it is made as you talk: any kind of game. You play it \
             right there, and it is saved with your scenarios."
                .to_owned(),
        ),
        facts: "made with the narrator".to_owned(),
        problem: None,
    }];
    items.extend(library_items(library));
    items
}

/// The library as the TUI shows it.
fn library_items(library: &Library) -> Vec<LibraryItem> {
    library
        .entries()
        .into_iter()
        // Still being made: found under Load game.
        .filter(|entry| !entry.tags.iter().any(|tag| tag == OPEN_TAG))
        .map(|entry| {
            let mut facts = entry.tags.clone();
            facts.extend(entry.length.clone());
            if let Some(rating) = entry.rating {
                facts.push(format!("{rating:?}").to_lowercase());
            }
            facts.push(match entry.source {
                Source::Mine => "yours".to_owned(),
                Source::Example => "example (copied to your folder when you play)".to_owned(),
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
        let mut library = match open_library() {
            Ok(library) => library,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        };
        let mut tui = Tui::start();
        let mut screen = LibraryScreen::new(new_game_items(&library));
        let Ok(Some(name)) = tui.library(&mut screen) else {
            return ExitCode::SUCCESS;
        };
        let mut first = None;
        let prepared = if let Some(idea) = name.strip_prefix(NEW_ITEM) {
            first = (!idea.is_empty()).then(|| idea.to_owned());
            open_game(idea, &options)
        } else {
            library
                .playable(&name)
                .map_err(|e| vec![e])
                .and_then(|entry| prepare(&entry.path, &options))
        };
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
        let result = play_in_tui(
            &mut tui,
            &mut prepared,
            first.as_deref(),
            &runtime,
            &options,
        );
        drop(tui);
        if let Err(e) = result {
            eprintln!("error: the terminal UI failed: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    };

    match prepare(&path, &options) {
        Ok(prepared) => play_prepared(prepared, None, &options, &runtime, plain),
        Err(errors) => {
            for e in errors {
                eprintln!("error: {e}");
            }
            eprintln!("Run `talecraft check {}` for details.", path.display());
            ExitCode::FAILURE
        }
    }
}

/// `talecraft continue`: the newest save that can still be played.
fn continue_last(options: PlayOptions, plain: bool) -> ExitCode {
    let prepared = runtime().and_then(|runtime| {
        let mut library = open_library()?;
        let root = saves_root(&data_dir().ok_or("no data folder (HOME is not set)")?);
        let saves = save::list(&root);
        let latest = latest_playable(&saves, &library)
            .ok_or("no saved game yet: start one with `talecraft play`")?;
        prepare_from_save(&mut library, &latest.path, &options)
            .map(|prepared| (prepared, runtime))
            .map_err(|errors| errors.join("; "))
    });
    match prepared {
        Ok((prepared, runtime)) => play_prepared(prepared, None, &options, &runtime, plain),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Plays a prepared game: full screen on a terminal, else line by line.
fn play_prepared(
    mut prepared: Prepared,
    mut first: Option<String>,
    options: &PlayOptions,
    runtime: &tokio::runtime::Runtime,
    plain: bool,
) -> ExitCode {
    if !plain && is_terminal() {
        let mut tui = Tui::start();
        let result = play_in_tui(&mut tui, &mut prepared, first.as_deref(), runtime, options);
        drop(tui);
        if let Err(e) = result {
            eprintln!("error: the terminal UI failed: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    if let Some(note) = attach_mcp(&mut prepared, runtime, options) {
        println!("{note}");
    }
    if let Some(note) = attach_images(&mut prepared, options) {
        println!("{note}");
    }
    match &prepared.narrator {
        Some(_) => println!("(narrator: {})", prepared.narrator_note),
        None => println!(
            "({}. Until then, /commands work; /help lists them.)",
            prepared.narrator_note
        ),
    }
    println!("{}\n", prepared.title);
    let skip = prepared.story.len().saturating_sub(2 * PLAIN_RECAP_TURNS);
    for (kind, text) in prepared.story.iter().skip(skip) {
        println!("{}\n", plain_entry(*kind, text));
    }
    if !prepared.intro.is_empty() {
        println!("{}\n", prepared.intro);
    }
    if !prepared.choices.is_empty() {
        println!("{}\n", choice_list(&prepared.choices));
    }
    let mut session = prepared.session(runtime, options, PLAIN_RECAP_TURNS);
    let interactive = io::stdin().is_terminal();
    let mut line = String::new();
    loop {
        if interactive && first.is_none() {
            print!("> ");
            let _ = io::stdout().flush();
        }
        line.clear();
        if let Some(typed) = first.take() {
            println!("> {typed}");
            line = typed;
        } else {
            match io::stdin().read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        if let Some(choice) = chosen(session.choices(), &line) {
            println!("> {choice}");
        }
        if interactive && let Some(ask) = claude_ask(&line) {
            println!("{}\n", open_claude(&mut session, ask));
            continue;
        }
        let Some(entries) = session.handle(&line, None) else {
            break;
        };
        for (kind, text) in entries {
            match session.picture(kind) {
                Some(file) => println!("{}\n", image_line(&file, &text)),
                None => println!("{}\n", plain_entry(kind, &text)),
            }
        }
    }
    ExitCode::SUCCESS
}

/// How many turns of the story line mode repeats after loading (the full-screen UI
/// shows them all: it scrolls).
const PLAIN_RECAP_TURNS: usize = 3;

/// An entry in line mode: the player's own lines get their `>` back.
fn plain_entry(kind: EntryKind, text: &str) -> String {
    match kind {
        EntryKind::Player => format!("> {text}"),
        _ => text.to_owned(),
    }
}

/// Saves as the list screen shows them. The item name is the file, to load it by.
fn save_items(saves: &[SaveInfo], library: &Library) -> Vec<LibraryItem> {
    saves
        .iter()
        .map(|info| LibraryItem {
            name: info.path.to_string_lossy().into_owned(),
            title: format!("{} · {}", info.title, info.name),
            summary: (!info.recap.is_empty()).then(|| info.recap.clone()),
            facts: format!("turn {} · {}", info.turns, ago(info.saved_at)),
            problem: (!scenario_exists(info, library))
                .then(|| format!("its scenario `{}` is gone", info.scenario)),
        })
        .collect()
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Ollama => "Ollama",
        Kind::Lmstudio => "LM Studio",
        Kind::Llamacpp => "llama.cpp",
        Kind::Koboldcpp => "KoboldCpp",
        Kind::Openai => "OpenAI",
        Kind::Openrouter => "OpenRouter",
        Kind::Gemini => "Gemini",
        Kind::Groq => "Groq",
        Kind::OpenaiCompat => "OpenAI-compatible",
        Kind::Anthropic => "Anthropic",
        Kind::ClaudeCode => "Claude Code",
        Kind::Mock => "Stand-in",
    }
}

/// The narrator setup screen (UI.md §4.1): local servers found on this computer, the
/// stand-in narrator, and help for hosted APIs. Returns a message for the menu.
fn setup_narrator(
    tui: &mut Tui,
    runtime: &tokio::runtime::Runtime,
    options: &PlayOptions,
) -> io::Result<Option<String>> {
    let Some(path) = options.config.clone().or_else(Config::default_path) else {
        return Ok(Some("No config folder (HOME is not set).".to_owned()));
    };
    let found = runtime.block_on(detect(&local_candidates()));
    let mut items = Vec::new();
    for server in &found {
        if server.models.is_empty() {
            items.push(LibraryItem {
                name: String::new(),
                title: format!("{} (no models yet)", kind_name(server.kind)),
                summary: Some("It's running, but has no models.".to_owned()),
                facts: "local".to_owned(),
                problem: Some("pull a model first, e.g. `ollama pull qwen3:14b`".to_owned()),
            });
        }
        for model in server.models.iter().take(8) {
            items.push(LibraryItem {
                name: format!("{}|{model}|{}", kind_name(server.kind), server.base_url),
                title: format!("{} · {model}", kind_name(server.kind)),
                summary: Some("Runs on this computer: nothing you type leaves it.".to_owned()),
                facts: format!("local · free · {}", server.base_url),
                problem: None,
            });
        }
    }
    if found.is_empty() {
        items.push(LibraryItem {
            name: "install".to_owned(),
            title: "Install a local model".to_owned(),
            summary: Some(
                "No local model server is running. Install Ollama (ollama.com), run \
                 `ollama pull qwen3:14b`, then open Settings again."
                    .to_owned(),
            ),
            facts: "free · private".to_owned(),
            problem: None,
        });
    }
    if setup::on_path("claude") {
        items.push(LibraryItem {
            name: "hosted|claude_code".to_owned(),
            title: Kind::ClaudeCode.label().to_owned(),
            summary: Some(
                "Claude through your installed Claude Code: its login and plan, no API key. \
                 Each turn runs `claude -p`, so replies are a little slower."
                    .to_owned(),
            ),
            facts: "no key needed".to_owned(),
            problem: None,
        });
    }
    for kind in Kind::hosted() {
        let has = kind.default_key_env().is_some_and(has_key)
            || (kind == Kind::Anthropic && has_key("ANTHROPIC_AUTH_TOKEN"));
        let summary = match kind {
            Kind::Anthropic => {
                "Claude. Paid per use (API credit, separate from a Claude subscription)."
            }
            Kind::Openrouter => "Hundreds of models behind one key; some are free (listed first).",
            Kind::Openai => "GPT models. Paid per use.",
            Kind::Gemini => "Google's models; has a free tier with limits.",
            Kind::Groq => "Fast open models; has a free tier with limits.",
            _ => "",
        };
        items.push(LibraryItem {
            name: format!("hosted|{}", kind.as_str()),
            title: kind.label().to_owned(),
            summary: Some(format!(
                "{summary} {}",
                if has {
                    "Your key is stored: next, pick a model."
                } else {
                    "You'll be asked for a key (hidden), then pick a model."
                }
            )),
            facts: if has {
                "key stored".to_owned()
            } else {
                "needs a key".to_owned()
            },
            problem: None,
        });
    }
    items.push(LibraryItem {
        name: "mock".to_owned(),
        title: "Stand-in narrator (no AI)".to_owned(),
        summary: Some(
            "Try Talecraft without a model: commands work, story replies are a placeholder."
                .to_owned(),
        ),
        facts: "for testing".to_owned(),
        problem: None,
    });
    let mut screen = LibraryScreen::titled("Set up the narrator", "choose", items);
    let Some(choice) = tui.library(&mut screen)? else {
        return Ok(None);
    };
    if let Some(kind) = choice.strip_prefix("hosted|").and_then(Kind::parse) {
        return Ok(Some(tui.suspend(|| setup::for_provider(&path, kind))));
    }
    let (name, spec_kind, model, base_url) = match choice.as_str() {
        "install" => {
            return Ok(Some(
                "Install Ollama (ollama.com), run `ollama pull qwen3:14b`, then open Settings again.".to_owned(),
            ));
        }
        "mock" => ("demo", Kind::Mock, "stand-in".to_owned(), None),
        other => {
            let mut parts = other.splitn(3, '|');
            let (label, model, base) = (
                parts.next().unwrap_or(""),
                parts.next().unwrap_or(""),
                parts.next().unwrap_or(""),
            );
            let Some(server) = found
                .iter()
                .find(|f| kind_name(f.kind) == label && f.base_url == base)
            else {
                return Ok(Some("That server is gone; open Settings again.".to_owned()));
            };
            let preset = server.kind.default_base_url().unwrap_or_default();
            let base_url = (base != preset).then(|| base.to_owned());
            ("local", server.kind, model.to_owned(), base_url)
        }
    };
    let spec = ProfileSpec {
        base_url,
        ..ProfileSpec::new(spec_kind, model.clone())
    };
    Ok(Some(
        match Config::write_profile(&path, name, &spec, true) {
            Ok(()) => format!(
                "Narrator set: {} · {model} (saved as profile `{name}` in {}).",
                kind_name(spec_kind),
                path.display()
            ),
            Err(e) => format!("Could not save the setting: {e}"),
        },
    ))
}

/// `talecraft` with no command: the main menu (UI.md §4.2).
fn main_menu(options: PlayOptions) -> ExitCode {
    if !is_terminal() {
        println!("talecraft {}", env!("CARGO_PKG_VERSION"));
        println!("Run `talecraft` in a terminal for the menu, or `talecraft play <name>`.");
        println!("`talecraft list` shows the scenarios; `talecraft --help` shows everything.");
        return ExitCode::SUCCESS;
    }
    let (mut library, runtime, data) = match open_library().and_then(|l| {
        let data = data_dir().ok_or("no data folder (HOME is not set)")?;
        runtime().map(|r| (l, r, data))
    }) {
        Ok(all) => all,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    let saves_dir = saves_root(&data);
    let names: Vec<String> = library_items(&library)
        .into_iter()
        .map(|i| i.name)
        .collect();
    let mut tui = Tui::start();
    let mut message: Option<String> = None;
    // First run (UI.md §4.1): no config file and no profile yet, so offer setup now.
    let first_run = options
        .config
        .clone()
        .or_else(Config::default_path)
        .is_some_and(|path| !path.exists());
    if first_run && profile_label(&options) == NO_NARRATOR {
        match setup_narrator(&mut tui, &runtime, &options) {
            Ok(note) => message = note,
            Err(e) => {
                drop(tui);
                eprintln!("error: the terminal UI failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    }
    loop {
        let status = profile_label(&options);
        if message.is_none() && status == NO_NARRATOR {
            message = Some(
                "No narrator yet: choose Settings to set one up (commands work without it)."
                    .to_owned(),
            );
        }
        // Rebuilt every time, so Continue follows the latest autosave.
        let saves = save::list(&saves_dir);
        let latest = latest_playable(&saves, &library).cloned();
        let mut menu = MainMenu::new(env!("CARGO_PKG_VERSION"), &status, names.clone());
        if let Some(latest) = &latest {
            menu = menu.with_continue(&format!("{} · {}", latest.title, ago(latest.saved_at)));
        }
        if let Some(text) = message.take() {
            menu.set_message(&text);
        }
        let choice = match tui.menu(&mut menu) {
            Ok(choice) => choice,
            Err(e) => {
                drop(tui);
                eprintln!("error: the terminal UI failed: {e}");
                return ExitCode::FAILURE;
            }
        };
        let mut first = None;
        let prepared = match choice {
            MenuChoice::Quit => return ExitCode::SUCCESS,
            MenuChoice::Settings => {
                match setup_narrator(&mut tui, &runtime, &options) {
                    Ok(note) => message = note,
                    Err(e) => {
                        drop(tui);
                        eprintln!("error: the terminal UI failed: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                continue;
            }
            MenuChoice::NewScenario(line) => {
                let game = open_game(line.as_deref().unwrap_or_default(), &options);
                first = line;
                game
            }
            MenuChoice::Continue => match &latest {
                Some(latest) => prepare_from_save(&mut library, &latest.path, &options),
                None => continue,
            },
            MenuChoice::Load(Some(name)) => match saves.iter().find(|s| s.name == name) {
                Some(info) => prepare_from_save(&mut library, &info.path, &options),
                None => Err(vec![format!("There is no save called {name}.")]),
            },
            MenuChoice::Load(None) => {
                if saves.is_empty() {
                    message = Some("No saves yet: start a new game, it saves itself.".to_owned());
                    continue;
                }
                let mut screen =
                    LibraryScreen::titled("Load game", "load", save_items(&saves, &library));
                match tui.library(&mut screen) {
                    Ok(Some(file)) => prepare_from_save(&mut library, Path::new(&file), &options),
                    Ok(None) => continue,
                    Err(e) => {
                        drop(tui);
                        eprintln!("error: the terminal UI failed: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            MenuChoice::NewGame(query) => {
                let query = match query {
                    Some(query) => query,
                    None => {
                        let mut screen = LibraryScreen::new(new_game_items(&library));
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
                if let Some(idea) = query.strip_prefix(NEW_ITEM) {
                    first = (!idea.is_empty()).then(|| idea.to_owned());
                    open_game(idea, &options)
                } else {
                    library
                        .playable(&query)
                        .map_err(|e| vec![e])
                        .and_then(|entry| prepare(&entry.path, &options))
                }
            }
        };
        let mut prepared = match prepared {
            Ok(prepared) => prepared,
            Err(errors) => {
                message = Some(errors.join("; "));
                continue;
            }
        };
        match play_in_tui(
            &mut tui,
            &mut prepared,
            first.as_deref(),
            &runtime,
            &options,
        ) {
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

/// What follows `!claude`, if the line is that.
fn claude_ask(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("!claude")?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim())
}

/// `!claude`: Claude Code in the game's scenario, here in this terminal. When the player
/// comes back, its changes are loaded. Returns what to show.
fn open_claude(session: &mut Session<'_>, ask: &str) -> String {
    let folder = match session.folder_to_edit() {
        Ok(folder) => folder,
        Err(e) => return e,
    };
    let mut visit = claude::Visit::new();
    match claude::command(&folder, ask, Some(&visit)).status() {
        Err(e) => claude::trouble(&e),
        Ok(_) => session.back_from_claude(&visit.news().unwrap_or_default()),
    }
}

/// A session on the full-screen terminal.
struct OnScreen<'a>(Session<'a>);

impl OnScreen<'_> {
    /// Shows what a key or a tick did.
    fn played(&self, app: &mut App, said: Option<String>) {
        if let Some(text) = said {
            app.push(EntryKind::System, &text);
        }
        app.set_canvas(self.0.canvas());
        app.set_panels(self.0.panels());
    }
}

impl talecraft_tui::Driver for OnScreen<'_> {
    fn submit(
        &mut self,
        app: &mut App,
        line: String,
        screen: &mut dyn talecraft_tui::Screen,
    ) -> bool {
        let session = &mut self.0;
        let line = chosen(session.choices(), &line).map_or(line, str::to_owned);
        app.push(EntryKind::Player, &line);
        if let Some(ask) = claude_ask(&line) {
            let mut run = || {
                let said = open_claude(session, ask);
                app.push(EntryKind::System, &said);
            };
            screen.step_aside(&mut run);
            app.set_canvas(session.canvas());
            app.set_panels(session.panels());
            return true;
        }
        let mut follow = |text: &str| {
            app.set_live(text);
            screen.tick(app)
        };
        let entries = session.handle(&line, Some(&mut follow));
        app.set_live("");
        let Some(entries) = entries else {
            return false;
        };
        if session.was_loaded() {
            app.clear();
        }
        for (kind, text) in entries {
            match session.picture(kind) {
                Some(file) => app.push_image(file, &text),
                None => app.push(kind, &text),
            }
        }
        app.set_title(&session.title());
        app.set_canvas(session.canvas());
        app.set_panels(session.panels());
        app.set_inline_pictures(session.inline_pictures());
        if let Some(label) = session.narrator_label() {
            app.set_status(&label);
        }
        true
    }

    fn key(&mut self, app: &mut App, key: &str) {
        let said = self.0.press(key);
        self.played(app, said);
    }

    fn tick(&mut self, app: &mut App) {
        let said = self.0.tick();
        self.played(app, said);
    }

    fn complete(&mut self, input: &str) -> Vec<talecraft_core::game::Completion> {
        self.0.complete(input)
    }

    fn waiting(&self) -> bool {
        self.0.drawing()
    }

    fn arrived(&mut self, app: &mut App) {
        for (kind, text) in self.0.drawn() {
            match self.0.picture(kind) {
                Some(file) => app.push_image(file, &text),
                None => app.push(kind, &text),
            }
        }
    }
}

/// The start menu entry's icon (the same art as the Godot client's).
const MENU_ICON: &str = include_str!("../../../godot/icon.svg");

/// Quotes a path for a desktop entry's Exec key: double quotes, with the reserved
/// characters escaped, then backslashes escaped again for the string value.
fn desktop_quote(path: &str) -> String {
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '\\' => quoted.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// The path to put in the menu entry: the `talecraft` on your PATH when it is this
/// program (so a symlink like ~/.local/bin/talecraft keeps working after rebuilds),
/// else this program's own path.
fn menu_exec_path() -> io::Result<PathBuf> {
    let me = std::env::current_exe()?;
    let real = fs::canonicalize(&me).unwrap_or_else(|_| me.clone());
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join("talecraft"))
            .find(|candidate| fs::canonicalize(candidate).is_ok_and(|c| c == real))
    });
    Ok(on_path.unwrap_or(me))
}

fn menu_entry(remove: bool) -> ExitCode {
    let Some(share) = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    else {
        eprintln!("error: no data folder (HOME is not set)");
        return ExitCode::FAILURE;
    };
    let entry = share.join("applications/talecraft-terminal.desktop");
    let icon = share.join("icons/hicolor/scalable/apps/talecraft-terminal.svg");
    let refresh = |dir: &Path| {
        let _ = std::process::Command::new("update-desktop-database")
            .arg(dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    };
    if remove {
        let _ = fs::remove_file(&entry);
        let _ = fs::remove_file(&icon);
        if let Some(dir) = entry.parent() {
            refresh(dir);
        }
        println!("Removed Talecraft (terminal) from the start menu.");
        return ExitCode::SUCCESS;
    }
    let result = (|| -> io::Result<()> {
        let exec = menu_exec_path()?;
        for path in [&entry, &icon] {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
        }
        fs::write(&icon, MENU_ICON)?;
        let text = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Talecraft (terminal)\n\
             GenericName=Games made of words\n\
             Comment=Play anything you can describe: the story is free and the rules are real\n\
             Exec={}\n\
             Icon=talecraft-terminal\n\
             Terminal=true\n\
             Categories=Game;AdventureGame;\n\
             Keywords=interactive fiction;IF;AI;story;Zork;\n",
            desktop_quote(&exec.display().to_string())
        );
        let tmp = entry.with_extension("desktop.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &entry)?;
        if let Some(dir) = entry.parent() {
            refresh(dir);
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            println!(
                "Added Talecraft (terminal) to the start menu ({}). `talecraft menu --remove` takes it away.",
                entry.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: could not add the menu entry: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The transcript line for an image: its alt text and where the file is.
fn image_line(file: &Path, alt: &str) -> String {
    format!("🖼 {alt}\n   {}", file.display())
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
        let script_errors = scripts_for(&scenario).errors().to_vec();
        if !script_errors.is_empty() {
            for e in &script_errors {
                println!("{name}: script error: {e}");
            }
            failed += 1;
            continue;
        }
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
            let report = run_game(
                &walk,
                Game::with_mechanics(state.clone(), scripts_for(&scenario).into_mechanics()),
            );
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
            errors.extend(scripts_for(&scenario).errors().iter().cloned());
            let world = match State::seed(&scenario.docs) {
                Ok(state) => {
                    // Nobody can play a game they can't start.
                    let mut trial = state.clone();
                    errors.extend(start_player(&mut trial, PLAYER).err());
                    Some(state)
                }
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

    let world = world.and_then(|w| w.get("/world"));
    let mut world_warnings = world
        .map(talecraft_core::world::warnings)
        .unwrap_or_default();
    if let Some(world) = world {
        let files = script_files(s);
        // The standard rules don't open ways or hand out items; other scripts may.
        if files
            .iter()
            .all(|(_, source)| rules::ALL.iter().any(|rule| rule.source == source))
        {
            world_warnings.extend(talecraft_core::world::loose_ends(world));
        }
        let name = s.root.file_name().unwrap_or_default().to_string_lossy();
        for rule in rules::missing(world, &files) {
            world_warnings.push(format!(
                "no script defines /{}: players can't use it. `talecraft rules add {} {}` adds it",
                rule.commands.join(", /"),
                short_name(&name),
                rule.name
            ));
        }
    }
    for warning in s.warnings.iter().chain(&world_warnings) {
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
        s.warnings.len() + world_warnings.len()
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

#[cfg(test)]
mod key_tests {
    use super::key_target;

    fn target(a: &str, b: Option<&str>) -> Result<(String, Option<String>), String> {
        key_target(a.to_owned(), b.map(str::to_owned))
    }

    #[test]
    fn key_set_takes_a_name_a_name_and_key_or_just_a_key() {
        assert_eq!(
            target("ANTHROPIC_API_KEY", None),
            Ok(("ANTHROPIC_API_KEY".into(), None))
        );
        assert_eq!(
            target("OPENAI_API_KEY", Some(" sk-abc ")),
            Ok(("OPENAI_API_KEY".into(), Some("sk-abc".into())))
        );
        for (key, name) in [
            ("sk-ant-api03-xyz", "ANTHROPIC_API_KEY"),
            ("sk-ant-oat01-xyz", "ANTHROPIC_AUTH_TOKEN"),
            ("sk-or-v1-xyz", "OPENROUTER_API_KEY"),
            ("AIzaSyXyz", "GEMINI_API_KEY"),
            ("gsk_xyz", "GROQ_API_KEY"),
            ("sk-proj-xyz", "OPENAI_API_KEY"),
        ] {
            assert_eq!(
                target(key, None),
                Ok((name.into(), Some(key.into()))),
                "{key}"
            );
        }
    }

    #[test]
    fn key_set_errors_never_contain_the_key() {
        let secret = "zz-unknown-provider-key-0123456789";
        let e = target(secret, None).unwrap_err();
        assert!(
            e.contains("can't tell which provider") && !e.contains(secret),
            "{e}"
        );
        let e = target(secret, Some("other")).unwrap_err();
        assert!(!e.contains(secret), "{e}");
        assert!(
            target("lower", None)
                .unwrap_err()
                .contains("ANTHROPIC_API_KEY")
        );
    }
}

#[cfg(test)]
mod choice_tests {
    use super::chosen;

    #[test]
    fn a_number_picks_a_choice_and_anything_else_is_typed_as_is() {
        let choices = vec!["Light the lamp".to_owned(), "Call out".to_owned()];
        assert_eq!(chosen(&choices, "2"), Some("Call out"));
        assert_eq!(chosen(&choices, " 1 "), Some("Light the lamp"));
        assert_eq!(chosen(&choices, "0"), None);
        assert_eq!(chosen(&choices, "3"), None);
        assert_eq!(chosen(&choices, "light it"), None);
        assert_eq!(chosen(&[], "1"), None);
    }
}

#[cfg(test)]
mod menu_tests {
    use super::desktop_quote;

    #[test]
    fn exec_paths_are_quoted_for_desktop_entries() {
        assert_eq!(
            desktop_quote("/home/a b/talecraft"),
            "\"/home/a b/talecraft\""
        );
        assert_eq!(desktop_quote(r#"/x/"$`\y"#), r#""/x/\\"\\$\\`\\\\y""#);
    }
}
