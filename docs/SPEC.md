# Talecraft — Clarified Specification

This document restates the original request, then defines it precisely, following the
*intent* behind each point rather than its literal wording. When code and this spec
disagree, fix one of them in the same PR.

---

## 1. Original request (verbatim intent)

- A modern Zork-like text adventure that uses AI to generate stories.
- You can define custom **mechanics** (inventory is an example), **scenarios**,
  **minigames**, **commands**, etc.
- Supports **local models** and **API keys**.
- Has a **TUI** and a **Godot** display. Both read from a **shared core**.
- Both interfaces are **good** and **simple**.
- You can **edit the context** yourself, or **ask the AI to edit it**, when a certain
  **mode** is enabled.
- Scales from **simple to complicated** scenarios.
- The AI agent has **tools**: edit data, edit the scenario, draw to the screen/TUI, and
  generate images when an image model is available (e.g. Perchance).
- Everything must be clearly explained.

## 2. The intent behind it

1. **The AI tells the story; the engine keeps the truth.** Pure AI adventures forget
   your inventory and invent rules. Talecraft fixes this: game state lives in the engine,
   and the AI can only change it through validated tools.
2. **Authoring is a dial, not a cliff.** A scenario can be one paragraph of prose, or a
   full game with stats, rooms, rules and minigames. Each step up is optional and
   additive.
3. **One game, many screens.** All logic lives in the core. The TUI and Godot are thin
   renderers of the same protocol, so a scenario never has to care which one is in use.
4. **You own your setup.** Run fully offline with a local model, or use any API. No
   vendor lock-in, and no keys are ever stored inside scenarios.
5. **The AI is a co-author when you allow it.** In play it acts as a narrator with
   limited powers. In author mode it can rewrite the world, but you see a diff and
   approve each change.

## 3. Core concepts

| Term | Definition |
|---|---|
| **Core** | Headless engine: state, rules, AI orchestration, tools, saves. No UI code. |
| **Frontend** | A renderer plus input source: TUI or Godot. Talks to the core over the Talecraft Protocol. |
| **Scenario** | A folder (a "pack") that defines a playable world: lore, starting state, enabled mechanics, commands, minigames, assets. |
| **Mechanic** | A reusable module that adds **state**, **rules**, **commands**, **AI tools** and **UI panels**. Inventory, health, money, time, relationships, and map are all mechanics. |
| **Command** | A player input handled deterministically by the engine (`take lamp`, `/inv`, `/save`). Anything that does not match a command goes to the AI narrator. |
| **Minigame** | A self-contained sub-loop with its own input and rendering (lockpicking, dice duel, riddle, card game). It returns a result to the main game. |
| **Tool** | A function the AI may call (`inventory.add`, `scene.draw`, `image.generate`...). Tools are validated, permissioned and logged. |
| **Context** | Everything sent to the model on a turn, built from named, editable layers. |
| **Mode** | A permission set that decides what the player and the AI may change. |
| **Provider** | A backend for text or image generation (local or API). |

## 4. Architecture

```
            ┌──────────────── Scenario pack (files) ────────────────┐
            │ scenario.toml · lore/*.md · state.yaml · mechanics/   │
            │ commands.yaml · minigames/ · assets/                  │
            └──────────────────────────┬────────────────────────────┘
                                       │ load / hot-reload
┌──────────────────────────────────────▼─────────────────────────────────────┐
│                               TALECRAFT CORE                                │
│  State store ── Rules/Mechanics ── Command parser ── Minigame runner       │
│        │                 │                                │                │
│  Context builder ── AI orchestrator (tool loop) ── Tool registry + perms   │
│        │                                                                   │
│  Providers: text (local / API) · image (local / API / optional adapters)   │
│  Event log (append-only) ── Saves / snapshots / undo                       │
└───────────────┬───────────────────────────────────────┬────────────────────┘
                │   Talecraft Protocol (serde messages)  │
          in-process                     in-process (GDExtension) or WebSocket
                │                                       │
        ┌───────▼───────┐                       ┌───────▼───────┐
        │  TUI frontend │                       │ Godot frontend│
        └───────────────┘                       └───────────────┘
```

**Decision (recorded in ADR-0001):** everything is written in **Rust**, as one Cargo
workspace:

| Crate | Role |
|---|---|
| `talecraft-core` | State, events, scenario loader, mechanics, command parser, modes. No I/O to models, no UI. |
| `talecraft-protocol` | Serde message types (the protocol) plus transports: in-process channel and WebSocket. |
| `talecraft-ai` | Provider trait, local/API providers, context builder, tool registry, orchestrator (tokio). |
| `talecraft-script` | Embedded **Lua** (via `mlua`, sandboxed stdlib) for scripted mechanics. |
| `talecraft-tui` | **ratatui** + crossterm renderer; images through `ratatui-image` (kitty, sixel, half-blocks). |
| `talecraft-godot` | **godot-rust (gdext)** GDExtension `cdylib`. It links the core directly into Godot 4. |
| `talecraft-cli` | The `talecraft` binary: `play`, `serve`, `new`, `test`. |

