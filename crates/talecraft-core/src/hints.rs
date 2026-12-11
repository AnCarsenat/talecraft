//! Tiered hints (SPEC §11.3), Invisiclues style: each `## heading` in a `kind: hints`
//! doc is a puzzle, and its numbered list holds hints from gentle to explicit.
//!
//! ```markdown
//! ## It's too dark in the hall
//! 1. You saw something at the cave mouth that could help.
//! 2. Take the lamp.
//! 3. `/take lamp`, then `/light lamp`.
//! ```

use crate::doc::{Doc, DocKind};

/// One puzzle and its hints, gentlest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Puzzle {
    /// The `##` heading.
    pub title: String,
    /// The numbered hints, in order.
    pub tiers: Vec<String>,
}

/// The puzzles of every `kind: hints` doc, in order.
pub fn parse(docs: &[Doc]) -> Vec<Puzzle> {
    let mut puzzles: Vec<Puzzle> = Vec::new();
    for doc in docs.iter().filter(|d| d.kind == DocKind::Hints) {
        for line in doc.body.lines().map(str::trim) {
            if let Some(title) = line.strip_prefix("## ") {
                puzzles.push(Puzzle {
                    title: title.trim().to_owned(),
                    tiers: Vec::new(),
                });
            } else if let Some(hint) = numbered(line)
                && let Some(puzzle) = puzzles.last_mut()
            {
                puzzle.tiers.push(hint.to_owned());
            }
        }
    }
    puzzles.retain(|p| !p.tiers.is_empty());
    puzzles
}

/// `"2. Take the lamp."` gives `"Take the lamp."`.
fn numbered(line: &str) -> Option<&str> {
    let (number, rest) = line.split_once(". ")?;
    (!number.is_empty() && number.chars().all(|c| c.is_ascii_digit())).then(|| rest.trim())
}
