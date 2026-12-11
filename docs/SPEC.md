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
- A **scenario is a folder** containing:
  - any number of **markdown documents** explaining the story, map, items, general
    instructions for the AI, etc.
  - **scripts** that add commands, tools, and **mixins** that change existing behaviour.
  - any **assets** (png, webp, etc.).
- **MCP server** support.
- **Multiple agent** support.
- **Playing with friends** support.
- Everything must be clearly explained.

## 2. The intent behind it

1. **The AI tells the story; the engine keeps the truth.** Pure AI adventures forget
   your inventory and invent rules. Talecraft fixes this: game state lives in the engine,
   and AI agents can only change it through validated tools.
2. **Writing a scenario feels like writing notes.** Drop markdown files in a folder and
   you have a game. Scripts and assets are optional and additive.
3. **Everything is extendable, including the built-ins.** Scripts add new things;
   mixins change existing things (commands, tools, mechanics, prompts, UI) without
   forking them.
4. **One game, many screens, many people.** All logic lives in the core. The TUI and
   Godot are thin renderers of the same protocol, whether you play alone or with
   friends over the network.
5. **You own your setup.** Run fully offline with a local model, or use any API. Plug in
   any MCP server. No vendor lock-in, and no keys ever stored in scenarios.
6. **AI is a cast, not a single voice.** A narrator, NPCs, a referee and an artist can
   each be their own agent with their own model, memory and tools.
7. **The AI is a co-author when you allow it.** In play it acts with limited powers. In
   author mode it can rewrite the world, but every change is shown as a diff you approve.

## 3. Core concepts

| Term | Definition |
|---|---|
| **Core** | Headless engine: state, rules, agents, tools, saves, sessions. No UI code. |
| **Frontend** | A renderer plus input source: TUI or Godot. Talks to the core over the Talecraft Protocol. |
| **Scenario** | A folder of markdown docs, scripts and assets that defines a playable world (§5). |
| **Doc** | A markdown file in a scenario. It can describe lore, a map, items, characters, rules, or instructions for agents. |
| **Script** | A sandboxed Lua file in a scenario that registers commands, tools, mechanics, minigames, hooks or mixins (§6). |
| **Mixin** | A script entry that changes something that already exists: wraps, extends or replaces a command, tool, mechanic, context layer or panel (§6.3). |
| **Asset** | Any other file in a scenario (images, audio, fonts, data), addressable by path. |
| **Mechanic** | A reusable bundle of **state**, **rules**, **commands**, **tools**, **panels** and a **context snippet**. Inventory, health, money, time, map are mechanics. |
| **Command** | A player input handled deterministically by the engine (`take lamp`, `/inv`, `/save`). Anything else goes to the agents. |
| **Minigame** | A self-contained sub-loop with its own input and rendering. It returns a result to the main game. |
| **Tool** | A function an agent may call (`inventory.add`, `scene.draw`, `image.generate`, or an MCP tool). Validated, permissioned and logged. |
| **Agent** | An AI role with its own provider, context, memory and tool allowlist: narrator, NPC, referee, artist... (§10). |
| **Context** | Everything sent to one agent on one call, built from named, editable layers. |
| **Mode** | A permission set that decides what players and agents may change. |
| **Provider** | A backend for text or image generation (local or API). |
| **MCP server** | An external tool/resource server speaking the Model Context Protocol (§11). |
| **Session** | One running game: a scenario, its state, its players and its agents (§12). |
| **Player** | A person connected to a session, with a role (host, player, spectator) and, usually, a character. |

## 4. Architecture

