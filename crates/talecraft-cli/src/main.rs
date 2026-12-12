//! The `talecraft` command-line tool.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use talecraft_core::scenario::Scenario;

/// Talecraft: AI-narrated text adventures where the story is free and the rules are real.
#[derive(Debug, Parser)]
#[command(name = "talecraft", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check a scenario folder: list its docs, scripts, walkthroughs and assets, and
    /// report problems. Exits 1 if the scenario cannot be loaded.
    Check {
        /// The scenario folder.
        path: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Check { path }) => check(path),
        None => {
            println!("talecraft {}", env!("CARGO_PKG_VERSION"));
            println!("The game itself is not playable yet. Try `talecraft check <scenario>`,");
            println!("or `talecraft --help`.");
            ExitCode::SUCCESS
        }
    }
}

fn check(path: PathBuf) -> ExitCode {
    match Scenario::discover(&path) {
        Ok(scenario) => {
            print!("{}", report(&scenario));
            if scenario.errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The human-readable report printed by `talecraft check`.
fn report(s: &Scenario) -> String {
    let mut out = String::new();
    // Writing to a String cannot fail, so the results of `writeln!` are ignored.
    let _ = writeln!(out, "{}  ({})", s.title(), s.root.display());
    if let Some(summary) = s
        .manifest
        .as_ref()
        .and_then(|m| m.scenario.summary.as_ref())
    {
        let _ = writeln!(out, "  {summary}");
    }
    let _ = writeln!(
        out,
        "  manifest: {}",
        if s.manifest.is_some() {
            "scenario.toml"
        } else {
            "none (defaults)"
        }
    );
    let _ = writeln!(out, "  cover: {}", s.cover.as_deref().unwrap_or("none"));

    let mut section = |name: &str, items: Vec<String>| {
        let _ = writeln!(out, "  {name} ({})", items.len());
        for item in items {
            let _ = writeln!(out, "    {item}");
        }
    };
    section(
        "docs",
        s.docs
            .iter()
            .map(|d| {
                let guessed = if d.kind_guessed { " (guessed)" } else { "" };
                let mut line = format!("{}  {}{guessed}  \"{}\"", d.path, d.kind, d.title);
                if d.load != talecraft_core::doc::Load::Auto {
                    let _ = write!(line, "  load: {}", d.load);
                }
                if !d.keys.is_empty() {
                    let _ = write!(line, "  keys: {}", d.keys.join(", "));
                }
                if d.data.is_some() {
                    line.push_str("  +data");
                }
                line
            })
            .collect(),
    );
    section("scripts", s.scripts.clone());
    section("walkthroughs", s.walkthroughs.clone());
    section(
        "assets",
        s.assets
            .iter()
            .map(|a| format!("{}  {}  {}", a.path, a.mime, human_size(a.size)))
            .collect(),
    );

    for warning in &s.warnings {
        let _ = writeln!(out, "warning: {warning}");
    }
    for error in &s.errors {
        let _ = writeln!(out, "error: {error}");
    }
    if !s.errors.is_empty() {
        let n = s.errors.len();
        let _ = writeln!(
            out,
            "FAILED: {n} error{}, the scenario is not playable until fixed",
            if n == 1 { "" } else { "s" }
        );
        return out;
    }
    let _ = writeln!(
        out,
        "ok: {} docs, {} scripts, {} walkthroughs, {} assets, {} warnings",
        s.docs.len(),
        s.scripts.len(),
        s.walkthroughs.len(),
        s.assets.len(),
        s.warnings.len()
    );
    out
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::human_size;

    #[test]
    fn sizes_are_human_readable() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
