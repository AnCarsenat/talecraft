//! Talecraft core engine: state, events, scenarios, mechanics, parser, modes and
//! sessions. See `docs/SPEC.md`.

/// The engine version (the workspace version).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod doc;
pub mod input;
pub mod scenario;
pub mod state;
pub mod world;
