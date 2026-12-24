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

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind,
};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};
use talecraft_core::canvas::Canvas;
pub use talecraft_core::game::EntryKind;
use talecraft_core::game::{Completion, Panel};
use talecraft_core::input::{Input, hint, parse};

mod line;
pub mod menu;

use line::{InputLine, LineAction, dim};
use menu::{LibraryScreen, MainMenu, MenuChoice, render_library, render_menu};

const WRITING: &str = "the narrator is writing… (Esc stops)";
/// Below this width the panel column is hidden (UI.md §5.1).
const PANELS_MIN_WIDTH: u16 = 80;
const PANEL_WIDTH: u16 = 30;
const SCROLL_STEP: usize = 10;
/// Lines per wheel notch. Touchpads send many notches, so it stays small.
const WHEEL_STEP: isize = 2;

/// One transcript entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its kind.
    pub kind: EntryKind,
    /// Its text (may hold several lines).
    pub text: String,
    /// For [`EntryKind::Image`]: the file, and its width and height in pixels.
    pub picture: Option<(std::path::PathBuf, (u32, u32))>,
}

/// What a key press asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Nothing for the caller to do.
    None,
    /// Send this line to the game.
    Submit(String),
    /// Press this key on the script's screen.
    Key(String),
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
    /// player leaves the game. While that takes time, it calls [`Screen::tick`] often.
    fn submit(&mut self, app: &mut App, line: String, screen: &mut dyn Screen) -> bool;
    /// A key was pressed on the script's screen ([`App::set_canvas`]).
    fn key(&mut self, app: &mut App, key: &str);
    /// A moment passed on it.
    fn tick(&mut self, app: &mut App);
    /// Suggestions for the text typed so far.
    fn complete(&mut self, input: &str) -> Vec<Completion>;
    /// Whether something is on its way that wasn't asked for again: a picture being drawn.
    fn waiting(&self) -> bool {
        false
    }
    /// Adds what has arrived meanwhile.
    fn arrived(&mut self, _app: &mut App) {}
}

/// The latest scene image and its alt text.
#[derive(Debug, Clone)]
struct Scene {
    path: std::path::PathBuf,
    alt: String,
}

/// The terminal, while the driver is busy.
pub trait Screen {
    /// Draws `app` and looks at the keyboard. Returns whether the player wants the
    /// narrator to stop (`Esc`, or `Ctrl+C`, which then also quits). Other keys wait
    /// until the driver is done.
    fn tick(&mut self, app: &mut App) -> bool;
    /// Gives the terminal to another program while `run` runs.
    fn step_aside(&mut self, run: &mut dyn FnMut());
}

