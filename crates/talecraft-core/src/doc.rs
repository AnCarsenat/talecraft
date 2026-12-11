//! Markdown docs and their optional YAML frontmatter (SPEC §5.1).
//!
//! ```markdown
//! ---
//! kind: character          # what the doc is (guessed from its path if absent)
//! audience: ai             # ai | players | both
//! load: auto               # auto | always | on_demand | keys | when
//! keys: [vex, smuggler]    # lorebook-style trigger words (implies load: keys)
//! when: "flags.met_vex"    # a condition over state (implies load: when)
//! for: [narrator, vex]     # which agents receive it
//! priority: 10             # ordering within a context layer
//! data: { ... }            # structured facts seeded into state
//! ---
//! # Vex
//! A smuggler who owes you a favour...
//! ```
//!
//! Frontmatter is strict: an unknown field is an error, so typos never pass silently.

use std::fmt;
use std::path::Path;

use serde::Deserialize;

/// What a doc is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    /// World background (the default).
    Lore,
    /// Places; its `data:` seeds the rooms mechanic.
    Map,
    /// Objects; its `data:` seeds item definitions.
    Items,
    /// People and creatures; its `data:` seeds NPCs.
    Character,
    /// House rules for the referee and narrator.
    Rules,
    /// Style and behaviour instructions for agents.
    Instructions,
    /// Defines an agent (SPEC §10.2).
    Agent,
    /// Plot beats the director steers toward.
    Beats,
    /// Tiered hints.
    Hints,
    /// A player-facing letter or map shown in the Journal.
    Handout,
    /// Questions asked during character creation.
    CharacterTemplate,
    /// Author notes, never sent to any agent.
    Notes,
}

impl DocKind {
    /// The name used in frontmatter, e.g. `character_template`.
    pub fn as_str(self) -> &'static str {
        match self {
            DocKind::Lore => "lore",
            DocKind::Map => "map",
            DocKind::Items => "items",
            DocKind::Character => "character",
            DocKind::Rules => "rules",
            DocKind::Instructions => "instructions",
            DocKind::Agent => "agent",
            DocKind::Beats => "beats",
            DocKind::Hints => "hints",
            DocKind::Handout => "handout",
            DocKind::CharacterTemplate => "character_template",
            DocKind::Notes => "notes",
        }
    }
}

impl fmt::Display for DocKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Who may see a doc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Audience {
    /// Agents only. Players see it only in context or debug mode.
    Ai,
    /// Players only (the Journal).
    Players,
    /// Both.
    Both,
}

/// When a doc goes into an agent's context (SPEC §14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Load {
    /// Short docs every turn, long docs on demand.
    Auto,
    /// Every turn.
    Always,
    /// Only when an agent reads it (`doc.read`, `doc.search`).
    OnDemand,
    /// When one of its `keys` appears in recent turns.
    Keys,
    /// When its `when` condition holds.
    When,
}

impl fmt::Display for Load {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Load::Auto => "auto",
            Load::Always => "always",
            Load::OnDemand => "on_demand",
            Load::Keys => "keys",
            Load::When => "when",
        })
    }
}

/// Extra frontmatter fields allowed in `kind: agent` docs (SPEC §10.5). Same shape as
/// a Claude Code subagent file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentFields {
    /// Agent name (defaults to the file stem later, in the agents milestone).
    pub name: Option<String>,
    /// When the main agent should use this sub-agent.
    pub description: Option<String>,
    /// Provider profile from the user's config.
    pub profile: Option<String>,
    /// `via_main` (results go back to the main agent; the default) or `direct` (its
    /// lines appear in the transcript under its name).
    pub speaks: Option<String>,
    /// Tool allowlist.
    pub tools: Vec<String>,
    /// Docs in its context.
    pub sees: Vec<String>,
}

