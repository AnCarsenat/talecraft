//! The main menu and the library screen (UI.md §4.2, §4.3).

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use talecraft_tui::menu::{
    LibraryItem, LibraryScreen, MainMenu, MenuChoice, render_library, render_menu,
};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn typed<T>(screen: &mut T, text: &str, handle: impl Fn(&mut T, KeyEvent)) {
    for c in text.chars() {
        handle(screen, key(KeyCode::Char(c)));
    }
}

fn items() -> Vec<LibraryItem> {
    vec![
        LibraryItem {
            name: "hello-cave".into(),
            title: "Hello, cave".into(),
            summary: None,
            facts: "example".into(),
            problem: None,
        },
        LibraryItem {
            name: "lamp-and-key".into(),
            title: "The Lamp and the Key".into(),
            summary: Some("A dark cave, a brass lamp, and something that hums back.".into()),
            facts: "classic · cave · tutorial · 20m · everyone · example".into(),
            problem: None,
        },
        LibraryItem {
            name: "broken".into(),
            title: "broken".into(),
            summary: None,
            facts: "yours".into(),
            problem: Some("scenario.toml:2:10: invalid type".into()),
        },
    ]
}

fn menu() -> MainMenu {
    MainMenu::new(
        "0.0.1",
        "ollama · qwen3:14b",
        vec!["hello-cave".into(), "lamp-and-key".into()],
    )
}

fn draw(render: impl Fn(&mut ratatui::Frame), width: u16, height: u16) -> String {
    let mut terminal =
        Terminal::new(TestBackend::new(width, height)).unwrap_or_else(|e| panic!("{e}"));
    terminal
        .draw(|f| render(f))
        .unwrap_or_else(|e| panic!("{e}"));
    terminal.backend().to_string()
}

#[test]
fn arrows_and_enter_pick_a_menu_item() {
    let mut m = menu();
    assert_eq!(
        m.handle_key(key(KeyCode::Enter)),
        Some(MenuChoice::NewGame(None)),
        "New game is first"
    );
    for _ in 0..10 {
        m.handle_key(key(KeyCode::Down));
    }
    assert_eq!(
        m.handle_key(key(KeyCode::Enter)),
        Some(MenuChoice::Quit),
        "Quit is last"
    );
}

#[test]
fn items_that_are_not_built_yet_say_so() {
    let mut m = menu();
    m.handle_key(key(KeyCode::Down));
    m.handle_key(key(KeyCode::Down));
    assert_eq!(
        m.handle_key(key(KeyCode::Enter)),
        None,
        "Join game stays on the menu"
    );
    assert!(
        m.message().unwrap_or("").contains("coming soon"),
        "{:?}",
        m.message()
    );
}

#[test]
fn everything_is_also_a_typed_command() {
    let mut m = menu();
    typed(&mut m, "/new lamp", |m, k| {
        m.handle_key(k);
    });
    assert_eq!(
        m.handle_key(key(KeyCode::Enter)),
        Some(MenuChoice::NewGame(Some("lamp".into())))
    );

    let mut m = menu();
    typed(&mut m, "/quit", |m, k| {
        m.handle_key(k);
    });
    assert_eq!(m.handle_key(key(KeyCode::Enter)), Some(MenuChoice::Quit));
}

#[test]
fn menu_commands_and_scenario_names_autocomplete() {
    let m = menu();
    let all: Vec<String> = m.complete("/").into_iter().map(|c| c.text).collect();
    assert!(
        all.contains(&"/new ".to_owned()) && all.contains(&"/quit".to_owned()),
        "{all:?}"
    );
    let names: Vec<String> = m.complete("/new l").into_iter().map(|c| c.text).collect();
    assert_eq!(names, vec!["/new lamp-and-key"]);
}

#[test]
fn ctrl_c_quits_from_the_menu() {
    let mut m = menu();
    assert_eq!(
        m.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Some(MenuChoice::Quit)
    );
}

#[test]
fn the_library_filters_as_you_type_and_enter_picks() {
    let mut l = LibraryScreen::new(items());
    typed(&mut l, "lamp", |l, k| {
        l.handle_key(k);
    });
    assert_eq!(l.visible().len(), 1);
    assert_eq!(
        l.handle_key(key(KeyCode::Enter)),
        Some(Some("lamp-and-key".into()))
    );
}

