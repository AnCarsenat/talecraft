//! Playing: one typed line in, what to show out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use talecraft_ai::agent::{Narrator, RetryError};
use talecraft_ai::by_hand;
use talecraft_ai::config::{Config, Kind, ProfileSpec};
use talecraft_ai::provider::{Provider, ProviderError};
use talecraft_core::canvas::Canvas;
use talecraft_core::game::{Completion, EntryKind, Game, Panel, Possible, Reply, Subject};
use talecraft_core::library::data_dir;
use talecraft_core::save::{self, AUTOSAVE, SaveFile};
use talecraft_core::scenario::Scenario;
use talecraft_core::state::State;
use talecraft_core::walk::PLAYER;

use crate::changes::{self, Change, Snapshot};
use crate::claude::Visit;
use crate::transcript::{self, Format};
use crate::{
    PlayOptions, Prepared, SaveTarget, ago, choice_list, chosen, has_key, inline_images,
    open_folder, script_files, story_so_far,
};
use talecraft_ai::art::Wanted;

impl Prepared {
    /// Starts playing. `recap_turns`: how many turns of the story `/load` shows again.
    pub fn session<'a>(
        &'a mut self,
        runtime: &'a tokio::runtime::Runtime,
        options: &PlayOptions,
        recap_turns: usize,
    ) -> Session<'a> {
        Session {
            game: &mut self.game,
            narrator: self.narrator.as_mut(),
            runtime,
            show_tools: options.show_tools,
            saves: self.saves.as_ref(),
            recap_turns,
            keep_last: self.keep_last,
            loaded: false,
            config: options.config.clone(),
            switched_to: None,
            start_profile: options.profile.clone(),
            choices: std::mem::take(&mut self.choices),
            choices_set: false,
            dev: DevLog::default(),
            pictures: std::collections::VecDeque::new(),
            inline_images: inline_images(options),
            unsaved: false,
            saved_at: std::time::Instant::now(),
            files: Snapshot::default(),
            changes: Vec::new(),
            visit: None,
            drawings: Vec::new(),
            draw_later: false,
        }
        .reading_files()
    }
}

/// One player's game, narrator and settings, shared by the TUI and line mode.
pub struct Session<'a> {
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
    /// Whether keys or ticks changed something since the last save.
    unsaved: bool,
    saved_at: std::time::Instant,
    /// The scenario's files as this game last read or wrote them.
    files: Snapshot,
    /// What the last reload found changed, for `!changes`.
    changes: Vec<Change>,
    /// Claude Code, open in a window of its own.
    visit: Option<Visit>,
    /// Pictures being drawn, and what each shows.
    drawings: Vec<(tokio::task::JoinHandle<Result<PathBuf, String>>, String)>,
    /// Whether pictures appear when they are ready ([`Session::drawn`]) instead of the
    /// line waiting for them.
    draw_later: bool,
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

    /// Adds tokens used beside a turn.
    fn count(&mut self, label: &str, usage: &talecraft_ai::chat::Usage) {
        let entry = self.usage.entry(label.to_owned()).or_default();
        entry.1 += usage.input;
        entry.2 += usage.output;
    }

    fn record(&mut self, line: String) {
        if self.turns.len() == Self::KEEP {
            self.turns.pop_front();
        }
        self.turns.push_back(line);
    }
}

