//! The main menu and the library (UI.md §4.2, §4.3). Both end with the same input line
//! as the game: every item is also a typed command (`/new lamp`, `/quit`).

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph, Wrap};
use talecraft_core::game::Completion;

use crate::line::{InputLine, LineAction, dim};
use crate::render_header;

/// What the player chose on the main menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuChoice {
    /// Start a new game: open the library, or the scenario named (`/new lamp`).
    NewGame(Option<String>),
    /// Leave Talecraft.
    Quit,
}

/// One menu item: label, command, description, and whether it works yet.
struct Item {
    label: &'static str,
    command: &'static str,
    detail: &'static str,
    ready: bool,
}

const ITEMS: [Item; 6] = [
    Item {
        label: "New game",
        command: "/new",
        detail: "Pick a scenario and play",
        ready: true,
    },
    Item {
        label: "Load game",
        command: "/load",
        detail: "coming soon",
        ready: false,
    },
    Item {
        label: "Join game",
        command: "/join",
        detail: "coming soon",
        ready: false,
    },
    Item {
        label: "Create",
        command: "/create",
        detail: "coming soon",
        ready: false,
    },
    Item {
        label: "Settings",
        command: "/settings",
        detail: "coming soon",
        ready: false,
    },
    Item {
        label: "Quit",
        command: "/quit",
        detail: "Leave Talecraft",
        ready: true,
    },
];

/// The main menu's state.
#[derive(Debug, Clone)]
pub struct MainMenu {
    version: String,
    status: String,
    scenarios: Vec<String>,
    selected: usize,
    line: InputLine,
    message: Option<String>,
}

impl MainMenu {
    /// A menu showing `version` and `status` (e.g. the model), offering `scenarios`
    /// (names) to `/new`.
    pub fn new(version: &str, status: &str, scenarios: Vec<String>) -> Self {
        MainMenu {
            version: version.to_owned(),
            status: status.to_owned(),
            scenarios,
            selected: 0,
            line: InputLine::new(false),
            message: None,
        }
    }

    /// The last message shown under the items (e.g. "Load game is coming soon.").
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Shows a message under the items (e.g. why a scenario could not start).
    pub fn set_message(&mut self, message: &str) {
        self.message = Some(message.to_owned());
    }

    /// The text on the input line.
    pub fn input(&self) -> String {
        self.line.text()
    }

    /// Replaces the autocompletion suggestions.
    pub fn set_completions(&mut self, completions: Vec<Completion>) {
        self.line.set_completions(completions);
    }

    /// Suggestions for the menu's input line: its commands, then scenario names.
    pub fn complete(&self, input: &str) -> Vec<Completion> {
        let Some(rest) = input.trim_start().strip_prefix('/') else {
            return Vec::new();
        };
        match rest.split_once(' ') {
            None => ITEMS
                .iter()
                .map(|i| (i.command, i.detail))
                .chain([("/help", "Show the menu commands")])
                .filter(|(command, _)| command[1..].starts_with(&rest.to_lowercase()))
                .map(|(command, detail)| Completion {
                    text: if command == "/new" {
                        "/new ".to_owned()
                    } else {
                        command.to_owned()
                    },
                    label: if command == "/new" {
                        "/new [scenario]".to_owned()
                    } else {
                        command.to_owned()
                    },
                    detail: detail.to_owned(),
                })
                .collect(),
            Some(("new", partial)) => {
                let partial = partial.trim().to_lowercase();
                self.scenarios
                    .iter()
                    .filter(|name| name.to_lowercase().starts_with(&partial))
                    .map(|name| Completion {
                        text: format!("/new {name}"),
                        label: name.clone(),
                        detail: "scenario".to_owned(),
                    })
                    .collect()
            }
            Some(_) => Vec::new(),
        }
    }