/// The game screen's state.
#[derive(Debug, Clone)]
pub struct App {
    title: String,
    scene: Option<Scene>,
    /// Pictures go into the transcript, where they came up, instead of the scene box.
    inline_pictures: bool,
    /// The player closed the pictures (until the next one).
    pictures_closed: bool,
    status: String,
    busy: Option<String>,
    transcript: Vec<Entry>,
    /// Narration that is being written: shown after the transcript.
    live: String,
    /// A line to play before any is typed.
    first: Option<String>,
    /// The screen a script draws.
    canvas: Option<Canvas>,
    /// The player types: the screen's keys are only letters now, and its time stands.
    typing: bool,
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
            scene: None,
            inline_pictures: false,
            pictures_closed: false,
            busy: None,
            transcript: Vec::new(),
            live: String::new(),
            first: None,
            canvas: None,
            typing: false,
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
            picture: None,
        });
        self.scroll_back = 0;
    }

    /// Scrolls the transcript `lines` back (towards the start) or, if negative, forward,
    /// on a screen of `area`. Stops at both ends.
    pub fn scroll(&mut self, lines: isize, area: Rect) {
        let regions = regions(area, self);
        let transcript = regions.transcript;
        let width = transcript.width.saturating_sub(2) as usize;
        let most = transcript_lines(self, regions.in_story, width, transcript.height)
            .0
            .len()
            .saturating_sub(transcript.height as usize);
        self.scroll_back = self
            .scroll_back
            .min(most)
            .saturating_add_signed(lines)
            .min(most);
    }

    /// Adds a picture to the transcript, and shows it: in the scene box, or right there
    /// with [`App::set_inline_pictures`]. Pictures the player closed open again.
    pub fn push_image(&mut self, path: std::path::PathBuf, alt: &str) {
        // A file that isn't an image keeps its alt text; its size doesn't matter then.
        let size = image::image_dimensions(&path).unwrap_or((3, 2));
        self.transcript.push(Entry {
            kind: EntryKind::Image,
            text: alt.to_owned(),
            picture: Some((path.clone(), size)),
        });
        self.scroll_back = 0;
        self.pictures_closed = false;
        self.set_scene(path, alt);
    }

    /// Whether pictures show in the transcript (`true`) or in the scene box.
    pub fn set_inline_pictures(&mut self, inline: bool) {
        self.inline_pictures = inline;
    }

    /// Shows an image above the transcript (the latest scene), with its alt text.
    pub fn set_scene(&mut self, path: std::path::PathBuf, alt: &str) {
        self.scene = Some(Scene {
            path,
            alt: alt.to_owned(),
        });
    }

    /// The scene's image file, if there is one.
    pub fn scene_path(&self) -> Option<&std::path::Path> {
        self.scene.as_ref().map(|s| s.path.as_path())
    }

    /// Shows narration that is still being written (empty: none).
    pub fn set_live(&mut self, text: &str) {
        text.clone_into(&mut self.live);
    }

    /// Plays this line first, as if it was typed.
    pub fn say_first(&mut self, line: &str) {
        self.first = Some(line.to_owned());
    }

    /// Shows the screen a script draws, above the story (or nothing).
    pub fn set_canvas(&mut self, canvas: Option<Canvas>) {
        self.canvas = canvas;
    }

    /// Whether keys go to the script's screen: there is one, and nothing is being typed.
    pub fn plays(&self) -> bool {
        self.canvas.is_some() && !self.typing && self.line.text().is_empty()
    }

    /// Changes the title in the header.
    pub fn set_title(&mut self, title: &str) {
        title.clone_into(&mut self.title);
    }

    /// Changes the footer status, e.g. after switching the narrator's model.
    pub fn set_status(&mut self, status: &str) {
        status.clone_into(&mut self.status);
    }

    /// Empties the transcript (another game was loaded over this one).
    pub fn clear(&mut self) {
        self.transcript.clear();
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

    /// Puts pasted text into the input line. It is sent with Enter, like typed text.
    pub fn paste(&mut self, text: &str) {
        self.line.paste(text);
    }

    /// Handles one key press. Shortcuts submit the typed command they stand for.
    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c' | 'd') if ctrl => return Action::Quit,
            KeyCode::Char('z') if ctrl => return Action::Submit("/undo".to_owned()),
            KeyCode::Char('r') if ctrl => return Action::Submit("/retry".to_owned()),
            KeyCode::F(1) => return Action::Submit("/help".to_owned()),
            _ => {}
        }
        if self.canvas.is_some() {
            if key.code == KeyCode::Esc && self.line.text().is_empty() {
                self.typing = !self.typing;
                return Action::None;
            }
            if self.plays()
                && let Some(name) = key_name(key)
                && let Some(canvas) = &self.canvas
                && canvas.keys.iter().any(|(k, _)| *k == name)
            {
                return Action::Key(name);
            }
        }
        match self.line.handle_key(key) {
            LineAction::Submit(line) => {
                self.typing = false;
                Action::Submit(line)
            }
            LineAction::None => Action::None,
            LineAction::Unhandled => {
                match key.code {
                    KeyCode::Esc if self.scene.is_some() => self.pictures_closed = true,
                    KeyCode::F(3) => self.pictures_closed = !self.pictures_closed,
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

/// Where each part of the game screen goes.
struct Regions {
    header: Rect,
    panels: Option<Rect>,
    /// The script's screen. The scene picture goes beside it.
    canvas: Option<Rect>,
    scene: Option<Rect>,
    /// Pictures go into the story: the player wants them there, or a script's screen
    /// leaves no room beside it.
    in_story: bool,
    transcript: Rect,
    input: Rect,
    below: Rect,
}

/// The scene box takes at most this many rows, and needs this much room to appear.
const SCENE_MAX_ROWS: u16 = 14;
const SCENE_MIN_BODY: (u16, u16) = (40, 16);
/// Beside a script's screen it needs at least this many rows to be worth it.
const SCENE_MIN_ROWS: u16 = 8;
const BESIDE_MAX_ROWS: u16 = 18;
/// What a script's screen leaves for the story, and its own least width.
const STORY_MIN_ROWS: u16 = 8;
const CANVAS_MIN_WIDTH: u16 = 36;

fn regions(area: Rect, app: &App) -> Regions {
    let [header, body, input, below] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(app.line.box_height(area.width)),
        Constraint::Length(app.line.below_height()),
    ])
    .areas(area);
    let (left, panels) = if body.width >= PANELS_MIN_WIDTH && !app.panels.is_empty() {
        let [left, right] =
            Layout::horizontal([Constraint::Min(20), Constraint::Length(PANEL_WIDTH)]).areas(body);
        (left, Some(right))
    } else {
        (body, None)
    };
    let boxed = app.scene.is_some() && !app.inline_pictures && !app.pictures_closed;
    if let Some(canvas) = &app.canvas {
        let (canvas, scene, transcript) = beside(left, canvas, boxed);
        return Regions {
            header,
            panels,
            canvas: Some(canvas),
            scene,
            in_story: !app.pictures_closed && scene.is_none(),
            transcript,
            input,
            below,
        };
    }
    let (scene, transcript) =
        if boxed && left.width >= SCENE_MIN_BODY.0 && left.height >= SCENE_MIN_BODY.1 {
            let rows = (left.height * 2 / 5).min(SCENE_MAX_ROWS);
            let [scene, transcript] =
                Layout::vertical([Constraint::Length(rows), Constraint::Min(1)]).areas(left);
            (Some(scene), transcript)
        } else {
            (None, left)
        };
    Regions {
        header,
        panels,
        canvas: None,
        scene,
        in_story: app.inline_pictures && !app.pictures_closed,
        transcript,
        input,
        below,
    }
}

/// Where a script's screen goes, the picture beside it (if `boxed` and there is room), and
/// the story under them. The story always keeps some lines.
fn beside(area: Rect, canvas: &Canvas, boxed: bool) -> (Rect, Option<Rect>, Rect) {
    let room = area
        .height
        .saturating_sub(STORY_MIN_ROWS)
        .max(area.height / 2);
    let needs = |width: u16| {
        let keys = keys_lines(canvas, width.saturating_sub(2) as usize).len();
        (canvas.lines.len() + keys) as u16 + 2
    };
    // A picture is three wide to two high, and a cell twice as high as wide.
    let picture = |rows: u16| rows.saturating_sub(2) * 3 + 2;
    let own = (canvas_width(canvas) as u16 + 4).max(CANVAS_MIN_WIDTH);
    let rows = needs(area.width.saturating_sub(picture(needs(own))).max(own))
        .max((area.height * 2 / 5).min(BESIDE_MAX_ROWS))
        .min(room);
    let wide = picture(rows);
    let beside = boxed && rows >= SCENE_MIN_ROWS && area.width >= own + wide;
    let rows = if beside {
        rows
    } else {
        needs(area.width).min(room)
    };
    let [top, story] = Layout::vertical([Constraint::Length(rows), Constraint::Min(1)]).areas(area);
    if !beside {
        return (top, None, story);
    }
    let [screen, scene] =
        Layout::horizontal([Constraint::Min(own), Constraint::Length(wide)]).areas(top);
    (screen, Some(scene), story)
}

/// The widest line of a script's screen, in characters.
fn canvas_width(canvas: &Canvas) -> usize {
    let width = |line: &Vec<talecraft_core::canvas::Piece>| -> usize {
        line.iter().map(|piece| piece.text.chars().count()).sum()
    };
    canvas.lines.iter().map(width).max().unwrap_or(0)
}

/// The keys of a script's screen, in as many lines as they need.
fn keys_lines(canvas: &Canvas, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for (key, what) in &canvas.keys {
        let key = format!("[{key}] {what}");
        match lines.last_mut() {
            Some(line) if line.chars().count() + 2 + key.chars().count() <= width => {
                line.push_str("  ");
                line.push_str(&key);
            }
            _ => lines.push(key),
        }
    }
    lines
}

/// Where the scene picture goes on a screen of `area` (inside its box), or `None` when
/// there is no scene or no room for one. The TUI draws the image there.
pub fn scene_area(area: Rect, app: &App) -> Option<Rect> {
    regions(area, app)
        .scene
        .map(|outer| Block::bordered().inner(outer))
}

/// Draws the game screen.
pub fn render(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let r = regions(area, app);
    render_header(frame, r.header, &app.title, " play ");
    if let Some(panels) = r.panels {
        render_panels(frame, panels, &app.panels);
    }
    if let (Some(outer), Some(scene)) = (r.scene, &app.scene) {
        // The box and its alt text: the text fallback, and what shows until (or
        // unless) the picture is drawn over it.
        let block = Block::bordered()
            .border_style(dim())
            .title(Span::styled(" scene ", dim()))
            .title_bottom(Line::styled(" Esc closes ", dim()).right_aligned());
        let inner = block.inner(outer);
        frame.render_widget(block, outer);
        frame.render_widget(
            Paragraph::new(format!("🖼 {}", scene.alt))
                .style(dim())
                .wrap(Wrap { trim: true }),
            inner,
        );
    }
    if let (Some(area), Some(canvas)) = (r.canvas, &app.canvas) {
        render_canvas(frame, area, canvas, app.plays());
    }
    render_transcript(frame, r.transcript, r.in_story, app);
    app.line.render_box(frame, r.input);
    let text = app.line.text();
    let left = match &app.busy {
        Some(busy) => (busy.as_str(), Style::default().fg(Color::Yellow)),
        None if app.plays() => ("keys play · Esc to type", dim()),
        None if app.canvas.is_some() && text.is_empty() => ("type · Esc back to the keys", dim()),
        None => (hint(&text), dim()),
    };
    let right = [
        format!("{} · F1 help ", app.status),
        format!("{} ", app.status),
        String::new(),
    ];
    app.line.render_below(frame, r.below, left, &right);
}

/// A script's screen: its text in the middle, its keys under it.
fn render_canvas(frame: &mut Frame, area: Rect, canvas: &Canvas, plays: bool) {
    let block = Block::bordered().border_style(if plays {
        Style::default().fg(Color::Yellow)
    } else {
        dim()
    });
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let keys = keys_lines(canvas, inner.width as usize);
    let [inner, under] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(keys.len() as u16)]).areas(inner);
    let keys: Vec<Line> = keys.into_iter().map(|k| Line::styled(k, dim())).collect();
    frame.render_widget(Paragraph::new(keys).centered(), under);
    // Centred as a whole, so that columns stay under each other.
    let widest = canvas_width(canvas) as u16;
    let side = inner.width.saturating_sub(widest) / 2;
    let middle = Rect {
        x: inner.x + side,
        width: inner.width - side,
        ..inner
    };
    let lines = canvas.lines.iter().map(|line| {
        Line::from_iter(line.iter().map(|piece| {
            let style = Style::default();
            let style = match piece.colour.as_str() {
                "red" => style.fg(Color::Red),
                "green" => style.fg(Color::Green),
                "yellow" => style.fg(Color::Yellow),
                "blue" => style.fg(Color::Blue),
                "magenta" => style.fg(Color::Magenta),
                "cyan" => style.fg(Color::Cyan),
                "white" => style.fg(Color::White).add_modifier(Modifier::BOLD),
                "dim" => dim(),
                _ => style,
            };
            Span::styled(piece.text.clone(), style)
        }))
    });
    frame.render_widget(Paragraph::new(lines.collect::<Vec<_>>()), middle);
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
/// The first transcript line on a screen of `height` lines, given how far back it is
/// scrolled.
fn first_line(app: &App, lines: usize, height: usize) -> usize {
    let back = app.scroll_back.min(lines.saturating_sub(height));
    lines.saturating_sub(height + back)
}

