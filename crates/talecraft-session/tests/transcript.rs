//! The story as a file.

use talecraft_core::game::Game;
use talecraft_core::state::State;
use talecraft_session::transcript::{Format, is_empty};

fn game() -> Game {
    let mut game = Game::new(State::default());
    game.join("ana").unwrap_or_else(|e| panic!("{e}"));
    game
}

#[test]
fn it_is_the_story_without_what_is_not_worth_reading() {
    let mut game = game();
    assert!(is_empty(&game));
    game.submit("ana", "/steer slower");
    assert!(is_empty(&game), "only a setting");
    let turns = [
        (
            "I bow.\n\"Good <evening>.\"",
            "He *smiles*.\n\nHe is **old**.",
        ),
        ("I leave", "Gone."),
    ];
    for (line, text) in turns {
        game.record_turn("ana", line, text, Vec::new());
    }
    game.submit("ana", "/undo");
    game.record_turn("ana", "!keys", "Score: 5 * 3", Vec::new());
    game.record_turn("ana", "!keys", "", Vec::new());

    assert_eq!(
        Format::Markdown.write("Bows", &game),
        "# Bows\n\n> I bow.\n> \"Good <evening>.\"\n\nHe *smiles*.\n\nHe is **old**.\n\nScore: 5 * 3\n"
    );
    let html = Format::Html.write("Bows & <co>", &game);
    for part in [
        "<title>Bows &amp; &lt;co&gt;</title>",
        "<p class=\"you\">I bow.\n\"Good &lt;evening&gt;.\"</p>",
        "<p>He <em>smiles</em>.</p>\n<p>He is <strong>old</strong>.</p>",
        "<p>Score: 5 * 3</p>",
    ] {
        assert!(html.contains(part), "{part} in {html}");
    }
    assert!(!html.contains("slower") && !html.contains("Gone."));
}

#[test]
fn each_time_is_a_new_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut game = game();
    game.record_turn("ana", "I hum", "It echoes.", Vec::new());
    let html = Format::parse("HTML").unwrap();
    let save = |format: Format| {
        let path = format.save(&folder.path().join("new"), "cave", "Cave", &game);
        path.unwrap().file_name().unwrap().to_owned()
    };
    assert_eq!(save(html), "cave.html");
    assert_eq!(save(html), "cave-2.html");
    assert_eq!(save(Format::parse("").unwrap()), "cave.md");
    assert_eq!(Format::parse("pdf"), None);
}