    /// Handles a key. Returns a choice when the menu is done.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<MenuChoice> {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'd'))
        {
            return Some(MenuChoice::Quit);
        }
        match self.line.handle_key(key) {
            LineAction::Submit(text) => self.command(&text),
            LineAction::None => None,
            LineAction::Unhandled => match key.code {
                KeyCode::Up => {
                    self.selected = self.selected.saturating_sub(1);
                    None
                }
                KeyCode::Down => {
                    self.selected = (self.selected + 1).min(ITEMS.len() - 1);
                    None
                }
                KeyCode::Enter => self.activate(self.selected),
                _ => None,
            },
        }
    }

    fn activate(&mut self, index: usize) -> Option<MenuChoice> {
        let item = &ITEMS[index];
        if !item.ready {
            self.message = Some(format!("{} is coming soon.", item.label));
            return None;
        }
        self.message = None;
        match item.command {
            "/new" => Some(MenuChoice::NewGame(None)),
            _ => Some(MenuChoice::Quit),
        }
    }

    fn command(&mut self, text: &str) -> Option<MenuChoice> {
        let (name, args) = match text.split_once(' ') {
            Some((name, args)) => (name, args.trim()),
            None => (text, ""),
        };
        if name == "/new" {
            self.message = None;
            return Some(MenuChoice::NewGame(
                (!args.is_empty()).then(|| args.to_owned()),
            ));
        }
        if name == "/help" {
            self.message = Some(
                "Commands: /new [scenario], /load, /join, /create, /settings, /quit. ↑↓ and Enter work too."
                    .to_owned(),
            );
            return None;
        }
        match ITEMS.iter().position(|i| i.command == name) {
            Some(index) => self.activate(index),
            None => {
                self.message = Some(format!(
                    "There is no {name} here. Type / to see the menu commands."
                ));
                None
            }
        }
    }
}

/// Draws the main menu.
pub fn render_menu(frame: &mut Frame, menu: &MainMenu) {
    let area = frame.area();
    let [body, input, below] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(menu.line.box_height(area.width)),
        Constraint::Length(menu.line.below_height()),
    ])
    .areas(area);

    let mut lines = vec![
        Line::raw(""),
        Line::raw(""),
        Line::styled(
            "T A L E C R A F T",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )
        .centered(),
        Line::styled("the story is free, the rules are real", dim()).centered(),
        Line::raw(""),
    ];
    for (i, item) in ITEMS.iter().enumerate() {
        let selected = i == menu.selected;
        let marker = if selected { "▸ " } else { "  " };
        let label_style = match (selected, item.ready) {
            (true, _) => Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            (false, true) => Style::default(),
            (false, false) => dim(),
        };
        lines.push(
            Line::from(vec![
                Span::styled(format!("{marker}{:<12}", item.label), label_style),
                Span::styled(format!("{:<11}", item.command), dim()),
                Span::styled(format!("{:<24}", item.detail), dim()),
            ])
            .centered(),
        );
    }
    lines.push(Line::raw(""));
    if let Some(message) = &menu.message {
        lines.push(Line::styled(message.clone(), Style::default().fg(Color::Yellow)).centered());
    }
    frame.render_widget(Paragraph::new(lines), body);

    menu.line.render_box(frame, input);
    let right = [
        format!("v{} · {} ", menu.version, menu.status),
        format!("v{} ", menu.version),
        String::new(),
    ];
    menu.line.render_below(
        frame,
        below,
        ("↑↓ choose · Enter open · / commands", dim()),
        &right,
    );
}

/// A scenario as the library shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    /// The name to play it by.
    pub name: String,
    /// Its title.
    pub title: String,
    /// One-line summary.
    pub summary: Option<String>,
    /// Tags, length, rating, source, joined with ` · `.
    pub facts: String,
    /// Why it can't be played, if it can't.
    pub problem: Option<String>,
}

/// The library screen's state: a list filtered by what is typed.
#[derive(Debug, Clone)]
pub struct LibraryScreen {
    items: Vec<LibraryItem>,
    selected: usize,
    line: InputLine,
    message: Option<String>,
}

impl LibraryScreen {
    /// A library of `items`.
    pub fn new(items: Vec<LibraryItem>) -> Self {
        LibraryScreen {
            items,
            selected: 0,
            line: InputLine::new(false),
            message: None,
        }
    }

