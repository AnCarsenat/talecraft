//! The scenario library: bundled examples plus the player's own scenarios, findable by
//! name from anywhere.

use std::fs;

use talecraft_core::library::{Library, Source};
use tempfile::TempDir;

fn open() -> (TempDir, Library) {
    let data = TempDir::new().unwrap_or_else(|e| panic!("{e}"));
    let library = Library::open(data.path()).unwrap_or_else(|e| panic!("{e}"));
    (data, library)
}

#[test]
fn bundled_examples_are_installed_and_listed() {
    let (data, library) = open();
    assert!(
        data.path()
            .join("examples/01-lamp-and-key/map.md")
            .is_file()
    );
    assert!(
        data.path().join("scenarios").is_dir(),
        "a folder for the player's own scenarios"
    );

    let entries = library.entries();
    let lamp = entries
        .iter()
        .find(|e| e.name == "01-lamp-and-key")
        .expect("lamp scenario");
    assert_eq!(lamp.title, "The Lamp and the Key");
    assert_eq!(
        lamp.summary.as_deref(),
        Some("A dark cave, a brass lamp, and something that hums back.")
    );
    assert_eq!(lamp.source, Source::Example);
    assert!(entries.iter().any(|e| e.name == "00-hello-cave"));
}

#[test]
fn scenarios_are_found_by_folder_name_short_name_title_or_prefix() {
    let (_data, library) = open();
    for query in [
        "01-lamp-and-key",
        "lamp-and-key",
        "LAMP-AND-KEY",
        "The Lamp and the Key",
        "lamp",
    ] {
        let found = library
            .find(query)
            .unwrap_or_else(|e| panic!("{query}: {e}"));
        assert_eq!(found.name, "01-lamp-and-key", "{query}");
    }
}

#[test]
fn unknown_and_ambiguous_names_list_the_choices() {
    let (data, library) = open();
    let err = library.find("dragon").unwrap_err();
    assert!(
        err.contains("lamp-and-key") && err.contains("hello-cave"),
        "{err}"
    );

    fs::create_dir_all(data.path().join("scenarios/lamp-post")).unwrap();
    fs::write(
        data.path().join("scenarios/lamp-post/story.md"),
        "# Lamp post",
    )
    .unwrap();
    let library = Library::open(data.path()).unwrap();
    let err = library.find("lamp").unwrap_err();
    assert!(
        err.contains("lamp-post") && err.contains("lamp-and-key"),
        "{err}"
    );
}

#[test]
fn the_players_own_scenarios_win_over_examples() {
    let (data, _) = open();
    let mine = data.path().join("scenarios/lamp-and-key");
    fs::create_dir_all(&mine).unwrap();
    fs::write(mine.join("story.md"), "# My own lamp").unwrap();

    let library = Library::open(data.path()).unwrap();
    let found = library.find("lamp-and-key").unwrap();
    assert_eq!(found.source, Source::Mine);
    assert_eq!(found.path, mine);
}

#[test]
fn examples_are_refreshed_but_the_players_scenarios_are_never_touched() {
    let (data, _) = open();
    let example_doc = data.path().join("examples/01-lamp-and-key/map.md");
    fs::write(&example_doc, "edited").unwrap();
    fs::write(data.path().join("examples/.version"), "old").unwrap();
    let mine = data.path().join("scenarios/keep/story.md");
    fs::create_dir_all(mine.parent().unwrap()).unwrap();
    fs::write(&mine, "mine").unwrap();

    Library::open(data.path()).unwrap();

    assert_ne!(
        fs::read_to_string(&example_doc).unwrap(),
        "edited",
        "examples follow the binary"
    );
    assert_eq!(fs::read_to_string(&mine).unwrap(), "mine");
}

#[test]
fn a_broken_scenario_is_listed_with_its_problem() {
    let (data, _) = open();
    let broken = data.path().join("scenarios/broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join("scenario.toml"), "[scenario]\nrating = 5\n").unwrap();
    let library = Library::open(data.path()).unwrap();
    let entry = library
        .entries()
        .into_iter()
        .find(|e| e.name == "broken")
        .unwrap();
    assert!(
        entry
            .problem
            .as_deref()
            .unwrap_or("")
            .contains("scenario.toml:2"),
        "{:?}",
        entry.problem
    );
}

#[test]
fn playing_an_example_copies_it_into_your_folder_once() {
    let (dir, mut library) = open();
    let entry = library.playable("hello-cave").unwrap();
    assert_eq!(entry.source, Source::Mine);
    assert_eq!(entry.path, dir.path().join("scenarios/00-hello-cave"));
    assert!(entry.path.join("cave.md").is_file() || fs::read_dir(&entry.path).unwrap().count() > 0);

    // The listing now shows your copy and hides the example it came from.
    let caves: Vec<Source> = library
        .entries()
        .into_iter()
        .filter(|e| e.name == "00-hello-cave")
        .map(|e| e.source)
        .collect();
    assert_eq!(caves, vec![Source::Mine]);

    // Your edits survive playing again and reopening (which refreshes the examples).
    let marker = entry.path.join("my-notes.md");
    fs::write(&marker, "# Mine\n").unwrap();
    let again = library.playable("hello-cave").unwrap();
    assert_eq!(again.path, entry.path);
    let mut reopened = Library::open(dir.path()).unwrap();
    assert!(
        reopened
            .playable("hello-cave")
            .unwrap()
            .path
            .join("my-notes.md")
            .is_file()
    );
    assert!(marker.is_file());
}
