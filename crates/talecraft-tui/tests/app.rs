//! The TUI game screen: key handling and rendering (UI.md §5.1).

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use talecraft_core::game::Panel;
use talecraft_tui::{Action, App, EntryKind, render};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
}

fn sample() -> App {
    let mut app = App::new("The Lamp and the Key", "ollama · qwen3:14b");
    app.push(
        EntryKind::System,
        "Cave mouth\nA cold wind blows from the dark.\nExits: north.",
    );
    app.push(EntryKind::Player, "/take lamp");
    app.push(EntryKind::System, "Taken: brass lamp.");
    app.push(EntryKind::Player, "I hum to keep my nerve");
    app.push(EntryKind::Tool, "⚙ /look → Cave mouth");
    app.push(
        EntryKind::Narration,
        "Your humming echoes back wrong, half a beat late, as if someone further in is humming along. The dripping stops.",
    );
    app.set_panels(vec![
        Panel {
            title: "Location".into(),
            lines: vec!["Cave mouth".into(), "Exits: north".into()],
        },
        Panel {
            title: "Inventory".into(),
            lines: vec!["brass lamp".into()],
        },
    ]);
    app
}

fn draw(app: &App, width: u16, height: u16) -> String {
    let mut terminal =
        Terminal::new(TestBackend::new(width, height)).unwrap_or_else(|e| panic!("{e}"));
    terminal
        .draw(|frame| render(frame, app))
        .unwrap_or_else(|e| panic!("{e}"));
    terminal.backend().to_string()
}

#[test]
fn typing_editing_and_submitting() {
    let mut app = App::new("t", "s");
    typed(&mut app, "/take lampp");
    app.handle_key(key(KeyCode::Backspace));
    assert_eq!(app.input(), "/take lamp");
    app.handle_key(key(KeyCode::Home));
    app.handle_key(key(KeyCode::Delete));
    typed(&mut app, "/");
    assert_eq!(app.input(), "/take lamp");
    assert_eq!(
        app.handle_key(key(KeyCode::Enter)),
        Action::Submit("/take lamp".into())
    );
    assert_eq!(app.input(), "", "the line clears after Enter");
    assert_eq!(
        app.handle_key(key(KeyCode::Enter)),
        Action::None,
        "blank lines are not sent"
    );
}

#[test]
fn history_with_up_and_down() {
    let mut app = App::new("t", "s");
    typed(&mut app, "/look");
    app.handle_key(key(KeyCode::Enter));
    typed(&mut app, "/i");
    app.handle_key(key(KeyCode::Enter));
    typed(&mut app, "draft");
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.input(), "/i");
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.input(), "/look");
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.input(), "draft", "back to what was being typed");
}

#[test]
fn shortcuts_run_typed_commands() {
    let mut app = App::new("t", "s");
    assert_eq!(app.handle_key(ctrl('z')), Action::Submit("/undo".into()));
    assert_eq!(
        app.handle_key(key(KeyCode::F(1))),
        Action::Submit("/help".into())
    );
    assert_eq!(app.handle_key(ctrl('c')), Action::Quit);
    typed(&mut app, "abc");
    assert_eq!(app.handle_key(key(KeyCode::Esc)), Action::None);
    assert_eq!(app.input(), "", "Esc clears the line");
}

#[test]
fn page_up_scrolls_back_and_new_text_returns_to_the_bottom() {
    let mut app = sample();
    for i in 0..40 {
        app.push(EntryKind::Narration, &format!("Line {i}."));
    }
    let bottom = draw(&app, 80, 24);
    app.handle_key(key(KeyCode::PageUp));
    assert_ne!(draw(&app, 80, 24), bottom, "PageUp shows earlier lines");
    app.push(EntryKind::Narration, "Something new.");
    assert!(
        draw(&app, 80, 24).contains("Something new."),
        "new text scrolls to the bottom"
    );
}

#[test]
fn game_screen_80x24() {
    let mut app = sample();
    typed(&mut app, "/take ke");
    insta::assert_snapshot!(draw(&app, 80, 24));
}

#[test]
fn game_screen_160x48() {
    insta::assert_snapshot!(draw(&sample(), 160, 48));
}

#[test]
fn narrow_terminals_hide_the_panels() {
    let screen = draw(&sample(), 60, 20);
    assert!(!screen.contains("Inventory"), "{screen}");
    insta::assert_snapshot!(screen);
}

#[test]
fn the_status_bar_shows_when_the_narrator_is_busy() {
    let mut app = sample();
    app.set_busy(Some("the narrator is writing…"));
    assert!(draw(&app, 80, 24).contains("the narrator is writing…"));
}
