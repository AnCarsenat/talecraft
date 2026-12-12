//! Talecraft's terminal frontend (ratatui). It draws what the core gives it and sends
//! typed lines back: no game logic lives here (SPEC §19, UI.md §4–§5).
//!
//! Every screen ends with the same input line, like Claude Code's:
//!
//! ```text
//! ─ The Lamp and the Key ───────────────────────────── play
//!  transcript (scrolls)                          │ panels │
//! ╭──────────────────────────────────────────────────────╮
//! │ > /ta                                                │
//! ╰──────────────────────────────────────────────────────╯
//!   /take <item>      Pick something up.       ← autocompletion menu, or
//!   what Enter will do                 model · F1 help   ← the footer line
//! ```

use std::io;

use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph};
use ratatui::{DefaultTerminal, Frame};
use talecraft_core::game::{Completion, Panel};
use talecraft_core::input::{Input, hint, parse};

mod line;
pub mod menu;

use line::{InputLine, LineAction, dim};
use menu::{LibraryScreen, MainMenu, MenuChoice, render_library, render_menu};

/// Below this width the panel column is hidden (UI.md §5.1).
const PANELS_MIN_WIDTH: u16 = 80;
const PANEL_WIDTH: u16 = 30;
const SCROLL_STEP: usize = 10;

/// What a transcript entry is, which decides its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// The player's own line, as typed.
    Player,
    /// The narrator's prose.
    Narration,
    /// A deterministic game reply (command results, help).
    System,
    /// A tool call shown with `--show-tools` (`⚙ ...`).
    Tool,
}

/// One transcript entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its kind.
    pub kind: EntryKind,
    /// Its text (may hold several lines).
    pub text: String,
}

/// What a key press asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing for the caller to do.
    None,
    /// Send this line to the game.
    Submit(String),
    /// Leave.
    Quit,
}

/// How a game screen ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameExit {
    /// The player left the game (`/quit`, `/menu`): back to the menu, if there is one.
    Left,
    /// The player quit the program (Ctrl+C).
    Quit,
}

/// What the game screen needs from the game: handle a line, and suggest completions.
pub trait Driver {
    /// Handles one submitted line, adding its results to `app`. Returns `false` when the
    /// player leaves the game.
    fn submit(&mut self, app: &mut App, line: String) -> bool;
    /// Suggestions for the text typed so far.
    fn complete(&mut self, input: &str) -> Vec<Completion>;
}

/// The game screen's state.
#[derive(Debug, Clone)]
pub struct App {
    title: String,
    status: String,
    busy: Option<String>,
    transcript: Vec<Entry>,
    panels: Vec<Panel>,
    line: InputLine,
    scroll_back: usize,
}

impl App {
    /// A screen for a scenario. `status` is shown in the footer (e.g. the model).
    pub fn new(title: &str, status: &str) -> Self {
        App {
            title: title.to_owned(),
            status: status.to_owned(),
            busy: None,
            transcript: Vec::new(),
            panels: Vec::new(),
            line: InputLine::new(true),
            scroll_back: 0,
        }
    }

    /// Adds a transcript entry and scrolls to the bottom.
    pub fn push(&mut self, kind: EntryKind, text: &str) {
        self.transcript.push(Entry {
            kind,
            text: text.to_owned(),
        });
        self.scroll_back = 0;
    }

    /// Changes the footer status, e.g. after switching the narrator's model.
    pub fn set_status(&mut self, status: &str) {
        status.clone_into(&mut self.status);
    }

    /// Replaces the side panels.
    pub fn set_panels(&mut self, panels: Vec<Panel>) {
        self.panels = panels;
    }

    /// Shows (or clears) a busy message in the footer.
    pub fn set_busy(&mut self, busy: Option<&str>) {
        self.busy = busy.map(str::to_owned);
    }

    /// Replaces the autocompletion suggestions. A different list starts at the top.
    pub fn set_completions(&mut self, completions: Vec<Completion>) {
        self.line.set_completions(completions);
    }

    /// Whether the autocompletion menu is showing.
    pub fn menu_visible(&self) -> bool {
        self.line.menu_visible()
    }

    /// The highlighted suggestion.
    pub fn selected(&self) -> usize {
        self.line.selected()
    }

    /// The text on the input line.
    pub fn input(&self) -> String {
        self.line.text()
    }

    /// Handles one key press. Shortcuts submit the typed command they stand for.
    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c' | 'd') if ctrl => return Action::Quit,
            KeyCode::Char('z') if ctrl => return Action::Submit("/undo".to_owned()),
            KeyCode::F(1) => return Action::Submit("/help".to_owned()),
            _ => {}
        }
        match self.line.handle_key(key) {
            LineAction::Submit(line) => Action::Submit(line),
            LineAction::None => Action::None,
            LineAction::Unhandled => {
                match key.code {
                    KeyCode::PageUp => self.scroll_back += SCROLL_STEP,
                    KeyCode::PageDown => {
                        self.scroll_back = self.scroll_back.saturating_sub(SCROLL_STEP);
                    }
                    _ => {}
                }
                Action::None
            }
        }
    }
}

/// Draws the game screen.
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let [header, body, input, below] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(app.line.box_height(area.width)),
        Constraint::Length(app.line.below_height()),
    ])
    .areas(area);

    render_header(frame, header, &app.title, " play ");
    let transcript_area = if body.width >= PANELS_MIN_WIDTH && !app.panels.is_empty() {
        let [left, right] =
            Layout::horizontal([Constraint::Min(20), Constraint::Length(PANEL_WIDTH)]).areas(body);
        render_panels(frame, right, &app.panels);
        left
    } else {
        body
    };
    render_transcript(frame, transcript_area, app);
    app.line.render_box(frame, input);
    let text = app.line.text();
    let left = match &app.busy {
        Some(busy) => (busy.as_str(), Style::default().fg(Color::Yellow)),
        None => (hint(&text), dim()),
    };
    let right = [
        format!("{} · F1 help ", app.status),
        format!("{} ", app.status),
        String::new(),
    ];
    app.line.render_below(frame, below, left, &right);
}

