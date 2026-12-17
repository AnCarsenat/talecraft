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
    /// Resume the latest autosave.
    Continue,
    /// Start a new game: open the library, or the scenario named (`/new lamp`).
    NewGame(Option<String>),
    /// Make a new scenario in the game screen (`/new scenario`), starting with what was
    /// said already (`/new scenario a date in Lisbon`).
    NewScenario(Option<String>),
    /// Load a save: open the list, or the save named (`/load before-the-hall`).
    Load(Option<String>),
    /// Settings: set up the narrator (the AI model).
    Settings,
    /// Leave Talecraft.
    Quit,
}

/// What follows `/new` to make one instead of picking one.
pub const NEW_SCENARIO: &str = "scenario";

/// One menu item: label, command, description, and whether it works yet.
struct Item {
    label: &'static str,
    command: &'static str,
    detail: String,
    ready: bool,
}

fn item(label: &'static str, command: &'static str, detail: &str, ready: bool) -> Item {
    Item {
        label,
        command,
        detail: detail.to_owned(),
        ready,
    }
}

/// The main menu's state.
#[derive(Debug, Clone)]
pub struct MainMenu {
    version: String,
    status: String,
    scenarios: Vec<String>,
    continue_label: Option<String>,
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
            continue_label: None,
            selected: 0,
            line: InputLine::new(false),
            message: None,
        }
    }

    /// Offers Continue (first), for the latest autosave described by `label`.
    pub fn with_continue(mut self, label: &str) -> Self {
        self.continue_label = Some(label.to_owned());
        self
    }

    fn items(&self) -> Vec<Item> {
        let mut items = Vec::new();
        if let Some(label) = &self.continue_label {
            items.push(item("Continue", "/continue", label, true));
        }
        items.extend([
            item("New game", "/new", "Pick a scenario and play", true),
            item("Load game", "/load", "Resume a saved game", true),
            item("Join game", "/join", "coming soon", false),
            item("Create", "/create", "coming soon", false),
            item(
                "Settings",
                "/settings",
                "Set up the narrator (the AI model)",
                true,
            ),
            item("Quit", "/quit", "Leave Talecraft", true),
        ]);
        items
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
            None => self
                .items()
                .into_iter()
                .map(|i| (i.command, i.detail))
                .chain([("/help", "Show the menu commands".to_owned())])
                .filter(|(command, _)| command[1..].starts_with(&rest.to_lowercase()))
                .map(|(command, detail)| {
                    let (text, label) = match command {
                        "/new" => ("/new ".to_owned(), "/new [scenario]".to_owned()),
                        "/load" => ("/load".to_owned(), "/load [save]".to_owned()),
                        other => (other.to_owned(), other.to_owned()),
                    };
                    Completion {
                        text,
                        label,
                        detail,
                    }
                })
                .collect(),
            Some(("new", partial)) => {
                let partial = partial.trim().to_lowercase();
                let new = NEW_SCENARIO.starts_with(&partial).then(|| Completion {
                    text: format!("/new {NEW_SCENARIO} "),
                    label: "New scenario".to_owned(),
                    detail: "say what it should be, and it is made as you talk".to_owned(),
                });
                let named = self
                    .scenarios
                    .iter()
                    .filter(|name| name.to_lowercase().starts_with(&partial))
                    .map(|name| Completion {
                        text: format!("/new {name}"),
                        label: name.clone(),
                        detail: "scenario".to_owned(),
                    });
                new.into_iter().chain(named).collect()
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
                    self.selected = (self.selected + 1).min(self.items().len() - 1);
                    None
                }
                KeyCode::Enter => self.activate(self.selected),
                _ => None,
            },
        }
    }

    fn activate(&mut self, index: usize) -> Option<MenuChoice> {
        let items = self.items();
        let item = &items[index];
        if !item.ready {
            self.message = Some(format!("{} is coming soon.", item.label));
            return None;
        }
        self.message = None;
        match item.command {
            "/continue" => Some(MenuChoice::Continue),
            "/new" => Some(MenuChoice::NewGame(None)),
            "/load" => Some(MenuChoice::Load(None)),
            "/settings" => Some(MenuChoice::Settings),
            _ => Some(MenuChoice::Quit),
        }
    }

    fn command(&mut self, text: &str) -> Option<MenuChoice> {
        let (name, args) = match text.split_once(' ') {
            Some((name, args)) => (name, args.trim()),
            None => (text, ""),
        };
        if name == "/new"
            && let Some(about) = args.strip_prefix(NEW_SCENARIO)
            && (about.is_empty() || about.starts_with(' '))
        {
            self.message = None;
            let about = about.trim();
            return Some(MenuChoice::NewScenario(
                (!about.is_empty()).then(|| about.to_owned()),
            ));
        }
        if name == "/new" {
            self.message = None;
            return Some(MenuChoice::NewGame(
                (!args.is_empty()).then(|| args.to_owned()),
            ));
        }
        if name == "/load" && !args.is_empty() {
            self.message = None;
            return Some(MenuChoice::Load(Some(args.to_owned())));
        }
        if name == "/continue" && self.continue_label.is_none() {
            self.message = Some("There is nothing to continue yet.".to_owned());
            return None;
        }
        if name == "/help" {
            self.message = Some(
                "Commands: /continue, /new [name], /new scenario [what it should be], /load [save], /join, /create, /settings, /quit. ↑↓ and Enter work too."
                    .to_owned(),
            );
            return None;
        }
        match self.items().iter().position(|i| i.command == name) {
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
    for (i, item) in menu.items().iter().enumerate() {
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
                Span::styled(format!("{:<34}", item.detail), dim()),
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

/// The name of the list entry that makes a new scenario. What was typed into the list
/// follows it, if that names nothing there.
pub const NEW_ITEM: &str = "+new ";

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
    title: String,
    verb: String,
    items: Vec<LibraryItem>,
    selected: usize,
    line: InputLine,
    message: Option<String>,
}

impl LibraryScreen {
    /// A library of `items`.
    pub fn new(items: Vec<LibraryItem>) -> Self {
        Self::titled("Library", "play", items)
    }

    /// The same list screen for something else, e.g. `("Load game", "load", saves)`.
    pub fn titled(title: &str, verb: &str, items: Vec<LibraryItem>) -> Self {
        LibraryScreen {
            title: title.to_owned(),
            verb: verb.to_owned(),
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
                    // Always there: what is typed may be what the new one should be.
                    || i.name == NEW_ITEM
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
                        self.message =
                            Some(format!("Can't {} {}: {problem}", self.verb, item.name));
                        return None;
                    }
                    // With nothing else matching, what was typed is the idea for it.
                    let typed = self.line.text().trim().to_owned();
                    if item.name == NEW_ITEM && count == 1 && !typed.is_empty() {
                        return Some(Some(format!("{NEW_ITEM}{typed}")));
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
    render_header(frame, header, &library.title, " type to filter ");

    let visible = library.visible();
    let [list, detail] = if body.width >= 70 {
        Layout::horizontal([Constraint::Min(30), Constraint::Length(36)]).areas(body)
    } else {
        [body, Rect::default()]
    };
    let mut lines = vec![Line::raw("")];
    if visible.is_empty() {
        lines.push(Line::styled("  Nothing here matches.", dim()));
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
        if library.verb == "play" {
            text.push(Line::raw(""));
            text.push(Line::styled(format!("talecraft play {}", item.name), dim()));
        }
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
    let keys = format!(
        "↑↓ choose · Enter {} · Esc back · type to filter",
        library.verb
    );
    crate::line::render_footer(frame, below, (&keys, dim()), &[String::new()]);
}
