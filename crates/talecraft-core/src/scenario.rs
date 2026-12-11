//! Scenario folders (SPEC §5).
//!
//! A scenario is just a folder. [`Scenario::discover`] walks it and sorts every file
//! into what the engine will do with it:
//!
//! | File | Becomes |
//! |---|---|
//! | `*.md` | a doc, parsed with its frontmatter ([`Doc`]) |
//! | `*.lua` | a script |
//! | `*.walk` | a walkthrough test |
//! | `scenario.toml` (root) | the optional manifest |
//! | `cover.{png,webp,jpg,jpeg}` (root) | the cover image |
//! | anything else | an asset |
//!
//! Names starting with `.` or `_` are skipped, as is anything matched by a
//! `.talecraftignore` file (gitignore syntax). Symlinks are never followed, so a
//! scenario cannot reach files outside its own folder.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::doc::Doc;

/// The manifest file name, looked up at the scenario root only.
pub const MANIFEST_FILE: &str = "scenario.toml";
/// The ignore file name, in gitignore syntax, honoured in any folder of a scenario.
pub const IGNORE_FILE: &str = ".talecraftignore";

const COVER_EXTENSIONS: [&str; 4] = ["png", "webp", "jpg", "jpeg"];
/// Manifest sections defined by the spec. Others produce a warning.
const KNOWN_SECTIONS: [&str; 7] = [
    "scenario", "style", "play", "modes", "context", "agents", "mcp",
];

/// A discovered scenario folder.
///
/// All paths are relative to [`Scenario::root`], use `/` as the separator, and are
/// sorted, so discovery is deterministic across platforms.
#[derive(Debug, Clone, PartialEq)]
pub struct Scenario {
    /// The scenario folder, as given to [`Scenario::discover`].
    pub root: PathBuf,
    /// The parsed `scenario.toml`, if there is one.
    pub manifest: Option<Manifest>,
    /// Markdown docs that parsed. Docs with errors are in [`Scenario::errors`] instead.
    pub docs: Vec<Doc>,
    /// Lua scripts.
    pub scripts: Vec<String>,
    /// Walkthrough tests.
    pub walkthroughs: Vec<String>,
    /// Every other file.
    pub assets: Vec<Asset>,
    /// The cover image shown in the library, if any.
    pub cover: Option<String>,
    /// Problems that do not stop the scenario from loading.
    pub warnings: Vec<String>,
    /// Files that could not be used (a broken doc...). The rest of the scenario still
    /// loads, so every problem can be reported at once; a scenario with errors is not
    /// playable.
    pub errors: Vec<String>,
}

/// A file that is not a doc, script, walkthrough, manifest or cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// Path relative to the scenario root, with `/` separators.
    pub path: String,
    /// MIME type guessed from the extension (`application/octet-stream` if unknown).
    pub mime: String,
    /// Size in bytes.
    pub size: u64,
}

/// The optional `scenario.toml` manifest (SPEC §5.4).
///
/// Only `[scenario]` is interpreted so far. The other known sections are kept as raw
/// tables until the milestones that use them.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Manifest {
    /// The `[scenario]` section.
    #[serde(default)]
    pub scenario: ScenarioMeta,
    /// `[style]`: narration person, tense and brevity.
    pub style: Option<toml::Table>,
    /// `[play]`: players, view, turns, checks, improvisation.
    pub play: Option<toml::Table>,
    /// `[modes]`: which modes the scenario allows.
    pub modes: Option<toml::Table>,
    /// `[context]`: context budget settings.
    pub context: Option<toml::Table>,
    /// `[agents.*]`: per-agent overrides.
    pub agents: Option<toml::Table>,
    /// `[mcp]`: MCP servers the scenario would like to use.
    pub mcp: Option<toml::Table>,
}

/// The `[scenario]` section of the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioMeta {
    /// Display title. Defaults to the folder name.
    pub title: Option<String>,
    /// One-line summary for the library.
    pub summary: Option<String>,
    /// Library tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Rough play length, e.g. `"1-2h"`.
    pub length: Option<String>,
    /// Content rating.
    pub rating: Option<Rating>,
    /// Scenarios this one inherits from, in order (later wins).
    #[serde(default)]
    pub extends: Vec<String>,
}