/// A picture in the transcript, where the screen shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlinePicture {
    /// The file.
    pub path: std::path::PathBuf,
    /// Its size in cells.
    pub size: ratatui::layout::Size,
    /// The transcript's area: the picture is cut off at its edges.
    pub area: Rect,
    /// Its top, in rows from the area's: negative when scrolled partly out.
    pub top: i16,
}

/// The pictures to draw into the transcript of a screen of `area`, as scrolled.
pub fn inline_pictures(area: Rect, app: &App) -> Vec<InlinePicture> {
    let regions = regions(area, app);
    let transcript = regions.transcript;
    let inner = Rect {
        x: transcript.x + 1,
        width: transcript.width.saturating_sub(2),
        ..transcript
    };
    let (lines, pictures) =
        transcript_lines(app, regions.in_story, inner.width as usize, inner.height);
    let start = first_line(app, lines.len(), inner.height as usize) as i64;
    pictures
        .into_iter()
        .filter_map(|(line, entry, size)| {
            let top = line as i64 - start;
            let seen = top < i64::from(inner.height) && top + i64::from(size.height) > 0;
            let (path, _) = app.transcript[entry].picture.as_ref()?;
            seen.then(|| InlinePicture {
                path: path.clone(),
                size,
                area: inner,
                top: top as i16,
            })
        })
        .collect()
}

