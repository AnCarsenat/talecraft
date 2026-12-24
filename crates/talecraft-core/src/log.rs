//! The event log: every turn that changes the game, as a tree of branches (SPEC §18).
//!
//! A turn records who did what, the reply, and the state [`Change`]s it made. The log
//! never forgets: undoing moves the head back (reverting the changes), and new input
//! after an undo starts a new branch next to the old one. Switching branches reverts
//! back to the common ancestor, then re-applies the other branch.

use serde::{Deserialize, Serialize};

use crate::state::{Change, State, StateError};

/// One logged turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    /// Position in the log (stable).
    pub id: usize,
    /// The turn before it on its branch.
    pub parent: Option<usize>,
    /// Who played it.
    pub player: String,
    /// The line as typed.
    pub input: String,
    /// The reply shown.
    pub output: String,
    /// The state changes, in order.
    pub changes: Vec<Change>,
    /// Notes of the story up to and including this turn, where the narrator made some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// The tree of turns, and where the game currently is in it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Log {
    turns: Vec<Turn>,
    head: Option<usize>,
    /// How the game's pictures look. Not part of the story: undo leaves it.
    #[serde(default, skip_serializing_if = "Art::is_empty")]
    art: Art,
}

/// How a game's pictures look, so that they look like one game: a style, and how each
/// person and place that comes up looks. Chosen once, then reused.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Art {
    /// Medium, line, palette, mood: one line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub style: String,
    /// What each one looks like, by the name the game uses.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub looks: std::collections::BTreeMap<String, String>,
}

impl Art {
    /// Whether nothing was chosen yet.
    pub fn is_empty(&self) -> bool {
        self.style.is_empty() && self.looks.is_empty()
    }
}

impl Log {
    /// How the game's pictures look.
    pub fn art(&self) -> &Art {
        &self.art
    }

    /// How the game's pictures look, to change it.
    pub fn art_mut(&mut self) -> &mut Art {
        &mut self.art
    }

    /// Number of turns on all branches.
    pub fn len(&self) -> usize {
        self.turns.len()
    }

    /// Whether nothing has been logged yet.
    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    /// The current turn, if any.
    pub fn head(&self) -> Option<&Turn> {
        self.head.map(|id| &self.turns[id])
    }

    /// Whether everything in `other` is in this log too: it is the same game, played on.
    pub fn contains(&self, other: &Log) -> bool {
        let same = |(a, b): (&Turn, &Turn)| {
            (a.parent, &a.input, &a.output) == (b.parent, &b.input, &b.output)
        };
        other.turns.len() <= self.turns.len() && self.turns.iter().zip(&other.turns).all(same)
    }

    /// A turn by id.
    pub fn get(&self, id: usize) -> Option<&Turn> {
        self.turns.get(id)
    }

    /// Adds a turn after the head and makes it the head. Returns its id.
    pub fn record(
        &mut self,
        player: &str,
        input: &str,
        output: &str,
        changes: Vec<Change>,
    ) -> usize {
        let id = self.turns.len();
        self.turns.push(Turn {
            id,
            parent: self.head,
            player: player.to_owned(),
            input: input.to_owned(),
            output: output.to_owned(),
            changes,
            summary: None,
        });
        self.head = Some(id);
        id
    }

    /// Keeps notes of the story up to and including a turn.
    pub fn summarize(&mut self, id: usize, notes: String) {
        if let Some(turn) = self.turns.get_mut(id) {
            turn.summary = Some(notes);
        }
    }

    /// The newest notes on the current branch, and the turn they reach up to.
    pub fn summary(&self) -> Option<(&Turn, &str)> {
        let branch = self.current_branch().into_iter().rev();
        branch
            .filter_map(|turn| Some((turn, turn.summary.as_deref()?)))
            .next()
    }

    /// Adds to the head turn instead of starting a new one. Writes to the same place
    /// become one, so a long stretch of playing stays small.
    pub fn extend_head(&mut self, output: &str, changes: Vec<Change>) {
        let Some(turn) = self.head.map(|id| &mut self.turns[id]) else {
            return;
        };
        if !output.is_empty() {
            output.clone_into(&mut turn.output);
        }
        for change in changes {
            let related = |other: &Change| {
                let inside =
                    |a: &str, b: &str| a.strip_prefix(b).is_some_and(|rest| rest.starts_with('/'));
                other.path == change.path
                    || inside(&other.path, &change.path)
                    || inside(&change.path, &other.path)
            };
            // Only with the last change that touched the place: order matters otherwise.
            match turn.changes.iter_mut().rev().find(|other| related(other)) {
                Some(last) if last.path == change.path => last.after = change.after,
                _ => turn.changes.push(change),
            }
        }
    }

    /// Reverts the head turn and moves the head to its parent. Returns the undone turn's
    /// input, or `None` when there is nothing to undo.
    pub fn undo(&mut self, state: &mut State) -> Result<Option<String>, StateError> {
        let Some(id) = self.head else {
            return Ok(None);
        };
        revert_turn(state, &self.turns[id])?;
        self.head = self.turns[id].parent;
        Ok(Some(self.turns[id].input.clone()))
    }

    /// The turns from the start to the head, in order.
    pub fn current_branch(&self) -> Vec<&Turn> {
        self.path_to(self.head)
            .into_iter()
            .map(|id| &self.turns[id])
            .collect()
    }

    /// The turns that follow `parent` (`None`: the first turns), one per branch.
    pub fn children(&self, parent: Option<usize>) -> Vec<&Turn> {
        self.turns.iter().filter(|t| t.parent == parent).collect()
    }

    /// Moves the game to another point in the tree (`None`: before the first turn).
    pub fn switch_to(
        &mut self,
        state: &mut State,
        target: Option<usize>,
    ) -> Result<(), StateError> {
        let from = self.path_to(self.head);
        let to = self.path_to(target);
        let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
        for &id in from[common..].iter().rev() {
            revert_turn(state, &self.turns[id])?;
        }
        for &id in &to[common..] {
            for change in &self.turns[id].changes {
                state.apply(change)?;
            }
        }
        self.head = target;
        Ok(())
    }

    /// Ids from the root to `id`, in order.
    fn path_to(&self, id: Option<usize>) -> Vec<usize> {
        let mut path = Vec::new();
        let mut current = id;
        while let Some(i) = current {
            path.push(i);
            current = self.turns[i].parent;
        }
        path.reverse();
        path
    }
}

fn revert_turn(state: &mut State, turn: &Turn) -> Result<(), StateError> {
    for change in turn.changes.iter().rev() {
        state.revert(change)?;
    }
    Ok(())
}