#[test]
fn the_library_goes_back_with_esc_and_does_not_play_broken_scenarios() {
    let mut l = LibraryScreen::new(items());
    assert_eq!(l.handle_key(key(KeyCode::Esc)), Some(None));

    let mut l = LibraryScreen::new(items());
    l.handle_key(key(KeyCode::Down));
    l.handle_key(key(KeyCode::Down));
    assert_eq!(
        l.handle_key(key(KeyCode::Enter)),
        None,
        "a broken scenario can't be started"
    );
}

#[test]
fn main_menu_80x24() {
    let m = menu();
    insta::assert_snapshot!(draw(|f| render_menu(f, &m), 80, 24));
}

#[test]
fn library_80x24() {
    let mut l = LibraryScreen::new(items());
    l.handle_key(key(KeyCode::Down));
    insta::assert_snapshot!(draw(|f| render_library(f, &l), 80, 24));
}

#[test]
fn continue_comes_first_when_there_is_an_autosave() {
    let mut m = menu().with_continue("The Lamp and the Key · 14 min ago");
    assert_eq!(
        m.handle_key(key(KeyCode::Enter)),
        Some(MenuChoice::Continue)
    );

    let mut m = menu();
    typed(&mut m, "/continue", |m, k| {
        m.handle_key(k);
    });
    assert_eq!(m.handle_key(key(KeyCode::Enter)), None);
    assert!(m.message().unwrap_or("").contains("nothing to continue"));
}

#[test]
fn load_game_opens_the_saves_or_loads_one_by_name() {
    let mut m = menu();
    m.handle_key(key(KeyCode::Down));
    assert_eq!(
        m.handle_key(key(KeyCode::Enter)),
        Some(MenuChoice::Load(None))
    );

    let mut m = menu();
    typed(&mut m, "/load before-the-hall", |m, k| {
        m.handle_key(k);
    });
    assert_eq!(
        m.handle_key(key(KeyCode::Enter)),
        Some(MenuChoice::Load(Some("before-the-hall".into())))
    );
}

#[test]
fn main_menu_with_continue_80x24() {
    let m = menu().with_continue("The Lamp and the Key · 14 min ago");
    insta::assert_snapshot!(draw(|f| render_menu(f, &m), 80, 24));
}

#[test]
fn a_new_scenario_from_the_menu_line() {
    let typed = |text: &str| {
        let mut menu = MainMenu::new("0.0.1", "mock", vec!["lamp-and-key".into()]);
        for c in text.chars() {
            menu.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        menu.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
    };
    let new = |about: Option<&str>| Some(MenuChoice::NewScenario(about.map(str::to_owned)));
    assert_eq!(typed("/new scenario"), new(None));
    assert_eq!(
        typed("/new scenario a date in Lisbon"),
        new(Some("a date in Lisbon"))
    );
    assert_eq!(
        typed("/new lamp-and-key"),
        Some(MenuChoice::NewGame(Some("lamp-and-key".into())))
    );
    let menu = MainMenu::new("0.0.1", "mock", vec!["lamp-and-key".into()]);
    let labels: Vec<String> = menu
        .complete("/new ")
        .into_iter()
        .map(|c| c.label)
        .collect();
    assert_eq!(labels, ["New scenario", "lamp-and-key"]);
}

#[test]
fn the_new_game_list_always_offers_a_new_scenario() {
    use talecraft_tui::menu::NEW_ITEM;
    let item = |name: &str, title: &str| LibraryItem {
        name: name.into(),
        title: title.into(),
        summary: None,
        facts: String::new(),
        problem: None,
    };
    let pick = |text: &str| {
        let items = vec![item(NEW_ITEM, "+ New scenario"), item("lamp", "The Lamp")];
        let mut list = LibraryScreen::new(items);
        for c in text.chars() {
            list.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        let shown = list.visible().len();
        let picked = list.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        (shown, picked.flatten().unwrap_or_default())
    };
    assert_eq!(pick(""), (2, NEW_ITEM.to_owned()));
    assert_eq!(pick("lam"), (2, NEW_ITEM.to_owned()), "still a filter");
    // Naming nothing in the list, what was typed is what the new one should be.
    assert_eq!(pick("a duel"), (1, format!("{NEW_ITEM}a duel")));
}
