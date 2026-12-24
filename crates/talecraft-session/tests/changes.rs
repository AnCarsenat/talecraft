//! After another program worked on the scenario, the game says what is different.

use std::fs;

use talecraft_core::library::keep_everything_in;
use talecraft_session::{PlayOptions, prepare, runtime};

#[test]
fn a_reload_tells_what_changed() {
    let home = tempfile::tempdir().unwrap();
    keep_everything_in(home.path().to_path_buf());
    let folder = home.path().join("scenarios/pier");
    fs::create_dir_all(folder.join("scripts")).unwrap();
    let write = |file: &str, text: &str| fs::write(folder.join(file), text).unwrap();
    let command = |name: &str, help: &str| {
        format!(
            "tc.command {{ name = \"{name}\", help = \"{help}\", run = function() return \"ok\" end }}\n"
        )
    };
    write("scenario.toml", "[scenario]\ntitle = \"The Pier\"\n");
    write("story.md", "# Story\nA pier.\nGulls.\n");
    write("old.md", "# Old\nGone soon.\n");
    write("scripts/fish.lua", &command("fish", "Catch one."));

    let options = PlayOptions {
        profile: None,
        config: None,
        show_tools: false,
    };
    let runtime = runtime().unwrap();
    let mut game = prepare(&folder, &options).unwrap_or_else(|e| panic!("{e:?}"));
    let mut session = game.session(&runtime, &options, 3);
    let mut say = |line: &str| -> String {
        let entries = session.handle(line, None).unwrap();
        let texts: Vec<String> = entries.into_iter().map(|(_, text)| text).collect();
        texts.join("\n")
    };
    assert!(say("!reload").starts_with("No file of the scenario has changed."));
    assert!(say("!changes").starts_with("Nothing was changed"));

    write("story.md", "# Story\nA long pier.\nGulls.\nFog.\n");
    fs::remove_file(folder.join("old.md")).unwrap();
    write("scripts/fish.lua", &command("swim", "Get wet."));
    write(".hidden", "not ours");
    let told = say("!reload");
    for part in [
        "Changed in the scenario:\n  old.md            removed\n",
        "  scripts/fish.lua  +1 -1\n",
        "  story.md          +2 -1\n",
        "New command: /swim. Get wet.",
        "Gone: /fish",
        "Reloaded The Pier",
        "`!changes`",
    ] {
        assert!(told.contains(part), "{part:?} in {told}");
    }
    assert!(!told.contains("hidden"), "{told}");
    let lines = say("!changes");
    assert!(
        lines.contains("-A pier.\n+A long pier.\n Gulls.\n+Fog."),
        "{lines}"
    );
    assert_eq!(say("/swim"), "ok");

    // What is broken is not loaded, and stays news until it works.
    write("scenario.toml", "[scenario\n");
    let told = say("!reload");
    assert!(
        told.contains("scenario.toml") && told.contains("Not reloaded"),
        "{told}"
    );
    write("scenario.toml", "[scenario]\ntitle = \"The Long Pier\"\n");
    let told = say("!reload");
    assert!(
        told.contains("scenario.toml") && told.contains("Reloaded The Long Pier"),
        "{told}"
    );
    assert!(say("!reload").starts_with("No file"));
}

#[test]
fn a_scenario_can_set_the_style_of_its_pictures() {
    let home = tempfile::tempdir().unwrap();
    keep_everything_in(home.path().to_path_buf());
    let folder = home.path().join("scenarios/ink");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("scenario.toml"),
        "[scenario]\ntitle = \"Ink\"\n[style]\nart = \"woodcut, black and red\"\n",
    )
    .unwrap();
    fs::write(folder.join("story.md"), "# Ink\n").unwrap();
    let options = PlayOptions {
        profile: None,
        config: None,
        show_tools: false,
    };
    let game = prepare(&folder, &options).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(game.game.art().style, "woodcut, black and red");
}
