//! Opening a scenario in Claude Code, to work on its files.

use std::path::Path;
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

/// Claude Code in a scenario's folder, ready to run. `ask`: what to start with, if
/// anything.
pub fn command(folder: &Path, ask: &str) -> Command {
    let mut command = Command::new("claude");
    command.current_dir(folder);
    command.args(["--append-system-prompt", ABOUT]);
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
pub fn in_a_window(folder: &Path, ask: &str) -> Result<(), String> {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return Err("Claude Code runs on a computer, not on a phone.".to_owned());
    }
    if !crate::on_path("claude") {
        return Err(trouble(&std::io::ErrorKind::NotFound.into()));
    }
    let claude = command(folder, ask);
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
        let command = super::command(Path::new("/tmp"), " --make it; rm harder ");
        let args: Vec<_> = command.get_args().map(|a| a.to_string_lossy()).collect();
        assert_eq!(command.get_current_dir(), Some(Path::new("/tmp")));
        assert_eq!(args[0], "--append-system-prompt");
        assert_eq!(args[2..], ["--", "--make it; rm harder"]);
        assert_eq!(super::command(Path::new("/tmp"), " ").get_args().count(), 2);
    }
}
