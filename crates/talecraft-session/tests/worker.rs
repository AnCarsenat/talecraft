//! A frontend's whole evening through the worker: setup, a game, the narrator, leaving and
//! coming back. One test, because the folder for everything is set once per process.

use std::time::Duration;

use serde_json::json;
use talecraft_session::PlayOptions;
use talecraft_session::worker::{Ask, Event, Screen, Worker};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// The next event that isn't progress.
async fn next(worker: &Worker) -> Event {
    for _ in 0..500 {
        match worker.poll() {
            Some(Event::Busy { .. } | Event::Live { .. }) => {}
            Some(event) => return event,
            None => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    }
    panic!("nothing happened");
}

async fn said(worker: &Worker, line: &str) -> Screen {
    worker.ask(Ask::Say { line: line.into() });
    match next(worker).await {
        Event::Said { screen } => screen,
        other => panic!("{other:?}"),
    }
}

fn stream(words: &[&str]) -> ResponseTemplate {
    let mut body = String::new();
    for word in words {
        let event = json!({ "choices": [{ "delta": { "content": word } }] });
        body.push_str(&format!("data: {event}\n\n"));
    }
    body.push_str("data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n");
    ResponseTemplate::new(200).set_body_raw(body, "text/event-stream")
}

#[tokio::test(flavor = "multi_thread")]
async fn an_evening_with_the_worker() {
    let home = tempfile::tempdir().unwrap();
    talecraft_core::library::keep_everything_in(home.path().to_path_buf());
    let server = MockServer::start().await;
    let models = json!({ "data": [{ "id": "storyteller" }] });
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(models))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(stream(&["[do] You hum. ", "It echoes."]))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(stream(&["Too late."]).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;

    let options = PlayOptions {
        profile: None,
        config: None,
        show_tools: false,
    };
    let worker = Worker::start(options.clone()).unwrap();
    let Event::Menu {
        last, scenarios, ..
    } = next(&worker).await
    else {
        panic!("the menu comes first")
    };
    // Whether it wants a setup depends on the keys this computer has.
    assert!(last.is_none());
    let lamp = scenarios.iter().find(|s| s.id == "lamp-and-key").unwrap();
    assert_eq!(lamp.title, "The Lamp and the Key");
    let cave = scenarios.iter().find(|s| s.id == "hello-cave").unwrap();
    assert_eq!(cave.title, "Hello cave", "it has no title of its own");

    worker.ask(Ask::Models {
        provider: "openai_compat".into(),
        base_url: server.uri(),
        key: String::new(),
    });
    let Event::Models { items, .. } = next(&worker).await else {
        panic!("no models")
    };
    assert_eq!(items[0].0, "storyteller");
    worker.ask(Ask::SetNarrator {
        provider: "openai_compat".into(),
        model: "storyteller".into(),
        base_url: server.uri(),
    });
    assert!(
        matches!(next(&worker).await, Event::NarratorSet { narrator } if narrator.contains("storyteller"))
    );

    worker.ask(Ask::New {
        name: "lamp-and-key".into(),
    });
    let Event::Opened { title, screen } = next(&worker).await else {
        panic!("no game")
    };
    assert_eq!(title, "The Lamp and the Key");
    assert!(screen.fresh && screen.entries[0].text.starts_with("Cave mouth"));
    assert_eq!(screen.panels[0].0, "Location");
    let go = screen.actions.iter().find(|a| a.command == "go").unwrap();
    assert!(go.moves);
    assert_eq!(go.what, [("north".to_owned(), "The hall".to_owned())]);

    let screen = said(&worker, "/take lamp").await;
    assert_eq!(screen.entries[0].kind, "system");
    assert_eq!(screen.entries[0].text, "Taken: brass lamp.");
    assert!(screen.panels[1].1.contains(&"brass lamp".to_owned()));

    worker.ask(Ask::Complete {
        text: "/drop ".into(),
    });
    let Event::Completions { items, .. } = next(&worker).await else {
        panic!("no suggestions")
    };
    assert_eq!(items[0].text, "/drop brass lamp");

    let screen = said(&worker, "I hum").await;
    assert_eq!(screen.entries[0].kind, "narration");
    assert_eq!(screen.entries[0].text, "You hum. It echoes.");

    // Stopped long before the slow answer comes.
    worker.ask(Ask::Say {
        line: "I wait".into(),
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    worker.stop();
    let started = std::time::Instant::now();
    let Event::Said { screen } = next(&worker).await else {
        panic!("no answer")
    };
    assert!(screen.entries[0].text.contains("Stopped"));
    assert!(started.elapsed() < Duration::from_secs(2));

    worker.ask(Ask::Leave);
    assert_eq!(next(&worker).await, Event::Left);
    let Event::Menu { last, saves, .. } = next(&worker).await else {
        panic!("no menu")
    };
    assert_eq!(last.as_ref().unwrap().title, "The Lamp and the Key");
    assert_eq!(saves.len(), 1);
    drop(worker);

    // Another evening.
    let worker = Worker::start(options).unwrap();
    assert!(matches!(next(&worker).await, Event::Menu { .. }));
    worker.ask(Ask::Continue);
    let Event::Opened { screen, .. } = next(&worker).await else {
        panic!("no game")
    };
    let told: Vec<&str> = screen.entries.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(told[..4], ["player", "system", "player", "narration"]);
    worker.ask(Ask::New {
        name: "nowhere".into(),
    });
    assert!(matches!(next(&worker).await, Event::Error { .. }));

    // Closing the window in the game: it ends, saved, before the worker is gone; the program
    // can then exit without its thread still running.
    worker.ask(Ask::Key { key: "x".into() });
    let saves = home.path().join("saves");
    let newest = || {
        let files = walk(&saves);
        files
            .iter()
            .filter_map(|f| f.metadata().ok()?.modified().ok())
            .max()
    };
    let before = newest();
    let closing = std::time::Instant::now();
    drop(worker);
    assert!(
        closing.elapsed() < Duration::from_secs(3),
        "{:?}",
        closing.elapsed()
    );
    assert!(newest() >= before);
}

fn walk(folder: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[test]
fn asks_and_events_are_plain_json() {
    let ask: Ask = serde_json::from_str(r#"{"do":"say","line":"I hum"}"#).unwrap();
    assert_eq!(
        ask,
        Ask::Say {
            line: "I hum".into()
        }
    );
    let ask: Ask =
        serde_json::from_str(r#"{"do":"new_scenario","line":"chess, but rude"}"#).unwrap();
    assert!(matches!(ask, Ask::NewScenario { line } if line == "chess, but rude"));
    let event = serde_json::to_value(Event::Live { text: "You".into() }).unwrap();
    assert_eq!(event, json!({ "event": "live", "text": "You" }));
}
