//! Improvise: the narrator builds a whole scenario from a premise (or invents one),
//! through a `create_scenario` tool. The result is checked (exits lead to real rooms,
//! items exist, the start room exists), mistakes go back to the model to fix, and the
//! scenario is written as an ordinary folder: it can be played, saved, edited and
//! reloaded like any other.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use talecraft_core::doc::Doc;
use talecraft_core::game::Game;
use talecraft_core::live::ScriptHost;
use talecraft_core::state::State;
use talecraft_script::rules;

use crate::chat::{ChatRequest, Message, ToolSpec};
use crate::provider::Provider;

/// How many times the model may try before giving up.
const ATTEMPTS: usize = 5;

/// A scenario the narrator built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// Its title.
    pub title: String,
    /// Its folder.
    pub path: PathBuf,
}

const SYSTEM: &str = "You design scenarios for Talecraft, a text adventure where an AI \
narrates and a game engine keeps the rules. Build one complete, playable scenario by calling \
create_scenario exactly once.\n\
\n\
Guidelines:\n\
- 3 to 8 rooms, a clear goal the player can reach, and at least one small puzzle (an item \
that opens a way, a light for a dark room, a person who wants something).\n\
- Room and item ids are short lowercase words joined by underscores, e.g. cellar_door.\n\
- Exits map a name to a room id. Name an exit the way someone standing there would say it: \
usually the place it leads to, as a short id (field, bridge, trail, kitchen, upstairs), so \
that the player knows where they are going. Use compass directions only where finding the way \
is part of the game (a maze, a wilderness, a dungeon to map). up, down, in and out are fine \
anywhere. Make exits two-way unless a one-way passage is part of the story.\n\
- For every exit, `ways` gives a short phrase saying where it goes, starting with a \
preposition. For a named exit it stands alone, so it must contain the place: `\"field\": \
\"to the field of stones\"`, `\"bridge\": \"towards the bridge, where the old woman sits\"`. \
The player sees \"You can go to the field of stones; or towards the bridge, where the old \
woman sits\". A direction is named first: `\"down\": \"through the hatch\"` reads \"down, \
through the hatch\". A room's `desc` must not name \
a compass direction (north, south, east, west, ...) unless the room has that exit.\n\
- A room's `items` lists the ids of items lying there at the start. Every item must be \
described under `items`. Set `portable: false` for things that can't be carried, \
`light: true` for light sources, and `dark: true` on rooms that need light.\n\
- `story` is markdown for the narrator: premise, tone, the goal, the people in it and what \
they want, and secrets the player should discover. It is never shown to the player as is.\n\
- The game has no commands of its own: the scenario's scripts define every one. `rules` \
lists the standard scripts it uses: `rooms` (/look, /exits, /go, /travel), `inventory` \
(/inventory, /take, /drop, /examine), `light` (/light, /extinguish) and `time` (/wait, for \
mechanics where time matters). Choose those the story needs. If one of their commands should \
work differently, leave that rule out and write the commands as a mechanic.\n\
- `mechanics` are the other rules the game itself must enforce, as Lua scripts by name. What is \
only in `story` can be walked around: if someone blocks a bridge, a door is locked, an item \
does something, or the story has danger, money, time or magic, write it as a mechanic. When \
words should solve it (convincing a guard), guard the way with a mixin and give the narrator \
a tool that opens it, and say in `story` when to use that tool. Leave `mechanics` empty only \
if nothing needs enforcing. The player must always be able to reach the goal.\n\
- Make it original, with a strong sense of place.\n\
\n\
How to write mechanics:\n";

/// Starts a script host for a trial game, e.g. `|| Box::new(LuaHost)`.
pub type HostFactory = fn() -> Box<dyn ScriptHost>;

fn spec() -> ToolSpec {
    ToolSpec {
        name: "create_scenario".to_owned(),
        description: "Create the scenario: its title, story notes and world.".to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "summary": { "type": "string", "description": "One line, for the library." },
                "story": { "type": "string", "description": "Markdown notes for the narrator." },
                "start": { "type": "string", "description": "The room id the player starts in." },
                "rooms": {
                    "type": "object",
                    "additionalProperties": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "desc": { "type": "string" },
                            "exits": { "type": "object", "additionalProperties": { "type": "string" } },
                            "ways": {
                                "type": "object",
                                "additionalProperties": { "type": "string" },
                                "description": "Per exit direction: how that way looks, e.g. through a low arch",
                            },
                            "items": { "type": "array", "items": { "type": "string" } },
                            "dark": { "type": "boolean" },
                        },
                        "required": ["name", "desc", "exits", "ways"],
                    },
                },
                "rules": {
                    "type": "array",
                    "items": { "type": "string", "enum": rules::ALL.map(|rule| rule.name) },
                    "description": "The standard rules this scenario uses.",
                },
                "mechanics": {
                    "type": "object",
                    "additionalProperties": { "type": "string" },
                    "description": "Rules the game enforces: name (lowercase) to its whole Lua script. {} if none.",
                },
                "items": {
                    "type": "object",
                    "additionalProperties": {
                        "type": "object",
                        "properties": {
                            "name": { "type": "string" },
                            "desc": { "type": "string" },
                            "aliases": { "type": "array", "items": { "type": "string" } },
                            "portable": { "type": "boolean" },
                            "light": { "type": "boolean" },
                        },
                        "required": ["name", "desc"],
                    },
                },
            },
            "required": ["title", "summary", "story", "start", "rooms", "items", "rules", "mechanics"],
        }),
    }
}