/// How many cells a picture takes in a transcript of this size: its whole width if it
/// can, but never more than half the height. (A cell is about twice as tall as wide.)
fn picture_size(pixels: (u32, u32), width: u16, height: u16) -> ratatui::layout::Size {
    let (w, h) = (f64::from(pixels.0.max(1)), f64::from(pixels.1.max(1)));
    let most = f64::from((height / 2).clamp(4, 20));
    let rows = (f64::from(width) * h / w / 2.0).min(most).max(1.0);
    let columns = (rows * 2.0 * w / h).min(f64::from(width)).max(1.0);
    ratatui::layout::Size::new(columns.round() as u16, rows.ceil() as u16)
}

/// The whole transcript as lines, and the pictures in it: their first line, their entry
/// and their size. Their lines are left blank.
#[allow(clippy::type_complexity)]
fn transcript_lines(
    app: &App,
    in_story: bool,
    width: usize,
    height: u16,
) -> (
    Vec<Line<'static>>,
    Vec<(usize, usize, ratatui::layout::Size)>,
) {
    let width = width.max(10);
    let mut pictures = Vec::new();
    let mut lines = Vec::new();
    let live = (!app.live.is_empty()).then(|| Entry {
        kind: EntryKind::Narration,
        text: app.live.clone(),
        picture: None,
    });
    for (i, entry) in app.transcript.iter().chain(&live).enumerate() {
        if i > 0 {
            lines.push(Line::raw(""));
        }
        let (prefix, style) = match entry.kind {
            EntryKind::Player => ("> ", Style::default().fg(Color::Cyan)),
            EntryKind::Narration => ("", Style::default()),
            EntryKind::System => ("", Style::default().fg(Color::Yellow)),
            EntryKind::Tool => ("", dim()),
            EntryKind::Image => ("🖼 ", dim()),
        };
        if let Some((_, pixels)) = &entry.picture
            && in_story
        {
            let size = picture_size(*pixels, width as u16, height);
            pictures.push((lines.len(), i, size));
            lines.extend((0..size.height).map(|_| Line::raw("")));
        }
        for paragraph in entry.text.lines() {
            let text = format!("{prefix}{paragraph}");
            for piece in textwrap::wrap(&text, width) {
                lines.push(Line::styled(piece.into_owned(), style));
            }
        }
    }
    (lines, pictures)
}