    /// The items matching the typed filter.
    pub fn visible(&self) -> Vec<&LibraryItem> {
        let filter = self.line.text().trim().to_lowercase();
        self.items
            .iter()
            .filter(|i| {
                filter.is_empty()
                    || [&i.name, &i.title, &i.facts]
                        .iter()
                        .any(|f| f.to_lowercase().contains(&filter))
            })
            .collect()
    }

    /// Handles a key. `Some(Some(name))` plays a scenario, `Some(None)` goes back.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<Option<String>> {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c' | 'd'))
        {
            return Some(None);
        }
        let action = match key.code {
            // Enter always picks from the list; the typed text is only a filter.
            KeyCode::Enter => LineAction::Unhandled,
            _ => self.line.handle_key(key),
        };
        let count = self.visible().len();
        self.selected = self.selected.min(count.saturating_sub(1));
        match action {
            LineAction::Unhandled => match key.code {
                KeyCode::Esc => Some(None),
                KeyCode::Up => {
                    self.selected = self.selected.saturating_sub(1);
                    None
                }
                KeyCode::Down => {
                    self.selected = (self.selected + 1).min(count.saturating_sub(1));
                    None
                }
                KeyCode::Enter => {
                    let item = (*self.visible().get(self.selected)?).clone();
                    if let Some(problem) = &item.problem {
                        self.message = Some(format!("Can't play {}: {problem}", item.name));
                        return None;
                    }
                    Some(Some(item.name))
                }
                _ => None,
            },
            _ => None,
        }
    }
}

/// Draws the library.
pub fn render_library(frame: &mut Frame, library: &LibraryScreen) {
    let area = frame.area();
    let [header, body, input, below] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(library.line.box_height(area.width)),
        Constraint::Length(1),
    ])
    .areas(area);
    render_header(frame, header, "Library", " type to filter ");

    let visible = library.visible();
    let [list, detail] = if body.width >= 70 {
        Layout::horizontal([Constraint::Min(30), Constraint::Length(36)]).areas(body)
    } else {
        [body, Rect::default()]
    };
    let mut lines = vec![Line::raw("")];
    if visible.is_empty() {
        lines.push(Line::styled("  No scenario matches.", dim()));
    }
    for (i, item) in visible.iter().enumerate() {
        let selected = i == library.selected;
        let marker = if selected { " ▸ " } else { "   " };
        let style = match (selected, item.problem.is_some()) {
            (true, _) => Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            (false, true) => dim(),
            (false, false) => Style::default(),
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{marker}{:<26}", item.title), style),
            Span::styled(item.name.clone(), dim()),
        ]));
    }
    if let Some(message) = &library.message {
        lines.push(Line::raw(""));
        lines.push(Line::styled(
            format!("  {message}"),
            Style::default().fg(Color::Yellow),
        ));
    }
    frame.render_widget(Paragraph::new(lines), list);

    if detail.width > 0
        && let Some(item) = visible.get(library.selected)
    {
        let mut text = vec![
            Line::styled(
                item.title.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Line::raw(""),
        ];
        if let Some(summary) = &item.summary {
            text.push(Line::raw(summary.clone()));
            text.push(Line::raw(""));
        }
        text.push(Line::styled(item.facts.clone(), dim()));
        if let Some(problem) = &item.problem {
            text.push(Line::raw(""));
            text.push(Line::styled(
                format!("Problem: {problem}"),
                Style::default().fg(Color::Red),
            ));
        }
        text.push(Line::raw(""));
        text.push(Line::styled(format!("talecraft play {}", item.name), dim()));
        let block = Block::default()
            .borders(Borders::LEFT)
            .border_style(dim())
            .padding(Padding::new(2, 1, 1, 0));
        frame.render_widget(
            Paragraph::new(text).wrap(Wrap { trim: true }).block(block),
            detail,
        );
    }

    library.line.render_box(frame, input);
    crate::line::render_footer(
        frame,
        below,
        ("↑↓ choose · Enter play · Esc back · type to filter", dim()),
        &[String::new()],
    );
}
