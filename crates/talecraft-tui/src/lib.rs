//! Talecraft's terminal frontend (ratatui). It draws what the core gives it and sends
//! typed lines back: no game logic lives here (SPEC §19, UI.md §5.1).
//!
//! The bottom of the screen works like Claude Code's:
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

use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph};
use talecraft_core::game::{Completion, Panel};
use talecraft_core::input::{Input, hint, parse};

/// Below this width the panel column is hidden (UI.md §5.1).
const PANELS_MIN_WIDTH: u16 = 80;
const PANEL_WIDTH: u16 = 30;
const SCROLL_STEP: usize = 10;
/// Rows of the autocompletion menu; longer lists scroll with the selection.
const MENU_ROWS: usize = 8;
/// The input box grows with wrapped text up to this many lines.
const INPUT_MAX_LINES: usize = 5;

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

/// What the screen needs from the game: handle a line, and suggest completions.
pub trait Driver {
    /// Handles one submitted line, adding its results to `app`. Returns `false` to quit.
    fn submit(&mut self, app: &mut App, line: String) -> bool;
    /// Suggestions for the text typed so far.
    fn complete(&mut self, input: &str) -> Vec<Completion>;
}

/// The screen's state.
#[derive(Debug, Clone)]
pub struct App {
    title: String,
    status: String,
    busy: Option<String>,
    transcript: Vec<Entry>,
    panels: Vec<Panel>,
    input: Vec<char>,
    cursor: usize,
    history: Vec<String>,
    history_pos: Option<usize>,
    draft: String,
    scroll_back: usize,
    completions: Vec<Completion>,
    selected: usize,
    dismissed: bool,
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
            input: Vec::new(),
            cursor: 0,
            history: Vec::new(),
            history_pos: None,
            draft: String::new(),
            scroll_back: 0,
            completions: Vec::new(),
            selected: 0,
            dismissed: false,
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
        if completions != self.completions {
            self.selected = 0;
        }
        self.completions = completions;
    }

    /// Whether the autocompletion menu is showing.
    pub fn menu_visible(&self) -> bool {
        !self.dismissed && !self.completions.is_empty()
    }

    /// The highlighted suggestion.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The text on the input line.
    pub fn input(&self) -> String {
        self.input.iter().collect()
    }

    fn set_input(&mut self, text: &str) {
        self.input = text.chars().collect();
        self.cursor = self.input.len();
        self.dismissed = false;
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
        if self.menu_visible()
            && let Some(action) = self.menu_key(key.code)
        {
            return action;
        }
        match key.code {
            KeyCode::Char(c) if !ctrl => {
                self.input.insert(self.cursor, c);
                self.cursor += 1;
                self.dismissed = false;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.input.remove(self.cursor);
                self.dismissed = false;
            }
            KeyCode::Delete if self.cursor < self.input.len() => {
                self.input.remove(self.cursor);
                self.dismissed = false;
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.input.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.input.len(),
            KeyCode::Esc => self.set_input(""),
            KeyCode::Up => self.history_step(-1),
            KeyCode::Down => self.history_step(1),
            KeyCode::PageUp => self.scroll_back += SCROLL_STEP,
            KeyCode::PageDown => self.scroll_back = self.scroll_back.saturating_sub(SCROLL_STEP),
            KeyCode::Enter => return self.submit(),
            _ => {}
        }
        Action::None
    }

    /// Keys that act on the open menu. `None` lets the key through.
    fn menu_key(&mut self, code: KeyCode) -> Option<Action> {
        let last = self.completions.len().saturating_sub(1);
        match code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::Esc => self.dismissed = true,
            KeyCode::Tab => {
                let choice = self.completions[self.selected].text.clone();
                self.set_input(&choice);
            }
            KeyCode::Enter => {
                let choice = self.completions[self.selected].text.clone();
                if choice.trim_end() == self.input().trim() {
                    return None; // already typed: submit it as it is
                }
                self.set_input(&choice);
                if choice.ends_with(' ') {
                    return Some(Action::None); // it still needs an argument
                }
                return Some(self.submit());
            }
            _ => return None,
        }
        Some(Action::None)
    }

    fn submit(&mut self) -> Action {
        let line = self.input().trim().to_owned();
        if line.is_empty() {
            return Action::None;
        }
        self.history.push(line.clone());
        self.history_pos = None;
        self.set_input("");
        self.completions.clear();
        Action::Submit(line)
    }

    fn history_step(&mut self, direction: isize) {
        if self.history.is_empty() {
            return;
        }
        let next = match (self.history_pos, direction) {
            (None, d) if d < 0 => {
                self.draft = self.input();
                Some(self.history.len() - 1)
            }
            (None, _) => None,
            (Some(0), d) if d < 0 => Some(0),
            (Some(i), d) if d < 0 => Some(i - 1),
            (Some(i), _) if i + 1 < self.history.len() => Some(i + 1),
            (Some(_), _) => None,
        };
        self.history_pos = next;
        let text = match next {
            Some(i) => self.history[i].clone(),
            None => self.draft.clone(),
        };
        self.set_input(&text);
    }
}

