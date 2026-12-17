//! The input line shared by every screen: a rounded box, Claude Code style, with
//! history, the autocompletion menu under it, and the footer line.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph};
use talecraft_core::game::Completion;

/// Rows of the autocompletion menu; longer lists scroll with the selection.
pub(crate) const MENU_ROWS: usize = 8;
/// The input box grows with wrapped text up to this many lines.
const INPUT_MAX_LINES: usize = 5;

/// What the line did with a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LineAction {
    /// Handled; nothing more to do.
    None,
    /// The player sent this text.
    Submit(String),
    /// Not for the line: the screen may use it (arrows for a list, Enter on an
    /// empty line, Esc on an empty line...).
    Unhandled,
}

/// The editable line, its history and its autocompletion state.
#[derive(Debug, Clone, Default)]
pub(crate) struct InputLine {
    text: Vec<char>,
    cursor: usize,
    with_history: bool,
    history: Vec<String>,
    history_pos: Option<usize>,
    draft: String,
    completions: Vec<Completion>,
    selected: usize,
    dismissed: bool,
}

pub(crate) fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

impl InputLine {
    /// A line; `with_history` is for the game screen: ↑/↓ walk earlier lines, and
    /// Shift+Enter adds a line. The menus' lines are single commands.
    pub(crate) fn new(with_history: bool) -> Self {
        InputLine {
            with_history,
            ..Default::default()
        }
    }

    pub(crate) fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub(crate) fn set_text(&mut self, text: &str) {
        self.text = text.chars().collect();
        self.cursor = self.text.len();
        self.dismissed = false;
    }

    pub(crate) fn set_completions(&mut self, completions: Vec<Completion>) {
        if completions != self.completions {
            self.selected = 0;
        }
        self.completions = completions;
    }

