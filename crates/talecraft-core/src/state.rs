//! The game state store.
//!
//! State is a JSON tree, so scripts and mechanics can add fields of their own:
//!
//! ```json
//! { "world": { "rooms": {...}, "items": {...}, "flags": {...} },
//!   "players": { "ana": { "inventory": {...} } } }
//! ```
//!
//! Paths are [JSON Pointers](https://www.rfc-editor.org/rfc/rfc6901) such as
//! `/world/rooms/hall/dark`. Only paths under `/world/...` and `/players/...` can be
//! changed; the root and those two containers are fixed.
//!
//! Every write returns a [`Change`] that can be [reverted](State::revert) and
//! [re-applied](State::apply) exactly. Undo, branches and the event log are built on
//! that. Object keys are kept sorted, so the same state always serializes the same way.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::map::Entry;
use serde_json::{Map, Value};

use crate::doc::Doc;

/// The two top-level containers. Everything else under the root is off limits.
pub const TOP_LEVEL: [&str; 2] = ["world", "players"];

/// The whole game state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Value", into = "Value")]
pub struct State {
    root: Value,
}

/// One reversible write: at `path`, the value went from `before` to `after`.
///
/// `None` means "absent". When a write creates missing parent objects, the change is
/// recorded at the highest created parent, so reverting it removes them all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// JSON Pointer of the changed value.
    pub path: String,
    /// The value before the write, if there was one.
    pub before: Option<Value>,
    /// The value after the write, if there is one.
    pub after: Option<Value>,
}

/// A rejected state operation. The state is never modified when one is returned.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StateError {
    /// The path is not a JSON Pointer.
    #[error("`{0}` is not a state path: paths are JSON Pointers like `/world/rooms/hall`")]
    BadPath(String),
    /// The path is the root, a top-level container, or outside them.
    #[error("`{0}` cannot be changed: only paths under /world/... and /players/... can")]
    Protected(String),
    /// A parent on the way is not an object.
    #[error("cannot write `{path}`: `{parent}` is not an object")]
    NotAnObject {
        /// The path being written.
        path: String,
        /// The parent that blocks it.
        parent: String,
    },
    /// The path (or its parent) does not exist.
    #[error("`{0}` does not exist")]
    Missing(String),
}

/// A problem found while seeding state from docs.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SeedError {
    /// Two docs give different values for the same path.
    #[error("{path}: set by {first} and again, differently, by {second}")]
    Clash {
        /// The contested path.
        path: String,
        /// The doc that set it first.
        first: String,
        /// The doc that tried to change it.
        second: String,
    },
    /// A doc's `data:` is not a map.
    #[error("{doc}: `data:` must be a map of keys (for example `rooms: {{...}}`)")]
    NotAMap {
        /// The doc's path.
        doc: String,
    },
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    /// An empty state: `{"world": {}, "players": {}}`.
    pub fn new() -> Self {
        let mut root = Map::new();
        for key in TOP_LEVEL {
            root.insert(key.to_owned(), Value::Object(Map::new()));
        }
        State {
            root: Value::Object(root),
        }
    }

    /// Builds the starting state from the docs' `data:` blocks, deep-merged into
    /// `/world` in the order given.
    ///
    /// Maps from different docs combine. The same value given twice is fine. Different
    /// values for the same path are a [`SeedError::Clash`]. Every problem is reported.
    pub fn seed(docs: &[Doc]) -> Result<State, Vec<SeedError>> {
        let mut world = Map::new();
        let mut origins = BTreeMap::new();
        let mut errors = Vec::new();
        for doc in docs {
            match &doc.data {
                None => {}
                Some(Value::Object(data)) => {
                    merge(
                        &mut world,
                        data,
                        "/world",
                        &doc.path,
                        &mut origins,
                        &mut errors,
                    );
                }
                Some(_) => errors.push(SeedError::NotAMap {
                    doc: doc.path.clone(),
                }),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut state = State::new();
        if let Value::Object(root) = &mut state.root {
            root.insert("world".to_owned(), Value::Object(world));
        }
        Ok(state)
    }

    /// The value at `path`, if any. `""` is the whole state.
    pub fn get(&self, path: &str) -> Option<&Value> {
        self.root.pointer(path)
    }

    /// The whole state as JSON.
    pub fn to_json(&self) -> Value {
        self.root.clone()
    }

    /// Writes `value` at `path`, creating missing parent objects.
    pub fn set(&mut self, path: &str, value: Value) -> Result<Change, StateError> {
        let segments = writable_segments(path)?;
        let (parents, last) = segments.split_at(segments.len() - 1);
        let mut current = &mut self.root;
        for (i, segment) in parents.iter().enumerate() {
            let Value::Object(map) = current else {
                return Err(StateError::NotAnObject {
                    path: path.to_owned(),
                    parent: pointer(&segments[..i]),
                });
            };
            match map.entry(segment.clone()) {
                Entry::Vacant(slot) => {
                    let subtree = nest(&segments[i + 1..], value);
                    slot.insert(subtree.clone());
                    return Ok(Change {
                        path: pointer(&segments[..=i]),
                        before: None,
                        after: Some(subtree),
                    });
                }
                Entry::Occupied(slot) => current = slot.into_mut(),
            }
        }
        let Value::Object(map) = current else {
            return Err(StateError::NotAnObject {
                path: path.to_owned(),
                parent: pointer(parents),
            });
        };
        let before = map.insert(last[0].clone(), value.clone());
        Ok(Change {
            path: path.to_owned(),
            before,
            after: Some(value),
        })
    }

    /// Removes the value at `path`.
    pub fn remove(&mut self, path: &str) -> Result<Change, StateError> {
        let before = self.write_exact(path, None)?;
        Ok(Change {
            path: path.to_owned(),
            before,
            after: None,
        })
    }

    /// Re-applies a change (redo).
    pub fn apply(&mut self, change: &Change) -> Result<(), StateError> {
        self.write_exact(&change.path, change.after.clone())
            .map(|_| ())
    }

    /// Undoes a change.
    pub fn revert(&mut self, change: &Change) -> Result<(), StateError> {
        self.write_exact(&change.path, change.before.clone())
            .map(|_| ())
    }

    /// Sets (`Some`) or removes (`None`) the value at `path`. Parents must exist.
    /// Returns the previous value.
    fn write_exact(
        &mut self,
        path: &str,
        value: Option<Value>,
    ) -> Result<Option<Value>, StateError> {
        let segments = writable_segments(path)?;
        let (parents, last) = segments.split_at(segments.len() - 1);
        let parent = self
            .root
            .pointer_mut(&pointer(parents))
            .ok_or_else(|| StateError::Missing(pointer(parents)))?;
        let Value::Object(map) = parent else {
            return Err(StateError::NotAnObject {
                path: path.to_owned(),
                parent: pointer(parents),
            });
        };
        match value {
            Some(value) => Ok(map.insert(last[0].clone(), value)),
            None => map
                .remove(&last[0])
                .map(Some)
                .ok_or_else(|| StateError::Missing(path.to_owned())),
        }
    }
}

impl From<State> for Value {
    fn from(state: State) -> Self {
        state.root
    }
}

impl TryFrom<Value> for State {
    type Error = String;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        let Value::Object(root) = &value else {
            return Err("game state must be a JSON object".to_owned());
        };
        if let Some(key) = root.keys().find(|k| !TOP_LEVEL.contains(&k.as_str())) {
            return Err(format!("unexpected top-level key `{key}` in game state"));
        }
        for key in TOP_LEVEL {
            if !matches!(root.get(key), Some(Value::Object(_))) {
                return Err(format!("game state needs an object at `/{key}`"));
            }
        }
        Ok(State { root: value })
    }
}