/// The one-line header: `─ title ───── right`.
pub(crate) fn render_header(frame: &mut Frame, area: Rect, title: &str, right: &str) {
    let title = format!("─ {title} ");
    let fill = (area.width as usize).saturating_sub(title.chars().count() + right.chars().count());
    let line = Line::from(vec![
        Span::styled(title, Style::default().add_modifier(Modifier::BOLD)),
        Span::styled("─".repeat(fill), dim()),
        Span::styled(right.to_owned(), dim()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// The transcript as wrapped, styled lines.
fn transcript_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let width = width.max(10);
    let mut lines = Vec::new();
    for (i, entry) in app.transcript.iter().enumerate() {
        if i > 0 {
            lines.push(Line::raw(""));
        }
        let (prefix, style) = match entry.kind {
            EntryKind::Player => ("> ", Style::default().fg(Color::Cyan)),
            EntryKind::Narration => ("", Style::default()),
            EntryKind::System => ("", Style::default().fg(Color::Yellow)),
            EntryKind::Tool => ("", dim()),
        };
        for paragraph in entry.text.lines() {
            let text = format!("{prefix}{paragraph}");
            for piece in textwrap::wrap(&text, width) {
                lines.push(Line::styled(piece.into_owned(), style));
            }
        }
    }
    lines
}

fn render_transcript(frame: &mut Frame, area: Rect, app: &App) {
    let inner = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        ..area
    };
    let lines = transcript_lines(app, inner.width as usize);
    let height = inner.height as usize;
    let max_back = lines.len().saturating_sub(height);
    let back = app.scroll_back.min(max_back);
    let start = lines.len().saturating_sub(height + back);
    let visible: Vec<Line> = lines.into_iter().skip(start).take(height).collect();
    frame.render_widget(Paragraph::new(visible), inner);
}

fn render_panels(frame: &mut Frame, area: Rect, panels: &[Panel]) {
    let mut y = area.y;
    for panel in panels {
        let height = (panel.lines.len() as u16 + 2).min(area.bottom().saturating_sub(y));
        if height < 3 {
            break;
        }
        let rect = Rect { y, height, ..area };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(dim())
            .padding(Padding::horizontal(1))
            .title(format!(" {} ", panel.title));
        let lines: Vec<Line> = panel.lines.iter().map(|l| Line::raw(l.clone())).collect();
        frame.render_widget(Paragraph::new(lines).block(block), rect);
        y += height;
    }
}

/// The terminal, taken over for the whole session (alternate screen, raw mode), and
/// given back when dropped.
pub struct Tui {
    terminal: DefaultTerminal,
}

impl Tui {
    /// Takes over the terminal.
    pub fn start() -> Self {
        Tui {
            terminal: ratatui::init(),
        }
    }

    fn next_key(&mut self) -> io::Result<KeyEvent> {
        loop {
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                return Ok(key);
            }
        }
    }

    /// Gives the terminal back while `f` runs (for plain prompts, like a hidden key),
    /// then takes it over again.
    pub fn suspend<T>(&mut self, f: impl FnOnce() -> T) -> T {
        ratatui::restore();
        let result = f();
        self.terminal = ratatui::init();
        result
    }

    /// Runs the main menu until the player picks something.
    pub fn menu(&mut self, menu: &mut MainMenu) -> io::Result<MenuChoice> {
        loop {
            self.terminal.draw(|frame| render_menu(frame, menu))?;
            let key = self.next_key()?;
            if let Some(choice) = menu.handle_key(key) {
                return Ok(choice);
            }
            let suggestions = menu.complete(&menu.input());
            menu.set_completions(suggestions);
        }
    }

    /// Runs the library until the player picks a scenario (`Some(name)`) or goes back.
    pub fn library(&mut self, library: &mut LibraryScreen) -> io::Result<Option<String>> {
        loop {
            self.terminal.draw(|frame| render_library(frame, library))?;
            let key = self.next_key()?;
            if let Some(choice) = library.handle_key(key) {
                return Ok(choice);
            }
        }
    }

    /// Runs a game screen until the player leaves it or quits.
    pub fn game(&mut self, app: &mut App, driver: &mut impl Driver) -> io::Result<GameExit> {
        let suggestions = driver.complete(&app.input());
        app.set_completions(suggestions);
        loop {
            self.terminal.draw(|frame| render(frame, app))?;
            let key = self.next_key()?;
            match app.handle_key(key) {
                Action::None => {}
                Action::Quit => return Ok(GameExit::Quit),
                Action::Submit(line) => {
                    if !matches!(parse(&line), Input::Command { .. }) {
                        app.set_busy(Some("the narrator is writing…"));
                        self.terminal.draw(|frame| render(frame, app))?;
                    }
                    let keep_going = driver.submit(app, line);
                    app.set_busy(None);
                    if !keep_going {
                        return Ok(GameExit::Left);
                    }
                }
            }
            let suggestions = driver.complete(&app.input());
            app.set_completions(suggestions);
        }
    }
}

impl Drop for Tui {
    fn drop(&mut self) {
        ratatui::restore();
    }
}

/// Runs one game screen in its own terminal session, until the player leaves or quits.
pub fn run(mut app: App, driver: &mut impl Driver) -> io::Result<()> {
    let mut tui = Tui::start();
    tui.game(&mut app, driver).map(|_| ())
}