```
       ┌─────────────── Scenario folder ───────────────┐
       │ *.md docs · scripts/*.lua · assets/* · (opt.) │
       │ scenario.toml                                 │
       └───────────────────────┬───────────────────────┘
                               │ load / hot-reload
┌──────────────────────────────▼──────────────────────────────────────────┐
│                             TALECRAFT CORE                              │
│  Session (players, roles, turns) ── State store ── Event log / saves    │
│  Doc index ── Script runtime (Lua) ── Mixin registry                    │
│  Mechanics ── Command parser ── Minigame runner                         │
│  Agent orchestrator ── Context builder ── Tool registry + permissions   │
│        │                                   │                            │
│  Providers: text / image (local, API)      MCP client ──► MCP servers   │
└──────┬──────────────────────────┬──────────────────────┬────────────────┘
       │ Talecraft Protocol       │                      │ MCP (server side)
   in-process              WebSocket (remote)     talecraft mcp
       │                    │          │                 │
   ┌───▼───┐          ┌─────▼─┐   ┌────▼──┐     external agents
   │  TUI  │          │  TUI  │   │ Godot │     (Claude Code, etc.)
   └───────┘          └───────┘   └───────┘
   (host)             (friends, or a Godot host embedding the core)
```

**Decision (recorded in ADR-0001):** everything is written in **Rust**, as one Cargo
workspace:

| Crate | Role |
|---|---|
| `talecraft-core` | State, events, scenario loader, doc index, mechanics, command parser, modes, sessions. No model I/O, no UI. |
| `talecraft-protocol` | Serde message types plus transports: in-process channel and WebSocket. |
| `talecraft-ai` | Provider trait, local/API providers, agent orchestrator, context builder, tool registry (tokio). |
| `talecraft-script` | Embedded **Lua** (via `mlua`, sandboxed) for scripts and mixins. |
| `talecraft-mcp` | MCP client and server (official Rust SDK `rmcp`). |
| `talecraft-tui` | **ratatui** + crossterm renderer; images through `ratatui-image` (kitty, sixel, half-blocks). |
| `talecraft-godot` | **godot-rust (gdext)** GDExtension `cdylib`. It links the core directly into Godot 4. |
| `talecraft-cli` | The `talecraft` binary: `play`, `host`, `join`, `serve`, `mcp`, `new`, `test`. |

Because the core is a Rust library, **both frontends can embed the same core
in-process**: the TUI calls it directly, and Godot loads it as a GDExtension. Either one
can also connect to a remote core over WebSocket. That is how friends join (§12).

### 4.1 The Talecraft Protocol

The core sends **render state**, per player. Frontends send **input**. Frontends hold no
game logic.

Core → frontend (notifications):
- `transcript.append` `{role, speaker?, text, style?, visibility}` (streamed in chunks; `speaker` names the agent or player)
- `panels.update` `[{id, title, kind: list|bars|kv|text, data}]`
- `canvas.update` `{layers: [...]}` (see 4.2)
- `asset.offer` `{id, path, mime, size, hash}` (the frontend fetches it with `asset.get` and caches it by hash)
- `input.request` `{kind: text|choice|keys, prompt, choices?, deadline?}`
- `session.players`, `turn.state`, `mode.changed`, `diff.proposed`, `error`, `status`

Frontend → core (requests):
- `session.create|join|leave|load|save|undo`, `player.set_character`
- `input.submit` `{text}` · `input.choice` `{id}` · `input.key` `{key}` · `chat.ooc` `{text}`
- `mode.set`, `context.get|set`, `diff.accept|reject`, `asset.get`

Message types are defined once in `talecraft-protocol` (serde). `protocol/schema.json` is
generated from them (`schemars`) for non-Rust clients. Both frontends are tested against
the same conformance suite.

### 4.2 Drawing: one model for both screens

The canvas is a stack of layers that each frontend renders as well as it can:

| Layer kind | TUI rendering | Godot rendering |
|---|---|---|
| `text` (styled lines) | Rich text | RichTextLabel |
| `grid` (cells: char, fg, bg) | Character grid (maps, ASCII art) | TileMap / monospace grid |
| `image` (asset or generated) | Kitty/Sixel if the terminal supports it, otherwise half-blocks, otherwise the alt text | TextureRect |
| `sprite` (image at a grid position) | Glyph fallback | Sprite2D |