fn render_transcript(frame: &mut Frame, area: Rect, in_story: bool, app: &App) {
    let inner = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        ..area
    };
    let (lines, _) = transcript_lines(app, in_story, inner.width as usize, inner.height);
    let height = inner.height as usize;
    let start = first_line(app, lines.len(), height);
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

/// What the terminal reported.
enum Happened {
    Key(KeyEvent),
    /// Text was pasted, in one go.
    Paste(String),
    /// The wheel or touchpad moved: lines back (positive) or forward.
    Scroll(isize),
    /// The window changed size.
    Redraw,
}

/// Asks the terminal for wheel and touchpad events, or stops asking. Only presses and
/// the wheel (not every movement): selecting text then takes Shift, as in any
/// full-screen program that scrolls.
fn mouse_wheel(on: bool) {
    use std::io::Write as _;
    let mut out = io::stdout();
    let codes = if on {
        "\x1b[?1000h\x1b[?1006h"
    } else {
        "\x1b[?1006l\x1b[?1000l"
    };
    // Failing is fine: PageUp and PageDown scroll too.
    let _ = out.write_all(codes.as_bytes()).and_then(|()| out.flush());
}

/// Asks the terminal to say what is pasted, or stops asking. Without it, every line of a
/// pasted text would be sent as if typed.
fn whole_pastes(on: bool) {
    use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
    use ratatui::crossterm::execute;
    // Failing is fine: pasted text then comes as keys.
    let _ = if on {
        execute!(io::stdout(), EnableBracketedPaste)
    } else {
        execute!(io::stdout(), DisableBracketedPaste)
    };
}