/// Content rating of a scenario (SPEC §11.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rating {
    /// Suitable for everyone.
    Everyone,
    /// Teen and up.
    Teen,
    /// Adults only.
    Mature,
}

/// Why a scenario folder could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum ScenarioError {
    /// The path does not exist.
    #[error("{0}: no such folder")]
    NotFound(PathBuf),
    /// The path exists but is not a folder.
    #[error("{0}: not a folder (a scenario is a folder)")]
    NotADirectory(PathBuf),
    /// A file or folder could not be read.
    #[error("{path}: {source}")]
    Io {
        /// The path that failed.
        path: PathBuf,
        /// The underlying error.
        source: io::Error,
    },
    /// Walking the folder failed (unreadable folder, bad `.talecraftignore`...).
    #[error("{0}")]
    Walk(String),
    /// `scenario.toml` is not valid.
    #[error("{file}:{line}:{column}: {message}")]
    Manifest {
        /// The manifest path, relative to the scenario root.
        file: String,
        /// 1-based line of the problem.
        line: usize,
        /// 1-based column of the problem, in characters.
        column: usize,
        /// What is wrong.
        message: String,
    },
}

impl Scenario {
    /// Walks a scenario folder and classifies its files.
    ///
    /// Problems that make the scenario unusable are errors. Anything else (skipped
    /// symlinks, unknown manifest sections, a folder with no docs) is a warning in
    /// [`Scenario::warnings`].
    pub fn discover(root: impl AsRef<Path>) -> Result<Self, ScenarioError> {
        let root = root.as_ref().to_path_buf();
        match fs::metadata(&root) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Err(ScenarioError::NotFound(root));
            }
            Err(source) => return Err(ScenarioError::Io { path: root, source }),
            Ok(meta) if !meta.is_dir() => return Err(ScenarioError::NotADirectory(root)),
            Ok(_) => {}
        }

        let mut s = Scenario {
            root: root.clone(),
            manifest: None,
            docs: Vec::new(),
            scripts: Vec::new(),
            walkthroughs: Vec::new(),
            assets: Vec::new(),
            cover: None,
            warnings: Vec::new(),
            errors: Vec::new(),
        };
        let mut has_manifest = false;

        let walker = ignore::WalkBuilder::new(&root)
            .standard_filters(false)
            .follow_links(false)
            .add_custom_ignore_filename(IGNORE_FILE)
            .filter_entry(|entry| entry.depth() == 0 || !is_skipped_name(entry.file_name()))
            .build();

        for entry in walker {
            let entry = entry.map_err(|e| ScenarioError::Walk(e.to_string()))?;
            if entry.depth() == 0 {
                continue;
            }
            let Some(rel) = relative_path(&root, entry.path()) else {
                s.warnings.push(format!(
                    "skipped {}: the path is not valid UTF-8",
                    entry.path().display()
                ));
                continue;
            };
            let Some(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                s.warnings.push(format!(
                    "skipped symlink {rel}: symlinks are never followed"
                ));
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let at_root = entry.depth() == 1;
            match classify(&rel, at_root) {
                Kind::Manifest => has_manifest = true,
                Kind::Doc => match fs::read(entry.path()) {
                    Err(e) => s.errors.push(format!("{rel}: {e}")),
                    Ok(bytes) => match String::from_utf8(bytes) {
                        Err(_) => s.errors.push(format!("{rel}: not valid UTF-8 text")),
                        Ok(text) => match Doc::parse(&rel, &text) {
                            Ok((doc, warnings)) => {
                                s.docs.push(doc);
                                s.warnings.extend(warnings);
                            }
                            Err(e) => s.errors.push(e.to_string()),
                        },
                    },
                },
                Kind::Script => s.scripts.push(rel),
                Kind::Walkthrough => s.walkthroughs.push(rel),
                Kind::Cover => s.cover = Some(rel),
                Kind::Asset => {
                    let size = entry
                        .metadata()
                        .map_err(|e| ScenarioError::Walk(e.to_string()))?
                        .len();
                    let mime = mime_guess::from_path(&rel)
                        .first_or_octet_stream()
                        .essence_str()
                        .to_owned();
                    s.assets.push(Asset {
                        path: rel,
                        mime,
                        size,
                    });
                }
            }
        }

        if has_manifest {
            let (manifest, warnings) = load_manifest(&root)?;
            s.manifest = Some(manifest);
            s.warnings.extend(warnings);
        }
        if s.docs.is_empty() && s.errors.is_empty() {
            s.warnings
                .push("no markdown docs: there is nothing for the narrator to read yet".to_owned());
        }

        s.docs.sort_by(|a, b| a.path.cmp(&b.path));
        s.scripts.sort();
        s.walkthroughs.sort();
        s.assets.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(s)
    }

    /// The display title: the manifest's `title`, or else the folder name.
    pub fn title(&self) -> String {
        self.manifest
            .as_ref()
            .and_then(|m| m.scenario.title.clone())
            .unwrap_or_else(|| {
                self.root
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| self.root.display().to_string())
            })
    }
}

