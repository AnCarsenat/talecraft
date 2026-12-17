//! `/transcript`: the story so far as a file to read, print or share.

use std::path::{Path, PathBuf};

use talecraft_core::game::Game;

/// What kind of file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Markdown.
    Markdown,
    /// One web page, with its style inside.
    Html,
}

/// Lines that set something up and are not worth reading again.
const SETTINGS: [&str; 5] = ["/steer", "/choices", "/directed", "/hint", "/hints"];

/// One turn to read: what the player typed (if it should be shown), and the reply.
struct Told<'a> {
    line: Option<&'a str>,
    text: &'a str,
}

impl Format {
    /// From what follows the command. `None`: no such format.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "" | "md" | "markdown" => Some(Format::Markdown),
            "html" => Some(Format::Html),
            _ => None,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Format::Markdown => "md",
            Format::Html => "html",
        }
    }

    /// The story of the current branch.
    pub fn write(self, title: &str, game: &Game) -> String {
        let turns = told(game);
        match self {
            Format::Markdown => markdown(title, &turns),
            Format::Html => html(title, &turns),
        }
    }

    /// Writes the story into `folder`, in a new file: `name.md`, `name-2.md`...
    pub fn save(
        self,
        folder: &Path,
        name: &str,
        title: &str,
        game: &Game,
    ) -> std::io::Result<PathBuf> {
        use std::io::Write as _;
        std::fs::create_dir_all(folder)?;
        let mut number = 1;
        loop {
            let ending = if number == 1 {
                String::new()
            } else {
                format!("-{number}")
            };
            let path = folder.join(format!("{name}{ending}.{}", self.extension()));
            match std::fs::File::create_new(&path) {
                Ok(mut file) => {
                    file.write_all(self.write(title, game).as_bytes())?;
                    return Ok(path);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(e),
            }
        }
    }
}

/// Whether there is anything to write.
pub fn is_empty(game: &Game) -> bool {
    told(game).is_empty()
}

fn told(game: &Game) -> Vec<Told<'_>> {
    let turns = game.log().current_branch().into_iter();
    turns
        .filter(|turn| {
            let command = turn.input.split_whitespace().next().unwrap_or_default();
            !SETTINGS.contains(&command.to_lowercase().as_str())
        })
        .map(|turn| Told {
            line: (!turn.input.starts_with('!')).then_some(turn.input.as_str()),
            text: turn.output.trim(),
        })
        .filter(|told| told.line.is_some() || !told.text.is_empty())
        .collect()
}

fn markdown(title: &str, turns: &[Told]) -> String {
    let mut out = format!("# {title}\n");
    for turn in turns {
        if let Some(line) = turn.line {
            out.push('\n');
            for line in line.lines() {
                out.push_str(format!("> {line}").trim_end());
                out.push('\n');
            }
        }
        if !turn.text.is_empty() {
            out.push_str(&format!("\n{}\n", turn.text));
        }
    }
    out
}

const STYLE: &str = "body{max-width:38rem;margin:3rem auto;padding:0 1.2rem;\
font:1.1rem/1.65 Georgia,serif;color:#2b2630;background:#faf6ee}\
p{white-space:pre-line}.you{color:#8a5a12;font-style:italic;margin-top:2rem}\
@media(prefers-color-scheme:dark){body{color:#e9e2d3;background:#15121d}.you{color:#e5a84b}}";

fn html(title: &str, turns: &[Told]) -> String {
    let title = escape(title);
    let mut out = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width\">\n\
         <title>{title}</title>\n<style>{STYLE}</style>\n</head>\n<body>\n<h1>{title}</h1>\n"
    );
    for turn in turns {
        if let Some(line) = turn.line {
            out.push_str(&format!("<p class=\"you\">{}</p>\n", escape(line)));
        }
        for paragraph in turn.text.split("\n\n").filter(|p| !p.trim().is_empty()) {
            out.push_str(&format!("<p>{}</p>\n", emphasis(&escape(paragraph.trim()))));
        }
    }
    out.push_str("</body>\n</html>\n");
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `**strong**` and `*stressed*`, where every mark has its partner.
fn emphasis(text: &str) -> String {
    let strong = pairs(text, "**", "strong");
    pairs(&strong, "*", "em")
}

fn pairs(text: &str, mark: &str, tag: &str) -> String {
    let parts: Vec<&str> = text.split(mark).collect();
    if parts.len().is_multiple_of(2) {
        return text.to_owned();
    }
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        match i % 2 {
            0 => out.push_str(part),
            _ => out.push_str(&format!("<{tag}>{part}</{tag}>")),
        }
    }
    out
}
