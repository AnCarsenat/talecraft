//! A session on a thread of its own, for frontends with a window to keep alive: they
//! [`Worker::ask`] and [`Worker::poll`], and never wait. Both are plain data that turns
//! into JSON, so a frontend in another language needs nothing else.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::detect::{detect, local_candidates};
use talecraft_ai::keys::{KeyStore as _, store};
use talecraft_ai::models::list_models;
use talecraft_core::game::EntryKind;
use talecraft_core::library::{Library, Source, data_dir, short_name};
use talecraft_core::save::{self, saves_root};
use tokio::runtime::Runtime;

use crate::{
    OPEN_TAG, PlayOptions, Prepared, Session, ago, attach_images, attach_mcp, choice_list, chosen,
    has_key, latest_playable, on_path, open_game, open_library, prepare, prepare_from_save,
    profile_label, runtime, scenario_exists,
};

/// How often to look whether Claude Code, in its window, is done.
const LISTEN: Duration = Duration::from_millis(700);

/// What a frontend can ask for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Ask {
    /// The main menu's contents ([`Event::Menu`]).
    Menu,
    /// Start a new game of a scenario in the library.
    New {
        /// Its name, as [`Event::Menu`] gave it.
        name: String,
    },
    /// Start a new scenario: the player says what it should be, in the game screen.
    NewScenario {
        /// What they said already. Empty: nothing yet.
        #[serde(default)]
        line: String,
    },
    /// Go on with the last game.
    Continue,
    /// Load a save.
    Load {
        /// Its file, as [`Event::Menu`] gave it.
        file: PathBuf,
    },
    /// A typed line, in a game.
    Say {
        /// The line.
        line: String,
    },
    /// A key pressed on a script's screen, in a game ([`Event::Played`]).
    Key {
        /// One of the screen's keys.
        key: String,
    },
    /// A moment passed on a script's screen that runs by itself ([`Event::Played`]).
    Tick,
    /// Suggestions for a line being typed, in a game.
    Complete {
        /// The text so far.
        text: String,
    },
    /// Leave the game. It is saved already.
    Leave,
    /// Who could narrate ([`Event::Narrators`]).
    Narrators,
    /// A provider's models ([`Event::Models`]).
    Models {
        /// The provider, e.g. `ollama`.
        provider: String,
        /// Its address, when it isn't the usual one.
        #[serde(default)]
        base_url: String,
        /// A new API key. It is checked with the provider, then kept in the key store;
        /// no event ever holds it.
        #[serde(default)]
        key: String,
    },
    /// Choose the narrator for the next games.
    SetNarrator {
        /// The provider.
        provider: String,
        /// Its model.
        model: String,
        /// Its address, when it isn't the usual one.
        #[serde(default)]
        base_url: String,
    },
}

/// What a frontend is told.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The main menu.
    Menu {
        /// The narrator, or why there is none.
        narrator: String,
        /// Whether no narrator was ever set up.
        needs_setup: bool,
        /// The last game, if it can go on.
        last: Option<Item>,
        /// The scenarios, the player's own first.
        scenarios: Vec<Item>,
        /// The saves, newest first.
        saves: Vec<Item>,
    },
    /// A game started: draw its screen anew.
    Opened {
        /// The scenario's title.
        title: String,
        /// What to show.
        screen: Screen,
    },
    /// Something is going on that takes a while.
    Busy {
        /// What, for people.
        what: String,
        /// Whether [`Worker::stop`] ends it.
        can_stop: bool,
    },
    /// The narration so far, while it is written. Replaces the last one.
    Live {
        /// The text.
        text: String,
    },
    /// The answer to a line.
    Said {
        /// What to show.
        screen: Screen,
    },
    /// What a key or a tick did.
    Played {
        /// What to show.
        screen: Screen,
    },
    /// Suggestions.
    Completions {
        /// The text they are for.
        text: String,
        /// Whole lines to put in its place, best first.
        items: Vec<Suggestion>,
    },
    /// The game was left. A new [`Event::Menu`] follows.
    Left,
    /// Who could narrate.
    Narrators {
        /// The providers.
        items: Vec<NarratorOption>,
    },
    /// A provider's models.
    Models {
        /// The provider.
        provider: String,
        /// Its address.
        base_url: String,
        /// Model ids, each with a note (`free`, or how much it can keep in mind).
        items: Vec<(String, String)>,
    },
    /// The narrator was chosen.
    NarratorSet {
        /// Its label.
        narrator: String,
    },
    /// Something didn't work.
    Error {
        /// Why, for people.
        text: String,
    },
}