/// Asks the narrator's model to build a scenario from `premise` (empty: it invents
/// one), checks it, and writes it into a new folder under `scenarios`. Its mechanics are
/// tried in a game of their own (on `host`) first.
pub async fn build_scenario(
    provider: &Provider,
    premise: &str,
    scenarios: &Path,
    host: HostFactory,
) -> Result<Built, String> {
    let ask = if premise.trim().is_empty() {
        "Surprise me: invent an original premise and build it.".to_owned()
    } else {
        format!("Build a scenario from this premise: {}", premise.trim())
    };
    let system = format!("{SYSTEM}{}", crate::agent::SCRIPTING);
    let mut messages = vec![Message::system(system), Message::user(ask)];
    let mut last_problem = String::from("it never called create_scenario");
    for _ in 0..ATTEMPTS {
        let request = ChatRequest {
            messages: messages.clone(),
            tools: vec![spec()],
            max_tokens: None,
            temperature: None,
            conversation: None,
        };
        let response = provider.chat(&request).await.map_err(|e| e.to_string())?;
        let Some(call) = response
            .tool_calls
            .iter()
            .find(|c| c.name == "create_scenario")
            .cloned()
        else {
            messages.push(Message::from_response(&response));
            messages.push(Message::user(
                "Call create_scenario now, with the whole scenario.",
            ));
            continue;
        };
        messages.push(Message::from_response(&response));
        let world: Value = serde_json::from_str(&call.arguments).unwrap_or(Value::Null);
        let mut problems = check(&world);
        if problems.is_empty() {
            problems = check_mechanics(&world, host);
        }
        if problems.is_empty() {
            return write(&world, premise, scenarios);
        }
        last_problem = problems.join("; ");
        messages.push(Message::tool_error(
            call.id.clone(),
            format!(
                "error: fix these and call create_scenario again with the whole scenario: {last_problem}"
            ),
        ));
    }
    Err(format!(
        "the narrator didn't build a playable scenario ({last_problem}). Try again, or give a \
         simpler premise."
    ))
}

/// What's wrong with a scenario, if anything.
fn check(world: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let text = |key: &str| {
        world
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    if text("title").is_empty() {
        problems.push("`title` is missing".to_owned());
    }
    let empty = serde_json::Map::new();
    let rooms = world
        .get("rooms")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let items = world
        .get("items")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    if rooms.is_empty() {
        problems.push("there are no `rooms`".to_owned());
    }
    let start = text("start");
    if !rooms.contains_key(&start) {
        problems.push(format!("the start room `{start}` is not in `rooms`"));
    }
    let id_ok = |id: &str| {
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    for id in rooms.keys().chain(items.keys()) {
        if !id_ok(id) {
            problems.push(format!(
                "`{id}` is not a valid id (lowercase letters, digits, _)"
            ));
        }
    }
    for (id, room) in rooms {
        if let Some(exits) = room.get("exits").and_then(Value::as_object) {
            for (direction, to) in exits {
                let to = to.as_str().unwrap_or("");
                if !rooms.contains_key(to) {
                    problems.push(format!(
                        "room `{id}` exit `{direction}` leads to `{to}`, which is not in `rooms`"
                    ));
                }
            }
        }
        let ways = room.get("ways").and_then(Value::as_object);
        let exits = room.get("exits").and_then(Value::as_object);
        for direction in exits.into_iter().flatten().map(|(d, _)| d) {
            let described = ways
                .and_then(|w| w.get(direction))
                .and_then(Value::as_str)
                .is_some_and(|t| !t.trim().is_empty());
            if !described {
                problems.push(format!("room `{id}` exit `{direction}` has no `ways` text"));
            }
        }
        for item in room
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let item = item.as_str().unwrap_or("");
            if !items.contains_key(item) {
                problems.push(format!(
                    "room `{id}` lists item `{item}`, which is not in `items`"
                ));
            }
        }
    }
    // The same checks `talecraft check` warns about: descriptions that promise a way
    // that isn't there.
    problems.extend(talecraft_core::world::warnings(&json!({ "rooms": rooms })));
    problems
}

/// The scenario's scripts from the standard rules: `(path, source)`.
fn rule_files(world: &Value) -> Vec<(String, String)> {
    let names = world.get("rules").and_then(Value::as_array);
    let names = names.into_iter().flatten().filter_map(Value::as_str);
    names
        .filter_map(rules::find)
        .map(rules::Rule::file)
        .collect()
}

/// The scenario's mechanics: `(name, source)`.
fn mechanics(world: &Value) -> Vec<(String, String)> {
    world
        .get("mechanics")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, source)| (name.clone(), source.as_str().unwrap_or("").to_owned()))
        .filter(|(_, source)| !source.trim().is_empty())
        .collect()
}