/// The terminal, taken over for the whole session (alternate screen, raw mode), and
/// given back when dropped.
pub struct Tui {
    terminal: DefaultTerminal,
    /// How this terminal shows images: kitty, sixel or iTerm2 graphics when it can,
    /// coloured half-blocks otherwise.
    picker: ratatui_image::picker::Picker,
    /// The scene image, decoded for the terminal, and its file.
    shown: Option<(
        std::path::PathBuf,
        ratatui_image::protocol::StatefulProtocol,
    )>,
    /// Pictures in the transcript, decoded for the terminal at a size. `None`: the file
    /// can't be shown.
    inline: std::collections::HashMap<
        (std::path::PathBuf, ratatui::layout::Size),
        Option<ratatui_image::sliced::SlicedProtocol>,
    >,
    /// Keys pressed and text pasted while the driver was busy.
    waiting: VecDeque<Happened>,
}

/// Reads a picture. `None` leaves its alt text to speak for it.
fn read_picture(path: &std::path::Path) -> Option<image::DynamicImage> {
    let reader = image::ImageReader::open(path).ok()?;
    reader.with_guessed_format().ok()?.decode().ok()
}

impl Screen for Tui {
    fn step_aside(&mut self, run: &mut dyn FnMut()) {
        self.suspend(run);
    }

    fn tick(&mut self, app: &mut App) -> bool {
        // A frame that can't be drawn now is drawn at the next tick.
        let _ = self.draw_game(app);
        let mut stop = false;
        let mut scrolled = 0;
        // Only what is already there: `next_event` would wait for more.
        while event::poll(Duration::ZERO).unwrap_or(false) {
            match event::read() {
                Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                    stop |= stops(key);
                    if key.code != KeyCode::Esc {
                        self.waiting.push_back(Happened::Key(key));
                    }
                }
                Ok(Event::Paste(text)) => self.waiting.push_back(Happened::Paste(text)),
                Ok(Event::Mouse(mouse)) => match mouse.kind {
                    MouseEventKind::ScrollUp => scrolled += WHEEL_STEP,
                    MouseEventKind::ScrollDown => scrolled -= WHEEL_STEP,
                    _ => {}
                },
                Ok(_) => {}
                Err(_) => break,
            }
        }
        if let (true, Ok(size)) = (scrolled != 0, self.terminal.size()) {
            app.scroll(scrolled, size.into());
        }
        stop
    }
}

/// What scripts call a key: `a`, `left`, `space`.
fn key_name(key: KeyEvent) -> Option<String> {
    if key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
    {
        return None;
    }
    Some(match key.code {
        KeyCode::Char(' ') => "space".to_owned(),
        KeyCode::Char(c) => c.to_lowercase().collect(),
        KeyCode::Left => "left".to_owned(),
        KeyCode::Right => "right".to_owned(),
        KeyCode::Up => "up".to_owned(),
        KeyCode::Down => "down".to_owned(),
        KeyCode::Enter => "enter".to_owned(),
        _ => return None,
    })
}

/// Whether a key pressed while the narrator writes stops it.
fn stops(key: KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    key.code == KeyCode::Esc || (ctrl && key.code == KeyCode::Char('c'))
}

impl Tui {
    /// Takes over the terminal.
    pub fn start() -> Self {
        let terminal = ratatui::init();
        // Asks the terminal which graphics it supports (it answers within a moment, or
        // not at all: then half-blocks, which every colour terminal can show).
        let picker = ratatui_image::picker::Picker::from_query_stdio()
            .unwrap_or_else(|_| ratatui_image::picker::Picker::halfblocks());
        // After the query: its answer is easier to read in the plain key mode.
        detailed_keys(true);
        mouse_wheel(true);
        whole_pastes(true);
        Tui {
            terminal,
            picker,
            shown: None,
            inline: std::collections::HashMap::new(),
            waiting: VecDeque::new(),
        }
    }

