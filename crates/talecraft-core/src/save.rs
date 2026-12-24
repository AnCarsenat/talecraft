//! Saves (SPEC §18): one JSON file holding the state and the whole branching log, so
//! loading restores every branch and undo keeps working.
//!
//! Saves live in `<data dir>/saves/<scenario>/<name>.json`. `autosave` is written after
//! every turn that changes something. Files are written to a temporary file first and
//! then renamed, so a crash never leaves a half-written save.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::game::Game;
use crate::log::Log;
use crate::state::State;

/// The save file format this build writes and reads.
pub const FORMAT: u32 = 1;
/// The name of the save written after every turn.
pub const AUTOSAVE: &str = "autosave";
/// The last autosave of the playthrough before, kept when a new game starts. The ones
/// before that are `previous-2`, `previous-3`...
pub const PREVIOUS: &str = "previous";
/// How many earlier playthroughs are kept besides `previous`.
const EARLIER: usize = 9;

/// Everything needed to resume a game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveFile {
    /// File format version.
    pub format: u32,
    /// The scenario's library name (e.g. `lamp-and-key`).
    pub scenario: String,
    /// Where the scenario was loaded from.
    pub scenario_path: PathBuf,
    /// The scenario's title.
    pub title: String,
    /// The player id.
    pub player: String,
    /// Seconds since the Unix epoch.
    pub saved_at: u64,
    /// Turns on the current branch.
    pub turns: usize,
    /// The last thing shown, as a reminder ("Previously…").
    pub recap: String,
    /// The game state.
    pub state: State,
    /// The whole event log, every branch.
    pub log: Log,
    /// The numbered choices on offer, so that typing a number works after loading.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// A save as listed (without its state).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveInfo {
    /// The save's name (the file name without `.json`).
    pub name: String,
    /// The file.
    pub path: PathBuf,
    /// The scenario's library name.
    pub scenario: String,
    /// The scenario's title.
    pub title: String,
    /// Seconds since the Unix epoch.
    pub saved_at: u64,
    /// Turns on the current branch.
    pub turns: usize,
    /// The last thing shown.
    pub recap: String,
}

/// Seconds since the Unix epoch, now.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// `<data dir>/saves`.
pub fn saves_root(data_dir: &Path) -> PathBuf {
    data_dir.join("saves")
}

impl SaveFile {
    /// Captures a game.
    pub fn capture(
        game: &Game,
        scenario: &str,
        scenario_path: &Path,
        title: &str,
        player: &str,
        recap: &str,
    ) -> Self {
        SaveFile {
            format: FORMAT,
            scenario: scenario.to_owned(),
            scenario_path: scenario_path.to_path_buf(),
            title: title.to_owned(),
            player: player.to_owned(),
            saved_at: now(),
            turns: game.log().current_branch().len(),
            recap: recap.to_owned(),
            state: game.state().clone(),
            log: game.log().clone(),
            choices: Vec::new(),
        }
    }

    /// A game from this save, with every branch, but no mechanics: the
    /// scenario's scripts bring those.
    pub fn restore(&self) -> Game {
        Game::from_parts(self.state.clone(), self.log.clone())
    }

    /// Loads this save into an existing game, keeping its mechanics (scripts).
    pub fn restore_into(&self, game: &mut Game) {
        game.restore(self.state.clone(), self.log.clone());
    }
}

/// Save names are plain: letters, digits, `-` and `_` (they become file names).
fn check_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    if ok {
        Ok(())
    } else {
        Err(format!(
            "`{name}` can't be a save name: use letters, digits, - and _ (e.g. before-the-hall)"
        ))
    }
}

/// Writes a save as `<dir>/<name>.json`, crash-safely. Returns the file.
pub fn write(dir: &Path, name: &str, save: &SaveFile) -> Result<PathBuf, String> {
    check_name(name)?;
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(format!("{name}.json"));
    let temp = dir.join(format!(".{name}.json.tmp"));
    let text =
        serde_json::to_string(save).map_err(|e| format!("could not encode the save: {e}"))?;
    fs::write(&temp, text).map_err(|e| format!("{}: {e}", temp.display()))?;
    fs::rename(&temp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Puts the autosave aside as `previous`, because another playthrough is about to write
/// its own. The playthroughs before it are kept too. With too many, the shortest goes:
/// starting over a few times must never cost a long game.
pub fn keep_autosave(dir: &Path) -> Result<(), String> {
    let file = |name: &str| dir.join(format!("{name}.json"));
    let (autosave, previous) = (file(AUTOSAVE), file(PREVIOUS));
    if !autosave.exists() {
        return Ok(());
    }
    let rename = |from: &Path, to: &Path| {
        fs::rename(from, to).map_err(|e| format!("{}: {e}", from.display()))
    };
    let contained = match (read(&autosave), read(&previous)) {
        (Ok(autosave), Ok(previous)) => autosave.log.contains(&previous.log),
        _ => false,
    };
    if previous.exists() && !contained {
        let slots: Vec<PathBuf> = (2..EARLIER + 2)
            .map(|n| file(&format!("{PREVIOUS}-{n}")))
            .collect();
        match slots.iter().find(|slot| !slot.exists()) {
            Some(free) => rename(&previous, free)?,
            None => {
                // What can't be read counts as long: it is not ours to throw away.
                let turns = |path: &PathBuf| read(path).map_or(usize::MAX, |s| s.log.len());
                let shortest = slots.iter().min_by_key(|slot| turns(slot));
                if let Some(slot) = shortest.filter(|slot| turns(slot) <= turns(&previous)) {
                    rename(&previous, slot)?;
                }
            }
        }
    }
    rename(&autosave, &previous)
}

/// Reads a save file.
pub fn read(path: &Path) -> Result<SaveFile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let raw: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{}: not a Talecraft save ({e})", path.display()))?;
    let format = raw
        .get("format")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    if format > u64::from(FORMAT) {
        return Err(format!(
            "{}: made by a newer Talecraft (format {format}); update Talecraft to load it",
            path.display()
        ));
    }
    serde_json::from_value(raw)
        .map_err(|e| format!("{}: not a Talecraft save ({e})", path.display()))
}

/// Every readable save under `root` (its own files and one level of scenario folders),
/// newest first. Unreadable files are skipped.
pub fn list(root: &Path) -> Vec<SaveInfo> {
    let mut files = Vec::new();
    let mut collect = |dir: &Path| {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                if !hidden && path.extension().is_some_and(|e| e == "json") {
                    files.push(path);
                }
            }
        }
    };
    collect(root);
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if !hidden && entry.path().is_dir() {
                collect(&entry.path());
            }
        }
    }
    let mut saves: Vec<SaveInfo> = files
        .into_iter()
        .filter_map(|path| {
            let save = read(&path).ok()?;
            Some(SaveInfo {
                name: path.file_stem()?.to_string_lossy().into_owned(),
                path,
                scenario: save.scenario,
                title: save.title,
                saved_at: save.saved_at,
                turns: save.turns,
                recap: save.recap,
            })
        })
        .collect();
    saves.sort_by(|a, b| {
        b.saved_at
            .cmp(&a.saved_at)
            .then_with(|| a.name.cmp(&b.name))
    });
    saves
}