/// Draws the game screen.
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let box_inner_width = area.width.saturating_sub(4).max(1) as usize;
    let input_lines = input_rows(app, box_inner_width)
        .len()
        .clamp(1, INPUT_MAX_LINES);
    let below = if app.menu_visible() {
        app.completions.len().min(MENU_ROWS)
    } else {
        1
    };
    let [header, body, input, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(input_lines as u16 + 2),
        Constraint::Length(below as u16),
    ])
    .areas(area);

    render_header(frame, header, app);
    let transcript_area = if body.width >= PANELS_MIN_WIDTH && !app.panels.is_empty() {
        let [left, right] =
            Layout::horizontal([Constraint::Min(20), Constraint::Length(PANEL_WIDTH)]).areas(body);
        render_panels(frame, right, &app.panels);
        left
    } else {
        body
    };
    render_transcript(frame, transcript_area, app);
    render_input(frame, input, app);
    if app.menu_visible() {
        render_menu(frame, bottom, app);
    } else {
        render_footer(frame, bottom, app);
    }
}

fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

fn render_header(frame: &mut Frame, area: Rect, app: &App) {
    let right = " play ";
    let title = format!("─ {} ", app.title);
    let fill = (area.width as usize).saturating_sub(title.chars().count() + right.chars().count());
    let line = Line::from(vec![
        Span::styled(title, Style::default().add_modifier(Modifier::BOLD)),
        Span::styled("─".repeat(fill), dim()),
        Span::styled(right, dim()),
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

/// The input as rows of at most `width` characters, starting with the `> ` prompt.
fn input_rows(app: &App, width: usize) -> Vec<String> {
    let text: Vec<char> = "> ".chars().chain(app.input.iter().copied()).collect();
    text.chunks(width.max(1))
        .map(|c| c.iter().collect())
        .collect()
}

fn render_input(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(dim())
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let width = inner.width.max(1) as usize;
    let rows = input_rows(app, width);
    // Keep the cursor's row visible when the text is longer than the box.
    let cursor_index = app.cursor + 2;
    let cursor_row = cursor_index / width;
    let first = cursor_row.saturating_sub(inner.height.saturating_sub(1) as usize);
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(first)
        .take(inner.height as usize)
        .map(|(i, row)| {
            if i == 0 {
                let rest: String = row.chars().skip(2).collect();
                Line::from(vec![
                    Span::styled("> ", Style::default().fg(Color::Cyan)),
                    Span::raw(rest),
                ])
            } else {
                Line::raw(row.clone())
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    let x = inner.x + (cursor_index % width) as u16;
    let y = inner.y + (cursor_row - first) as u16;
    frame.set_cursor_position(Position::new(x.min(inner.right().saturating_sub(1)), y));
}

fn render_menu(frame: &mut Frame, area: Rect, app: &App) {
    let rows = area.height as usize;
    let first = app.selected.saturating_sub(rows.saturating_sub(1));
    let label_width = app
        .completions
        .iter()
        .map(|c| c.label.chars().count())
        .max()
        .unwrap_or(0)
        .min(28);
    let lines: Vec<Line> = app
        .completions
        .iter()
        .enumerate()
        .skip(first)
        .take(rows)
        .map(|(i, c)| {
            let (label_style, detail_style) = if i == app.selected {
                let s = Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD);
                (s, Style::default().fg(Color::Cyan))
            } else {
                (Style::default(), dim())
            };
            Line::from(vec![
                Span::raw("  "),
                Span::styled(format!("{:<label_width$}", c.label), label_style),
                Span::raw("   "),
                Span::styled(c.detail.clone(), detail_style),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let (left, style) = match &app.busy {
        Some(busy) => (format!("  {busy}"), Style::default().fg(Color::Yellow)),
        None => (format!("  {}", hint(&app.input())), dim()),
    };
    let width = area.width as usize;
    let used = left.chars().count() + 1;
    // Count characters, not bytes: `·` is two bytes in UTF-8.
    let right = [
        format!("{} · F1 help ", app.status),
        format!("{} ", app.status),
        String::new(),
    ]
    .into_iter()
    .find(|r| used + r.chars().count() <= width)
    .unwrap_or_default();
    let fill = width.saturating_sub(left.chars().count() + right.chars().count());
    let line = Line::from(vec![
        Span::styled(left, style),
        Span::raw(" ".repeat(fill)),
        Span::styled(right, dim()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// Runs the screen until the player quits.
pub fn run(mut app: App, driver: &mut impl Driver) -> io::Result<()> {
    let mut terminal = ratatui::init();
    let result = (|| -> io::Result<()> {
        loop {
            terminal.draw(|frame| render(frame, &app))?;
            let Event::Key(key) = event::read()? else {
                continue;
            };
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match app.handle_key(key) {
                Action::None => {}
                Action::Quit => return Ok(()),
                Action::Submit(line) => {
                    if !matches!(parse(&line), Input::Command { .. }) {
                        app.set_busy(Some("the narrator is writing…"));
                        terminal.draw(|frame| render(frame, &app))?;
                    }
                    let keep_going = driver.submit(&mut app, line);
                    app.set_busy(None);
                    if !keep_going {
                        return Ok(());
                    }
                }
            }
            let suggestions = driver.complete(&app.input());
            app.set_completions(suggestions);
        }
    })();
    ratatui::restore();
    result
}
