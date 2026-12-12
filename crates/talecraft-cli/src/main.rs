//! The `talecraft` command-line tool.

use clap::Parser;

/// Talecraft: AI-narrated text adventures where the story is free and the rules are real.
#[derive(Debug, Parser)]
#[command(name = "talecraft", version)]
struct Cli {}

fn main() -> anyhow::Result<()> {
    let _cli = Cli::parse();
    Ok(())
}