Every visual has a **text fallback** (`alt`). A scenario that draws an image still plays
fine in a plain terminal.

## 5. The scenario folder

A scenario is **just a folder**. There is no required file and no required layout.
Talecraft discovers what is inside by file type:

```
night-heist/
  scenario.toml          optional: title, settings, mode locks, agents, MCP requests
  story.md               docs: any number, any names, any subfolders
  map.md
  characters/
    vex.md
    guard-captain.md
  items.md
  ai/
    narrator-style.md    instructions for agents are docs too
  scripts/
    lockpick.lua         scripts: commands, tools, minigames, mixins
    stealth.lua
  assets/
    vault.webp           assets: anything else, referenced by path
    alarm.ogg
```

Discovery rules:
- `*.md` files are **docs**.
- `*.lua` files are **scripts**.
- `scenario.toml` is the optional **manifest**.
- **Every other file** is an **asset**.
- Files and folders starting with `.` or `_` are ignored, as is anything listed in
  `.talecraftignore`.

### 5.1 Docs

Docs are plain markdown. Optional YAML **frontmatter** tells the engine how to use one:

```markdown
---
kind: character          # lore | map | items | character | rules | instructions | agent | notes
audience: ai             # ai | players | both   (default: ai)
load: always             # always | on_demand | when   (default: auto, see below)
when: "flags.met_vex"    # with load: when; an expression over state
for: [narrator, vex]     # which agents receive it (default: all)
priority: 10             # ordering within a context layer
data:                    # optional structured data, seeded into state at start
  npc: { id: vex, trust: 0, location: docks }
---
# Vex
A smuggler who owes the player a favour, and hates the guard captain...
```

- **No frontmatter** means: `kind` is guessed from the folder or file name (`map.md` is
  `map`, `characters/*` is `character`), with `lore` as the fallback. `audience: ai`.
- **`load: auto`** (the default) puts short docs in context every turn. Long docs are
  indexed instead, and agents read them on demand with `doc.read` / `doc.search`. The
  threshold is a token budget in `scenario.toml`.
- **`audience: players`** docs are shown in a "Journal / Handbook" panel. **`ai`** docs
  are never shown to players, except in `context` or `debug` mode.
- **`kind: instructions`** docs become part of the agents' instruction layer (style,
  rules of play, what to never reveal).
- **`kind: agent`** docs define an extra agent (§10.2).
- **`data:`** blocks give the engine structured facts (rooms, items, NPC stats). This is
  how a doc-only scenario still gets a real, unforgettable inventory and map.
- Images in docs (`![vault](assets/vault.webp)`) become assets the agents can show.

### 5.2 Scripts

Lua files that register things with the engine. See §6.

### 5.3 Assets

Any file: `png`, `webp`, `jpg`, `gif`, `svg`, `ogg`, `wav`, `mp3`, `ttf`, `json`,
`csv`...
- Referenced by **relative path** (`assets/vault.webp`) from docs, scripts and agent tools.
- The core sends them to frontends on demand, cached by hash, so remote friends receive
  only what they need.
- Images are listed with their alt text (or a doc caption) so agents know what exists
  and can `scene.show_asset` them instead of generating new ones.
- Generated images are saved as session assets, next to the save file.

### 5.4 Manifest (optional)

```toml
[scenario]
title = "Night Heist"          # default: folder name
extends = ["../base-fantasy"]  # inherit docs/scripts/assets from other scenarios (later ones win)

[play]
players = { min = 1, max = 4 } # default 1..8
turns = "round"                # free | round | gm   (§12.2)
allow_improvise = true         # may agents create items/rooms in play mode?

[modes]
allowed = ["play", "context", "debug"]  # lock out author mode for a published game

[context]
always_load_tokens = 1500      # docs shorter than this are loaded every turn

[agents.vex]                   # optional overrides; agents can also be docs
profile = "local-small"

[mcp]                          # servers this scenario would like; the user must approve
wants = ["dice", "wiki"]
```