    pub(crate) fn menu_visible(&self) -> bool {
        !self.dismissed && !self.completions.is_empty()
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    pub(crate) fn handle_key(&mut self, key: KeyEvent) -> LineAction {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        // Not every terminal tells Shift+Enter from Enter: Alt+Enter and Ctrl+J always work.
        if key.code == KeyCode::Enter && ctrl && self.with_history && self.text.is_empty() {
            return LineAction::Submit("/continue".to_owned());
        }
        let newline = match key.code {
            KeyCode::Enter => shift || alt || ctrl,
            KeyCode::Char('j') => ctrl,
            _ => false,
        };
        if newline && self.with_history {
            self.text.insert(self.cursor, '\n');
            self.cursor += 1;
            return LineAction::None;
        }
        if self.menu_visible()
            && let Some(action) = self.menu_key(key.code)
        {
            return action;
        }
        match key.code {
            // Ctrl+Backspace is Ctrl+H in older terminals.
            KeyCode::Backspace if ctrl || alt => self.delete_to(self.word_left()),
            KeyCode::Char('h' | 'w') if ctrl => self.delete_to(self.word_left()),
            KeyCode::Delete if ctrl || alt => self.delete_to(self.word_right()),
            KeyCode::Left if ctrl || alt => self.cursor = self.word_left(),
            KeyCode::Right if ctrl || alt => self.cursor = self.word_right(),
            KeyCode::Char(c) if !ctrl => {
                self.text.insert(self.cursor, c);
                self.cursor += 1;
                self.dismissed = false;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.cursor);
                self.dismissed = false;
            }
            KeyCode::Delete if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
                self.dismissed = false;
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.text.len()),
            KeyCode::Home => self.cursor = self.line_start(self.cursor),
            KeyCode::End => self.cursor = self.line_end(self.cursor),
            KeyCode::Esc if !self.text.is_empty() => self.set_text(""),
            KeyCode::Up if self.line_start(self.cursor) > 0 => {
                let start = self.line_start(self.cursor);
                let above = self.line_start(start - 1);
                self.cursor = (above + self.cursor - start).min(start - 1);
            }
            KeyCode::Down if self.line_end(self.cursor) < self.text.len() => {
                let below = self.line_end(self.cursor) + 1;
                let column = self.cursor - self.line_start(self.cursor);
                self.cursor = (below + column).min(self.line_end(below));
            }
            KeyCode::Up if self.with_history => self.history_step(-1),
            KeyCode::Down if self.with_history => self.history_step(1),
            KeyCode::Enter if !self.text().trim().is_empty() => return self.submit(),
            _ => return LineAction::Unhandled,
        }
        LineAction::None
    }

    /// Puts pasted text at the cursor, all its lines, without sending anything.
    pub(crate) fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text.trim_end_matches('\n').replace('\t', "    ");
        let pasted: Vec<char> = text
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .collect();
        let end = self.cursor + pasted.len();
        self.text.splice(self.cursor..self.cursor, pasted);
        self.cursor = end;
        self.dismissed = false;
    }

    /// Deletes between the cursor and `to`, on either side of it.
    fn delete_to(&mut self, to: usize) {
        let (from, to) = (self.cursor.min(to), self.cursor.max(to));
        self.text.drain(from..to);
        self.cursor = from;
        self.dismissed = false;
    }

    /// Where the word before the cursor starts (spaces after it are skipped).
    fn word_left(&self) -> usize {
        let mut i = self.cursor;
        while i > 0 && self.text[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !self.text[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    /// Where the word after the cursor ends.
    fn word_right(&self) -> usize {
        let mut i = self.cursor;
        while i < self.text.len() && self.text[i].is_whitespace() {
            i += 1;
        }
        while i < self.text.len() && !self.text[i].is_whitespace() {
            i += 1;
        }
        i
    }

    /// The start of the line that holds position `at`.
    fn line_start(&self, at: usize) -> usize {
        self.text[..at]
            .iter()
            .rposition(|&c| c == '\n')
            .map_or(0, |i| i + 1)
    }

    /// The end of the line that holds position `at` (its `\n`, or the end of the text).
    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .iter()
            .position(|&c| c == '\n')
            .map_or(self.text.len(), |i| at + i)
    }

    /// Keys for the open completion menu. `None` lets the key through.
    fn menu_key(&mut self, code: KeyCode) -> Option<LineAction> {
        let last = self.completions.len().saturating_sub(1);
        match code {
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected = (self.selected + 1).min(last),
            KeyCode::Esc => self.dismissed = true,
            KeyCode::Tab => {
                let choice = self.completions[self.selected].text.clone();
                self.set_text(&choice);
            }
            KeyCode::Enter => {
                let choice = self.completions[self.selected].text.clone();
                if choice.trim_end() == self.text().trim() {
                    return None; // already typed: submit it as it is
                }
                self.set_text(&choice);
                if choice.ends_with(' ') {
                    return Some(LineAction::None); // it still needs an argument
                }
                return Some(self.submit());
            }
            _ => return None,
        }
        Some(LineAction::None)
    }

    fn submit(&mut self) -> LineAction {
        let line = self.text().trim().to_owned();
        if self.with_history {
            self.history.push(line.clone());
        }
        self.history_pos = None;
        self.set_text("");
        self.completions.clear();
        LineAction::Submit(line)
    }

    fn history_step(&mut self, direction: isize) {
        if self.history.is_empty() {
            return;
        }
        let next = match (self.history_pos, direction) {
            (None, d) if d < 0 => {
                self.draft = self.text();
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
        self.set_text(&text);
    }

    /// The text as rows of at most `width` characters, starting with the `> ` prompt
    /// (new lines line up with it), and the cursor's row and column.
    fn rows(&self, width: usize) -> (Vec<String>, usize, usize) {
        let width = width.max(1);
        let mut rows = vec!["> ".to_owned()];
        let mut column = 2;
        let mut at = (0, 2);
        for (i, &c) in self.text.iter().enumerate() {
            if column >= width && c != '\n' {
                rows.push(String::new());
                column = 0;
            }
            if i == self.cursor {
                at = (rows.len() - 1, column);
            }
            if c == '\n' {
                rows.push("  ".to_owned());
                column = 2;
            } else if let Some(row) = rows.last_mut() {
                row.push(c);
                column += 1;
            }
        }
        if self.cursor == self.text.len() {
            if column >= width {
                rows.push(String::new());
                column = 0;
            }
            at = (rows.len() - 1, column);
        }
        (rows, at.0, at.1)
    }

    /// Height of the box for a screen `width` wide (borders included).
    pub(crate) fn box_height(&self, width: u16) -> u16 {
        let inner = width.saturating_sub(4).max(1) as usize;
        self.rows(inner).0.len().clamp(1, INPUT_MAX_LINES) as u16 + 2
    }

    /// Height of what goes under the box: the completion menu, or one footer line.
    pub(crate) fn below_height(&self) -> u16 {
        if self.menu_visible() {
            self.completions.len().min(MENU_ROWS) as u16
        } else {
            1
        }
    }

    /// Draws the box and places the cursor.
    pub(crate) fn render_box(&self, frame: &mut Frame, area: Rect) {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(dim())
            .padding(Padding::horizontal(1));
        let inner = block.inner(area);
        frame.render_widget(block, area);

        let width = inner.width.max(1) as usize;
        let (rows, cursor_row, cursor_column) = self.rows(width);
        // Keep the cursor's row visible when the text is longer than the box.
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
        let x = inner.x + cursor_column as u16;
        let y = inner.y + (cursor_row - first) as u16;
        frame.set_cursor_position(Position::new(x.min(inner.right().saturating_sub(1)), y));
    }

    /// Draws the completion menu (when open) or the footer line with `left` and `right`.
    pub(crate) fn render_below(
        &self,
        frame: &mut Frame,
        area: Rect,
        left: (&str, Style),
        right: &[String],
    ) {
        if self.menu_visible() {
            self.render_menu(frame, area);
        } else {
            render_footer(frame, area, left, right);
        }
    }

    fn render_menu(&self, frame: &mut Frame, area: Rect) {
        let rows = area.height as usize;
        let first = self.selected.saturating_sub(rows.saturating_sub(1));
        let label_width = self
            .completions
            .iter()
            .map(|c| c.label.chars().count())
            .max()
            .unwrap_or(0)
            .min(28);
        let lines: Vec<Line> = self
            .completions
            .iter()
            .enumerate()
            .skip(first)
            .take(rows)
            .map(|(i, c)| {
                let (label_style, detail_style) = if i == self.selected {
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
}

/// One footer line: `left` and the longest of the `right` variants that fits.
/// (Count characters, not bytes: `·` is two bytes in UTF-8.)
pub(crate) fn render_footer(frame: &mut Frame, area: Rect, left: (&str, Style), right: &[String]) {
    let left_text = format!("  {}", left.0);
    let width = area.width as usize;
    let used = left_text.chars().count() + 1;
    let right = right
        .iter()
        .find(|r| used + r.chars().count() <= width)
        .cloned()
        .unwrap_or_default();
    let fill = width.saturating_sub(left_text.chars().count() + right.chars().count());
    let line = Line::from(vec![
        Span::styled(left_text, left.1),
        Span::raw(" ".repeat(fill)),
        Span::styled(right, dim()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}