/// A parsed markdown doc.
#[derive(Debug, Clone, PartialEq)]
pub struct Doc {
    /// Path relative to the scenario root, with `/` separators.
    pub path: String,
    /// The first `# heading`, or the file stem.
    pub title: String,
    /// What the doc is.
    pub kind: DocKind,
    /// True when `kind` was guessed from the path rather than written.
    pub kind_guessed: bool,
    /// Who may see it.
    pub audience: Audience,
    /// When it is loaded into context.
    pub load: Load,
    /// Trigger words for `load: keys`.
    pub keys: Vec<String>,
    /// Condition for `load: when`.
    pub when: Option<String>,
    /// Agents that receive it (empty means all).
    pub for_agents: Vec<String>,
    /// Ordering within a context layer.
    pub priority: i64,
    /// Structured data seeded into state.
    pub data: Option<serde_json::Value>,
    /// Agent fields, for `kind: agent` docs.
    pub agent: Option<AgentFields>,
    /// The markdown after the frontmatter.
    pub body: String,
    /// The 1-based file line where the body starts.
    pub body_line: usize,
}

/// A doc that cannot be used, with its location.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{path}:{line}:{column}: {message}")]
pub struct DocError {
    /// Path relative to the scenario root.
    pub path: String,
    /// 1-based file line.
    pub line: usize,
    /// 1-based column.
    pub column: usize,
    /// What is wrong.
    pub message: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFrontmatter {
    kind: Option<DocKind>,
    audience: Option<Audience>,
    load: Option<Load>,
    keys: Option<Vec<String>>,
    when: Option<String>,
    #[serde(rename = "for")]
    for_agents: Option<Vec<String>>,
    priority: Option<i64>,
    data: Option<serde_json::Value>,
    // Agent-only fields; rejected on other kinds after parsing.
    name: Option<String>,
    description: Option<String>,
    profile: Option<String>,
    speaks: Option<String>,
    tools: Option<Vec<String>>,
    sees: Option<Vec<String>>,
}

const AGENT_ONLY_FIELDS: [&str; 6] = ["name", "description", "profile", "speaks", "tools", "sees"];

impl Doc {
    /// Parses a doc. `path` is relative to the scenario root and is used for kind
    /// guessing, the fallback title, and error messages.
    ///
    /// Returns the doc and any warnings (settings that are allowed but have no effect).
    pub fn parse(path: &str, text: &str) -> Result<(Doc, Vec<String>), DocError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let error = |line: usize, column: usize, message: String| DocError {
            path: path.to_owned(),
            line,
            column,
            message,
        };

        let split = split_frontmatter(text).map_err(|()| {
            error(
                1,
                1,
                "frontmatter opened with `---` on line 1 has no closing `---` line".to_owned(),
            )
        })?;
        let (yaml, body, body_line) = match split {
            Some(parts) => parts,
            None => ("", text, 1),
        };

        let raw: RawFrontmatter = if yaml.trim().is_empty() {
            RawFrontmatter::default()
        } else {
            serde_saphyr::from_str(yaml).map_err(|e| {
                let (line, column) = e
                    .location()
                    .map(|l| (l.line() as usize + 1, l.column() as usize))
                    .unwrap_or((2, 1));
                error(line, column, yaml_message(&e))
            })?
        };
        // Line of a top-level key in the file (frontmatter starts on line 2).
        let key_line = |key: &str| {
            yaml.lines()
                .position(|l| l.trim_end().starts_with(&format!("{key}:")))
                .map_or(1, |i| i + 2)
        };

        let mut warnings = Vec::new();
        let (kind, kind_guessed) = match raw.kind {
            Some(kind) => (kind, false),
            None => (guess_kind(path), true),
        };

        if kind != DocKind::Agent {
            let present = [
                raw.name.is_some(),
                raw.description.is_some(),
                raw.profile.is_some(),
                raw.speaks.is_some(),
                raw.tools.is_some(),
                raw.sees.is_some(),
            ];
            if let Some(i) = present.iter().position(|p| *p) {
                let field = AGENT_ONLY_FIELDS[i];
                return Err(error(
                    key_line(field),
                    1,
                    format!(
                        "`{field}` is only allowed in agent docs (`kind: agent`); this doc is `{kind}`"
                    ),
                ));
            }
        }

