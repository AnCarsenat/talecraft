//! Turning an open game into a scenario: its world, its notes and its title as files.

use std::fs;
use std::path::Path;

use serde_json::Value;
use talecraft_core::scenario::Scenario;
use talecraft_core::state::State;
use talecraft_core::walk::PLAYER;

/// What belongs to this one game, or is written elsewhere.
const NOT_WORLD: [&str; 4] = ["scripts", "seed", "open", "title"];
const WORLD: &str = "world.md";
const NOTES: &str = "about.md";

/// Writes an open game's world (and the narrator's notes, if it gave any) into its
/// scenario, as it is now. Returns the files written. Its scripts are the caller's.
pub(crate) fn write(
    folder: &Path,
    title: &str,
    state: &State,
    notes: Option<&str>,
) -> Result<Vec<String>, String> {
    let put = |file: &str, text: &str| {
        let path = folder.join(file);
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    };
    let mut written = Vec::new();
    // An author's own docs hold the world then, and two can't say different things.
    let scenario = Scenario::discover(folder).map_err(|e| e.to_string())?;
    let theirs = |doc: &&talecraft_core::doc::Doc| {
        let only_open = doc.data.as_ref().is_some_and(|data| {
            serde_json::to_value(data)
                .is_ok_and(|data| data.as_object().is_some_and(|d| d.keys().eq(["open"])))
        });
        doc.path != WORLD && doc.data.is_some() && !only_open
    };
    if !scenario.docs.iter().any(|doc| theirs(&doc)) {
        let json = serde_json::to_string_pretty(&world(state)).map_err(|e| e.to_string())?;
        // JSON is YAML, as long as it is indented.
        let json = json.replace('\n', "\n  ");
        let text = format!("---\ndata:\n  {json}\n---\n# World\n");
        put(WORLD, &text)?;
        written.push(WORLD.to_owned());
    }
    if let Some(notes) = notes {
        put(
            NOTES,
            &format!("# About this scenario\n\n{}\n", notes.trim()),
        )?;
        written.push(NOTES.to_owned());
    }
    let path = folder.join("scenario.toml");
    let failed = |e: String| format!("{}: {e}", path.display());
    let text = fs::read_to_string(&path).unwrap_or_default();
    let mut manifest: toml::Table = text.parse().map_err(|e| failed(format!("{e}")))?;
    let section = manifest
        .entry("scenario")
        .or_insert_with(|| toml::Table::new().into());
    if let toml::Value::Table(scenario) = section {
        scenario.insert("title".to_owned(), title.into());
        if let Some(toml::Value::Array(tags)) = scenario.get_mut("tags") {
            tags.retain(|tag| tag.as_str() != Some(crate::OPEN_TAG));
        }
    }
    fs::write(&path, manifest.to_string()).map_err(|e| failed(e.to_string()))?;
    Ok(written)
}

/// The world a new game of it begins with: this one's, with the player where they are and
/// what they carry lying there.
fn world(state: &State) -> Value {
    let mut world = state.get("/world").cloned().unwrap_or_default();
    let Some(fields) = world.as_object_mut() else {
        return world;
    };
    for key in NOT_WORLD {
        fields.remove(key);
    }
    let at = state.get(&format!("/players/{PLAYER}/location"));
    if let Some(here) = at.and_then(Value::as_str) {
        fields.insert("start".to_owned(), here.into());
        let carried = state.get(&format!("/players/{PLAYER}/inventory"));
        let carried = carried.and_then(Value::as_array).cloned();
        if let (Some(carried), Some(room)) = (
            carried.filter(|items| !items.is_empty()),
            world.pointer_mut(&format!("/rooms/{here}")),
        ) {
            let mut items = room["items"].as_array().cloned().unwrap_or_default();
            items.extend(carried);
            room["items"] = items.into();
        }
    }
    world
}
