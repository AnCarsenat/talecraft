//! A picture never holds up the game: it is drawn in the background, and working it out
//! can be stopped like a turn.

use std::time::{Duration, Instant};

use serde_json::json;
use talecraft_core::game::EntryKind;
use talecraft_core::library::keep_everything_in;
use talecraft_session::{PlayOptions, attach_images, prepare, runtime};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F'];

#[test]
fn pictures_come_when_they_are_ready_and_working_one_out_can_be_stopped() {
    let home = tempfile::tempdir().unwrap();
    keep_everything_in(home.path().to_path_buf());
    let server_runtime = runtime().unwrap();
    let (painter, writer) = server_runtime.block_on(async {
        let painter = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(JPEG)
                    .set_delay(Duration::from_millis(800)),
            )
            .mount(&painter)
            .await;
        // A narrator that takes its time.
        let writer = MockServer::start().await;
        let answer =
            json!({ "choices": [{ "message": { "content": "{\"picture\": \"a gull\"}" } }] });
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(answer)
                    .set_delay(Duration::from_secs(20)),
            )
            .mount(&writer)
            .await;
        (painter, writer)
    });
    let config = home.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "[image]\nprovider = \"pollinations\"\nbase_url = \"{}\"\n\n[text.slow]\nprovider = \"openai_compat\"\nmodel = \"m\"\nbase_url = \"{}/v1\"\ntools = \"text\"\n",
            painter.uri(),
            writer.uri()
        ),
    )
    .unwrap();
    let folder = home.path().join("scenarios/pier");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("story.md"), "# The pier\nGulls.\n").unwrap();
    let options = PlayOptions {
        profile: None,
        config: Some(config),
        show_tools: false,
    };
    let runtime = runtime().unwrap();
    let mut game = prepare(&folder, &options).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(attach_images(&mut game, &options), None);
    let mut session = game.session(&runtime, &options, 3);
    session.draw_later(true);

    // Typed exactly: nothing to work out, so only the drawing takes time, and it doesn't wait.
    let asked = Instant::now();
    let now = session.handle("/illustrate a red door", None).unwrap();
    assert!(
        asked.elapsed() < Duration::from_millis(500),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(
        now,
        [(EntryKind::System, "(Drawing: a red door…)".to_owned())]
    );
    assert!(session.drawing());
    let mut shown = Vec::new();
    while shown.is_empty() && asked.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
        shown = session.drawn();
    }
    assert_eq!(shown, [(EntryKind::Image, "a red door".to_owned())]);
    assert!(
        session
            .picture(EntryKind::Image)
            .is_some_and(|file| file.is_file())
    );
    assert!(!session.drawing());

    // Working one out asks the narrator, which is slow here: Esc stops it.
    let asked = Instant::now();
    let mut stop = |_: &str| asked.elapsed() > Duration::from_millis(300);
    let told = session
        .handle("/illustrate scene", Some(&mut stop))
        .unwrap();
    assert!(
        asked.elapsed() < Duration::from_secs(5),
        "{:?}",
        asked.elapsed()
    );
    assert_eq!(
        told,
        [(EntryKind::System, "(Stopped: nothing is drawn.)".to_owned())]
    );
    assert!(!session.drawing());
    drop(server_runtime);
}