/// A scenario or a save, in a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// What to ask for: a scenario's name, or a save's file.
    pub id: String,
    /// Its title.
    pub title: String,
    /// A line or two about it.
    pub summary: String,
    /// Small facts: tags, length, when it was saved.
    pub facts: Vec<String>,
    /// Why it can't be played. Empty: it can.
    pub problem: String,
}

/// The part of the game screen that changed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    /// Whether the transcript starts over with these entries.
    pub fresh: bool,
    /// Entries to add.
    pub entries: Vec<Line>,
    /// The side panels: title and lines.
    pub panels: Vec<(String, Vec<String>)>,
    /// The narrator's choices. Say the number, or anything else.
    pub choices: Vec<String>,
    /// What can be done here and now, one per command.
    pub actions: Vec<Action>,
    /// The narrator's label. Empty: there is none.
    pub narrator: String,
    /// The screen a script shows, if any.
    pub canvas: Option<CanvasView>,
    /// What the game is called now: an open one gets its name while playing.
    pub title: String,
}

/// A script's screen ([`talecraft_core::canvas`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanvasView {
    /// Its lines, each as pieces of text and their colour (empty: the usual one).
    pub lines: Vec<Vec<(String, String)>>,
    /// The keys it takes, with what each does.
    pub keys: Vec<(String, String)>,
    /// Seconds between the ticks it wants, or 0.
    pub every: f64,
}

/// A command and what it can take right now. Say `/command name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    /// The command's name.
    pub command: String,
    /// One line of help.
    pub help: String,
    /// Whether it goes somewhere.
    pub moves: bool,
    /// What it can take: names, each with a detail (where a way leads).
    pub what: Vec<(String, String)>,
}

/// A transcript entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// `player`, `narration`, `system`, `tool` or `image`.
    pub kind: String,
    /// Its text; for an image, what it shows.
    pub text: String,
    /// An image's file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<PathBuf>,
}

/// A suggestion for the input line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// The whole line after taking it.
    pub text: String,
    /// What to show.
    pub label: String,
    /// What it does.
    pub detail: String,
}

/// A provider that could narrate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NarratorOption {
    /// The provider, for [`Ask::Models`].
    pub provider: String,
    /// Its address.
    pub base_url: String,
    /// Its name.
    pub title: String,
    /// What it means for the player: cost and privacy.
    pub summary: String,
    /// Whether a key is needed and missing.
    pub needs_key: bool,
    /// Where to get one.
    pub key_url: String,
}

/// A session running on its own thread. Dropping it ends the thread; the game is saved
/// after every turn.
#[derive(Debug)]
pub struct Worker {
    asks: Sender<Ask>,
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    /// Says when the thread has ended.
    ended: Receiver<()>,
}

/// How long a closing window waits for the game to be saved and its thread to end.
const CLOSING: Duration = Duration::from_secs(3);

impl Worker {
    /// Starts the thread. It reports the menu first.
    pub fn start(options: PlayOptions) -> Result<Worker, String> {
        let (asks, inbox) = channel();
        let (outbox, events) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (end, ended) = channel();
        std::thread::Builder::new()
            .name("talecraft".to_owned())
            .spawn(move || {
                let desk = Desk {
                    inbox,
                    outbox,
                    stop: stopped,
                    options,
                };
                if let Err(text) = desk.run() {
                    desk.tell(Event::Error { text });
                }
                // The worker may be gone already: then nobody waits.
                let _ = end.send(());
            })
            .map_err(|e| format!("could not start the game's thread: {e}"))?;
        Ok(Worker {
            asks,
            events,
            stop,
            ended,
        })
    }

    /// Asks for something. The answer comes as events.
    pub fn ask(&self, ask: Ask) {
        // It can only fail if the thread is gone, and then an error was the last event.
        let _ = self.asks.send(ask);
    }

    /// The next event, if there is one. Never waits.
    pub fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Stops the narrator. The turn never happened.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Worker {
    /// Ends the game (it is saved on the way) and waits a moment for the thread: a program
    /// that exits while it runs can crash. A thread that takes longer is left to end on its
    /// own.
    fn drop(&mut self) {
        self.stop();
        // Without anyone to ask, the thread's loops end.
        drop(std::mem::replace(&mut self.asks, channel().0));
        let _ = self.ended.recv_timeout(CLOSING);
    }
}

/// The thread's side.
struct Desk {
    inbox: Receiver<Ask>,
    outbox: Sender<Event>,
    stop: Arc<AtomicBool>,
    options: PlayOptions,
}

impl Desk {
    fn tell(&self, event: Event) {
        // The frontend is gone: the loops end at the next ask.
        let _ = self.outbox.send(event);
    }