impl Session<'_> {
    /// Suggestions for the text typed so far: the game's, and saves after `/load`.
    pub fn complete(&self, input: &str) -> Vec<Completion> {
        if let Some(typed) = input.trim_start().strip_prefix("/load ")
            && let Some(target) = self.saves
        {
            return save::list(&target.dir)
                .into_iter()
                .filter(|info| info.name.starts_with(typed.trim()))
                .map(|info| Completion {
                    text: format!("/load {}", info.name),
                    detail: format!("turn {} · {}", info.turns, ago(info.saved_at)),
                    label: info.name,
                })
                .collect();
        }
        self.game.complete(PLAYER, input)
    }

    /// The screen a script shows now, if any.
    pub fn canvas(&self) -> Option<Canvas> {
        self.game.canvas(PLAYER)
    }

    /// Presses a key on that screen. Returns what there is to show in the transcript.
    pub fn press(&mut self, key: &str) -> Option<String> {
        let said = self.game.press(PLAYER, key);
        self.save_now_and_then();
        said
    }

    /// Lets a moment pass on that screen. Returns what there is to show.
    pub fn tick(&mut self) -> Option<String> {
        let said = self.game.tick(PLAYER);
        self.save_now_and_then();
        said
    }

    /// Keys and ticks come many times a second: they are saved every few seconds, and
    /// when the game is left ([`Session::finish`]).
    fn save_now_and_then(&mut self) {
        self.unsaved = true;
        if self.saved_at.elapsed() > std::time::Duration::from_secs(5) {
            self.finish();
        }
    }

    /// Saves what keys and ticks changed. Call it when the player leaves.
    pub fn finish(&mut self) {
        if std::mem::take(&mut self.unsaved) {
            self.autosave();
        }
        self.saved_at = std::time::Instant::now();
    }

    /// The side panels now.
    pub fn panels(&self) -> Vec<Panel> {
        self.game.panels(PLAYER)
    }

    /// What the game is called now.
    pub fn title(&self) -> String {
        let given = self.saves.map(|saves| saves.title.as_str());
        let title = self.game.title().or(given);
        title.unwrap_or_default().to_owned()
    }

    /// The scenario's folder, if it has one.
    pub fn folder(&self) -> Option<&Path> {
        self.saves.map(|saves| saves.path.as_path())
    }

    /// The scenario's folder to work on with another program. One still being made has
    /// only this game to it so far: it is written there first.
    pub fn folder_to_edit(&mut self) -> Result<PathBuf, String> {
        let folder = self.folder().map(Path::to_path_buf);
        let folder = folder.ok_or("This game has no scenario folder.")?;
        let made = Scenario::discover(&folder).is_ok_and(|scenario| {
            let meta = scenario.manifest.map(|manifest| manifest.scenario);
            !meta.is_some_and(|meta| meta.tags.iter().any(|tag| tag == crate::OPEN_TAG))
        });
        if self.game.open() && !made {
            self.keep(None);
        }
        Ok(folder)
    }

    /// What can be done here and now, for buttons.
    pub fn possible(&self) -> Vec<Possible> {
        self.game.possible(PLAYER)
    }

    /// The narrator's label, e.g. `ollama · qwen3:14b`, if there is one.
    pub fn narrator_label(&self) -> Option<String> {
        self.narrator.as_deref().map(Narrator::label)
    }

    /// The narrator's numbered choices for the next move.
    pub fn choices(&self) -> &[String] {
        &self.choices
    }

    /// Whether the last line loaded another game: the transcript starts over.
    pub fn was_loaded(&self) -> bool {
        self.loaded
    }

    /// The file of the next entry to show, if that is a picture. Call it once per entry
    /// [`Session::handle`] returned, in order.
    pub fn picture(&mut self, kind: EntryKind) -> Option<PathBuf> {
        self.pictures.pop_front_if(|_| kind == EntryKind::Image)
    }

    /// Whether pictures belong in the story instead of beside it.
    pub fn inline_pictures(&self) -> bool {
        self.inline_images
    }

    /// `/transcript`: writes the story into a file.
    fn transcript(&self, format: &str) -> String {
        let Some(format) = Format::parse(format) else {
            return "Usage: /transcript [md|html]".to_owned();
        };
        if transcript::is_empty(self.game) {
            return "Nothing has happened yet.".to_owned();
        }
        let Some(data) = data_dir() else {
            return "There is no data folder to write to (HOME is not set).".to_owned();
        };
        let (name, title) = match self.saves {
            Some(target) => (target.scenario.as_str(), target.title.as_str()),
            None => ("story", "Story"),
        };
        let title = self.game.title().unwrap_or(title);
        match format.save(&data.join("transcripts"), name, title, self.game) {
            Ok(path) => format!("The story is in {}", path.display()),
            Err(e) => format!("Could not write it: {e}"),
        }
    }

    /// `/recap`: the story so far, told by the narrator if there is one.
    fn recap(&mut self) -> (EntryKind, String) {
        let told = match self.narrator.as_deref_mut() {
            Some(narrator) => {
                let told = self.runtime.block_on(narrator.recap(self.game));
                let told = told.inspect(|(_, usage)| self.dev.count(&narrator.label(), usage));
                told.map(|(text, _)| text)
            }
            None => talecraft_ai::memory::plain_recap(self.game),
        };
        match told {
            Some(text) => (EntryKind::Narration, text),
            None => (EntryKind::System, "Nothing has happened yet.".to_owned()),
        }
    }

    /// `/illustrate`: draws what just happened, where the player is, or what they say.
    ///
    /// Working out the picture can be stopped like a turn; drawing it doesn't hold up the
    /// game when the frontend shows pictures as they come ([`Session::draw_later`]).
    fn illustrate(
        &mut self,
        subject: &Subject,
        follow: Option<Follow<'_>>,
    ) -> Vec<(EntryKind, String)> {
        let off = || vec![(EntryKind::System, IMAGES_OFF.to_owned())];
        let Some(narrator) = self.narrator.as_deref_mut() else {
            return off();
        };
        if narrator.images().is_none() {
            return off();
        }
        let wanted = match subject {
            Subject::Style(style) => {
                return vec![(EntryKind::System, self.art_style(style.as_deref()))];
            }
            Subject::Last(n) => Wanted::Moment(self.game.last_messages(*n)),
            Subject::Scene => Wanted::Scene,
            Subject::Prompt(text) => Wanted::Exact(text.clone()),
        };
        let live = follow.is_some().then(|| narrator.live());
        let planned = narrator.picture(self.game, PLAYER, wanted);
        let (picture, usage) = until_stopped(self.runtime, live, follow, planned);
        self.dev.count(&narrator.label(), &usage);
        let Some(picture) = picture else {
            return vec![(EntryKind::System, "(Stopped: nothing is drawn.)".to_owned())];
        };
        self.dev.record(format!("picture: {}", picture.prompt));
        self.autosave();
        self.draw(picture)
    }

    /// Draws a picture: now, or in the background when pictures are shown as they come.
    /// Returns what to show now.
    fn draw(&mut self, picture: talecraft_ai::art::Picture) -> Vec<(EntryKind, String)> {
        let images = self.narrator.as_deref().and_then(Narrator::images).cloned();
        let Some(images) = images else {
            return Vec::new();
        };
        let task = self
            .runtime
            .spawn(async move { images.generate(&picture.prompt).await });
        self.drawings.push((task, picture.caption.clone()));
        if self.draw_later {
            vec![(
                EntryKind::System,
                format!("(Drawing: {}…)", picture.caption),
            )]
        } else {
            self.wait_for_drawings()
        }
    }

    /// Shows pictures as they are ready, from now on: lines don't wait for them. The
    /// frontend asks [`Session::drawn`] now and then while [`Session::drawing`].
    pub fn draw_later(&mut self, later: bool) {
        self.draw_later = later;
    }

    /// Whether pictures are being drawn.
    pub fn drawing(&self) -> bool {
        !self.drawings.is_empty()
    }

    /// The pictures that are ready, to show (each takes its file from [`Session::picture`]).
    pub fn drawn(&mut self) -> Vec<(EntryKind, String)> {
        let (done, left) = std::mem::take(&mut self.drawings)
            .into_iter()
            .partition(|(task, _)| task.is_finished());
        self.drawings = left;
        self.show_drawings(done)
    }

    /// Waits for every picture being drawn.
    fn wait_for_drawings(&mut self) -> Vec<(EntryKind, String)> {
        let all = std::mem::take(&mut self.drawings);
        self.show_drawings(all)
    }

    fn show_drawings(
        &mut self,
        drawings: Vec<(tokio::task::JoinHandle<Result<PathBuf, String>>, String)>,
    ) -> Vec<(EntryKind, String)> {
        let mut entries = Vec::new();
        for (task, caption) in drawings {
            match self.runtime.block_on(task) {
                Ok(Ok(file)) => {
                    self.pictures.push_back(file);
                    entries.push((EntryKind::Image, caption));
                }
                Ok(Err(e)) => entries.push((EntryKind::System, format!("Could not draw it: {e}"))),
                Err(e) => entries.push((EntryKind::System, format!("Could not draw it: {e}"))),
            }
        }
        entries
    }

    /// `/illustrate style`: what the game's pictures look like; `/illustrate style <what>`
    /// sets it, `/illustrate style auto` has it chosen again with the next picture.
    fn art_style(&mut self, style: Option<&str>) -> String {
        let art = self.game.art_mut();
        let told = match style {
            None if art.style.is_empty() => {
                return "No style yet: it is chosen with the first picture, from what the game \
                        is. `/illustrate style ink and watercolour` sets one."
                    .to_owned();
            }
            None => {
                let mut told = format!("The pictures' style: {}", art.style);
                for (name, look) in &art.looks {
                    told.push_str(&format!("\n  {name}: {look}"));
                }
                return told;
            }
            Some("auto") => {
                art.style.clear();
                "The next picture chooses a style again.".to_owned()
            }
            Some(style) => {
                style.clone_into(&mut art.style);
                format!("The pictures' style from now on: {style}")
            }
        };
        self.autosave();
        told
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
                    images.describe(),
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
        // `/images pollinations flux`: a provider, and a model of it.
        let (provider, model) = choice.split_once(' ').unwrap_or((&choice, ""));
        let mut spec = talecraft_ai::images::ImageSpec::new(provider);
        spec.model = Some(model.trim().to_owned()).filter(|m| !m.is_empty());
        spec.show = saved.and_then(|spec| spec.show);
        let Some(cache) = data_dir().map(|d| d.join("images")) else {
            return "No data folder (HOME is not set).".to_owned();
        };
        let key = talecraft_ai::keys::lookup(talecraft_ai::images::POLLINATIONS_KEY);
        let images = match talecraft_ai::images::Images::new(&spec, &cache) {
            Ok(images) => images.with_key(key),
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
        let what = images.describe();
        narrator.set_images(Some(images));
        let mut told = format!(
            "Images on: {what}. /illustrate draws what just happened, `/illustrate style` says \
             how pictures look; the narrator also draws on its own. `/images off` turns it off."
        );
        if label == "pollinations" && !what.contains("your key") {
            told.push_str(
                "\nWhat is drawn is described to pollinations.ai. Their free service has one plain \
                 model; for better pictures (about $0.002 to $0.005 each) get a key at \
                 enter.pollinations.ai and run `talecraft key set POLLINATIONS_API_KEY`.",
            );
        }
        told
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
    /// An open game keeps everything: it becomes the scenario as it stands now, with
    /// `notes` for the next narrator.
    fn keep(&mut self, notes: Option<&str>) -> String {
        let told = self.keep_files(notes);
        // What the game wrote itself is not news.
        self.files = self.folder().map(Snapshot::of).unwrap_or_default();
        told
    }

    fn keep_files(&mut self, notes: Option<&str>) -> String {
        let Some(dir) = self.saves.map(|s| s.path.clone()) else {
            return "This game has no scenario folder.".to_owned();
        };
        let files = self.game.live_files();
        let mut kept = Vec::new();
        if self.game.open() {
            match crate::made::write(&dir, &self.title(), self.game.state(), notes) {
                Ok(written) => kept.extend(written),
                Err(e) => return format!("Could not save the scenario: {e}"),
            }
        } else if files.is_empty() {
            return "This game has no mechanics of its own to keep.".to_owned();
        }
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
        if self.game.open() {
            if let Err(errors) = crate::load(&dir) {
                return format!(
                    "Saved in {}, but it can't be played like this:\n  {}",
                    dir.display(),
                    errors.join("\n  ")
                );
            }
            return format!(
                "(Saved as a scenario: {}. New games of it begin as it is now. `!open scenario` \
                 shows its files, `!claude` opens it in Claude Code.)",
                self.title()
            );
        }
        format!(
            "Kept in {}:\n  {}\nNew games of this scenario have them too.",
            dir.display(),
            kept.join("\n  ")
        )
    }

    /// `!reload`: reads the scenario again and brings the changes into this game.
    ///
    /// Says what changed in the files since the game last read them, and what can be done
    /// now that couldn't before.
    fn reload(&mut self) -> String {
        let Some(dir) = self.folder().map(Path::to_path_buf) else {
            return "This game has no scenario folder.".to_owned();
        };
        let now = Snapshot::of(&dir);
        let changes = self.files.until(&now);
        let able = |game: &Game| {
            let tools = game.tools().into_iter();
            let tools: Vec<_> = tools.map(|t| (t.name, t.description)).collect();
            (game.command_help(), tools)
        };
        let before = able(self.game);
        let (loaded, result) = match self.read_again() {
            Ok(text) => (true, text),
            Err(text) => (false, text),
        };
        let mut told = Vec::new();
        if changes.is_empty() {
            told.push("No file of the scenario has changed.".to_owned());
        } else {
            told.push(format!(
                "Changed in the scenario:\n{}",
                changes::list(&changes)
            ));
        }
        if loaded {
            let after = able(self.game);
            told.extend(changes::abilities("command", &before.0, &after.0));
            told.extend(changes::abilities(
                "tool for the narrator",
                &before.1,
                &after.1,
            ));
            self.files = now;
        }
        told.push(result);
        if !changes.is_empty() {
            told.push("(`!changes` shows it line by line.)".to_owned());
            self.changes = changes;
        }
        told.join("\n")
    }

    /// Reads the files as the game's own from now on: nothing in them is news.
    fn reading_files(mut self) -> Self {
        self.files = self.folder().map(Snapshot::of).unwrap_or_default();
        self
    }

    /// Opens Claude Code in a window of its own, and listens for what it does there
    /// ([`Session::claude_news`]).
    fn claude_in_a_window(&mut self, ask: &str) -> Result<(), String> {
        let folder = self.folder_to_edit()?;
        let visit = Visit::new();
        crate::claude::in_a_window(&folder, ask, &visit)?;
        self.visit = Some(visit);
        Ok(())
    }

    /// Whether Claude Code was opened in a window: then [`Session::claude_news`] is worth
    /// asking now and then.
    pub fn claude_is_open(&self) -> bool {
        self.visit.is_some()
    }

    /// If Claude Code, in its window, has finished answering: loads what it changed, and
    /// returns what to show. `None` when there is nothing new.
    pub fn claude_news(&mut self) -> Option<String> {
        let said = self.visit.as_mut()?.news()?;
        let now = self.folder().map(Snapshot::of).unwrap_or_default();
        // Answers that change nothing can be read in its own window.
        (now != self.files).then(|| self.back_from_claude(&said))
    }

    /// Loads what Claude Code changed. `said`: its last message. Returns what to show.
    pub fn back_from_claude(&mut self, said: &str) -> String {
        const LONGEST: usize = 1200;
        let reloaded = self.reload();
        if said.is_empty() {
            return format!("(Back from Claude Code.)\n{reloaded}");
        }
        let mut short: String = said.chars().take(LONGEST).collect();
        if short.len() < said.len() {
            short.push('…');
        }
        format!("Claude Code: {short}\n\n{reloaded}")
    }

    /// Reads the scenario again and puts it into the game. The error says why it can't.
    fn read_again(&mut self) -> Result<String, String> {
        let Some(dir) = self.saves.map(|s| s.path.clone()) else {
            return Err("This game has no scenario folder.".to_owned());
        };
        let scenario = match Scenario::discover(&dir) {
            Ok(scenario) if scenario.errors.is_empty() => scenario,
            Ok(scenario) => {
                return Err(format!(
                    "Not reloaded, fix these first:\n  {}",
                    scenario.errors.join("\n  ")
                ));
            }
            Err(e) => return Err(format!("Not reloaded: {e}")),
        };
        let seed = match State::seed(&scenario.docs) {
            Ok(seed) => seed,
            Err(errors) => {
                let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
                return Err(format!(
                    "Not reloaded, fix these first:\n  {}",
                    errors.join("\n  ")
                ));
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
        Ok(text)
    }

    /// `!` commands the frontend answers (the core answers `!state` and `!history`).
    fn dev_command(&mut self, name: &str, args: &str) -> String {
        match name {
            "" | "help" => talecraft_core::game::DEV_COMMANDS
                .iter()
                .map(|(_, usage, help)| format!("{usage:<38} {help}"))
                .collect::<Vec<_>>()
                .join("\n"),
            "claude" => match self.claude_in_a_window(args) {
                Ok(()) => "Claude Code opens in a window of its own. What it changes is \
                               loaded into this game and shown here, each time it is done. \
                               (`!reload` does it by hand.)"
                    .to_owned(),
                Err(e) => e,
            },
            "changes" => match self.changes.as_slice() {
                [] => "Nothing was changed in the scenario's files while you played.".to_owned(),
                changes => changes::lines(changes),
            },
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
            "keep" => self.keep(None),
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
    pub fn handle(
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
            self.game.title().unwrap_or(&target.title),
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
            // Trouble here must not interrupt the game.
            let _ = save::keep_autosave(&target.dir);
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
            Reply::Recap => vec![self.recap()],
            Reply::Transcript(format) => vec![(EntryKind::System, self.transcript(&format))],
            Reply::Illustrate(subject) => self.illustrate(&subject, follow),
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
        for picture in turn.pictures {
            entries.extend(self.draw(picture));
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
        if let Some(notes) = turn.save {
            entries.push((EntryKind::System, self.keep(Some(&notes))));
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
pub type Follow<'a> = &'a mut dyn FnMut(&str) -> bool;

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

/// Runs `work` until it is done or the player stops it (`follow` returns `true`).
fn until_stopped<T>(
    runtime: &tokio::runtime::Runtime,
    live: Option<talecraft_ai::live::Live>,
    follow: Option<Follow<'_>>,
    work: impl std::future::Future<Output = T>,
) -> T {
    runtime.block_on(async {
        let (Some(follow), Some(live)) = (follow, live) else {
            return work.await;
        };
        let mut work = std::pin::pin!(work);
        loop {
            tokio::select! {
                biased;
                done = &mut work => return done,
                () = tokio::time::sleep(std::time::Duration::from_millis(50)) => {
                    if follow("") {
                        live.stop();
                    }
                }
            }
        }
    })
}

/// What `/illustrate` and `/images` say while images are off.
const IMAGES_OFF: &str = "Images are off. `/images pollinations` turns on free images from \
pollinations.ai (scene descriptions are sent there to be drawn), or `/images automatic1111` \
uses a local AUTOMATIC1111/Forge server.";