## 6. Scripts, mechanics and mixins

### 6.1 What a script can register

```lua
-- scripts/lockpick.lua
local tc = require("talecraft")

tc.command {                       -- deterministic player verb
  name = "pick", syntax = "pick <target>", aliases = { "lockpick" },
  run = function(ctx, args)
    if not ctx.player:has("lockpick") then return ctx.fail("You have nothing to pick it with.") end
    return ctx.minigame("lockpick", { target = args.target, pins = 4 })
  end,
}

tc.tool {                          -- something agents may call
  name = "alarm.raise", description = "Raise the vault alarm.",
  params = { reason = "string" }, modes = { "play" },
  run = function(ctx, p) ctx.state.flags.alarm = true; ctx.emit("sound", "assets/alarm.ogg") end,
}

tc.mechanic { name = "stealth", state = { noise = 0 }, panel = "bars", ... }
tc.minigame { name = "lockpick", input = "keys", ... }
tc.on("turn_end", function(ctx) ... end)   -- hooks: turn_start, turn_end, command, tool, enter_room...
```

### 6.2 Built-in mechanics

These ship with the core, and scripts use or mix them: `rooms`/`map`, `inventory`,
`stats`, `flags`, `clock`, `dice`, `journal`, `relationships`, `party` (multiplayer
characters). Each has a **scope**: `player` (one per player, e.g. inventory), `shared`
(the party's), or `world`.

### 6.3 Mixins: changing what already exists

A mixin targets something by name and changes it, without copying it:

```lua
-- inventory gets heavy: wrap the built-in tool
tc.mixin("tool:inventory.add", {
  before = function(ctx, p)        -- validate or modify the arguments; return false to block
    if ctx.player.stats.carry + p.item.weight > 20 then return false, "Too heavy." end
  end,
  after = function(ctx, p, result) ctx.player.stats.carry = ctx.player.stats.carry + p.item.weight end,
})

tc.mixin("command:look", { replace = function(ctx, args) ... end })  -- full override
tc.mixin("context:instructions", { append = "Never let NPCs reveal the vault code." })
tc.mixin("panel:inventory", { columns = { "item", "weight" } })
tc.mixin("agent:narrator", { tools_add = { "alarm.raise" } })
```

- **Targets:** `command:*`, `tool:*`, `mechanic:*`, `minigame:*`, `context:<layer>`,
  `panel:*`, `agent:*`.
- **Operations:** `before`, `after`, `replace`, `append`/`prepend` (text layers), and
  field overrides.
- **Order:** mixins apply in load order (`extends` scenarios first, then files
  alphabetically). `priority = n` overrides that. `/debug mixins` lists the effective
  chain for any target.
- This is also how **mods** work: a scenario that only contains mixins can be added to
  any other via `extends`.

### 6.4 Sandbox

Lua runs with no `io`, `os`, network or `require` outside the `talecraft` API, and with
memory and instruction limits per call. Scripts cannot read API keys or files outside
their scenario. A script that errors is disabled with a clear message. The game keeps
running.

## 7. The simple-to-complex ladder

| Level | What the author writes | What you get |
|---|---|---|
| 0 | One `story.md` | A free-form AI story |
| 1 | Several docs (map, items, characters) + `data:` frontmatter | A Zork-like game with a real map and inventory that agents can't forget |
| 2 | + small scripts (custom commands, win/lose flags) | Puzzles with guaranteed solutions |
| 3 | + mechanics, minigames, mixins, assets, extra agents | Full games with systems |
| 4 | + `extends`, MCP servers, multiplayer settings | Shared worlds, mods, campaigns with friends |
| ∞ | Author mode | Agents extend the scenario with you, every change reviewed |

The repo ships one example per level (`scenarios/00-*` … `04-*`).

## 8. Commands and input routing

1. Input starting with `/` is a **meta command** (`/save`, `/mode author`, `/context`,
   `/undo`, `/who`, `/ooc`, `/help`). Always deterministic.
2. Otherwise, the **command parser** tries scenario and mechanic verbs (with aliases;
   `get` = `take`). If it matches and validates, the engine runs it, then asks the
   narrator to describe the result (optional per command).
3. Otherwise, the input goes to the **agents**, through the narrator by default (§10).

So `take lamp` always works the same way, while `I try to charm the troll with a song`
gets a creative answer.

## 9. AI tools

Tools are grouped. Each mode and each agent allows a subset. Every call is validated,
logged in the event log, and can be undone.

| Group | Tools | Notes |
|---|---|---|
| state | `state.get`, `state.patch`, plus mechanic tools (`inventory.add`...) | `state.patch` is author-mode only; play goes through mechanic tools |
| docs | `doc.list`, `doc.read`, `doc.search` | Read-only in play; agents only see docs addressed to them |
| world | `room.create`, `npc.create`, `item.create` | Author mode, or play if `allow_improvise = true` |
| scenario | `scenario.edit_doc`, `scenario.edit_script`, `scenario.add_asset` | Author mode; every change is a diff for approval |
| context | `context.read`, `context.edit_layer`, `memory.add` | `memory.add` in play; layer edits need author mode |
| display | `scene.draw`, `scene.show_asset`, `panel.show`, `transcript.style` | Always allowed |
| media | `image.generate`, `sound.play` | Registered only if a capable provider exists |
| flow | `minigame.start`, `choice.offer`, `dice.roll`, `game.end` | Allowed in play |
| agents | `agent.ask(name, prompt)`, `agent.say(name, text)` | Delegation between agents (§10) |
| players | `player.whisper(player, text)`, `player.list` | Private messages in multiplayer |
| mcp | `mcp.<server>.<tool>` | Tools from approved MCP servers (§11) |
| script | anything registered with `tc.tool` | Same rules |

If a model has no native tool calling (some small local models), the core falls back to
a JSON-in-text protocol with strict parsing and a retry.

## 10. Multiple agents

### 10.1 Roles

A session runs one or more agents. Each one has its own **provider profile**, **context
layers**, **memory** and **tool allowlist**.

| Agent | Default | Job |
|---|---|---|
| `narrator` | Always on | Leads each turn: describes, routes, calls tools, delegates |
| `npc:<id>` | Opt-in per character | Speaks and decides as one character, with private memory (what *they* know) |
| `referee` | Opt-in | Checks proposed state changes against rules and docs before they apply |
| `director` | Opt-in | Watches pacing and plot every N turns; nudges the narrator with private notes |
| `artist` | On if an image provider exists | Turns scene descriptions into image prompts; reuses assets first |
| `author` | Author mode only | Edits docs and scripts with you |

### 10.2 Defining agents

An agent is a doc with `kind: agent`. Its body is the agent's instructions:

```markdown
---
kind: agent
name: vex
profile: local-small         # provider profile from the user's config
tools: [agent.say, memory.add, relationships.adjust]
sees: [characters/vex.md, story.md]   # docs in its context (default: docs `for` it)
---
You are Vex. Speak in short, clipped sentences. You never mention the vault code...
```

### 10.3 Orchestration

- The **narrator** handles each turn. It calls `agent.ask("npc:vex", ...)` when a
  character must answer, and folds the result into the scene, or lets the NPC speak
  directly with `agent.say`.
- **Budget:** a maximum number of agent calls and tokens per turn (configurable), so a
  turn can't spiral.
- **Mix models freely:** cheap local models for NPCs, a strong API model for the
  narrator.
- **Visibility:** each agent sees only its layers and the docs addressed to it, so NPCs
  can't know things they shouldn't.
- Every agent call is in the event log and visible in `debug` mode.

## 11. MCP support

Talecraft speaks MCP in **both directions**, using the official Rust SDK (`rmcp`).

### 11.1 Talecraft as an MCP client

- **User-level servers** in `~/.config/talecraft/config.toml` (stdio or HTTP).
- **Scenarios can request servers** by name (`[mcp] wants = [...]`). They are matched
  against the user's configured servers. A scenario **cannot** add, install or launch a
  server on its own. The user approves each one per scenario, once.
- MCP tools appear to agents as `mcp.<server>.<tool>`, subject to the same mode and agent
  allowlists as any other tool. MCP **resources** can be read like docs.
- Examples: an image-generation server, a dice/RNG server, a wiki or lore database, a
  music server.

### 11.2 Talecraft as an MCP server (`talecraft mcp`)

This lets an external AI agent (Claude Code, another client) **play, run or author** a
session:
- **Tools:** `submit_input`, `get_state`, `list_docs`, `read_doc`, `edit_doc`,
  `edit_script`, `run_scenario_test`... filtered by the session's mode.
- **Resources:** the scenario docs and assets, the transcript, the current state.
- Typical uses: authoring a scenario with an external coding agent, or an external
  agent acting as the game master for a group.
- It binds to localhost (stdio by default). Author tools still produce diffs that a
  human approves, unless the host opts out.

## 12. Playing with friends

### 12.1 Sessions

- **The host** runs the core: `talecraft host <scenario>`, or "Host" in Godot. The
  host's machine holds the scenario, the state, the agents and **the API keys**. Friends
  never see the keys or the hidden docs.
- **Friends join** with `talecraft join <address> --code <join-code>`, or "Join" in
  Godot. They use the TUI or Godot, whichever they like. The protocol is the same.
- **Roles:**
  - `host`: everything, including mode changes and kicking players.
  - `player`: plays a character.
  - `spectator`: read-only.
  - `gm`: optional. A human game master who gets author and context powers.
- **Characters:** each player picks or creates one. `player`-scope mechanics (inventory,
  stats) are tracked per character, and the party panel shows everyone.
- Players can reconnect into the same seat. Saves live on the host.

### 12.2 Turn styles (`[play] turns = ...`)

| Style | How it works | Good for |
|---|---|---|
| `free` | Anyone acts any time. Inputs arriving within a short window (default 3 s) are resolved together in one narrator turn. | Casual play, small groups |
| `round` | Each player submits an action (with an optional timer), then the narrator resolves the round. | Fair, tactical play |
| `gm` | A human GM approves, edits or writes each narration before players see it. Agents assist. | Tabletop-style campaigns |

### 12.3 Visibility

- Every transcript line has a visibility: `all`, `player:<id>`, or `gm`.
  `player.whisper` and `/w <name>` send private lines. A player only sees what their
  character perceives (e.g. the scout alone sees the trap).
- `/ooc` chat is out of character and never sent to agents.

### 12.4 Networking & safety

- WebSocket with TLS (self-signed by default, with the fingerprint shown to the host).
  Join codes are short-lived tokens.
- LAN works out of the box. Over the internet, use port forwarding or a tunnel
  (Tailscale, etc.). A relay service is out of scope for now.
- Rate limits per player. The host sets the per-session token and cost budget.

## 13. Modes

| Mode | Players can | Agents can | Purpose |
|---|---|---|---|
| **play** (default) | Play | Narrate; gameplay tools only | Normal game |
| **context** | View and edit context layers in an editor panel | Same as play | Steer the story by hand |
| **author** | Everything above, plus edit docs, scripts and assets | Scenario and context tools; every change is a diff to accept or reject | Build the world with the AI |
| **debug** | Inspect state, the event log, mixin chains and raw prompts per agent | Same as the current base mode | Development |

You switch with `/mode <name>` or a UI toggle. In multiplayer, only the host (or GM)
changes modes. Scenarios can lock modes.

## 14. Context, made explicit

Each agent's context is built from **named layers**, in order. You can view and edit
each one in context mode:

1. `system`: engine rules and tool instructions (core-owned; read-only unless in debug)
2. `instructions`: `kind: instructions` docs for this agent, plus the agent doc itself
3. `scenario`: always-loaded docs addressed to this agent (on-demand docs are listed by title only)
4. `mechanics`: each mechanic's context snippet (live state summary, scoped to what this agent may know)
5. `memory`: this agent's long-term journal (`memory.add`, editable by the user)
6. `summary`: a rolling summary of older turns (auto-generated, editable)
7. `recent`: the last N turns, verbatim, filtered by visibility
8. `turn`: the current input(s) plus command results

A token budget per layer keeps the total under the model's limit. `/context [agent]`
shows exactly what will be sent. No hidden prompts.

## 15. Providers

**Text:**
- Local: Ollama, llama.cpp server, KoboldCpp, LM Studio, and anything with an
  OpenAI-compatible endpoint.
- API: Anthropic, OpenAI, OpenRouter, Google, and any OpenAI-compatible service.

**Image (optional):**
- Local: ComfyUI, AUTOMATIC1111/Forge, stable-diffusion.cpp
- API: OpenAI images, Replicate, fal, and others behind the same interface
- Through MCP: any image-generation MCP server
- Perchance has no official API. Support is only an **optional community adapter**, off
  by default, and it must respect Perchance's terms of service.

**Config:** `~/.config/talecraft/config.toml` holds provider profiles (named, e.g.
`local-small`, `claude`) and MCP servers. Keys come from environment variables
(`ANTHROPIC_API_KEY`...) or the OS keyring. Keys are never stored in scenarios, saves or
logs, and are never sent to other players. The core probes **capabilities** (tool
calling, streaming, context size, images) and adapts.

## 16. Saves, undo, determinism

- Every action is an **event** in an append-only log (input, command, tool call, agent
  call, narration), tagged with player and agent.
- A save file is a snapshot plus the log, plus generated assets. Undo means rewinding to
  the previous snapshot (host-only in multiplayer).
- Mechanics, scripts and commands are deterministic given a seed, so scenario tests can
  replay logs with a **mock provider** (`cargo test` plus `talecraft test`).

## 17. Interface goals: good and simple

**TUI:** one screen. A transcript on the left, panels on the right (mechanics, party,
journal), the canvas above the transcript when in use, and an input line at the bottom.
Keyboard-first: `Tab` cycles focus, `Ctrl+K` opens the command palette, `F2` toggles
context mode. Speaker names are coloured per agent and player. It works in an 80×24
terminal and gets better with more space.

**Godot:** the same layout, adapted for the screen. A large canvas or image area, a
transcript, collapsible panels, an input box, choice buttons, and a lobby screen for
host and join. A theme per scenario is optional. GDScript only lays out nodes and
forwards input; all logic stays in the Rust core.

**Shared rule:** if a feature cannot be expressed in the protocol, it does not exist.
That keeps both frontends equal.

## 18. Non-goals (for now)

- Voice, mobile builds.
- A hosted relay or matchmaking service for multiplayer.
- Native (Rust) plugins loaded at runtime. Scripts and mixins cover extension.
- A visual scenario editor. Author mode plus plain files covers this at first.

## 19. Open questions

- Lua (`mlua`) or Rhai for scripts? The current answer is Lua: better known, fast, and
  sandboxable. Rhai is the fallback if cross-compiling Lua becomes painful.
- Provider HTTP layer: a thin in-house trait over `reqwest`, or an existing crate
  (`genai`, `async-openai`)? Start in-house and thin.
- In `free` turn style, should NPC agents be allowed to act unprompted between player
  inputs (a "living world" tick)? It is off by default until we see the costs.
- Should the `referee` validate every state change, or only flagged ones? The first
  answer is flagged ones only, for latency.
