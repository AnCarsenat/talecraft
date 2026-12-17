//! The scenario library (UI.md §4.3): the bundled examples plus the player's own
//! scenarios, so `talecraft play lamp-and-key` works from any folder.
//!
//! Layout of the data folder (`$XDG_DATA_HOME/talecraft`, or `~/.local/share/talecraft`):
//!
//! | Folder | Holds |
//! |---|---|
//! | `examples/` | The bundled example scenarios, refreshed when the binary changes. Don't edit them: copy them to `scenarios/` instead. |
//! | `scenarios/` | The player's own scenarios. Never touched by Talecraft. They win over examples with the same name. |

use std::fs;
use std::path::{Path, PathBuf};

use include_dir::{Dir, include_dir};

use crate::scenario::{Rating, Scenario};

/// The example scenarios, embedded at build time.
static EXAMPLES: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../../scenarios");

/// Where a library entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The player's own scenario (`scenarios/`).
    Mine,
    /// A bundled example (`examples/`).
    Example,
}

/// One scenario in the library.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The folder name, e.g. `01-lamp-and-key`.
    pub name: String,
    /// The folder.
    pub path: PathBuf,
    /// The display title.
    pub title: String,
    /// One-line summary, from the manifest.
    pub summary: Option<String>,
    /// Tags, from the manifest.
    pub tags: Vec<String>,
    /// Play length, from the manifest.
    pub length: Option<String>,
    /// Content rating, from the manifest.
    pub rating: Option<Rating>,
    /// Example or the player's own.
    pub source: Source,
    /// Why it can't be played, if it can't (it is still listed).
    pub problem: Option<String>,
}

/// The library over one data folder.
#[derive(Debug, Clone)]
pub struct Library {
    entries: Vec<Entry>,
    /// The player's own scenarios (`scenarios/`), where examples are copied to play.
    mine: PathBuf,
}

/// One folder for everything, where there is no home folder: an app's own storage on a
/// phone.
static ONE_FOLDER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keeps scenarios, saves, pictures and the config in `folder` from now on. Call it once,
/// before anything else; later calls change nothing.
pub fn keep_everything_in(folder: PathBuf) {
    let _ = ONE_FOLDER.set(folder);
}

/// The folder set with [`keep_everything_in`].
pub fn one_folder() -> Option<&'static Path> {
    ONE_FOLDER.get().map(PathBuf::as_path)
}

/// `$XDG_DATA_HOME/talecraft`, or `~/.local/share/talecraft` (or see
/// [`keep_everything_in`]).
pub fn data_dir() -> Option<PathBuf> {
    if let Some(folder) = one_folder() {
        return Some(folder.to_path_buf());
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
        })?;
    Some(base.join("talecraft"))
}

impl Library {
    /// Opens the library in `data_dir`: installs or refreshes the bundled examples,
    /// makes sure `scenarios/` exists, and reads every scenario's manifest.
    pub fn open(data_dir: &Path) -> Result<Library, String> {
        install_examples(&data_dir.join("examples")).map_err(|e| {
            format!(
                "could not install the example scenarios in {}: {e}",
                data_dir.display()
            )
        })?;
        let mine = data_dir.join("scenarios");
        fs::create_dir_all(&mine).map_err(|e| format!("{}: {e}", mine.display()))?;

        let mut entries = read_dir(&mine, Source::Mine);
        // An example you already have a copy of is listed once: as yours.
        let copied: Vec<String> = entries
            .iter()
            .map(|e| short_name(&e.name).to_owned())
            .collect();
        entries.extend(
            read_dir(&data_dir.join("examples"), Source::Example)
                .into_iter()
                .filter(|e| !copied.iter().any(|c| c == short_name(&e.name))),
        );
        Ok(Library { entries, mine })
    }

    /// Finds a scenario to play. Games always run from the player's own folder: an
    /// example is copied into `scenarios/` the first time (and that copy is used from
    /// then on, so it can be edited, and updates to the examples never touch it).
    pub fn playable(&mut self, query: &str) -> Result<Entry, String> {
        let found = self.find(query)?;
        if found.source == Source::Mine {
            return Ok(found);
        }
        let target = self.mine.join(&found.name);
        if !target.exists() {
            copy_dir(&found.path, &target).map_err(|e| {
                format!("could not copy {} to {}: {e}", found.name, target.display())
            })?;
        }
        let copy = entry(target, Source::Mine);
        if let Some(slot) = self.entries.iter_mut().find(|e| e.path == found.path) {
            *slot = copy.clone();
        }
        self.entries
            .sort_by_key(|e| (e.source == Source::Example, e.name.clone()));
        Ok(copy)
    }

    /// Every scenario: the player's own first, then the examples, each sorted by name.
    pub fn entries(&self) -> Vec<Entry> {
        self.entries.clone()
    }

