//! An open game becomes a scenario as it stands: places, what is carried, rules and the
//! narrator's notes, and a new game of it begins there.

use serde_json::json;
use talecraft_core::library::{Library, keep_everything_in};
use talecraft_session::{PlayOptions, open_game, prepare};

#[test]
fn what_was_made_begins_anew() {
    let home = tempfile::tempdir().unwrap();
    keep_everything_in(home.path().to_path_buf());
    std::fs::write(
        home.path().join("config.toml"),
        "[text.demo]\nprovider = \"mock\"\nmodel = \"none\"\n",
    )
    .unwrap();
    let options = PlayOptions {
        profile: None,
        config: None,
        show_tools: false,
    };
    let runtime = talecraft_session::runtime().unwrap();
    let mut made = open_game("", &options).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(made.intro.starts_with("What should it be?"));
    let folder = made.saves.as_ref().unwrap().path.clone();

    // As the narrator does it, with its tools.
    let place = json!({ "name": "Bar", "items": ["glass"] });
    for (path, value) in [
        ("/world/title", json!("Last Orders")),
        (
            "/world/rooms",
            json!({ "bar": place, "roof": { "name": "Roof" } }),
        ),
        (
            "/world/items",
            json!({ "glass": { "name": "glass" }, "key": { "name": "key" } }),
        ),
        ("/players/player/location", json!("bar")),
        ("/players/player/inventory", json!(["key"])),
    ] {
        made.game.tool_edit("set", path, Some(value)).unwrap();
    }
    let rule =
        "tc.command { name = 'toast', run = function() return 'Cheers: 100% \"fine\".' end }";
    let (_, change) = made.game.write_mechanic("player", "toast", rule).unwrap();
    made.game
        .record_turn("player", "a bar", "Here.", vec![change]);
    let mut session = made.session(&runtime, &options, 3);
    let said = session.handle("!keep", None).unwrap();
    assert!(
        said[0].1.contains("Saved as a scenario: Last Orders"),
        "{said:?}"
    );
    // Once more: it says the same again, and nothing doubles.
    let again = session.handle("!keep", None).unwrap();
    assert!(again[0].1.contains("Saved as a scenario"), "{again:?}");
    drop(session);

    let library = Library::open(home.path()).unwrap();
    let found = library.find("Last Orders").unwrap();
    assert!(found.tags.is_empty() && found.path == folder);
    let mut anew = prepare(&folder, &options).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(anew.game.log().is_empty() && anew.game.open());
    let state = anew.game.state();
    assert_eq!(state.get("/players/player/location"), Some(&json!("bar")));
    assert_eq!(
        state.get("/world/rooms/bar/items"),
        Some(&json!(["glass", "key"])),
        "what was carried lies there"
    );
    assert_eq!(
        state.get("/world/title"),
        None,
        "the title is the scenario's now"
    );
    let mut session = anew.session(&runtime, &options, 3);
    let said = session.handle("/toast", None).unwrap();
    assert_eq!(said[0].1, "Cheers: 100% \"fine\".");
}
