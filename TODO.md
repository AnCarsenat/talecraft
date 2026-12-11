# TODO / Roadmap

Each item is a `feat:` (or `chore:`/`test:`) sized for one PR. Check items off in the PR
that completes them. Milestones are ordered; items inside a milestone mostly are too.

## M0 — Foundations
- [ ] chore: Cargo workspace skeleton (`crates/talecraft-{core,protocol,ai,script,tui,godot,cli}`), `rust-toolchain.toml`, `rustfmt.toml`, clippy lints in `[workspace.lints]`
- [ ] chore: `cargo-deny` config (licenses, advisories), `cargo-nextest`
- [ ] chore: `scripts/gauntlet.sh` + CI workflow running it on every PR
- [ ] chore: branch protection on `main`, PR template, issue templates
- [ ] docs: ADR folder (`docs/adr/`) + ADR-0001 "Rust workspace, embedded core, serde protocol"

## M1 — Core engine (no AI)
- [ ] feat: state store (typed, serde) with snapshot + restore
- [ ] feat: append-only event log + undo
- [ ] feat: scenario pack loader (`scenario.toml`, `state.yaml`, `lore/`) with validation errors that point to file:line
- [ ] feat: mechanic interface (state schema, commands, tools, hooks, panels, context snippet)
- [ ] feat: built-in mechanics: `rooms`, `inventory`, `flags`
- [ ] feat: command parser with verbs, synonyms, objects (`take`, `get`, `drop`, `go`, `look`)
- [ ] feat: meta commands: `/help`, `/save`, `/load`, `/undo`, `/mode`, `/context`
- [ ] feat: seeded RNG + `dice` mechanic

## M2 — Protocol
- [ ] feat: protocol message types in `talecraft-protocol` (serde) + generated `protocol/schema.json` (schemars)
- [ ] feat: in-process transport (tokio channels)
- [ ] feat: WebSocket transport (`talecraft serve`, tokio-tungstenite)
- [ ] test: protocol conformance suite, reusable by any frontend

## M3 — AI layer
- [ ] feat: `Provider` trait (chat, stream, tools, capabilities probe) over `reqwest`
- [ ] feat: providers: OpenAI-compatible (covers Ollama, llama.cpp, KoboldCpp, LM Studio, OpenRouter)
- [ ] feat: provider: Anthropic
- [ ] feat: mock provider (scripted replies) for tests
- [ ] feat: config file + profiles + keys from env/keyring (never written to disk by us)
- [ ] feat: tool registry with JSON schemas, validation, permissions per mode
- [ ] feat: JSON-in-text tool fallback for models without native tool calling
- [ ] feat: context builder with named layers + per-layer token budgets
- [ ] feat: rolling summary + `memory.add` journal
- [ ] feat: input routing (meta, then command, then narrator)

## M4 — TUI (ratatui)
- [ ] feat: layout: transcript, panels, input, status bar
- [ ] feat: streaming narration
- [ ] feat: canvas: text + grid layers
- [ ] feat: image layer via `ratatui-image` (kitty/sixel, then half-blocks, then alt text)
- [ ] feat: command palette (`Ctrl+K`), choice selection
- [ ] feat: context mode editor (`F2`), diff review dialog for author mode
- [ ] test: `insta` snapshot tests (ratatui `TestBackend`) at 80×24 and 160×48

## M5 — Godot client
- [ ] feat: `talecraft-godot` GDExtension (gdext) exposing a `TalecraftSession` node that embeds the core
- [ ] feat: Godot 4 project in `godot/` loading the extension; optional WebSocket mode for a remote core
- [ ] feat: layout: canvas or image area, transcript, panels, input, choice buttons
- [ ] feat: render text, grid, image and sprite layers
- [ ] feat: context editor + diff review
- [ ] feat: optional per-scenario theme
- [ ] test: headless Godot run (`godot --headless`) against the protocol conformance suite
- [ ] chore: CI builds the GDExtension for Linux, Windows, macOS

## M6 — Authoring & modes
- [ ] feat: `author` mode: scenario tools (`scenario.read`, `scenario.edit_file`, `scenario.add_mechanic`)
- [ ] feat: diff proposal, accept, reject flow; edits saved as snapshots
- [ ] feat: hot reload of scenario files
- [ ] feat: `debug` mode: state inspector, event log viewer, raw prompt viewer
- [ ] feat: scenario mode locks (`[modes] allowed = [...]`)
- [ ] feat: `talecraft new <name> --level N` scaffolder

## M7 — Advanced mechanics & minigames
- [ ] feat: YAML-declared custom mechanics
- [ ] feat: Lua-scripted mechanics (`mlua`, sandboxed: no io/os, memory + instruction limits; API `ctx.state`, `ctx.emit`, `ctx.roll`)
- [ ] feat: built-ins: `stats`, `clock`, `journal`, `relationships`
- [ ] feat: minigame runner (pause main loop, own input mode + canvas, return `{outcome, data}`)
- [ ] feat: example minigames: lockpick (keys), riddle (text), dice duel (choice)
- [ ] feat: world tools: `room.create`, `npc.create`, `item.create` (author mode, or `allow_improvise`)

## M8 — Media
- [ ] feat: image provider interface + capability gating of `image.generate`
- [ ] feat: providers: ComfyUI, AUTOMATIC1111/Forge, OpenAI images
- [ ] feat: image cache in the save folder, with prompts stored for reproducibility
- [ ] feat: optional community Perchance adapter (off by default, ToS-respecting)
- [ ] feat: `sound.play` (Godot first, terminal bell / no-op in TUI)

## M9 — Example scenarios (one per level)
- [ ] feat: `00-hello-cave` (lore only)
- [ ] feat: `01-lamp-and-key` (rooms + inventory)
- [ ] feat: `02-locked-tower` (custom commands, win flag)
- [ ] feat: `03-night-heist` (stats, lockpick minigame, images)
- [ ] test: replay test for each example with the mock provider

## Later / ideas
- [ ] Scenario sharing format (zip + manifest + signature)
- [ ] Voice narration via TTS providers
- [ ] Multiplayer (shared core, many frontends)
