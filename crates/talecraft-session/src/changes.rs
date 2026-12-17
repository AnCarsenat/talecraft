//! What changed in a scenario's folder since the game last read it, told to the player.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use similar::{ChangeTag, TextDiff};

/// Files larger than this are only named.
const LARGEST: u64 = 512 * 1024;
/// Folders deeper than this are not looked into.
const DEEPEST: usize = 8;
/// Files a report lists before it only counts them.
const LISTED: usize = 12;

/// The files of a folder, as they were at some moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot(BTreeMap<String, Kept>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kept {
    Text(String),
    /// A picture, or something too large: its size and when it was written.
    Other(u64, Option<std::time::SystemTime>),
}

impl Snapshot {
    /// Reads a folder. What can't be read is left out, and hidden files too.
    pub fn of(folder: &Path) -> Self {
        let mut files = BTreeMap::new();
        collect(folder, "", DEEPEST, &mut files);
        Snapshot(files)
    }

    /// What is different in `now`, file by file.
    pub fn until(&self, now: &Snapshot) -> Vec<Change> {
        let mut names: Vec<&String> = self.0.keys().chain(now.0.keys()).collect();
        names.sort();
        names.dedup();
        let changed = names
            .into_iter()
            .filter(|n| self.0.get(*n) != now.0.get(*n));
        changed
            .map(|name| Change::new(name, self.0.get(name), now.0.get(name)))
            .collect()
    }
}

fn collect(folder: &Path, prefix: &str, deeper: usize, files: &mut BTreeMap<String, Kept>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let (Ok(kind), false) = (entry.file_type(), name.starts_with('.')) else {
            continue;
        };
        let name = format!("{prefix}{name}");
        if kind.is_dir() && deeper > 0 {
            collect(&entry.path(), &format!("{name}/"), deeper - 1, files);
        } else if kind.is_file()
            && let Ok(meta) = entry.metadata()
        {
            let text = (meta.len() <= LARGEST).then(|| fs::read_to_string(entry.path()).ok());
            let kept = match text.flatten() {
                Some(text) => Kept::Text(text),
                None => Kept::Other(meta.len(), meta.modified().ok()),
            };
            files.insert(name, kept);
        }
    }
}

/// A file that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The file, e.g. `scripts/dragon.lua`.
    pub file: String,
    /// `new`, `removed`, or how many lines came and went.
    pub how: String,
    /// The lines that came (`+`) and went (`-`), with a little around them.
    pub lines: String,
}

impl Change {
    fn new(file: &str, before: Option<&Kept>, after: Option<&Kept>) -> Self {
        let text = |kept: Option<&Kept>| match kept {
            Some(Kept::Text(text)) => text.clone(),
            _ => String::new(),
        };
        let (old, new) = (text(before), text(after));
        let diff = TextDiff::from_lines(&old, &new);
        let count = |tag: ChangeTag| diff.iter_all_changes().filter(|c| c.tag() == tag).count();
        let (came, went) = (count(ChangeTag::Insert), count(ChangeTag::Delete));
        let how = match (before, after) {
            (None, _) if came > 0 => {
                format!("new, {came} line{}", if came == 1 { "" } else { "s" })
            }
            (None, _) => "new".to_owned(),
            (_, None) => "removed".to_owned(),
            _ if came + went == 0 => "changed".to_owned(),
            _ => format!("+{came} -{went}"),
        };
        Change {
            file: file.to_owned(),
            how,
            lines: diff.unified_diff().context_radius(2).to_string(),
        }
    }
}

/// The files, one per line.
pub fn list(changes: &[Change]) -> String {
    let widest = changes.iter().take(LISTED).map(|c| c.file.chars().count());
    let width = widest.max().unwrap_or(0);
    let lines = changes.iter().take(LISTED);
    let mut lines: Vec<String> = lines
        .map(|c| format!("  {:<width$}  {}", c.file, c.how))
        .collect();
    if changes.len() > LISTED {
        lines.push(format!("  and {} more", changes.len() - LISTED));
    }
    lines.join("\n")
}

/// Every change, line by line.
pub fn lines(changes: &[Change]) -> String {
    let files = changes.iter();
    let files = files.map(|c| format!("{} ({})\n{}", c.file, c.how, c.lines.trim_end()));
    files.collect::<Vec<_>>().join("\n\n")
}

/// What can be done now that couldn't before, and the other way round. Both lists are
/// names with what each does.
pub fn abilities(what: &str, before: &[(String, String)], now: &[(String, String)]) -> Vec<String> {
    let has = |list: &[(String, String)], name: &str| list.iter().any(|(n, _)| n == name);
    let mut told = Vec::new();
    for (name, about) in now.iter().filter(|(name, _)| !has(before, name)) {
        told.push(format!("New {what}: {name}. {about}").trim_end().to_owned());
    }
    let gone = before.iter().filter(|(name, _)| !has(now, name));
    let gone: Vec<&str> = gone.map(|(name, _)| name.as_str()).collect();
    if !gone.is_empty() {
        told.push(format!("Gone: {}", gone.join(", ")));
    }
    told
}
