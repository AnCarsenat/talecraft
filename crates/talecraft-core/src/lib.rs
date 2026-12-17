//! Talecraft core engine: state, events, scenarios, mechanics, parser, modes and
//! sessions. See `docs/SPEC.md`.

/// The engine version (the workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod canvas;
pub mod dice;
pub mod doc;
pub mod game;
pub mod hints;
pub mod input;
pub mod library;
pub mod live;
pub mod log;
pub mod save;
pub mod scenario;
pub mod state;
pub mod tool_args;
pub mod walk;
pub mod world;