Because the core is a Rust library, **both frontends embed the same core in-process**:
the TUI calls it directly, and Godot loads it as a GDExtension. Both still talk to it
only through `talecraft-protocol` messages, so the boundary stays clean. `talecraft serve`
exposes the same protocol over WebSocket for a remote or separate-process frontend.

### 4.1 The Talecraft Protocol

The core sends **render state**. Frontends send **input**. Frontends hold no game logic.

Core → frontend (notifications):
- `transcript.append` `{role: narrator|player|system, text, style?}` (streamed in chunks)
- `panels.update` `[{id, title, kind: list|bars|kv|text, data}]` (mechanics expose these: inventory list, HP bar...)
- `canvas.update` `{layers: [...]}` (see 4.2)
- `input.request` `{kind: text|choice|keys, prompt, choices?}`
- `mode.changed`, `diff.proposed`, `error`, `status` (model name, tokens, latency)

Frontend → core (requests):
- `input.submit` `{text}` · `input.choice` `{id}` · `input.key` `{key}` (minigames)
- `session.new|load|save|undo`, `mode.set`, `context.get|set`, `diff.accept|reject`

Message types are defined once in `talecraft-protocol` (serde). `protocol/schema.json` is generated from them (`schemars`) for non-Rust clients. Both frontends are tested against the same conformance suite.

### 4.2 Drawing: one model for both screens

The canvas is a stack of layers that each frontend renders as well as it can:

| Layer kind | TUI rendering | Godot rendering |
|---|---|---|
| `text` (styled lines) | Rich text | RichTextLabel |
| `grid` (cells: char, fg, bg) | Character grid (maps, ASCII art) | TileMap / monospace grid |
| `image` (asset path or generated) | Kitty/Sixel if the terminal supports it, otherwise an ANSI block preview, otherwise the alt text | TextureRect |
| `sprite` (image at a grid position) | Glyph fallback | Sprite2D |

Every visual has a **text fallback** (`alt`). A scenario that draws an image still plays
fine in a plain terminal.

## 5. Mechanics: the extension model

Mechanics are how a scenario grows from simple to complex. Each one declares:

- **state schema**: typed fields it owns (`inventory.items: list[Item]`)
- **commands**: deterministic verbs (`take <item>`, `drop <item>`, `/inv`)
- **tools**: what the AI may call (`inventory.add(item, reason)`)
- **rules/hooks**: `on_turn`, `on_command`, `on_tool`, `validate` (for example, no
  adding an item that is not in the room unless `reason` is `"craft"`)
- **panels**: how its state appears in the UI
- **context snippet**: a short text summary injected into the AI's context each turn

They come in three tiers. Use the lowest tier that works:

1. **Declarative (YAML).** Fields, limits, simple commands and panels. No code.
   Example: an `inventory` with `max_items: 8`.
2. **Scripted (Lua).** Hooks and custom validation, in `mechanics/<name>.lua`, using a
   small, documented API (`ctx.state`, `ctx.emit`, `ctx.roll`). Lua runs **sandboxed**:
   no file, OS or network access, plus memory and instruction limits. Shared packs are
   therefore safe to try.
3. **Built-in.** Ships with the core: `inventory`, `stats`, `rooms/map`, `clock`,
   `dice`, `flags`, `journal`, `relationships`.

Minigames use the same model, plus their own input mode (`keys` or `choice`) and canvas.
When one starts, the main loop pauses. When it ends, it returns
`{outcome, data}` to the hook that started it.

## 6. The simple-to-complex ladder

| Level | What the author writes | What you get |
|---|---|---|
| 0 | `scenario.toml` + one `lore.md` | A free-form AI story; the AI narrates and the engine tracks the transcript |
| 1 | + `mechanics = ["inventory", "rooms"]` + `state.yaml` | A Zork-like game with a real inventory and map that the AI cannot forget |
| 2 | + `commands.yaml`, custom YAML mechanics, win/lose flags | Puzzles with guaranteed solutions |
| 3 | + Lua hooks, minigames, assets, images | Full games with systems |
| ∞ | AI author mode | The AI extends the scenario with you, every change reviewed |

The repo ships one example scenario per level (`scenarios/00-*` … `03-*`).

## 7. Commands and input routing

1. Input starting with `/` is a **meta command** (`/save`, `/mode author`, `/context`,
   `/undo`, `/help`). These are always deterministic.
2. Otherwise, the **command parser** tries the scenario and mechanic verbs (with
   synonyms; `get` = `take`). If it matches and validates, the engine runs it, then
   asks the AI to narrate the result (optional per command).
3. Otherwise, the input goes to the **AI narrator**, which may answer in prose and call
   tools.

So `take lamp` always works the same way, while `I try to charm the troll with a song`
gets a creative answer.

## 8. AI tools

Tools are grouped. Each mode allows a subset (§9). Every call is validated, logged in
the event log, and can be undone.