    /// Decodes the app's scene image for this terminal when it changed.
    fn load_scene(&mut self, app: &App) {
        let Some(path) = app.scene_path() else {
            self.shown = None;
            return;
        };
        if self.shown.as_ref().is_some_and(|(shown, _)| shown == path) {
            return;
        }
        // A file that can't be read or decoded leaves the box with its alt text.
        self.shown = read_picture(path)
            .map(|picture| (path.to_path_buf(), self.picker.new_resize_protocol(picture)));
    }

    /// Draws the game screen and, over its scene box, the picture.
    fn draw_game(&mut self, app: &App) -> io::Result<()> {
        self.load_scene(app);
        let pictures = inline_pictures(self.terminal.size()?.into(), app);
        // Keep only what is on screen: a long game has many pictures.
        self.inline
            .retain(|(path, size), _| pictures.iter().any(|p| p.path == *path && p.size == *size));
        for picture in &pictures {
            self.inline
                .entry((picture.path.clone(), picture.size))
                .or_insert_with(|| {
                    let decoded = read_picture(&picture.path)?;
                    ratatui_image::sliced::SlicedProtocol::new(
                        &self.picker,
                        decoded,
                        Some(picture.size),
                    )
                    .ok()
                });
        }
        let inline = &self.inline;
        let shown = &mut self.shown;
        self.terminal.draw(|frame| {
            render(frame, app);
            for picture in &pictures {
                let key = (picture.path.clone(), picture.size);
                if let Some(Some(decoded)) = inline.get(&key) {
                    let at = ratatui_image::sliced::SignedPosition::from((0, picture.top));
                    frame.render_widget(
                        ratatui_image::sliced::SlicedImage::new(decoded, at),
                        picture.area,
                    );
                }
            }
            if let (Some(area), Some((_, picture))) =
                (scene_area(frame.area(), app), shown.as_mut())
            {
                frame.render_stateful_widget(
                    ratatui_image::StatefulImage::default(),
                    area,
                    picture,
                );
            }
        })?;
        Ok(())
    }

    /// On a screen whose time runs: waits for the next tick or an event, whichever comes
    /// first. `false`: the tick did.
    fn due(&self, app: &App, ticked: &mut std::time::Instant) -> io::Result<bool> {
        let every = app.canvas.as_ref().and_then(|canvas| canvas.every);
        let Some(every) = every else {
            return Ok(true);
        };
        let left = Duration::from_secs_f64(every).saturating_sub(ticked.elapsed());
        // Keys pressed while the driver was busy come first.
        if !self.waiting.is_empty() || event::poll(left)? {
            return Ok(true);
        }
        *ticked = std::time::Instant::now();
        Ok(false)
    }

