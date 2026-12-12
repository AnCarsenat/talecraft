//! The bottom bar, Claude Code style: a rounded input box, a footer line, and the
//! autocompletion menu under the box.

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use talecraft_core::game::Completion;
use talecraft_tui::{Action, App, EntryKind, render};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
}

fn c(text: &str, label: &str, detail: &str) -> Completion {
    Completion {
        text: text.into(),
        label: label.into(),
        detail: detail.into(),
    }
}

fn commands() -> Vec<Completion> {
    vec![
        c("/again", "/again", "Repeat the last command."),
        c("/drop ", "/drop <item>", "Put something down."),
        c("/examine ", "/examine <item>", "Look closely at something."),
        c("/extinguish ", "/extinguish <item>", "Put a light out."),
        c("/go ", "/go <direction>", "Move."),
        c("/help", "/help", "Show the commands."),
        c("/inventory", "/inventory", "List what you carry."),
        c("/light ", "/light <item>", "Light a lamp, torch or candle."),
        c("/look", "/look", "Describe where you are."),
        c("/quit", "/quit", "Leave the game."),
    ]
}

fn menu_app() -> App {
    let mut app = App::new("The Lamp and the Key", "ollama · qwen3:14b");
    typed(&mut app, "/");
    app.set_completions(commands());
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
fn arrows_move_through_the_menu_and_tab_completes() {
    let mut app = menu_app();
    assert!(app.menu_visible());
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected(), 2);
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.selected(), 1);
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(app.input(), "/drop ");
}

#[test]
fn enter_runs_a_complete_command_and_fills_one_that_needs_more() {
    let mut app = menu_app();
    for _ in 0..8 {
        app.handle_key(key(KeyCode::Down));
    }
    assert_eq!(
        app.handle_key(key(KeyCode::Enter)),
        Action::Submit("/look".into())
    );

    let mut app = menu_app();
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.handle_key(key(KeyCode::Enter)), Action::None);
    assert_eq!(
        app.input(),
        "/drop ",
        "Enter fills in a command that still needs an argument"
    );
}

#[test]
fn enter_on_a_line_that_already_matches_just_submits_it() {
    let mut app = App::new("t", "s");
    typed(&mut app, "/look");
    app.set_completions(vec![c("/look", "/look", "Describe where you are.")]);
    assert_eq!(
        app.handle_key(key(KeyCode::Enter)),
        Action::Submit("/look".into())
    );
}

#[test]
fn esc_closes_the_menu_then_clears_the_line_and_typing_reopens_it() {
    let mut app = menu_app();
    app.handle_key(key(KeyCode::Esc));
    assert!(!app.menu_visible());
    assert_eq!(app.input(), "/");
    typed(&mut app, "l");
    app.set_completions(commands());
    assert!(app.menu_visible(), "typing reopens it");
    app.handle_key(key(KeyCode::Esc));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.input(), "");
}

#[test]
fn a_new_list_starts_at_the_top() {
    let mut app = menu_app();
    app.handle_key(key(KeyCode::Down));
    app.set_completions(vec![c("/look", "/look", "Describe where you are.")]);
    assert_eq!(app.selected(), 0);
}

#[test]
fn bottom_bar_empty() {
    let mut app = App::new("The Lamp and the Key", "ollama · qwen3:14b");
    app.push(
        EntryKind::System,
        "Cave mouth\nA cold wind blows from the dark.",
    );
    insta::assert_snapshot!(draw(&app, 80, 16));
}

#[test]
fn bottom_bar_with_the_command_menu() {
    let mut app = menu_app();
    app.push(
        EntryKind::System,
        "Cave mouth\nA cold wind blows from the dark.",
    );
    for _ in 0..9 {
        app.handle_key(key(KeyCode::Down));
    }
    let screen = draw(&app, 80, 24);
    assert!(
        screen.contains("/quit"),
        "the window scrolls to keep the selection visible"
    );
    insta::assert_snapshot!(screen);
}

#[test]
fn a_long_line_wraps_inside_the_box() {
    let mut app = App::new("The Lamp and the Key", "ollama · qwen3:14b");
    typed(
        &mut app,
        "I walk slowly towards the far end of the hall, holding the lamp high, and listen for the dripping water",
    );
    insta::assert_snapshot!(draw(&app, 60, 14));
}
