//! Talecraft AI layer: providers (local and API), and later the agent loop, context
//! builder and tool registry. See `docs/SPEC.md` §10, §14, §15.

pub mod agent;
mod anthropic;
pub mod builder;
pub mod by_hand;
pub mod chat;
pub mod claude_code;
pub mod config;
pub mod detect;
pub mod images;
pub mod keys;
pub mod mock;
pub mod models;
mod openai;
pub mod provider;
pub mod text_tools;