    /// Waits for something to react to. Wheel movement that is already waiting is
    /// added up, so a fast touchpad swipe is drawn once and not a hundred times.
    fn next_event(&mut self) -> io::Result<Happened> {
        if let Some(happened) = self.waiting.pop_front() {
            return Ok(happened);
        }
        let mut scrolled = 0;
        loop {
            if scrolled != 0 && !event::poll(std::time::Duration::ZERO)? {
                return Ok(Happened::Scroll(scrolled));
            }
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    return Ok(Happened::Key(key));
                }
                Event::Mouse(mouse) => match mouse.kind {
                    MouseEventKind::ScrollUp => scrolled += WHEEL_STEP,
                    MouseEventKind::ScrollDown => scrolled -= WHEEL_STEP,
                    _ => {}
                },
                Event::Paste(text) => return Ok(Happened::Paste(text)),
                Event::Resize(..) => return Ok(Happened::Redraw),
                _ => {}
            }
        }
    }

    /// The next key, for the menus: there the wheel moves the selection, one step at
    /// a time. `None`: just draw again.
    fn next_key(&mut self) -> io::Result<Option<KeyEvent>> {
        Ok(match self.next_event()? {
            Happened::Key(key) => Some(key),
            Happened::Scroll(lines) => Some(
                if lines > 0 {
                    KeyCode::Up
                } else {
                    KeyCode::Down
                }
                .into(),
            ),
            // The menus' lines are single commands: the first line is typed into them.
            Happened::Paste(text) => {
                let line = text.trim().lines().next().unwrap_or("");
                let keys = line.chars().filter(|c| !c.is_control());
                let keys = keys.map(|c| Happened::Key(KeyCode::Char(c).into()));
                self.waiting.extend(keys);
                None
            }
            Happened::Redraw => None,
        })
    }

    /// Gives the terminal back while `f` runs (for plain prompts, like a hidden key),
    /// then takes it over again.
    pub fn suspend<T>(&mut self, f: impl FnOnce() -> T) -> T {
        detailed_keys(false);
        mouse_wheel(false);
        whole_pastes(false);
        ratatui::restore();
        let result = f();
        self.terminal = ratatui::init();
        detailed_keys(true);
        mouse_wheel(true);
        whole_pastes(true);
        result
    }

    /// Runs the main menu until the player picks something.
    pub fn menu(&mut self, menu: &mut MainMenu) -> io::Result<MenuChoice> {
        loop {
            self.terminal.draw(|frame| render_menu(frame, menu))?;
            let Some(key) = self.next_key()? else {
                continue;
            };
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
            let Some(key) = self.next_key()? else {
                continue;
            };
            if let Some(choice) = library.handle_key(key) {
                return Ok(choice);
            }
        }
    }

    /// Runs a game screen until the player leaves it or quits.
    pub fn game(&mut self, app: &mut App, driver: &mut impl Driver) -> io::Result<GameExit> {
        let suggestions = driver.complete(&app.input());
        app.set_completions(suggestions);
        let mut ticked = std::time::Instant::now();
        loop {
            self.draw_game(app)?;
            let action = match app.first.take() {
                Some(line) => Action::Submit(line),
                None if app.plays() && !self.due(app, &mut ticked)? => {
                    driver.tick(app);
                    driver.arrived(app);
                    continue;
                }
                // While a picture is drawn: look now and then, between keys.
                None if driver.waiting()
                    && self.waiting.is_empty()
                    && !event::poll(Duration::from_millis(250))? =>
                {
                    driver.arrived(app);
                    continue;
                }
                None => match self.next_event()? {
                    Happened::Key(key) => app.handle_key(key),
                    Happened::Paste(text) => {
                        app.paste(&text);
                        Action::None
                    }
                    Happened::Scroll(lines) => {
                        app.scroll(lines, self.terminal.size()?.into());
                        continue;
                    }
                    Happened::Redraw => continue,
                },
            };
            match action {
                // PageUp past the start must not need as many PageDowns to come back.
                Action::None => app.scroll(0, self.terminal.size()?.into()),
                Action::Quit => return Ok(GameExit::Quit),
                Action::Key(key) => driver.key(app, &key),
                Action::Submit(line) => {
                    let busy = match parse(&line) {
                        Input::Command { name, .. } => match name.as_str() {
                            "retry" | "continue" => Some(WRITING),
                            "recap" => Some("remembering…"),
                            "illustrate" | "draw" | "picture" => Some("drawing…"),
                            _ => None,
                        },
                        _ => Some(WRITING),
                    };
                    if busy.is_some() {
                        app.set_busy(busy);
                        self.draw_game(app)?;
                    }
                    let keep_going = driver.submit(app, line, self);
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

/// Asks the terminal to tell keys like Shift+Enter and Ctrl+Backspace apart (the kitty
/// keyboard protocol), or stops asking. Terminals without it ignore the request.
fn detailed_keys(on: bool) {
    use ratatui::crossterm::event::{
        KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
    };
    use ratatui::crossterm::execute;
    // Failing is fine: Alt+Enter, Ctrl+J and Ctrl+W work everywhere.
    let _ = if on {
        execute!(
            io::stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )
    } else {
        execute!(io::stdout(), PopKeyboardEnhancementFlags)
    };
}

impl Drop for Tui {
    fn drop(&mut self) {
        detailed_keys(false);
        mouse_wheel(false);
        whole_pastes(false);
        ratatui::restore();
    }
}

/// Runs one game screen in its own terminal session, until the player leaves or quits.
pub fn run(mut app: App, driver: &mut impl Driver) -> io::Result<()> {
    let mut tui = Tui::start();
    tui.game(&mut app, driver).map(|_| ())
}
