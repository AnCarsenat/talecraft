//! A screen a script draws and takes keys for (SPEC §6.6): a board, a fight, a little
//! arcade game. Frontends show the text as it is, in a font where every character is as
//! wide as the next, and send the keys back.

/// The most a screen can show; the rest is cut off.
const MAX_LINES: usize = 40;
const MAX_WIDTH: usize = 120;
/// No faster than this many seconds between ticks.
const FASTEST: f64 = 0.05;

/// The names of the colours. Frontends choose what each looks like.
pub const COLOURS: [&str; 8] = [
    "red", "green", "yellow", "blue", "magenta", "cyan", "white", "dim",
];

/// What is on the screen now.
#[derive(Debug, Clone, PartialEq)]
pub struct Canvas {
    /// Its lines, in coloured pieces.
    pub lines: Vec<Vec<Piece>>,
    /// The keys it takes, with what each does: `("left", "Step back")`.
    pub keys: Vec<(String, String)>,
    /// Seconds between ticks, if time runs by itself.
    pub every: Option<f64>,
}

/// Text in one colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    /// The text.
    pub text: String,
    /// One of [`COLOURS`]. Empty: the usual one.
    pub colour: String,
}

impl Canvas {
    /// A screen from text. `{red}...{/}` colours a part of a line.
    pub fn new(text: &str, keys: Vec<(String, String)>, every: Option<f64>) -> Self {
        Canvas {
            lines: text.lines().take(MAX_LINES).map(pieces).collect(),
            keys,
            every: every.filter(|s| s.is_finite()).map(|s| s.max(FASTEST)),
        }
    }

    /// Its text without colours, for where there are none.
    pub fn plain(&self) -> String {
        let line = |line: &Vec<Piece>| line.iter().map(|p| p.text.as_str()).collect::<String>();
        self.lines.iter().map(line).collect::<Vec<_>>().join("\n")
    }

    /// Its keys in a line: `[left] Step back  [a] Strike`.
    pub fn keys_line(&self) -> String {
        let keys = self.keys.iter();
        let keys: Vec<String> = keys.map(|(key, what)| format!("[{key}] {what}")).collect();
        keys.join("  ")
    }
}

fn pieces(line: &str) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut colour = String::new();
    let mut room = MAX_WIDTH;
    let mut add = |text: &str, colour: &str| {
        let text: String = text.chars().take(room).collect();
        room -= text.chars().count();
        if !text.is_empty() {
            pieces.push(Piece {
                text,
                colour: colour.to_owned(),
            });
        }
    };
    let mut rest = line;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let tag = after.find('}').map(|end| &after[..end]);
        let Some(tag) = tag.filter(|tag| *tag == "/" || COLOURS.contains(tag)) else {
            // A brace that is just a brace.
            add(&rest[..=start], &colour);
            rest = after;
            continue;
        };
        add(&rest[..start], &colour);
        colour = tag.trim_start_matches('/').to_owned();
        rest = &after[tag.len() + 1..];
    }
    add(rest, &colour);
    pieces
}

#[cfg(test)]
mod tests {
    use super::Canvas;

    fn shown(text: &str) -> Vec<(String, String)> {
        let canvas = Canvas::new(text, Vec::new(), None);
        let pieces = canvas.lines.into_iter().flatten();
        pieces.map(|p| (p.text, p.colour)).collect()
    }

    #[test]
    fn colours_are_marked_in_the_text() {
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(
            shown("HP {red}♥♥{/} {dim}♥"),
            [
                pair("HP ", ""),
                pair("♥♥", "red"),
                pair(" ", ""),
                pair("♥", "dim")
            ]
        );
        let plain = |text: &str| Canvas::new(text, Vec::new(), None).plain();
        assert_eq!(plain("{x} {"), "{x} {", "a brace may be just a brace");
    }

    #[test]
    fn a_screen_has_its_limits() {
        let long = format!("{}\n", "x".repeat(500)).repeat(99);
        let canvas = Canvas::new(&long, Vec::new(), Some(0.0));
        assert_eq!(canvas.lines.len(), 40);
        assert_eq!(canvas.plain().lines().next().map(str::len), Some(120));
        assert_eq!(canvas.every, Some(0.05));
        assert_eq!(Canvas::new("", Vec::new(), Some(f64::NAN)).every, None);
    }
}