    fn busy(&self, what: &str, can_stop: bool) {
        self.tell(Event::Busy {
            what: what.to_owned(),
            can_stop,
        });
    }

    fn run(&self) -> Result<(), String> {
        let runtime = runtime()?;
        let mut library = open_library()?;
        self.menu(&library);
        while let Ok(ask) = self.inbox.recv() {
            let mut first = None;
            let game = match ask {
                Ask::Menu => {
                    // Scenarios may have been added meanwhile.
                    library = open_library()?;
                    self.menu(&library);
                    continue;
                }
                Ask::New { name } => {
                    self.busy("Opening…", false);
                    let entry = library.playable(&name).map_err(|e| vec![e]);
                    entry.and_then(|entry| prepare(&entry.path, &self.options))
                }
                Ask::NewScenario { line } => {
                    let game = open_game(&line, &self.options);
                    first = Some(line).filter(|line| !line.trim().is_empty());
                    game
                }
                Ask::Continue => {
                    let saves = data_dir().map(|data| save::list(&saves_root(&data)));
                    let saves = saves.unwrap_or_default();
                    match latest_playable(&saves, &library) {
                        Some(last) => prepare_from_save(&mut library, &last.path, &self.options),
                        None => Err(vec!["There is no game to go on with.".to_owned()]),
                    }
                }
                Ask::Load { file } => prepare_from_save(&mut library, &file, &self.options),
                Ask::Narrators => {
                    self.narrators(&runtime);
                    continue;
                }
                Ask::Models {
                    provider,
                    base_url,
                    key,
                } => {
                    self.busy("Asking for its models…", false);
                    self.answer(models(&runtime, &provider, &base_url, &key));
                    continue;
                }
                Ask::SetNarrator {
                    provider,
                    model,
                    base_url,
                } => {
                    self.answer(self.set_narrator(&provider, &model, &base_url));
                    continue;
                }
                // These belong to a game that was just left.
                Ask::Say { .. }
                | Ask::Key { .. }
                | Ask::Tick
                | Ask::Complete { .. }
                | Ask::Leave => continue,
            };
            match game {
                Ok(prepared) => {
                    self.play(prepared, first, &runtime);
                    self.tell(Event::Left);
                    library = open_library()?;
                    self.menu(&library);
                }
                Err(errors) => self.tell(Event::Error {
                    text: errors.join("\n"),
                }),
            }
        }
        Ok(())
    }

    fn answer(&self, result: Result<Event, String>) {
        self.tell(result.unwrap_or_else(|text| Event::Error { text }));
    }

    fn menu(&self, library: &Library) {
        let saves = data_dir().map(|data| save::list(&saves_root(&data)));
        let saves = saves.unwrap_or_default();
        let saved = |info: &save::SaveInfo| Item {
            id: info.path.to_string_lossy().into_owned(),
            title: info.title.clone(),
            summary: info.recap.clone(),
            facts: vec![
                info.name.clone(),
                format!("turn {}", info.turns),
                ago(info.saved_at),
            ],
            problem: if scenario_exists(info, library) {
                String::new()
            } else {
                format!("its scenario `{}` is gone", info.scenario)
            },
        };
        let narrator = profile_label(&self.options);
        self.tell(Event::Menu {
            needs_setup: narrator == crate::NO_NARRATOR,
            narrator,
            last: latest_playable(&saves, library).map(saved),
            scenarios: library
                .entries()
                .into_iter()
                // Still being made: found under the saves.
                .filter(|entry| !entry.tags.iter().any(|tag| tag == OPEN_TAG))
                .map(|entry| {
                    let mut facts = entry.tags;
                    facts.extend(entry.length);
                    if entry.source == Source::Example {
                        facts.push("example".to_owned());
                    }
                    Item {
                        title: readable(&entry.title, &entry.name),
                        id: short_name(&entry.name).to_owned(),
                        summary: entry.summary.unwrap_or_default(),
                        facts,
                        problem: entry.problem.unwrap_or_default(),
                    }
                })
                .collect(),
            saves: saves.iter().map(saved).collect(),
        });
    }

