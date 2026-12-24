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
    assert_eq!(app.handle_key(ctrl('r')), Action::Submit("/retry".into()));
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
fn ctrl_enter_on_an_empty_line_lets_the_story_go_on() {
    let mut app = App::new("t", "s");
    let go_on = with(KeyCode::Enter, KeyModifiers::CONTROL);
    assert_eq!(app.handle_key(go_on), Action::Submit("/continue".into()));
    typed(&mut app, "I bow.");
    assert_eq!(app.handle_key(go_on), Action::None, "a new line otherwise");
}

#[test]
fn pasted_lines_are_one_message() {
    let mut app = App::new("t", "s");
    typed(&mut app, "Make this: !");
    app.handle_key(key(KeyCode::Left));
    app.paste("a farm\r\n\tcows\rand \x1b[31mhens\n\n");
    let whole = "Make this: a farm\n    cows\nand [31mhens!";
    assert_eq!(app.input(), whole, "nothing is sent yet");
    assert_eq!(
        app.handle_key(key(KeyCode::Enter)),
        Action::Submit(whole.into())
    );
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

/// A picture file of 60×40 pixels.
fn picture(dir: &std::path::Path) -> std::path::PathBuf {
    let file = dir.join("cave.png");
    image::RgbImage::from_pixel(60, 40, image::Rgb([200, 60, 20]))
        .save(&file)
        .unwrap_or_else(|e| panic!("{e}"));
    file
}

#[test]
fn esc_closes_the_scene_f3_brings_it_back_and_a_new_one_opens() {
    let dir = tempfile::tempdir().unwrap();
    let area = ratatui::layout::Rect::new(0, 0, 100, 30);
    let mut app = sample();
    app.push_image(picture(dir.path()), "a cave");
    let shows = |app: &App| talecraft_tui::scene_area(area, app).is_some();
    assert!(shows(&app));

    typed(&mut app, "hm");
    app.handle_key(key(KeyCode::Esc));
    assert!(shows(&app), "the first Esc clears the line");
    app.handle_key(key(KeyCode::Esc));
    assert!(!shows(&app), "the next one closes the picture");
    assert!(
        draw(&app, 100, 30).contains("🖼 a cave"),
        "its alt text stays in the story"
    );
    app.handle_key(key(KeyCode::F(3)));
    assert!(shows(&app));
    app.handle_key(key(KeyCode::F(3)));
    app.push_image(picture(dir.path()), "another");
    assert!(shows(&app));
}

#[test]
fn pictures_can_live_in_the_story_and_scroll_with_it() {
    use talecraft_tui::{inline_pictures, scene_area};
    let dir = tempfile::tempdir().unwrap();
    let area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let mut app = App::new("t", "s");
    app.set_inline_pictures(true);
    app.push(EntryKind::Narration, "Before.");
    app.push_image(picture(dir.path()), "a cave at dawn");
    app.push(EntryKind::Narration, "After.");

    assert!(scene_area(area, &app).is_none(), "no box then");
    let shown = inline_pictures(area, &app);
    assert_eq!(shown.len(), 1);
    // Half the transcript's height at most, at the picture's own proportions.
    assert_eq!((shown[0].size.width, shown[0].size.height), (27, 9));
    assert_eq!(shown[0].top, 2, "under `Before.`");
    let screen = draw(&app, 80, 24);
    let row = |text: &str| screen.lines().position(|l| l.contains(text)).unwrap();
    assert_eq!(
        row("a cave at dawn") - row("Before."),
        2 + 9,
        "room for it, then its text"
    );

    for i in 0..10 {
        app.push(EntryKind::System, &format!("line {i}"));
    }
    let top = inline_pictures(area, &app).first().map(|p| p.top);
    assert!(
        top.is_none_or(|top| top < 0),
        "scrolled out at the top: {top:?}"
    );
    app.scroll(1000, area);
    assert_eq!(inline_pictures(area, &app)[0].top, 2);

    app.handle_key(key(KeyCode::F(3)));
    assert!(
        inline_pictures(area, &app).is_empty(),
        "closed: only the text"
    );
}

#[test]
fn narration_shows_while_it_is_written() {
    let mut app = sample();
    app.set_live("Far below, a bell");
    assert!(draw(&app, 100, 24).contains("Far below, a bell"));
    app.set_live("");
    assert!(!draw(&app, 100, 24).contains("Far below"));
}

#[test]
fn a_scripts_screen_takes_its_keys_until_you_type() {
    use talecraft_core::canvas::Canvas;
    let pair = |key: &str, what: &str| (key.to_owned(), what.to_owned());
    let keys = vec![pair("left", "Back"), pair("a", "Strike")];
    let mut app = sample();
    app.set_canvas(Some(Canvas::new("{red}R{/}  @\nHP 3", keys, None)));
    let screen = draw(&app, 100, 24);
    assert!(
        screen.contains("R  @") && screen.contains("HP 3"),
        "{screen}"
    );
    assert!(screen.contains("[left] Back  [a] Strike"), "{screen}");
    assert!(
        screen.contains("Taken: brass lamp."),
        "the story stays: {screen}"
    );

    assert_eq!(
        app.handle_key(key(KeyCode::Left)),
        Action::Key("left".into())
    );
    assert_eq!(
        app.handle_key(key(KeyCode::Char('a'))),
        Action::Key("a".into())
    );
    // Any other key types, and then every key does.
    typed(&mut app, "hah");
    assert_eq!(app.input(), "hah");
    assert!(!app.plays());
    app.handle_key(key(KeyCode::Enter));
    assert!(app.plays());
    // Esc: to type a line that starts with one of the keys.
    app.handle_key(key(KeyCode::Esc));
    typed(&mut app, "a");
    assert_eq!(app.input(), "a");
    app.handle_key(key(KeyCode::Backspace));
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(
        app.handle_key(key(KeyCode::Char('a'))),
        Action::Key("a".into())
    );
    app.set_canvas(None);
    typed(&mut app, "a");
    assert_eq!(app.input(), "a");
}

/// A game that is played on its own screen: ten lines, nine keys.
fn on_a_screen() -> App {
    use talecraft_core::canvas::Canvas;
    let line = "─".repeat(36);
    let text = format!(
        "{{yellow}}Day 3/14  Evening{{/}}   $30\nEnergy ████░░░░\n{line}\n   ( ^_^ )   Mara\n   \
         night baker, 29\n♥ ████░░░░░░░░░░░░░░░░ 20\nTime left ● ●\n{line}"
    );
    let keys = "up:Up down:Down t:Talk d:Date g:Gift w:Work r:Rest c:Confess l:Leave";
    let keys = keys.split(' ').filter_map(|k| k.split_once(':'));
    let keys = keys.map(|(k, what)| (k.to_owned(), what.to_owned()));
    let mut app = sample();
    app.set_canvas(Some(Canvas::new(&text, keys.collect(), None)));
    app
}

#[test]
fn a_picture_goes_beside_a_games_own_screen() {
    let mut app = on_a_screen();
    app.set_scene("/tmp/mara.jpg".into(), "a baker behind her counter");
    let screen = draw(&app, 160, 45);
    insta::assert_snapshot!("game_on_a_screen_with_picture_160x45", screen);
    let area = ratatui::layout::Rect::new(0, 0, 160, 45);
    let picture = talecraft_tui::scene_area(area, &app).expect("room beside it");
    assert!(picture.width >= 40 && picture.height >= 14, "{picture:?}");
    // Esc closes it, and the screen has the width again.
    app.handle_key(key(KeyCode::F(3)));
    assert!(talecraft_tui::scene_area(area, &app).is_none());
    assert!(!draw(&app, 160, 45).contains("a baker behind"));
}

#[test]
fn without_room_beside_the_screen_pictures_go_into_the_story() {
    use talecraft_tui::{inline_pictures, scene_area};
    let file = tempfile::tempdir().unwrap();
    let path = file.path().join("mara.png");
    image::RgbImage::new(96, 64).save(&path).unwrap();
    let mut app = on_a_screen();
    app.push_image(path, "a baker behind her counter");
    let area = ratatui::layout::Rect::new(0, 0, 80, 40);
    assert!(scene_area(area, &app).is_none());
    assert_eq!(inline_pictures(area, &app).len(), 1);
    // All keys are there, in as many lines as they need, and the story keeps its part.
    for (width, height) in [(80, 40), (80, 24), (50, 24)] {
        let screen = draw(&app, width, height);
        assert!(
            screen.contains("[up] Up") && screen.contains("[l] Leave"),
            "{screen}"
        );
        assert!(screen.contains("a baker behind"), "{screen}");
    }
}