| Group | Tools | Notes |
|---|---|---|
| state | `state.get`, `state.patch`, plus all mechanic tools (`inventory.add`...) | `state.patch` is author-mode only; play mode must go through mechanic tools |
| world | `room.describe`, `room.create`, `npc.create`, `item.create` | `*.create` is author mode, or play mode if the scenario sets `allow_improvise = true` |
| scenario | `scenario.read`, `scenario.edit_file`, `scenario.add_mechanic` | Author mode; produces a diff for approval |
| context | `context.read`, `context.edit_layer`, `memory.add` | `memory.add` is allowed in play (the journal); layer edits need author mode |
| display | `scene.draw` (canvas layers), `panel.show`, `transcript.style` | Always allowed |
| media | `image.generate(prompt, style?, size?)`, `sound.play` | Registered only if a capable provider is configured |
| flow | `minigame.start`, `choice.offer`, `dice.roll`, `game.end` | Allowed in play |

If a model has no native tool calling (some small local models), the core falls back to
a JSON-in-text protocol with strict parsing and a retry.

## 9. Modes

| Mode | Player can | AI can | Purpose |
|---|---|---|---|
| **play** (default) | Play | Narrate; use gameplay tools only | Normal game |
| **context** | View and edit context layers in an editor panel | Nothing more than in play | Steer the story by hand |
| **author** | Everything above, plus edit scenario files | Use scenario and context tools; every change is shown as a diff to accept or reject | Build the world with the AI |
| **debug** | Inspect state, the event log and raw prompts | Same as the current base mode | Development |

You switch with `/mode <name>` or a UI toggle. The scenario can lock modes (for example,
a published game that disables `author`).

## 10. Context, made explicit

The context for each turn is built from **named layers**, in order. You can view and
edit each one in context mode:

1. `system`: engine rules and tool instructions (core-owned; read-only unless in debug)
2. `scenario`: tone, setting and lore from the pack
3. `mechanics`: each mechanic's context snippet (a live summary of its state)
4. `memory`: a long-term journal (AI-written via `memory.add`, editable by the user)
5. `summary`: a rolling summary of older turns (auto-generated, editable)
6. `recent`: the last N turns, verbatim
7. `turn`: the current input plus the command result

A token budget per layer keeps the total under the model's limit. `/context` shows
exactly what will be sent. No hidden prompts.

## 11. Providers

**Text:**
- Local: Ollama, llama.cpp server, KoboldCpp, LM Studio, and anything with an
  OpenAI-compatible endpoint.
- API: Anthropic, OpenAI, OpenRouter, Google, and any OpenAI-compatible service.

**Image (optional):**
- Local: ComfyUI, AUTOMATIC1111/Forge, stable-diffusion.cpp
- API: OpenAI images, Replicate, fal, and others behind the same interface
- Perchance has no official API. Support is only an **optional community adapter**, off
  by default, and it must respect Perchance's terms of service.

**Config:** `~/.config/talecraft/config.toml` holds provider profiles. Keys come from
environment variables (`ANTHROPIC_API_KEY`...) or the OS keyring. Keys are never stored
in scenario packs, saves or logs. The core probes **capabilities** (tool calling,
streaming, context size, images) and adapts: it hides `image.generate` when there is no
image provider, and uses JSON-mode tools for models without tool calling.

## 12. Saves, undo, determinism

- Every action is an **event** in an append-only log (input, command, tool call,
  narration).
- A save file is a snapshot plus the log. Undo means rewinding to the previous
  snapshot.
- Mechanics and commands are deterministic given a seed, so scenario tests can replay
  logs with a **mock provider** (`cargo test` plus `talecraft test`).

## 13. Interface goals: good and simple

**TUI:** one screen. A transcript on the left, panels (from mechanics) on the right, the
canvas above the transcript when in use, and an input line at the bottom.
Keyboard-first: `Tab` cycles focus, `Ctrl+K` opens the command palette, `F2` toggles
context mode. It works in an 80×24 terminal and gets better with more space.

**Godot:** the same layout, adapted for the screen. A large canvas or image area, a
transcript, collapsible panels, an input box and choice buttons. A theme file per
scenario is optional. GDScript only lays out nodes and forwards input. All logic stays in the Rust core loaded via GDExtension.

**Shared rule:** if a feature cannot be expressed in the protocol, it does not exist.
That keeps both frontends equal.

## 14. Non-goals (for now)

- Multiplayer, voice, mobile builds.
- Native (Rust) plugins loaded at runtime. Custom built-in mechanics are added to the core crate instead.
- A visual scenario editor. Author mode plus plain files covers this at first.

## 15. Open questions

- Lua (`mlua`) or Rhai for scripts? The current answer is Lua: better known, fast, and
  sandboxable. Rhai is the fallback if cross-compiling Lua becomes painful.
- Provider HTTP layer: a thin in-house trait over `reqwest`, or an existing crate
  (`genai`, `async-openai`)? Start in-house and thin, so local quirks stay under our
  control.