    /// Finds a scenario by folder name, folder name without its `NN-` prefix, title,
    /// or a unique prefix of those (case-insensitive). The player's own scenarios win
    /// over examples with the same name.
    pub fn find(&self, query: &str) -> Result<Entry, String> {
        let query = query.trim().to_lowercase();
        let keys = |e: &Entry| {
            [
                e.name.to_lowercase(),
                short_name(&e.name).to_lowercase(),
                e.title.to_lowercase(),
            ]
        };
        let exact: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| keys(e).contains(&query))
            .collect();
        if let Some(first) = exact.first() {
            // Several exact matches: the player's own (listed first) wins.
            return Ok((*first).clone());
        }
        // One candidate per short name: the player's own (listed first) wins.
        let mut seen = std::collections::HashSet::new();
        let prefixed: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| keys(e).iter().any(|k| k.starts_with(&query)))
            .filter(|e| seen.insert(short_name(&e.name).to_lowercase()))
            .collect();
        match prefixed.as_slice() {
            [one] => Ok((*one).clone()),
            [] => Err(format!(
                "no scenario called `{query}`. Available: {}",
                self.names().join(", ")
            )),
            many => Err(format!(
                "`{query}` could be {}. Type more of the name",
                many.iter()
                    .map(|e| short_name(&e.name).to_owned())
                    .collect::<Vec<_>>()
                    .join(" or ")
            )),
        }
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .entries
            .iter()
            .map(|e| short_name(&e.name).to_owned())
            .collect();
        names.dedup();
        names
    }
}

/// `01-lamp-and-key` is also known as `lamp-and-key`.
pub fn short_name(name: &str) -> &str {
    match name.split_once('-') {
        Some((number, rest))
            if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) =>
        {
            rest
        }
        _ => name,
    }
}

fn read_dir(dir: &Path, source: Source) -> Vec<Entry> {
    let Ok(children) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = children
        .flatten()
        .map(|c| c.path())
        .filter(|p| p.is_dir())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| !n.to_string_lossy().starts_with(['.', '_']))
        })
        .collect();
    dirs.sort();
    dirs.into_iter().map(|path| entry(path, source)).collect()
}

fn entry(path: PathBuf, source: Source) -> Entry {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut entry = Entry {
        title: name.clone(),
        name,
        path,
        summary: None,
        tags: Vec::new(),
        length: None,
        rating: None,
        source,
        problem: None,
    };
    match Scenario::discover(&entry.path) {
        Ok(scenario) => {
            entry.title = scenario.title();
            if let Some(manifest) = &scenario.manifest {
                entry.summary = manifest.scenario.summary.clone();
                entry.tags = manifest.scenario.tags.clone();
                entry.length = manifest.scenario.length.clone();
                entry.rating = manifest.scenario.rating;
            }
            if let Some(error) = scenario.errors.first() {
                entry.problem = Some(error.clone());
            }
        }
        Err(e) => entry.problem = Some(e.to_string()),
    }
    entry
}

/// Writes the bundled examples to `dir`, replacing what is there, unless they are
/// already the ones from this build (a `.version` stamp).
fn install_examples(dir: &Path) -> std::io::Result<()> {
    let stamp = format!("{}+{}", crate::VERSION, examples_fingerprint());
    let stamp_file = dir.join(".version");
    if fs::read_to_string(&stamp_file).is_ok_and(|s| s == stamp) {
        return Ok(());
    }
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    fs::create_dir_all(dir)?;
    write_dir(&EXAMPLES, dir)?;
    fs::write(stamp_file, stamp)
}

/// Copies a folder and everything in it.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for child in fs::read_dir(from)? {
        let child = child?;
        let target = to.join(child.file_name());
        if child.file_type()?.is_dir() {
            copy_dir(&child.path(), &target)?;
        } else {
            fs::copy(child.path(), target)?;
        }
    }
    Ok(())
}

fn write_dir(source: &Dir<'_>, target: &Path) -> std::io::Result<()> {
    for file in source.files() {
        let path = target.join(file.path());
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, file.contents())?;
    }
    for child in source.dirs() {
        write_dir(child, target)?;
    }
    Ok(())
}

/// A fingerprint (FNV-1a over paths and contents) of the embedded examples, so a
/// rebuilt binary with changed examples refreshes them even at the same version.
fn examples_fingerprint() -> u64 {
    fn walk(dir: &Dir<'_>, hash: &mut u64) {
        for file in dir.files() {
            for byte in file
                .path()
                .to_string_lossy()
                .bytes()
                .chain(file.contents().iter().copied())
            {
                *hash = hash.wrapping_mul(0x100_0000_01b3) ^ u64::from(byte);
            }
        }
        for child in dir.dirs() {
            walk(child, hash);
        }
    }
    let mut hash = 0xcbf2_9ce4_8422_2325;
    walk(&EXAMPLES, &mut hash);
    hash
}
