//! Talecraft's terminal frontend (ratatui). It draws what the core gives it and sends
//! typed lines back: no game logic lives here (SPEC §19, UI.md §5.1).
//!
//! ```text
//! ┌ header: title ─────────────────────────────────────── play ┐
//! │ transcript (scrolls)                         │ panels      │
//! ├──────────────────────────────────────────────┴─────────────┤
//! │ > input line                                  prefix hint  │
//! └ status: model · key hints ─────────────────────────────────┘
//! ```

use std::io;

use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph};
use talecraft_core::game::Panel;
use talecraft_core::input::{Input, hint, parse};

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
}

impl App {
    /// A screen for a scenario. `status` is shown in the status bar (e.g. the model).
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

    /// Shows (or clears) a busy message in the status bar.
    pub fn set_busy(&mut self, busy: Option<&str>) {
        self.busy = busy.map(str::to_owned);
    }

    /// The text on the input line.
    pub fn input(&self) -> String {
        self.input.iter().collect()
    }

    fn set_input(&mut self, text: &str) {
        self.input = text.chars().collect();
        self.cursor = self.input.len();
    }

    /// Handles one key press. Shortcuts submit the typed command they stand for.
    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c' | 'd') if ctrl => return Action::Quit,
            KeyCode::Char('z') if ctrl => return Action::Submit("/undo".to_owned()),
            KeyCode::F(1) => return Action::Submit("/help".to_owned()),
            KeyCode::Char(c) if !ctrl => {
                self.input.insert(self.cursor, c);
                self.cursor += 1;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.input.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.input.len() => {
                self.input.remove(self.cursor);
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
            KeyCode::Enter => {
                let line = self.input().trim().to_owned();
                if line.is_empty() {
                    return Action::None;
                }
                self.history.push(line.clone());
                self.history_pos = None;
                self.set_input("");
                return Action::Submit(line);
            }
            _ => {}
        }
        Action::None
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
    let [header, body, input, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(2),
        Constraint::Length(1),
    ])
    .areas(frame.area());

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
    render_status(frame, status, app);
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

fn render_input(frame: &mut Frame, area: Rect, app: &App) {
    let block = Block::default().borders(Borders::TOP).border_style(dim());
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let text = app.input();
    let hint = hint(&text);
    let typed_width = text.chars().count() + 2;
    let room = (inner.width as usize).saturating_sub(typed_width + 1);
    let mut spans = vec![
        Span::styled("> ", Style::default().fg(Color::Cyan)),
        Span::raw(text),
    ];
    if hint.chars().count() < room {
        let pad = room - hint.chars().count();
        spans.push(Span::raw(" ".repeat(pad)));
        spans.push(Span::styled(hint, dim()));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), inner);
    let cursor_x = inner.x + 2 + app.cursor as u16;
    frame.set_cursor_position(Position::new(
        cursor_x.min(inner.right().saturating_sub(1)),
        inner.y,
    ));
}

fn render_status(frame: &mut Frame, area: Rect, app: &App) {
    let (left, style) = match &app.busy {
        Some(busy) => (format!(" {busy}"), Style::default().fg(Color::Yellow)),
        None => (format!(" {}", app.status), dim()),
    };
    let width = area.width as usize;
    let used = left.chars().count() + 1;
    // Longest key hints that still leave a gap after the left part; none if nothing fits.
    // Count characters, not bytes: `·` is two bytes in UTF-8.
    let keys = [
        "^Z undo · F1 help · PgUp scroll · ^C quit ",
        "F1 help · ^C quit ",
        "",
    ]
    .into_iter()
    .find(|k| used + k.chars().count() <= width)
    .unwrap_or("");
    let fill = width.saturating_sub(left.chars().count() + keys.chars().count());
    let line = Line::from(vec![
        Span::styled(left, style),
        Span::raw(" ".repeat(fill)),
        Span::styled(keys, dim()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// Runs the screen until the player quits. `on_submit` handles each typed line (it may
/// block while the narrator writes) and returns `false` to quit.
pub fn run(mut app: App, mut on_submit: impl FnMut(&mut App, String) -> bool) -> io::Result<()> {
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
                    let keep_going = on_submit(&mut app, line);
                    app.set_busy(None);
                    if !keep_going {
                        return Ok(());
                    }
                }
            }
        }
    })();
    ratatui::restore();
    result
}
