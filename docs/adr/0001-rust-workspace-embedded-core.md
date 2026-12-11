# ADR-0001: Rust workspace, embedded core, serde protocol

- **Status:** accepted
- **Date:** 2026-12-11

## Context

Talecraft needs one engine shared by a terminal UI and a Godot 4 client, with
multiplayer, scripting, MCP and many model providers. The first draft of the spec
proposed a Python core with a separate process for Godot. The project owner chose Rust.

## Decision

- Everything is one **Cargo workspace** (`crates/talecraft-*`).
- The **core is a library**. The TUI links it directly; Godot links it as a
  **GDExtension** built with `gdext`. Both talk to it only through the message types in
  `talecraft-protocol`, which keeps the boundary clean.
- The protocol is **serde types**, with a JSON Schema generated for non-Rust clients. The
  same messages go over in-process channels or WebSocket (`talecraft serve`,
  multiplayer).
- Scenario scripts use **sandboxed Lua** (`mlua`). Rhai is the fallback.

## Consequences

- One language and toolchain; one gauntlet (`cargo fmt`, `clippy`, `test`, `deny`).
- Godot needs no separate process for solo play. Builds must produce the GDExtension
  for each desktop platform (CI work in milestone M5).
- Contributors writing scenarios never need Rust: markdown and Lua are enough.
