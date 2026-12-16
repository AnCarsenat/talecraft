//! Saves (SPEC §18): state + the branching log in one file, written crash-safely.

use std::fs;

use serde_json::json;
use talecraft_core::doc::Doc;
use talecraft_core::game::{Game, Reply};
use talecraft_core::save::{SaveFile, list, read, write};
use talecraft_core::state::State;
use talecraft_core::world::Mechanics;
use talecraft_script::Scripts;
use tempfile::TempDir;

/// The standard rules, as a scenario has them in its `scripts/`.
fn rules() -> Mechanics {
    Scripts::load(talecraft_script::rules::files()).into_mechanics()
}

const MAP: &str = "---\ndata:\n  start: mouth\n  rooms:\n    mouth: { name: Cave mouth, exits: { n: hall }, items: [lamp] }\n    hall: { name: The hall, exits: { s: mouth } }\n---\n";

fn game() -> Game {
    let doc = Doc::parse("map.md", MAP)
        .unwrap_or_else(|e| panic!("{e}"))
        .0;
    let mut game = Game::with_mechanics(
        State::seed(&[doc]).unwrap_or_else(|e| panic!("{e:?}")),
        rules(),
    );
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

fn save_of(game: &Game) -> SaveFile {
    SaveFile::capture(
        game,
        "lamp-and-key",
        "/somewhere/01-lamp-and-key".as_ref(),
        "The Lamp",
        "ana",
        "Taken: lamp.",
    )
}

#[test]
fn a_save_round_trips_state_and_the_log() {
    let dir = TempDir::new().unwrap();
    let mut g = game();
    g.submit("ana", "/take lamp");
    g.submit("ana", "/n");

    let path = write(dir.path(), "first", &save_of(&g)).unwrap();
    let loaded = read(&path).unwrap();
    let mut restored = loaded.restore();

    assert_eq!(restored.state().to_json(), g.state().to_json());
    assert_eq!(restored.log().current_branch().len(), 2);
    assert_eq!(loaded.scenario, "lamp-and-key");
    assert_eq!(loaded.recap, "Taken: lamp.");
    assert!(
        matches!(restored.submit("ana", "/undo"), Reply::Text(t) if t == "Undone: /n"),
        "undo works after loading"
    );
    assert_eq!(
        restored.state().get("/players/ana/location"),
        Some(&json!("mouth"))
    );
}

#[test]
fn writing_is_crash_safe_and_replaces_the_old_file() {
    let dir = TempDir::new().unwrap();
    let g = game();
    write(dir.path(), "autosave", &save_of(&g)).unwrap();
    write(dir.path(), "autosave", &save_of(&g)).unwrap();
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["autosave.json"], "no temp files left behind");
}

#[test]
fn saves_are_listed_newest_first() {
    let dir = TempDir::new().unwrap();
    let g = game();
    let mut older = save_of(&g);
    older.saved_at = 100;
    let mut newer = save_of(&g);
    newer.saved_at = 200;
    write(&dir.path().join("lamp-and-key"), "older", &older).unwrap();
    write(&dir.path().join("hello-cave"), "newer", &newer).unwrap();

    let saves = list(dir.path());
    let names: Vec<&str> = saves.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["newer", "older"]);
    assert_eq!(saves[0].saved_at, 200);
}

#[test]
fn bad_names_and_bad_files_are_refused() {
    let dir = TempDir::new().unwrap();
    let g = game();
    assert!(write(dir.path(), "../escape", &save_of(&g)).is_err());
    assert!(write(dir.path(), "", &save_of(&g)).is_err());

    fs::write(dir.path().join("broken.json"), "{ not json").unwrap();
    assert!(
        read(&dir.path().join("broken.json"))
            .unwrap_err()
            .contains("broken.json")
    );

    let mut future = serde_json::to_value(save_of(&g)).unwrap();
    future["format"] = json!(99);
    fs::write(dir.path().join("future.json"), future.to_string()).unwrap();
    assert!(
        read(&dir.path().join("future.json"))
            .unwrap_err()
            .contains("newer")
    );
}

#[test]
fn a_restored_game_keeps_every_branch() {
    let mut g = game();
    g.submit("ana", "/take lamp");
    g.submit("ana", "/undo");
    g.submit("ana", "/n");
    let restored = save_of(&g).restore();
    assert_eq!(restored.log().len(), 2);
}