    /// Plays until the player leaves, or the frontend is gone.
    /// Starts with `first`, if the player typed it already.
    fn play(&self, mut prepared: Prepared, first: Option<String>, runtime: &Runtime) {
        if prepared.narrator.is_none() && profile_label(&self.options) == crate::NO_NARRATOR {
            // There is a screen for it here, and no command line.
            prepared.narrator_note = "No narrator yet: choose one in the menu".to_owned();
        }
        let notes = [
            attach_mcp(&mut prepared, runtime, &self.options),
            attach_images(&mut prepared, &self.options),
        ];
        let choices = prepared.choices.clone();
        let opening = prepared.opening(notes.into_iter().flatten());
        let mut session = prepared.session(runtime, &self.options, usize::MAX);
        session.draw_later(true);
        let mut screen = show(&mut session, opening, &choices);
        screen.fresh = true;
        if let Some(line) = &first {
            screen.entries.push(Line {
                kind: "player".to_owned(),
                text: line.clone(),
                picture: None,
            });
        }
        self.tell(Event::Opened {
            title: session.title(),
            screen,
        });
        let mut first = first.map(|line| Ask::Say { line });
        while let Some(ask) = first.take().or_else(|| self.next(&mut session)) {
            match ask {
                Ask::Say { line } => {
                    self.stop.store(false, Ordering::Relaxed);
                    let line = chosen(session.choices(), &line).map_or(line, str::to_owned);
                    let mut told = String::new();
                    let mut follow = |text: &str| {
                        if text != told {
                            text.clone_into(&mut told);
                            self.tell(Event::Live {
                                text: text.to_owned(),
                            });
                        }
                        self.stop.load(Ordering::Relaxed)
                    };
                    self.busy("The narrator is writing…", true);
                    let Some(entries) = session.handle(&line, Some(&mut follow)) else {
                        break;
                    };
                    let fresh = session.was_loaded();
                    let choices = session.choices().to_vec();
                    let mut screen = show(&mut session, entries, &choices);
                    screen.fresh = fresh;
                    self.tell(Event::Said { screen });
                }
                Ask::Complete { text } => {
                    let items = session.complete(&text).into_iter();
                    let items = items.map(|c| Suggestion {
                        text: c.text,
                        label: c.label,
                        detail: c.detail,
                    });
                    self.tell(Event::Completions {
                        items: items.collect(),
                        text,
                    });
                }
                Ask::Key { .. } | Ask::Tick => {
                    let said = match &ask {
                        Ask::Key { key } => session.press(key),
                        _ => session.tick(),
                    };
                    let said = said.map(|text| (EntryKind::System, text));
                    let choices = session.choices().to_vec();
                    let screen = show(&mut session, said.into_iter().collect(), &choices);
                    self.tell(Event::Played { screen });
                }
                Ask::Leave => break,
                _ => self.tell(Event::Error {
                    text: "Leave the game first.".to_owned(),
                }),
            }
        }
        session.finish();
    }