/// Tries the mechanics in a game of this world: each must load and run.
fn check_mechanics(world: &Value, host: HostFactory) -> Vec<String> {
    let mechanics = mechanics(world);
    let mut docs = Vec::new();
    for (path, text) in world_docs(world) {
        match Doc::parse(path, &text) {
            Ok((doc, _)) => docs.push(doc),
            Err(e) => return vec![e.to_string()],
        }
    }
    let state = match State::seed(&docs) {
        Ok(state) => state,
        Err(errors) => return errors.iter().map(ToString::to_string).collect(),
    };
    let seeded = state.get("/world").cloned().unwrap_or_default();
    let mut game = Game::with_scripts(state, host(), rule_files(world));
    if let Err(e) = game.join("player") {
        return vec![e];
    }
    let mut files = rule_files(world);
    let mut problems = Vec::new();
    for (name, source) in mechanics {
        if let Err(e) = game.write_mechanic("player", &name, &source) {
            problems.push(format!("mechanic `{name}`: {e}"));
        }
        files.push((format!("scripts/{name}.lua"), source));
    }
    if problems.is_empty() {
        let missing = rules::missing(&seeded, &files).into_iter();
        problems.extend(missing.map(|rule| {
            format!(
                "nothing defines /{}: add `{}` to `rules`, or write the commands as a mechanic",
                rule.commands.join(", /"),
                rule.name
            )
        }));
    }
    problems
}

/// `The Drowned Lighthouse` becomes `the-drowned-lighthouse`.
fn slug(title: &str) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
    }
    let slug = slug.trim_end_matches('-').to_owned();
    if slug.is_empty() {
        "improvised".to_owned()
    } else {
        slug
    }
}

fn write(world: &Value, premise: &str, scenarios: &Path) -> Result<Built, String> {
    let get = |key: &str| {
        world
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let title = get("title");
    let base = slug(&title);
    let mut path = scenarios.join(&base);
    let mut n = 2;
    while path.exists() {
        path = scenarios.join(format!("{base}-{n}"));
        n += 1;
    }
    let io = |e: std::io::Error| format!("could not write {}: {e}", path.display());
    std::fs::create_dir_all(&path).map_err(io)?;

    let mut manifest = toml::Table::new();
    let mut section = toml::Table::new();
    section.insert("title".to_owned(), toml::Value::String(title.clone()));
    section.insert("summary".to_owned(), toml::Value::String(get("summary")));
    section.insert(
        "tags".to_owned(),
        toml::Value::Array(vec![toml::Value::String("improvised".to_owned())]),
    );
    manifest.insert("scenario".to_owned(), toml::Value::Table(section));
    let manifest = toml::to_string(&manifest).map_err(|e| e.to_string())?;
    std::fs::write(path.join("scenario.toml"), manifest).map_err(io)?;

    let origin = if premise.trim().is_empty() {
        "invented by the narrator".to_owned()
    } else {
        format!("improvised from the premise: {}", premise.trim())
    };
    std::fs::write(
        path.join("story.md"),
        format!(
            "# {title}\n\n{}\n\n*This scenario was {origin}.*\n",
            without_title(&get("story"))
        ),
    )
    .map_err(io)?;

    for (file, text) in world_docs(world) {
        std::fs::write(path.join(file), text).map_err(io)?;
    }
    let mechanics = mechanics(world);
    let rules = rule_files(world);
    if !mechanics.is_empty() || !rules.is_empty() {
        std::fs::create_dir_all(path.join("scripts")).map_err(io)?;
    }
    // First the rules: a mechanic of the same name replaces one.
    for (file, source) in rules {
        std::fs::write(path.join(file), source).map_err(io)?;
    }
    for (name, source) in mechanics {
        let file = path.join("scripts").join(format!("{name}.lua"));
        std::fs::write(file, source.trim_end().to_owned() + "\n").map_err(io)?;
    }
    Ok(Built { title, path })
}

/// The story without a heading of its own: the file starts with the title already.
fn without_title(story: &str) -> &str {
    match story.strip_prefix("# ").and_then(|s| s.split_once('\n')) {
        Some((_, rest)) => rest.trim_start(),
        None => story,
    }
}

/// The docs holding the world. JSON is valid YAML, so it goes into their frontmatter
/// as is.
fn world_docs(world: &Value) -> [(&'static str, String); 2] {
    let start = world["start"].as_str().unwrap_or_default().trim();
    let map = json!({ "start": start, "rooms": world["rooms"] });
    let items = json!({ "items": world["items"] });
    [
        ("map.md", format!("---\ndata: {map}\n---\n# Map\n")),
        ("items.md", format!("---\ndata: {items}\n---\n# Items\n")),
    ]
}
