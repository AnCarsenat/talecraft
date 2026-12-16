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

#[test]
fn a_scene_image_gets_a_box_with_its_alt_text() {
    let mut app = sample();
    app.set_scene(
        std::path::PathBuf::from("/tmp/cave.jpg"),
        "the mouth of a cave at grey dawn",
    );
    let wide = draw(&app, 100, 30);
    insta::assert_snapshot!("game_screen_with_scene_100x30", wide);
    let area = talecraft_tui::scene_area(ratatui::layout::Rect::new(0, 0, 100, 30), &app)
        .expect("room for the scene");
    assert!(area.height >= 6 && area.width >= 40, "{area:?}");
    assert!(
        wide.contains("the mouth of a cave at grey dawn"),
        "alt text is the fallback"
    );

    // Too small for a picture: no scene box, the transcript keeps the room.
    assert!(talecraft_tui::scene_area(ratatui::layout::Rect::new(0, 0, 80, 14), &app).is_none());
    assert!(
        talecraft_tui::scene_area(ratatui::layout::Rect::new(0, 0, 100, 30), &sample()).is_none()
    );
}

fn with(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

#[test]
fn ctrl_backspace_deletes_a_word() {
    // Ctrl+Backspace, what older terminals send for it (Ctrl+H), and the shell's Ctrl+W.
    for press in [
        with(KeyCode::Backspace, KeyModifiers::CONTROL),
        with(KeyCode::Backspace, KeyModifiers::ALT),
        ctrl('h'),
        ctrl('w'),
    ] {
        let mut app = App::new("t", "s");
        typed(&mut app, "open the  door ");
        app.handle_key(press);
        assert_eq!(app.input(), "open the  ", "{press:?}");
        app.handle_key(press);
        assert_eq!(app.input(), "open ");
        app.handle_key(press);
        app.handle_key(press);
        assert_eq!(app.input(), "", "nothing left is fine");
    }
    // In the middle of a line, only what is before the cursor goes.
    let mut app = App::new("t", "s");
    typed(&mut app, "take lamp now");
    app.handle_key(with(KeyCode::Left, KeyModifiers::CONTROL));
    app.handle_key(with(KeyCode::Backspace, KeyModifiers::CONTROL));
    assert_eq!(app.input(), "take now");
    app.handle_key(with(KeyCode::Delete, KeyModifiers::CONTROL));
    assert_eq!(app.input(), "take ");
}

#[test]
fn shift_enter_starts_a_new_line_and_enter_sends_it_all() {
    for newline in [
        with(KeyCode::Enter, KeyModifiers::SHIFT),
        with(KeyCode::Enter, KeyModifiers::ALT),
        ctrl('j'),
    ] {
        let mut app = App::new("t", "s");
        typed(&mut app, "I bow.");
        assert_eq!(app.handle_key(newline), Action::None, "{newline:?}");
        typed(&mut app, "\"Good evening.\"");
        assert_eq!(app.input(), "I bow.\n\"Good evening.\"");
        assert_eq!(
            app.handle_key(key(KeyCode::Enter)),
            Action::Submit("I bow.\n\"Good evening.\"".into())
        );
    }
}

#[test]
fn up_and_down_move_between_lines_before_history() {
    let mut app = App::new("t", "s");
    typed(&mut app, "earlier");
    app.handle_key(key(KeyCode::Enter));
    typed(&mut app, "first");
    app.handle_key(with(KeyCode::Enter, KeyModifiers::SHIFT));
    typed(&mut app, "second");

    app.handle_key(key(KeyCode::Up));
    typed(&mut app, "!");
    assert_eq!(app.input(), "first!\nsecond", "same column, one line up");
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::End));
    typed(&mut app, "?");
    assert_eq!(app.input(), "first!\nsecond?");
    app.handle_key(key(KeyCode::Home));
    typed(&mut app, "-");
    assert_eq!(
        app.input(),
        "first!\n-second?",
        "Home is the start of the line"
    );

    app.handle_key(key(KeyCode::Up));
    app.handle_key(key(KeyCode::Up));
    assert_eq!(app.input(), "earlier", "from the first line, history");
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.input(), "first!\n-second?", "the draft comes back");
}

#[test]
fn a_two_line_input_80x24() {
    let mut app = sample();
    typed(&mut app, "I bow.");
    app.handle_key(with(KeyCode::Enter, KeyModifiers::SHIFT));
    typed(&mut app, "\"Good evening.\"");
    insta::assert_snapshot!("two_line_input_80x24", draw(&app, 80, 24));
}

#[test]
fn the_wheel_scrolls_and_stops_at_both_ends() {
    let area = ratatui::layout::Rect::new(0, 0, 80, 14);
    let mut app = App::new("t", "s");
    for i in 0..40 {
        app.push(EntryKind::System, &format!("line {i}"));
    }
    assert!(draw(&app, 80, 14).contains("line 39"));
    app.scroll(4, area);
    assert!(!draw(&app, 80, 14).contains("line 39"));
    app.scroll(-2, area);
    app.scroll(-100, area);
    assert!(draw(&app, 80, 14).contains("line 39"), "back at the end");

    app.scroll(10_000, area);
    assert!(draw(&app, 80, 14).contains("line 0"), "the start");
    app.scroll(-4, area);
    assert!(
        !draw(&app, 80, 14).contains("line 0 "),
        "no slack to unwind at the top"
    );
}