    /// The next thing asked for in a game. Meanwhile, shows pictures as they are drawn, and
    /// what Claude Code does to the game if it was opened in a window. `None`: the frontend
    /// is gone.
    fn next(&self, session: &mut Session<'_>) -> Option<Ask> {
        loop {
            if !session.claude_is_open() && !session.drawing() {
                return self.inbox.recv().ok();
            }
            let mut news = session.drawn();
            if let Some(text) = session.claude_news() {
                news.push((EntryKind::System, text));
            }
            if !news.is_empty() {
                let choices = session.choices().to_vec();
                let screen = show(session, news, &choices);
                self.tell(Event::Played { screen });
            }
            match self.inbox.recv_timeout(LISTEN) {
                Ok(ask) => return Some(ask),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
    }

    fn narrators(&self, runtime: &Runtime) {
        let mut items = Vec::new();
        if cfg!(not(any(target_os = "android", target_os = "ios"))) {
            for server in runtime.block_on(detect(&local_candidates())) {
                items.push(NarratorOption {
                    provider: server.kind.as_str().to_owned(),
                    base_url: server.base_url,
                    title: server.kind.label().to_owned(),
                    summary: "On this computer. Free, and nothing you type leaves it.".to_owned(),
                    needs_key: false,
                    key_url: String::new(),
                });
            }
            if on_path("claude") {
                items.push(option(
                    Kind::ClaudeCode,
                    "Uses your Claude plan through your installed Claude Code. No key needed.",
                    false,
                ));
            }
        }
        for (kind, summary) in [
            (Kind::Anthropic, "Claude. Paid per use."),
            (
                Kind::Openrouter,
                "Hundreds of models behind one key; some are free.",
            ),
            (Kind::Openai, "GPT models. Paid per use."),
            (
                Kind::Gemini,
                "Google's models. Has a free tier with limits.",
            ),
            (Kind::Groq, "Fast open models. Has a free tier with limits."),
        ] {
            let has = kind.default_key_env().is_some_and(has_key)
                || (kind == Kind::Anthropic && has_key("ANTHROPIC_AUTH_TOKEN"));
            items.push(option(kind, summary, !has));
        }
        self.tell(Event::Narrators { items });
    }

    fn set_narrator(&self, provider: &str, model: &str, base: &str) -> Result<Event, String> {
        let kind = kind(provider)?;
        let path = self.options.config.clone().or_else(Config::default_path);
        let path = path.ok_or("no config location")?;
        let spec = ProfileSpec {
            base_url: (!base.is_empty() && Some(base) != kind.default_base_url())
                .then(|| base.to_owned()),
            ..ProfileSpec::new(kind, model)
        };
        Config::write_profile(&path, kind.as_str(), &spec, true)?;
        Ok(Event::NarratorSet {
            narrator: profile_label(&self.options),
        })
    }
}

/// What to show after a line: the entries with their pictures, and the state around them.
fn show(
    session: &mut Session<'_>,
    entries: Vec<(EntryKind, String)>,
    choices: &[String],
) -> Screen {
    // Frontends with buttons show the choices themselves.
    let list = choice_list(choices);
    let mut lines = Vec::new();
    for (kind, text) in entries {
        let picture = session.picture(kind);
        if !choices.is_empty() && text == list {
            continue;
        }
        let kind = match kind {
            EntryKind::Player => "player",
            EntryKind::Narration => "narration",
            EntryKind::System => "system",
            EntryKind::Tool => "tool",
            EntryKind::Image => "image",
        };
        lines.push(Line {
            kind: kind.to_owned(),
            text,
            picture,
        });
    }
    Screen {
        fresh: false,
        entries: lines,
        panels: session
            .panels()
            .into_iter()
            .map(|panel| (panel.title, panel.lines))
            .collect(),
        choices: choices.to_vec(),
        actions: session
            .possible()
            .into_iter()
            .map(|possible| Action {
                command: possible.command,
                help: possible.help,
                moves: possible.moves,
                what: possible.what,
            })
            .collect(),
        narrator: session.narrator_label().unwrap_or_default(),
        canvas: session.canvas().map(|canvas| CanvasView {
            lines: canvas
                .lines
                .into_iter()
                .map(|line| line.into_iter().map(|p| (p.text, p.colour)).collect())
                .collect(),
            keys: canvas.keys,
            every: canvas.every.unwrap_or(0.0),
        }),
        title: session.title(),
    }
}

/// A title for people: a scenario without one goes by its folder, `00-hello-cave`.
fn readable(title: &str, folder: &str) -> String {
    if title != folder {
        return title.to_owned();
    }
    let words = short_name(folder).replace(['-', '_'], " ");
    let mut letters = words.chars();
    let first = letters.next().map(char::to_uppercase);
    first.into_iter().flatten().chain(letters).collect()
}

fn option(kind: Kind, summary: &str, needs_key: bool) -> NarratorOption {
    NarratorOption {
        provider: kind.as_str().to_owned(),
        base_url: kind.default_base_url().unwrap_or_default().to_owned(),
        title: kind.label().to_owned(),
        summary: summary.to_owned(),
        needs_key,
        key_url: kind.key_url().unwrap_or_default().to_owned(),
    }
}

fn kind(provider: &str) -> Result<Kind, String> {
    Kind::parse(provider).ok_or_else(|| format!("there is no provider `{provider}`"))
}

fn models(runtime: &Runtime, provider: &str, base_url: &str, key: &str) -> Result<Event, String> {
    let kind = kind(provider)?;
    let base = match base_url.trim() {
        "" => kind.default_base_url().unwrap_or_default(),
        base => base,
    };
    if base.is_empty() && kind != Kind::ClaudeCode {
        return Err(format!("{} needs an address.", kind.label()));
    }
    let typed = Some(key.trim()).filter(|key| !key.is_empty());
    let stored = kind.default_key_env().and_then(talecraft_ai::keys::lookup);
    let key = typed.map(str::to_owned).or(stored);
    let found = runtime.block_on(list_models(kind, base, key.as_deref()))?;
    if let (Some(key), Some(name)) = (typed, kind.default_key_env()) {
        // It works: the provider answered.
        store().set(name, key)?;
    }
    Ok(Event::Models {
        provider: kind.as_str().to_owned(),
        base_url: base.to_owned(),
        items: found
            .into_iter()
            .map(|m| {
                let note = match (m.free, m.context) {
                    (true, _) => "free".to_owned(),
                    (_, Some(tokens)) => format!("{}k context", tokens / 1000),
                    _ => String::new(),
                };
                (m.id, note)
            })
            .collect(),
    })
}