        let keys = raw.keys.unwrap_or_default();
        let load = match raw.load {
            Some(load) => load,
            None if !keys.is_empty() => Load::Keys,
            None if raw.when.is_some() => Load::When,
            None => Load::Auto,
        };
        if load == Load::Keys && keys.is_empty() {
            return Err(error(
                key_line("load"),
                1,
                "`load: keys` needs a non-empty `keys: [...]` list of trigger words".to_owned(),
            ));
        }
        if load == Load::When && raw.when.is_none() {
            return Err(error(
                key_line("load"),
                1,
                "`load: when` needs a `when: \"...\"` condition".to_owned(),
            ));
        }
        if load != Load::Keys && !keys.is_empty() {
            warnings.push(format!(
                "{path}:{}: `keys` has no effect with `load: {load}`",
                key_line("keys")
            ));
        }
        if load != Load::When && raw.when.is_some() {
            warnings.push(format!(
                "{path}:{}: `when` has no effect with `load: {load}`",
                key_line("when")
            ));
        }

        let audience = raw.audience.unwrap_or(if kind == DocKind::Handout {
            Audience::Players
        } else {
            Audience::Ai
        });

        let agent = (kind == DocKind::Agent).then(|| AgentFields {
            name: raw.name,
            description: raw.description,
            profile: raw.profile,
            speaks: raw.speaks,
            tools: raw.tools.unwrap_or_default(),
            sees: raw.sees.unwrap_or_default(),
        });

        let doc = Doc {
            path: path.to_owned(),
            title: title(body).unwrap_or_else(|| file_stem(path)),
            kind,
            kind_guessed,
            audience,
            load,
            keys,
            when: raw.when,
            for_agents: raw.for_agents.unwrap_or_default(),
            priority: raw.priority.unwrap_or(0),
            data: raw.data,
            agent,
            body: body.to_owned(),
            body_line,
        };
        Ok((doc, warnings))
    }
}

/// Splits `---\n<yaml>---\n<body>`.
///
/// Returns `Ok(None)` when the doc has no frontmatter, `Err(())` when the frontmatter is
/// never closed, and otherwise the YAML, the body and the body's 1-based line.
fn split_frontmatter(text: &str) -> Result<Option<(&str, &str, usize)>, ()> {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return Ok(None);
    };
    let mut offset = 0;
    for (i, line) in rest.split_inclusive('\n').enumerate() {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            let yaml = &rest[..offset];
            let body = &rest[offset + line.len()..];
            // Line 1 is the opening `---`, then the YAML lines, then the closing `---`.
            return Ok(Some((yaml, body, i + 3)));
        }
        offset += line.len();
    }
    Err(())
}

/// serde-saphyr renders `error: line L column C: message`; keep only the message,
/// since we report the location ourselves (shifted by the opening `---`).
fn yaml_message(e: &serde_saphyr::Error) -> String {
    let rendered = e.without_snippet().to_string();
    let first = rendered.lines().next().unwrap_or_default();
    let first = first.strip_prefix("error: ").unwrap_or(first);
    match first.strip_prefix("line ").and_then(|r| r.split_once(": ")) {
        Some((_location, message)) => message.trim().to_owned(),
        None => first.trim().to_owned(),
    }
}

fn guess_kind(path: &str) -> DocKind {
    let stem = file_stem(path).to_ascii_lowercase();
    let by_name = match stem.as_str() {
        "map" | "maps" => Some(DocKind::Map),
        "items" | "item" => Some(DocKind::Items),
        "hints" | "hint" => Some(DocKind::Hints),
        "beats" => Some(DocKind::Beats),
        "rules" => Some(DocKind::Rules),
        "notes" => Some(DocKind::Notes),
        _ => None,
    };
    if let Some(kind) = by_name {
        return kind;
    }
    let folder = path
        .rsplit_once('/')
        .and_then(|(dir, _)| dir.rsplit('/').next())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match folder.as_str() {
        "characters" | "npcs" => DocKind::Character,
        "agents" => DocKind::Agent,
        "handouts" => DocKind::Handout,
        "ai" | "instructions" => DocKind::Instructions,
        "notes" => DocKind::Notes,
        _ => DocKind::Lore,
    }
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_owned())
}

/// The first ATX level-1 heading (`# Title`).
fn title(body: &str) -> Option<String> {
    body.lines()
        .map(|l| l.trim_end_matches('\r'))
        .find_map(|l| l.strip_prefix("# "))
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
}
