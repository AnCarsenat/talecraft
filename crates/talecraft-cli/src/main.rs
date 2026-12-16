//! The `talecraft` command-line tool.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, IsTerminal, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

mod setup;
use serde_json::Value;
use talecraft_ai::agent::{Narrator, RetryError};
use talecraft_ai::by_hand;
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::detect::{detect, local_candidates};
use talecraft_ai::provider::{Provider, ProviderError};
use talecraft_core::game::{Game, Reply};
use talecraft_core::library::{Library, Source, data_dir, short_name};
use talecraft_core::save::{self, AUTOSAVE, PREVIOUS, SaveFile, SaveInfo, saves_root};
use talecraft_core::scenario::Scenario;
use talecraft_core::state::State;
use talecraft_core::walk::{PLAYER, Walkthrough, run_game};
use talecraft_core::world::start_player;
use talecraft_mcp::Hub;
use talecraft_script::{LuaHost, Scripts, rules};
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
    /// Play without a scenario: the narrator builds one from your premise (or invents
    /// one), saves it with your scenarios, and the game starts.
    Improvise {
        /// What the story is about, e.g. `a haunted lighthouse in 1920s Maine`. Left
        /// out: the narrator surprises you.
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
        Some(Command::Improvise {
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
            let built = runtime().and_then(|rt| improvise(&premise.join(" "), &options, &rt));
            match built {
                Ok(path) => play(Some(path), options, plain),
                Err(e) => {
                    eprintln!("error: {e}");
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
    let mut library = open_library_in(&data)?;
    library
        .playable(&arg.to_string_lossy())
        .map(|entry| entry.path)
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

/// Copies rules into a scenario: the named ones, or else those its world has a use for and
/// no script covers. Never overwrites a file.
fn add_rules(folder: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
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
fn open_library_in(data: &Path) -> Result<Library, String> {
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

/// The scenario's scripts, loaded into a sandbox. Problems are in `errors()`.
fn scripts_for(scenario: &Scenario) -> Scripts {
    Scripts::load(script_files(scenario))
}

/// The scenario's script files: path and source.
fn script_files(scenario: &Scenario) -> Vec<(String, String)> {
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
    Some(talecraft_ai::images::Images::new(&spec, &cache))
}

/// Whether the config puts images into the story.
fn inline_images(options: &PlayOptions) -> bool {
    let path = options.config.clone().or_else(Config::default_path);
    path.and_then(|path| Config::load(&path).ok())
        .and_then(|config| config.image)
        .is_some_and(|spec| spec.inline())
}

/// Turns on the narrator's images when the config has `[image]`. Returns a note when
/// the settings are wrong.
fn attach_images(prepared: &mut Prepared, options: &PlayOptions) -> Option<String> {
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
fn attach_mcp(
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

/// Builds a scenario with the narrator's model (Improvise) and returns its folder.
/// Prints progress, so it runs outside the full-screen UI.
fn improvise(
    premise: &str,
    options: &PlayOptions,
    runtime: &tokio::runtime::Runtime,
) -> Result<PathBuf, String> {
    let path = options
        .config
        .clone()
        .or_else(Config::default_path)
        .ok_or("no config location (HOME is not set)")?;
    let config = Config::load(&path)?.with_key_fallback(has_key);
    if config.text.is_empty() && options.profile.is_none() {
        return Err("Improvise needs a narrator: run `talecraft setup` first.".to_owned());
    }
    let provider = Provider::from_config(
        &config,
        options.profile.as_deref(),
        talecraft_ai::keys::lookup,
    )?;
    let data = data_dir().ok_or("no data folder (HOME is not set)")?;
    open_library_in(&data)?;
    println!(
        "{} with {}. This can take a minute...",
        if premise.trim().is_empty() {
            "Inventing a story".to_owned()
        } else {
            format!("Building \"{}\"", premise.trim())
        },
        provider.label()
    );
    let built = runtime.block_on(talecraft_ai::builder::build_scenario(
        &provider,
        premise,
        &data.join("scenarios"),
        || Box::new(LuaHost),
    ))?;
    println!("Built \"{}\" in {}.", built.title, built.path.display());
    Ok(built.path)
}

/// Settings shared by every way of starting a game.
#[derive(Debug, Clone)]
struct PlayOptions {
    profile: Option<String>,
    config: Option<PathBuf>,
    show_tools: bool,
}

/// A loaded game, ready to play.
/// Where a game's saves go.
#[derive(Debug, Clone)]
struct SaveTarget {
    /// `<data>/saves/<scenario>`.
    dir: PathBuf,
    /// The scenario's library name.
    scenario: String,
    /// The scenario folder.
    path: PathBuf,
    /// The scenario's title.
    title: String,
}

struct Prepared {
    title: String,
    saves: Option<SaveTarget>,
    game: Game,
    narrator: Option<Narrator>,
    /// The narrator's label, or why there is none.
    narrator_note: String,
    intro: String,
    /// The story so far, when the game comes from a save.
    story: Vec<(EntryKind, String)>,
    /// The choices on offer when it was saved.
    choices: Vec<String>,
    /// Whether the autosave on disk is another playthrough's (see `Session::keep_last`).
    keep_last: bool,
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

pub(crate) fn runtime() -> Result<tokio::runtime::Runtime, String> {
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
    options: &PlayOptions,
) -> io::Result<GameExit> {
    let show_tools = options.show_tools;
    let mcp_note = attach_mcp(prepared, runtime, options);
    let image_note = attach_images(prepared, options);
    let label = match &prepared.narrator {
        Some(narrator) => narrator.label(),
        None => "no narrator: /commands only".to_owned(),
    };
    let mut app = App::new(&prepared.title, &label);
    for (kind, text) in &prepared.story {
        app.push(*kind, text);
    }
    if !prepared.intro.is_empty() {
        app.push(EntryKind::System, &prepared.intro);
    }
    if !prepared.choices.is_empty() {
        app.push(EntryKind::System, &choice_list(&prepared.choices));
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
    for note in [mcp_note, image_note].into_iter().flatten() {
        app.push(EntryKind::System, &note);
    }
    app.set_panels(prepared.game.panels(PLAYER));
    app.set_inline_pictures(inline_images(options));
    let mut session = Session {
        game: &mut prepared.game,
        narrator: prepared.narrator.as_mut(),
        runtime,
        show_tools,
        saves: prepared.saves.as_ref(),
        recap_turns: usize::MAX,
        keep_last: prepared.keep_last,
        loaded: false,
        config: options.config.clone(),
        switched_to: None,
        start_profile: options.profile.clone(),
        choices: std::mem::take(&mut prepared.choices),
        choices_set: false,
        dev: DevLog::default(),
        pictures: std::collections::VecDeque::new(),
        inline_images: inline_images(options),
    };
    tui.game(&mut app, &mut session)
}

/// The New game list's entry that builds a scenario instead of picking one.
const IMPROVISE: &str = "+improvise";

/// The New game list: Improvise first, then the library.
fn new_game_items(library: &Library) -> Vec<LibraryItem> {
    let mut items = vec![LibraryItem {
        name: IMPROVISE.to_owned(),
        title: "✨ Improvise a new story".to_owned(),
        summary: Some(
            "No scenario needed: tell the narrator what the story is about (or let it \
             surprise you), and it builds a world to play, saved with your scenarios."
                .to_owned(),
        ),
        facts: "built by the narrator · about a minute".to_owned(),
        problem: None,
    }];
    items.extend(library_items(library));
    items
}

/// Improvise from the TUI: steps out of the full screen to ask for the premise (unless
/// given) and show progress, then returns the new scenario's folder.
fn improvise_in_tui(
    tui: &mut Tui,
    premise: Option<String>,
    options: &PlayOptions,
    runtime: &tokio::runtime::Runtime,
) -> Result<PathBuf, String> {
    tui.suspend(|| {
        let premise = premise.unwrap_or_else(|| {
            print!("What is the story about? (Enter: surprise me) ");
            let _ = io::stdout().flush();
            let mut line = String::new();
            let _ = io::stdin().read_line(&mut line);
            line.trim().to_owned()
        });
        improvise(&premise, options, runtime)
    })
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

fn open_library() -> Result<Library, String> {
    let data = data_dir().ok_or("no data folder (HOME is not set)")?;
    open_library_in(&data)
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
        let prepared = if name == IMPROVISE {
            improvise_in_tui(&mut tui, None, &options, &runtime)
                .map_err(|e| vec![e])
                .and_then(|path| prepare(&path, &options))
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
        let result = play_in_tui(&mut tui, &mut prepared, &runtime, &options);
        drop(tui);
        if let Err(e) = result {
            eprintln!("error: the terminal UI failed: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    };

    match prepare(&path, &options) {
        Ok(prepared) => play_prepared(prepared, &options, &runtime, plain),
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
        Ok((prepared, runtime)) => play_prepared(prepared, &options, &runtime, plain),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Plays a prepared game: full screen on a terminal, else line by line.
fn play_prepared(
    mut prepared: Prepared,
    options: &PlayOptions,
    runtime: &tokio::runtime::Runtime,
    plain: bool,
) -> ExitCode {
    if !plain && is_terminal() {
        let mut tui = Tui::start();
        let result = play_in_tui(&mut tui, &mut prepared, runtime, options);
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
    let mut session = Session {
        game: &mut prepared.game,
        narrator: prepared.narrator.as_mut(),
        runtime,
        show_tools: options.show_tools,
        saves: prepared.saves.as_ref(),
        recap_turns: PLAIN_RECAP_TURNS,
        keep_last: prepared.keep_last,
        loaded: false,
        config: options.config.clone(),
        switched_to: None,
        start_profile: options.profile.clone(),
        choices: std::mem::take(&mut prepared.choices),
        choices_set: false,
        dev: DevLog::default(),
        pictures: std::collections::VecDeque::new(),
        inline_images: inline_images(options),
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
        if let Some(choice) = chosen(&session.choices, &line) {
            println!("> {choice}");
        }
        let Some(entries) = session.handle(&line, None) else {
            break;
        };
        for (kind, text) in entries {
            match session.pictures.pop_front_if(|_| kind == EntryKind::Image) {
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

/// The last `limit` turns of the current branch, as the screen showed them.
fn story_so_far(game: &Game, limit: usize) -> Vec<(EntryKind, String)> {
    let turns = game.log().current_branch();
    let skip = turns.len().saturating_sub(limit);
    let mut entries = Vec::new();
    for turn in turns.into_iter().skip(skip) {
        let command = turn.input.starts_with(['/', '!']);
        entries.push((EntryKind::Player, turn.input.clone()));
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

/// An entry in line mode: the player's own lines get their `>` back.
fn plain_entry(kind: EntryKind, text: &str) -> String {
    match kind {
        EntryKind::Player => format!("> {text}"),
        _ => text.to_owned(),
    }
}

/// The narrator's choices as a numbered list.
fn choice_list(choices: &[String]) -> String {
    let list: Vec<String> = choices
        .iter()
        .enumerate()
        .map(|(i, c)| format!("  {}. {c}", i + 1))
        .collect();
    format!("{}\n(type a number, or anything else)", list.join("\n"))
}

/// "just now", "14 min ago", "3 h ago", "2 days ago".
fn ago(saved_at: u64) -> String {
    let seconds = save::now().saturating_sub(saved_at);
    match seconds {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86400),
    }
}

/// Whether a key is available (environment or keyring), for the built-in profile.
fn has_key(name: &str) -> bool {
    talecraft_ai::keys::lookup(name).is_some()
}

/// The label for the menu's status: the default profile's model, or why there is none.
fn profile_label(options: &PlayOptions) -> String {
    let config = options
        .config
        .clone()
        .or_else(Config::default_path)
        .map(|path| Config::load(&path))
        .and_then(Result::ok)
        .unwrap_or_default()
        .with_key_fallback(has_key);
    if config.text.is_empty() && options.profile.is_none() {
        return "no narrator configured".to_owned();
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
fn prepare_from_save(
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
    saved.restore_into(&mut prepared.game);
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
fn scenario_exists(info: &SaveInfo, library: &Library) -> bool {
    library.find(&info.scenario).is_ok()
        || save::read(&info.path).is_ok_and(|save| save.scenario_path.is_dir())
}

/// The save to continue: the newest one that can still be played. `saves` is newest
/// first.
fn latest_playable<'a>(saves: &'a [SaveInfo], library: &Library) -> Option<&'a SaveInfo> {
    saves.iter().find(|info| scenario_exists(info, library))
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
    if first_run && profile_label(&options) == "no narrator configured" {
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
        if message.is_none() && status == "no narrator configured" {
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
            MenuChoice::Improvise(premise) => {
                match improvise_in_tui(&mut tui, premise, &options, &runtime) {
                    Ok(path) => prepare(&path, &options),
                    Err(e) => {
                        message = Some(e);
                        continue;
                    }
                }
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
                            Ok(Some(name)) if name == IMPROVISE => {
                                match improvise_in_tui(&mut tui, None, &options, &runtime) {
                                    Ok(path) => path.display().to_string(),
                                    Err(e) => {
                                        message = Some(e);
                                        continue;
                                    }
                                }
                            }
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
                // An improvised scenario comes back as its folder; names go through
                // the library (which copies examples to your folder).
                if Path::new(&query).is_dir() {
                    prepare(Path::new(&query), &options)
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
        match play_in_tui(&mut tui, &mut prepared, &runtime, &options) {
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
    fn submit(
        &mut self,
        app: &mut App,
        line: String,
        screen: &mut dyn talecraft_tui::Screen,
    ) -> bool {
        let line = chosen(&self.choices, &line).map_or(line, str::to_owned);
        app.push(EntryKind::Player, &line);
        let mut follow = |text: &str| {
            app.set_live(text);
            screen.tick(app)
        };
        let entries = self.handle(&line, Some(&mut follow));
        app.set_live("");
        let Some(entries) = entries else {
            return false;
        };
        if std::mem::take(&mut self.loaded) {
            app.clear();
        }
        for (kind, text) in entries {
            match (
                kind,
                self.pictures.pop_front_if(|_| kind == EntryKind::Image),
            ) {
                (EntryKind::Image, Some(file)) => app.push_image(file, &text),
                _ => app.push(kind, &text),
            }
        }
        app.set_panels(self.game.panels(PLAYER));
        app.set_inline_pictures(self.inline_images);
        if let Some(narrator) = self.narrator.as_deref() {
            app.set_status(&narrator.label());
        }
        true
    }

    fn complete(&mut self, input: &str) -> Vec<talecraft_core::game::Completion> {
        if let Some(typed) = input.trim_start().strip_prefix("/load ")
            && let Some(target) = self.saves
        {
            return save::list(&target.dir)
                .into_iter()
                .filter(|info| info.name.starts_with(typed.trim()))
                .map(|info| talecraft_core::game::Completion {
                    text: format!("/load {}", info.name),
                    detail: format!("turn {} · {}", info.turns, ago(info.saved_at)),
                    label: info.name,
                })
                .collect();
        }
        self.game.complete(PLAYER, input)
    }
}

/// One player's game, narrator and settings, shared by the TUI and line mode.
struct Session<'a> {
    game: &'a mut Game,
    narrator: Option<&'a mut Narrator>,
    runtime: &'a tokio::runtime::Runtime,
    show_tools: bool,
    saves: Option<&'a SaveTarget>,
    /// How many turns of the story `/load` shows again.
    recap_turns: usize,
    /// The autosave on disk is from another point (another playthrough, or before a
    /// `/load`): keep it as `previous` before writing over it.
    keep_last: bool,
    /// Set when `/load` replaced the game: the transcript starts over.
    loaded: bool,
    /// The config file (`--config`), for `/model`.
    config: Option<PathBuf>,
    /// The profile in use: `Some(Some(name))` after `/model <profile>`,
    /// `Some(None)` after `/model <provider> <model>`, `None` while it's the one the
    /// game started with (`--profile`, else the config's default).
    switched_to: Option<Option<String>>,
    /// `--profile`, if given.
    start_profile: Option<String>,
    /// The narrator's numbered choices for the next move; a typed number picks one.
    choices: Vec<String>,
    /// This line offered its own choices (or loaded them), so they stay.
    choices_set: bool,
    /// Developer info for `!usage` and `!logs`.
    dev: DevLog,
    /// The files of the [`EntryKind::Image`] entries not shown yet, in order.
    pictures: std::collections::VecDeque<PathBuf>,
    /// Images go into the story (`/images inline`) instead of the box above it.
    inline_images: bool,
}

/// What `!usage` and `!logs` show: tokens per model, and the last narrator turns.
#[derive(Debug, Default)]
struct DevLog {
    /// Model label to (turns, input tokens, output tokens).
    usage: std::collections::BTreeMap<String, (u32, u64, u64)>,
    /// The last narrator turns, newest last.
    turns: std::collections::VecDeque<String>,
}

impl DevLog {
    const KEEP: usize = 200;

    fn record(&mut self, line: String) {
        if self.turns.len() == Self::KEEP {
            self.turns.pop_front();
        }
        self.turns.push_back(line);
    }
}

impl Session<'_> {
    /// `/illustrate [prompt]`: draws the scene (from the room's description) or the prompt.
    fn illustrate(&mut self, prompt: Option<String>) -> (EntryKind, String) {
        let Some(images) = self.narrator.as_deref().and_then(Narrator::images) else {
            return (EntryKind::System, IMAGES_OFF.to_owned());
        };
        let prompt = prompt.unwrap_or_else(|| {
            let scene: String = self.game.situation(PLAYER).chars().take(600).collect();
            format!("Atmospheric digital painting of a scene from a text adventure. {scene}")
        });
        match self.runtime.block_on(images.generate(&prompt)) {
            Ok(file) => {
                self.pictures.push_back(file);
                (EntryKind::Image, prompt)
            }
            Err(e) => (EntryKind::System, format!("Could not draw it: {e}")),
        }
    }

    /// `/images [provider | off]`: shows or changes the image provider, in the config
    /// and for this game.
    fn set_images(&mut self, choice: Option<String>) -> String {
        let Some(path) = self.config.clone().or_else(Config::default_path) else {
            return "No config location (HOME is not set).".to_owned();
        };
        let Some(choice) = choice else {
            return match self.narrator.as_deref().and_then(Narrator::images) {
                Some(images) => format!(
                    "Images: {}, {}. `/images off` turns them off; `/images inline` and \
                     `/images box` say where they go. Esc closes a picture, F3 brings it back.",
                    images.label(),
                    if self.inline_images {
                        "in the story"
                    } else {
                        "in a box above it"
                    }
                ),
                None => IMAGES_OFF.to_owned(),
            };
        };
        let saved = Config::load(&path).ok().and_then(|config| config.image);
        if choice == "inline" || choice == "box" {
            let Some(mut spec) = saved else {
                return IMAGES_OFF.to_owned();
            };
            self.inline_images = choice == "inline";
            spec.show = Some(choice);
            return match Config::write_image(&path, Some(&spec)) {
                Ok(()) if self.inline_images => "Images now appear in the story.".to_owned(),
                Ok(()) => "Images now appear in a box above the story.".to_owned(),
                Err(e) => format!("Could not save it: {e}"),
            };
        }
        if choice == "off" {
            if let Some(narrator) = self.narrator.as_deref_mut() {
                narrator.set_images(None);
            }
            return match Config::write_image(&path, None) {
                Ok(()) => "Images are off.".to_owned(),
                Err(e) => format!("Could not save it: {e}"),
            };
        }
        let mut spec = talecraft_ai::images::ImageSpec::new(&choice);
        spec.show = saved.and_then(|spec| spec.show);
        let Some(cache) = data_dir().map(|d| d.join("images")) else {
            return "No data folder (HOME is not set).".to_owned();
        };
        let images = match talecraft_ai::images::Images::new(&spec, &cache) {
            Ok(images) => images,
            Err(e) => return format!("Could not turn images on: {e}"),
        };
        if let Err(e) = Config::write_image(&path, Some(&spec)) {
            return format!("Could not save it: {e}");
        }
        let label = images.label();
        let Some(narrator) = self.narrator.as_deref_mut() else {
            return format!(
                "Images ({label}) are saved in the config; they need a narrator to draw."
            );
        };
        narrator.set_images(Some(images));
        if label == "pollinations" {
            "Images on: pollinations.ai, free and keyless. The descriptions of scenes are sent \
             to their server to be drawn. /illustrate draws the scene now; the narrator also \
             draws new places. `/images off` turns it off."
                .to_owned()
        } else {
            format!(
                "Images on: {label}. /illustrate draws the scene now; `/images off` turns it off."
            )
        }
    }

    /// The folders `!open` and `!paths` know, by name.
    fn folders(&self) -> Vec<(&'static str, Option<PathBuf>)> {
        let config = self.config.clone().or_else(Config::default_path);
        vec![
            ("scenario", self.saves.map(|s| s.path.clone())),
            ("saves", self.saves.map(|s| s.dir.clone())),
            (
                "config",
                config.and_then(|p| p.parent().map(Path::to_path_buf)),
            ),
            ("data", data_dir()),
        ]
    }

    /// `!edit [file]`: lists the scenario's files, or opens one in your editor
    /// (creating it if new).
    fn edit(&self, file: &str) -> String {
        let Some(dir) = self.saves.map(|s| s.path.clone()) else {
            return "This game has no scenario folder.".to_owned();
        };
        if file.is_empty() {
            let mut files = Vec::new();
            collect_files(&dir, &dir, &mut files);
            files.sort();
            return format!(
                "{} files in {}:\n  {}\n`!edit <file>` opens one (a new name creates it); then `!reload`.",
                files.len(),
                dir.display(),
                files.join("\n  ")
            );
        }
        let relative = Path::new(file);
        if relative.is_absolute()
            || relative
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return "Give a path inside the scenario, e.g. `!edit story.md`.".to_owned();
        }
        let path = dir.join(relative);
        if !path.exists() {
            let stem = relative
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let starter = if file.ends_with(".lua") {
                String::new()
            } else {
                format!("# {stem}\n")
            };
            if let Err(e) = path
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&path, starter))
            {
                return format!("Could not create {}: {e}", path.display());
            }
        }
        match open_folder(&path) {
            Ok(program) => format!(
                "Opening {} (with {program}). Save it, then type !reload to use it in this game.",
                path.display()
            ),
            Err(e) => format!("Could not open {}: {e}", path.display()),
        }
    }

    /// `!tool`: every tool the narrator has, with its arguments.
    fn list_tools(&self) -> String {
        let mut lines = vec!["The narrator's tools, to run yourself:".to_owned()];
        for tool in by_hand::tools(self.game, self.narrator.as_deref()) {
            let about = tool.description.split(". ").next().unwrap_or_default();
            lines.push(format!("  !{}", by_hand::usage(&tool)));
            let short: String = about.trim_end_matches('.').chars().take(90).collect();
            let more = if about.chars().count() > 91 {
                "…"
            } else {
                ""
            };
            lines.push(format!("      {short}{more}"));
        }
        lines.push(
            "Arguments: name=value pairs (quote values with spaces), a JSON object, or just the \
             value when a tool needs one."
                .to_owned(),
        );
        lines.join("\n")
    }

    /// `!tool <name> [args]`: runs one of them.
    fn run_tool(&mut self, name: &str, args: &str) -> String {
        let narrator = self.narrator.as_deref_mut();
        let run = by_hand::run(self.game, narrator, PLAYER, name, args);
        match self.runtime.block_on(run) {
            Ok(text) => format!("⚙ {name} → {text}"),
            Err(e) => format!("⚙ {name} ✗ {e}"),
        }
    }

    /// `!keep`: writes the mechanics added in this game into the scenario's scripts.
    fn keep(&mut self) -> String {
        let Some(dir) = self.saves.map(|s| s.path.clone()) else {
            return "This game has no scenario folder.".to_owned();
        };
        let files = self.game.live_files();
        if files.is_empty() {
            return "This game has no mechanics of its own to keep.".to_owned();
        }
        let mut kept = Vec::new();
        for (path, source) in files {
            let file = dir.join(&path);
            let done = if source.is_empty() {
                kept.push(format!("{path} (removed: it was turned off)"));
                match fs::remove_file(&file) {
                    Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                }
            } else {
                kept.push(path);
                file.parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| fs::write(&file, source))
            };
            if let Err(e) = done {
                return format!(
                    "Could not write {}: {e}. Nothing is lost: the mechanics stay in this game.",
                    file.display()
                );
            }
        }
        self.game.adopt_live(PLAYER);
        self.autosave();
        format!(
            "Kept in {}:\n  {}\nNew games of this scenario have them too.",
            dir.display(),
            kept.join("\n  ")
        )
    }

    /// `!reload`: reads the scenario again and brings the changes into this game.
    fn reload(&mut self) -> String {
        let Some(dir) = self.saves.map(|s| s.path.clone()) else {
            return "This game has no scenario folder.".to_owned();
        };
        let scenario = match Scenario::discover(&dir) {
            Ok(scenario) if scenario.errors.is_empty() => scenario,
            Ok(scenario) => {
                return format!(
                    "Not reloaded, fix these first:\n  {}",
                    scenario.errors.join("\n  ")
                );
            }
            Err(e) => return format!("Not reloaded: {e}"),
        };
        let seed = match State::seed(&scenario.docs) {
            Ok(seed) => seed,
            Err(errors) => {
                let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
                return format!("Not reloaded, fix these first:\n  {}", errors.join("\n  "));
            }
        };
        self.game.set_script_files(script_files(&scenario));
        let script_errors = self.game.script_errors().to_vec();
        self.game
            .set_puzzles(talecraft_core::hints::parse(&scenario.docs));
        let world = seed.get("/world").cloned().unwrap_or_default();
        let summary = self.game.reload_world(PLAYER, &world);
        if let Some(narrator) = self.narrator.as_deref_mut() {
            narrator.reload(&scenario.title(), &scenario.docs);
        }
        let mut text = format!(
            "Reloaded {}: {} docs, {summary}.",
            scenario.title(),
            scenario.docs.len()
        );
        if !script_errors.is_empty() {
            text.push_str(&format!(
                "\nSome scripts are off: {}",
                script_errors.join("; ")
            ));
        }
        text
    }

    /// `!` commands the frontend answers (the core answers `!state` and `!history`).
    fn dev_command(&mut self, name: &str, args: &str) -> String {
        match name {
            "" | "help" => talecraft_core::game::DEV_COMMANDS
                .iter()
                .map(|(_, usage, help)| format!("{usage:<38} {help}"))
                .collect::<Vec<_>>()
                .join("\n"),
            "usage" => {
                if self.dev.usage.is_empty() {
                    return "No narrator turns yet this session.".to_owned();
                }
                let mut lines = vec!["Tokens this session (reported by the provider):".to_owned()];
                let (mut turns, mut input, mut output) = (0, 0, 0);
                for (label, (t, i, o)) in &self.dev.usage {
                    lines.push(format!("  {label}: {t} turns, {i} in, {o} out"));
                    turns += t;
                    input += i;
                    output += o;
                }
                if self.dev.usage.len() > 1 {
                    lines.push(format!("  total: {turns} turns, {input} in, {output} out"));
                }
                lines.join("\n")
            }
            "logs" | "log" => {
                let n = args.trim().parse().unwrap_or(10).max(1);
                if self.dev.turns.is_empty() {
                    return "No narrator turns yet this session.".to_owned();
                }
                let skip = self.dev.turns.len().saturating_sub(n);
                self.dev
                    .turns
                    .iter()
                    .skip(skip)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            "paths" => self
                .folders()
                .into_iter()
                .map(|(name, path)| {
                    format!(
                        "{name:<9} {}",
                        path.map_or("(none)".to_owned(), |p| p.display().to_string())
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            "open" => {
                let which = if args.trim().is_empty() {
                    "scenario"
                } else {
                    args.trim()
                };
                let Some((_, path)) = self.folders().into_iter().find(|(n, _)| *n == which) else {
                    return format!("No folder `{which}`: try scenario, saves, config or data.");
                };
                let Some(path) = path else {
                    return format!("This game has no {which} folder.");
                };
                if let Err(e) = fs::create_dir_all(&path) {
                    return format!("{}: {e}", path.display());
                }
                match open_folder(&path) {
                    Ok(program) => format!("Opening {} (with {program}).", path.display()),
                    Err(e) => format!("Could not open {}: {e}", path.display()),
                }
            }
            "edit" => self.edit(args.trim()),
            "reload" => self.reload(),
            "keep" => self.keep(),
            "tool" | "tools" => {
                let args = args.trim();
                match args.split_once(char::is_whitespace) {
                    Some((name, args)) => self.run_tool(name, args),
                    None if !args.is_empty() => self.run_tool(args, ""),
                    None => self.list_tools(),
                }
            }
            // `!raise_alarm` is short for `!tool raise_alarm`.
            other
                if by_hand::tools(self.game, self.narrator.as_deref())
                    .iter()
                    .any(|t| t.name == other) =>
            {
                self.run_tool(other, args)
            }
            other => format!("Unknown developer command `!{other}`. Type !help for the list."),
        }
    }

    /// `/model`: lists the profiles (`*` marks the one in use), or switches to a
    /// profile, or to `<provider> <model>` without one.
    fn switch_model(&mut self, choice: Option<String>) -> String {
        let config = self
            .config
            .clone()
            .or_else(Config::default_path)
            .map(|path| Config::load(&path))
            .transpose()
            .map(|c| c.unwrap_or_default().with_key_fallback(has_key));
        let config = match config {
            Ok(config) => config,
            Err(e) => return format!("Could not read the config: {e}"),
        };
        let current = match &self.switched_to {
            Some(name) => name.clone(),
            None => self
                .start_profile
                .clone()
                .or_else(|| config.profile(None).ok().map(|p| p.name)),
        };
        let Some(choice) = choice else {
            let mut lines = vec!["Narrator profiles (`/model <name>` to switch):".to_owned()];
            for (name, spec) in &config.text {
                let label = Provider::from_config(&config, Some(name), talecraft_ai::keys::lookup)
                    .map(|p| p.label())
                    .unwrap_or_else(|_| format!("{} · {}", spec.provider.as_str(), spec.model));
                let mark = if current.as_deref() == Some(name.as_str()) {
                    "*"
                } else {
                    " "
                };
                lines.push(format!("{mark} {name:<14} {label}"));
            }
            if config.text.is_empty() {
                lines.push("  (none: run `talecraft setup`)".to_owned());
            }
            lines.push(
                "Or `/model <provider> <model>`, e.g. `/model claude_code sonnet`.".to_owned(),
            );
            return lines.join("\n");
        };
        let Some(narrator) = self.narrator.as_deref_mut() else {
            return "No narrator in this game yet: set one up from the menu's Settings (or \
                    `talecraft setup`), then start the game again."
                .to_owned();
        };
        let mut words = choice.split_whitespace();
        let first = words.next().unwrap_or_default();
        let (provider, what, name) = if config.text.contains_key(first) {
            (
                Provider::from_config(&config, Some(first), talecraft_ai::keys::lookup),
                format!("profile `{first}`"),
                Some(first.to_owned()),
            )
        } else if let (Some(kind), Some(model)) = (Kind::parse(first), words.next()) {
            let spec = ProfileSpec::new(kind, model);
            let profile = talecraft_ai::config::Profile {
                name: first.to_owned(),
                spec,
            };
            (
                Provider::from_profile(&profile, talecraft_ai::keys::lookup),
                format!("{} · {model}", kind.label()),
                None,
            )
        } else {
            return format!(
                "There's no profile or provider `{first}`. Type /model to list the profiles."
            );
        };
        match provider {
            Ok(provider) => {
                let label = provider.label();
                narrator.set_provider(provider);
                self.switched_to = Some(name);
                format!("Now narrating with {what} ({label}). The story so far is kept.")
            }
            Err(e) => format!("Could not switch: {e}"),
        }
    }

    /// Handles one typed line. `None` means quit; otherwise the entries to show.
    /// Turns that change the game are autosaved.
    fn handle(
        &mut self,
        line: &str,
        follow: Option<Follow<'_>>,
    ) -> Option<Vec<(EntryKind, String)>> {
        let picked = chosen(&self.choices, line).map(str::to_owned);
        let line = picked.as_deref().unwrap_or(line);
        // Where the story stands: a new turn, an undo and a load all move it.
        let place = |game: &Game| (game.log().len(), game.log().head().map(|t| t.id));
        let before = place(self.game);
        self.choices_set = false;
        self.loaded = false;
        let entries = self.reply(line, follow)?;
        if place(self.game) != before && !self.choices_set {
            self.choices.clear(); // they were for a moment that has passed
        }
        // Loading writes nothing: the autosave only follows once you play on.
        if place(self.game) != before && !self.loaded {
            self.autosave();
        }
        Some(entries)
    }

    fn capture(&self) -> Option<(SaveFile, &SaveTarget)> {
        let target = self.saves?;
        let recap = self.game.log().head().map(|t| t.output.clone());
        let mut save = SaveFile::capture(
            self.game,
            &target.scenario,
            &target.path,
            &target.title,
            PLAYER,
            recap.as_deref().unwrap_or_default(),
        );
        save.choices = self.choices.clone();
        Some((save, target))
    }

    fn autosave(&mut self) {
        if std::mem::take(&mut self.keep_last)
            && let Some(target) = self.saves
        {
            // There may be none: nothing to keep then.
            let file = |name: &str| target.dir.join(format!("{name}.json"));
            let _ = fs::rename(file(AUTOSAVE), file(PREVIOUS));
        }
        if let Some((save, target)) = self.capture() {
            // A failed autosave must not interrupt the game; /save reports errors.
            let _ = save::write(&target.dir, AUTOSAVE, &save);
        }
    }

    fn save(&self, name: Option<String>) -> String {
        let name = name.unwrap_or_else(|| "quicksave".to_owned());
        match self.capture() {
            None => "Saving is not available (no data folder: HOME is not set).".to_owned(),
            Some((save, target)) => match save::write(&target.dir, &name, &save) {
                Ok(_) => format!("Saved: {name}. Load it later with /load {name}."),
                Err(e) => format!("Could not save: {e}"),
            },
        }
    }

    fn load(&mut self, name: Option<String>) -> Vec<(EntryKind, String)> {
        match self.load_named(name) {
            Ok(entries) => entries,
            Err(message) => vec![(EntryKind::System, message)],
        }
    }

    /// The loaded story, or what to say instead (the list of saves, or a problem).
    fn load_named(&mut self, name: Option<String>) -> Result<Vec<(EntryKind, String)>, String> {
        let Some(target) = self.saves else {
            return Err("Loading is not available (no data folder: HOME is not set).".to_owned());
        };
        let Some(name) = name else {
            let saves = save::list(&target.dir);
            if saves.is_empty() {
                return Err("No saves for this scenario yet. /save <name> makes one.".to_owned());
            }
            let mut lines = vec!["Saves (newest first):".to_owned()];
            for info in saves {
                lines.push(format!(
                    "  {:<20} turn {:<4} {}",
                    info.name,
                    info.turns,
                    ago(info.saved_at)
                ));
            }
            lines.push("Load one with /load <name>.".to_owned());
            return Err(lines.join("\n"));
        };
        let path = target.dir.join(format!("{name}.json"));
        let loaded = match save::read(&path) {
            Ok(loaded) => loaded,
            Err(_) if !path.exists() => {
                return Err(format!("There is no save called {name}. /load lists them."));
            }
            Err(e) => return Err(format!("Could not load: {e}")),
        };
        loaded.restore_into(self.game);
        if let Err(e) = self.game.join(PLAYER) {
            return Err(format!("Could not load: {e}"));
        }
        if let Some(narrator) = self.narrator.as_deref_mut() {
            narrator.restore_history(self.game, PLAYER);
        }
        let mut entries = story_so_far(self.game, self.recap_turns);
        entries.push((
            EntryKind::System,
            format!("(Loaded: {name}, turn {}.)", loaded.turns),
        ));
        self.choices = loaded.choices;
        self.choices_set = true;
        if !self.choices.is_empty() {
            entries.push((EntryKind::System, choice_list(&self.choices)));
        }
        self.loaded = true;
        self.keep_last = name != AUTOSAVE;
        Ok(entries)
    }

    fn reply(
        &mut self,
        line: &str,
        follow: Option<Follow<'_>>,
    ) -> Option<Vec<(EntryKind, String)>> {
        Some(match self.game.submit(PLAYER, line) {
            Reply::Save(name) => vec![(EntryKind::System, self.save(name))],
            Reply::Load(name) => self.load(name),
            Reply::Model(choice) => vec![(EntryKind::System, self.switch_model(choice))],
            Reply::Illustrate(prompt) => vec![self.illustrate(prompt)],
            Reply::Images(choice) => vec![(EntryKind::System, self.set_images(choice))],
            Reply::Dev { name, args } => vec![(EntryKind::System, self.dev_command(&name, &args))],
            Reply::Context => vec![(
                EntryKind::System,
                match self.narrator.as_deref() {
                    Some(narrator) => narrator.preview(self.game, PLAYER),
                    None => "No narrator configured, so nothing is sent to a model.".to_owned(),
                },
            )],
            Reply::Empty => Vec::new(),
            Reply::Quit => return None,
            Reply::Text(text) | Reply::Ask(text) => vec![(EntryKind::System, text)],
            Reply::Chat(text) => vec![(EntryKind::System, format!("(table chat) {text}"))],
            Reply::NeedsAgent(input) => self.narrate(&Play::Turn(input), follow),
            Reply::Retry { note } => self.narrate(&Play::Again(note), follow),
            Reply::Version { text, number, of } => {
                if let Some(narrator) = self.narrator.as_deref_mut() {
                    narrator.restore_history(self.game, PLAYER);
                }
                let label = format!("(Version {number} of {of}. /alt shows the next.)");
                vec![(EntryKind::System, label), (EntryKind::Narration, text)]
            }
        })
    }

    /// Has the narrator play a turn, and returns what to show.
    fn narrate(&mut self, play: &Play, follow: Option<Follow<'_>>) -> Vec<(EntryKind, String)> {
        let Some(narrator) = self.narrator.as_deref_mut() else {
            return vec![(
                EntryKind::System,
                "(No narrator configured: only /commands work. /help lists them.)".to_owned(),
            )];
        };
        let turn = match logged_turn(
            narrator,
            self.game,
            self.runtime,
            &mut self.dev,
            play,
            follow,
        ) {
            Ok(turn) => turn,
            Err(RetryError::Provider(ProviderError::Stopped)) => {
                let text = match play {
                    Play::Turn(_) => "(Stopped: nothing happened.)",
                    Play::Again(_) => "(Stopped: the turn is as it was.)",
                };
                return vec![(EntryKind::System, text.to_owned())];
            }
            Err(e) => return vec![(EntryKind::System, format!("(narrator error: {e})"))],
        };
        let mut entries = Vec::new();
        if self.show_tools {
            entries.extend(turn.tool_lines.into_iter().map(|l| (EntryKind::Tool, l)));
        }
        for (file, alt) in turn.images {
            entries.push((EntryKind::Image, alt));
            self.pictures.push_back(file);
        }
        for line in turn.checks {
            entries.push((EntryKind::System, line));
        }
        for (name, text) in turn.voices {
            let mut chars = name.chars();
            let name: String = chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default();
            entries.push((EntryKind::Narration, format!("{name}: {text}")));
        }
        entries.push((EntryKind::Narration, turn.narration));
        for event in turn.events {
            entries.push((EntryKind::System, event));
        }
        if !turn.choices.is_empty() {
            entries.push((EntryKind::System, choice_list(&turn.choices)));
        }
        if turn.kind != talecraft_ai::agent::TurnKind::Answer {
            self.choices = turn.choices;
            self.choices_set = true;
        }
        entries
    }
}

/// The scenario's files, relative to `root`, skipping hidden ones.
fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(children) = fs::read_dir(dir) else {
        return;
    };
    for child in children.flatten() {
        let path = child.path();
        if child.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, out);
        } else if let Ok(relative) = path.strip_prefix(root) {
            out.push(relative.display().to_string());
        }
    }
}

/// Follows a turn while it is played: gets the narration so far, many times a second, and
/// returns whether to stop.
type Follow<'a> = &'a mut dyn FnMut(&str) -> bool;

/// What the narrator is asked to play.
enum Play {
    /// A new turn.
    Turn(talecraft_core::input::Input),
    /// The last one again, with what should be different.
    Again(String),
}

/// One narrator turn, recorded for `!usage` and `!logs` (time, tokens, tools, errors).
fn logged_turn(
    narrator: &mut Narrator,
    game: &mut Game,
    runtime: &tokio::runtime::Runtime,
    dev: &mut DevLog,
    play: &Play,
    follow: Option<Follow<'_>>,
) -> Result<talecraft_ai::agent::TurnResult, RetryError> {
    let started = std::time::Instant::now();
    let label = narrator.label();
    let live = follow.is_some().then(|| narrator.live());
    let turn = async {
        match play {
            Play::Turn(input) => {
                let turn = narrator.turn(game, PLAYER, input).await;
                turn.map_err(RetryError::Provider)
            }
            Play::Again(note) => narrator.retry(game, note).await,
        }
    };
    let result = runtime.block_on(async {
        let (Some(follow), Some(live)) = (follow, live) else {
            return turn.await;
        };
        let mut turn = std::pin::pin!(turn);
        loop {
            tokio::select! {
                biased;
                result = &mut turn => return result,
                () = tokio::time::sleep(std::time::Duration::from_millis(50)) => {
                    if follow(&live.text()) {
                        live.stop();
                    }
                }
            }
        }
    });
    let seconds = started.elapsed().as_secs_f32();
    match &result {
        Ok(turn) => {
            let entry = dev.usage.entry(label.clone()).or_default();
            entry.0 += 1;
            entry.1 += turn.usage.input;
            entry.2 += turn.usage.output;
            let mut line = format!(
                "{label} · {seconds:.1} s · {} in / {} out tokens · {:?}",
                turn.usage.input, turn.usage.output, turn.kind
            );
            for tool in &turn.tool_lines {
                line.push_str(&format!("\n    {tool}"));
            }
            dev.record(line);
        }
        Err(e) => dev.record(format!("{label} · {seconds:.1} s · error: {e}")),
    }
    result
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
             GenericName=Text adventure\n\
             Comment=AI-narrated text adventures where the story is free and the rules are real\n\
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

/// Opens a folder in the system's file manager (`TALECRAFT_OPEN` overrides the
/// program). Returns the program used.
fn open_folder(path: &Path) -> io::Result<String> {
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

/// What `/illustrate` and `/images` say while images are off.
const IMAGES_OFF: &str = "Images are off. `/images pollinations` turns on free images from \
pollinations.ai (scene descriptions are sent there to be drawn), or `/images automatic1111` \
uses a local AUTOMATIC1111/Forge server.";

/// The transcript line for an image: its alt text and where the file is.
fn image_line(file: &Path, alt: &str) -> String {
    format!("🖼 {alt}\n   {}", file.display())
}

/// The choice a typed number picks (`2` is the second), if it is one.
fn chosen<'a>(choices: &'a [String], line: &str) -> Option<&'a str> {
    let n: usize = line.trim().parse().ok()?;
    choices.get(n.checked_sub(1)?).map(String::as_str)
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