enum Kind {
    Manifest,
    Doc,
    Script,
    Walkthrough,
    Cover,
    Asset,
}

fn is_skipped_name(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    name.starts_with('.') || name.starts_with('_')
}

fn classify(rel: &str, at_root: bool) -> Kind {
    if at_root && rel == MANIFEST_FILE {
        return Kind::Manifest;
    }
    let path = Path::new(rel);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "md" => Kind::Doc,
        "lua" => Kind::Script,
        "walk" => Kind::Walkthrough,
        _ if at_root
            && path.file_stem().is_some_and(|stem| stem == "cover")
            && COVER_EXTENSIONS.contains(&ext.as_str()) =>
        {
            Kind::Cover
        }
        _ => Kind::Asset,
    }
}

/// `root/a/b.md` becomes `a/b.md`, with `/` separators on every platform.
fn relative_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?),
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

fn load_manifest(root: &Path) -> Result<(Manifest, Vec<String>), ScenarioError> {
    let path = root.join(MANIFEST_FILE);
    let text = fs::read_to_string(&path).map_err(|source| ScenarioError::Io {
        path: path.clone(),
        source,
    })?;
    let error = |e: toml::de::Error| {
        let (line, column) = e
            .span()
            .map(|span| line_column(&text, span.start))
            .unwrap_or((1, 1));
        ScenarioError::Manifest {
            file: MANIFEST_FILE.to_owned(),
            line,
            column,
            message: e.message().trim().to_owned(),
        }
    };
    let manifest: Manifest = toml::from_str(&text).map_err(error)?;
    let table: toml::Table = toml::from_str(&text).map_err(error)?;
    let warnings = table
        .keys()
        .filter(|key| !KNOWN_SECTIONS.contains(&key.as_str()))
        .map(|key| {
            format!(
                "{MANIFEST_FILE}: unknown section or key `{key}` is ignored (known: {})",
                KNOWN_SECTIONS.join(", ")
            )
        })
        .collect();
    Ok((manifest, warnings))
}

/// 1-based line and column (in characters) of a byte offset.
fn line_column(text: &str, offset: usize) -> (usize, usize) {
    let before = &text[..offset.min(text.len())];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before[line_start..].chars().count() + 1;
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_column_counts_from_one_in_characters() {
        let text = "a = 1\nbé = 2\n";
        assert_eq!(line_column(text, 0), (1, 1));
        assert_eq!(line_column(text, 6), (2, 1));
        // "bé = " is 6 bytes but 5 characters, so `2` is at column 6.
        assert_eq!(line_column(text, text.find('2').unwrap()), (2, 6));
    }

    #[test]
    fn skipped_names() {
        assert!(is_skipped_name(".git".as_ref()));
        assert!(is_skipped_name("_drafts".as_ref()));
        assert!(!is_skipped_name("story.md".as_ref()));
    }
}