/// Splits and validates a writable path: at least two segments, the first being a
/// top-level container.
fn writable_segments(path: &str) -> Result<Vec<String>, StateError> {
    if path.is_empty() {
        return Err(StateError::Protected(path.to_owned()));
    }
    let Some(rest) = path.strip_prefix('/') else {
        return Err(StateError::BadPath(path.to_owned()));
    };
    let segments: Vec<String> = rest
        .split('/')
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect();
    if segments.len() < 2 || !TOP_LEVEL.contains(&segments[0].as_str()) {
        return Err(StateError::Protected(path.to_owned()));
    }
    Ok(segments)
}

/// Joins segments back into a JSON Pointer, escaping `~` and `/`.
fn pointer(segments: &[String]) -> String {
    segments
        .iter()
        .map(|s| format!("/{}", s.replace('~', "~0").replace('/', "~1")))
        .collect()
}

/// `["a", "b"]` and `v` give `{"a": {"b": v}}`.
fn nest(segments: &[String], value: Value) -> Value {
    segments.iter().rev().fold(value, |inner, key| {
        let mut map = Map::new();
        map.insert(key.clone(), inner);
        Value::Object(map)
    })
}

fn merge(
    target: &mut Map<String, Value>,
    source: &Map<String, Value>,
    base: &str,
    doc: &str,
    origins: &mut BTreeMap<String, String>,
    errors: &mut Vec<SeedError>,
) {
    for (key, value) in source {
        let path = format!("{base}/{}", key.replace('~', "~0").replace('/', "~1"));
        match target.get_mut(key) {
            None => {
                target.insert(key.clone(), value.clone());
                origins.insert(path, doc.to_owned());
            }
            Some(Value::Object(existing)) if value.is_object() => {
                if let Value::Object(incoming) = value {
                    merge(existing, incoming, &path, doc, origins, errors);
                }
            }
            Some(existing) if existing == value => {}
            Some(_) => errors.push(SeedError::Clash {
                first: origin_of(origins, &path),
                path,
                second: doc.to_owned(),
            }),
        }
    }
}

/// The doc that set `path` or its nearest recorded ancestor.
fn origin_of(origins: &BTreeMap<String, String>, path: &str) -> String {
    let mut candidate = path;
    loop {
        if let Some(doc) = origins.get(candidate) {
            return doc.clone();
        }
        match candidate.rfind('/') {
            Some(0) | None => return "an earlier doc".to_owned(),
            Some(i) => candidate = &candidate[..i],
        }
    }
}
