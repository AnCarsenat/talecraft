//! Opening a scenario in Claude Code, to work on its files.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What Claude Code is told about the folder it is opened in.
const ABOUT: &str = "This folder is a scenario for Talecraft, a game played in text: an AI \
narrates, and the scenario's own Lua scripts keep the rules. Markdown files hold what the \
narrator knows, with the world's facts as YAML under `data:` in their frontmatter; `scripts/*.lua` \
define every command, rule, tool and screen. Before changing anything, read `talecraft docs` (how \
scenarios work) and `talecraft docs scripting` (the Lua library). After a change, run `talecraft \
check .`, and `talecraft test .` if there are walkthroughs in `tests/`. The player has a game of it \
open and loads your changes into it when you are done. A scenario can be any kind of game: don't \
assume rooms, items or an adventure.";

/// A visit to Claude Code, and how it lets the game know what it did: whenever it has
/// finished answering, a hook of ours writes its last message into a file.
#[derive(Debug)]
pub struct Visit {
    note: PathBuf,
    seen: String,
}

impl Visit {
    /// A visit that is about to start.
    pub fn new() -> Self {
        // Not in the shared temporary folder, where others could put something in its place.
        Self::with_note_in(&talecraft_core::library::data_dir().unwrap_or_else(std::env::temp_dir))
    }

    fn with_note_in(folder: &Path) -> Self {
        static VISITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = VISITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!(".claude-visit-{}-{number}.json", std::process::id());
        Visit {
            note: folder.join(name),
            seen: String::new(),
        }
    }

    /// Settings that add the hook, for this run only.
    fn settings(&self) -> String {
        // In quotes for the shell; `/` works there on Windows too.
        let note = self.note.display().to_string().replace('\\', "/");
        let write = format!("cat > '{}'", note.replace('\'', r"'\''"));
        let hook = serde_json::json!({ "type": "command", "command": write });
        serde_json::json!({ "hooks": { "Stop": [{ "hooks": [hook] }] } }).to_string()
    }

    /// What Claude said last, if it finished answering since this was asked before.
    pub fn news(&mut self) -> Option<String> {
        let note = std::fs::read_to_string(&self.note).ok()?;
        if note == self.seen {
            return None;
        }
        // Half of it may be written: then the rest is there next time.
        let json: serde_json::Value = serde_json::from_str(&note).ok()?;
        self.seen = note;
        let said = json.get("last_assistant_message");
        let said = said.and_then(serde_json::Value::as_str).unwrap_or_default();
        Some(said.trim().to_owned())
    }
}

impl Default for Visit {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.note);
    }
}

/// Claude Code in a scenario's folder, ready to run. `ask`: what to start with, if
/// anything. `visit`: how to hear of what it did, when a game waits for that.
pub fn command(folder: &Path, ask: &str, visit: Option<&Visit>) -> Command {
    let mut command = Command::new("claude");
    command.current_dir(folder);
    command.args(["--append-system-prompt", ABOUT]);
    if let Some(visit) = visit {
        command.args(["--settings", &visit.settings()]);
    }
    if !ask.trim().is_empty() {
        // After `--`: a line that starts with a dash is still only a line.
        command.args(["--", ask.trim()]);
    }
    command
}

/// What to say when it can't be started.
pub fn trouble(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        "Claude Code is not installed here: https://claude.com/claude-code".to_owned()
    } else {
        format!("Could not start Claude Code: {e}")
    }
}

/// Opens Claude Code in a terminal window of its own, for frontends that aren't in a
/// terminal.
pub fn in_a_window(folder: &Path, ask: &str, visit: &Visit) -> Result<(), String> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return Err("Claude Code runs on a computer, not on a phone.".to_owned());
    }
    if !crate::on_path("claude") {
        return Err(trouble(&std::io::ErrorKind::NotFound.into()));
    }
    let claude = command(folder, ask, Some(visit));
    for (program, before) in terminals() {
        let mut window = Command::new(&program);
        window
            .args(before)
            .arg(claude.get_program())
            .args(claude.get_args())
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if window.spawn().is_ok() {
            return Ok(());
        }
    }
    Err(format!(
        "No terminal was found to open it in. Run `talecraft claude {}` in one.",
        folder.display()
    ))
}

/// Terminals to try, and what goes before the command in each.
fn terminals() -> Vec<(String, Vec<&'static str>)> {
    let mut list = Vec::new();
    if let Ok(own) = std::env::var("TERMINAL")
        && !own.trim().is_empty()
    {
        list.push((own, vec!["-e"]));
    }
    let known: &[(&str, &[&str])] = if cfg!(windows) {
        &[("wt", &[]), ("cmd", &["/c", "start", "cmd", "/k"])]
    } else {
        &[
            ("konsole", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("kitty", &[]),
            ("alacritty", &["-e"]),
            ("foot", &[]),
            ("wezterm", &["start", "--"]),
            ("xfce4-terminal", &["-x"]),
            ("xterm", &["-e"]),
        ]
    };
    let known = known.iter();
    list.extend(known.map(|(program, before)| ((*program).to_owned(), before.to_vec())));
    list
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn it_opens_in_the_folder_with_the_wish_as_one_argument() {
        let command = super::command(Path::new("/tmp"), " --make it; rm harder ", None);
        let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy()).collect();
        assert_eq!(command.get_current_dir(), Some(Path::new("/tmp")));
        assert_eq!(args[0], "--append-system-prompt");
        assert_eq!(args[2..], ["--", "--make it; rm harder"]);
        assert_eq!(
            super::command(Path::new("/tmp"), " ", None)
                .get_args()
                .count(),
            2
        );
    }

    #[cfg(unix)]
    #[test]
    fn its_hook_tells_what_it_said_each_time_it_is_done() {
        use std::io::Write as _;
        let home = tempfile::tempdir().unwrap();
        let mut visit = super::Visit::with_note_in(home.path());
        let command = super::command(Path::new("/tmp"), "", Some(&visit));
        let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy()).collect();
        assert_eq!(args[2], "--settings");
        let settings: serde_json::Value = serde_json::from_str(&args[3]).unwrap();
        let hook = settings["hooks"]["Stop"][0]["hooks"][0]["command"].as_str();
        let hook = hook.unwrap().to_owned();
        // As Claude Code runs it: in a shell, with the event on its input.
        let stop = |said: &str| {
            let mut shell = std::process::Command::new("sh")
                .args(["-c", &hook])
                .stdin(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let event = serde_json::json!({ "last_assistant_message": said }).to_string();
            let mut input = shell.stdin.take().unwrap();
            input.write_all(event.as_bytes()).unwrap();
            drop(input);
            assert!(shell.wait().unwrap().success());
        };
        assert_eq!(visit.news(), None);
        stop("I added a dragon. ");
        assert_eq!(visit.news().as_deref(), Some("I added a dragon."));
        assert_eq!(visit.news(), None, "told once");
        stop("And a cave.");
        assert_eq!(visit.news().as_deref(), Some("And a cave."));
        let note = visit.note.clone();
        drop(visit);
        assert!(!note.exists());
    }
}
