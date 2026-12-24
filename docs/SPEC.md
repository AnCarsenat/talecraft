# Talecraft — Clarified Specification

This document restates the original request, then defines it precisely, following the
*intent* behind each point rather than its literal wording. When code and this spec
disagree, fix one of them in the same PR.

Companion documents:
- [`UI.md`](UI.md): every screen, the layout, navigation and keybindings
- [`INSPIRATION.md`](INSPIRATION.md): what similar games do well, and what we take from them

---

## 1. Original request (verbatim intent)

- A modern Zork-like text adventure that uses AI to generate stories.
- You can define custom **mechanics** (inventory is an example), **scenarios**,
  **minigames**, **commands**, etc.
- Supports **local models** and **API keys**.
- Has a **TUI** and a **Godot** display. Both read from a **shared core**.
- Both interfaces are **good** and **simple**. The main menu and UI are clearly defined.
- You can **edit the context** yourself, or **ask the AI to edit it**, when a certain
  **mode** is enabled.
- Scales from **simple to complicated** scenarios.
- The AI agent has **tools**: edit data, edit the scenario, draw to the screen/TUI, and
  generate images when an image model is available (e.g. Perchance).
- A **scenario is a folder** containing any number of **markdown docs** (story, map,
  items, instructions for the AI...), **scripts** (commands, tools, **mixins** that
  change existing behaviour) and any **assets** (png, webp...).
- **MCP server** support. **Multiple agent** support, **like Claude Code**: one agent
  that can run other agents. By default the main agent plays the NPCs itself. Other
  agents run only when you explicitly specify them. The turn loop is spelled out step
  by step.
- **Playing with friends**, where either **everyone sees everyone's decisions and
  chat**, or **everyone has their own story**.
- **Everything goes through the terminal**: you type. No prefix means *saying or
  doing something* in the story, and context decides which (when "X attacks you", you
  type `I cower`, not `> I cower`). A prefix marks commands (`/inventory`, `/map`,
  `/travel`), and another prefix marks talking to the agent itself ("change the story
  to X").
- Learn from what **similar games do well**.
- Everything must be clearly explained.

## 2. The intent behind it

1. **The AI tells the story; the engine keeps the truth.** Pure AI adventures forget
   your inventory and invent rules. Talecraft fixes this: game state lives in the engine,
   and AI agents can only change it through validated tools.
2. **Writing a scenario feels like writing notes.** Drop markdown files in a folder and
   you have a game. Scripts and assets are optional and additive.
3. **Everything is extendable, including the built-ins.** Scripts add new things;
   mixins change existing things without forking them.
4. **Type everything.** The input line is the one interface. Every action, menu
   included, is something you can type. Keys and buttons are shortcuts for typed
   commands.
5. **The player is in control of the story.** Retry, pick alternatives, edit, rewind,
   branch, and steer, as AI story games do. Undo is never far away.
6. **One game, many screens, many people.** All logic lives in the core. The TUI and
   Godot are thin renderers of the same protocol, solo or with friends.
7. **You own your setup.** Run fully offline with a local model, or use any API. Plug in
   any MCP server. No vendor lock-in, and no keys ever stored in scenarios.
8. **One agent, like Claude Code.** A single main agent runs the game with tools and
   plays every NPC. It can run sub-agents, but only the ones you specify (§10).
9. **Proven ideas over novelty.** When parser IF, AI story games, tabletop RPGs or VTTs
   have already solved a problem well, we reuse the solution (see `INSPIRATION.md`).

## 3. Core concepts

| Term | Definition |
|---|---|
| **Core** | Headless engine: state, rules, agents, tools, saves, sessions. No UI code. |
| **Frontend** | A renderer plus input source: TUI or Godot. Talks to the core over the Talecraft Protocol. |
| **Scenario** | A folder of markdown docs, scripts and assets that defines a playable world (§5). |
| **Doc** | A markdown file in a scenario: lore, map, items, characters, rules, hints, beats, handouts, or instructions for agents. |
| **Script** | A sandboxed Lua file that registers commands, tools, mechanics, minigames, hooks or mixins (§6). |
| **Mixin** | A script entry that changes something that already exists: wraps, extends or replaces it (§6.3). |
| **Asset** | Any other file in a scenario (images, audio, fonts, data), addressable by path. |
| **Mechanic** | A reusable bundle of state, rules, commands, tools, panels and a context snippet. |
| **Command** | A player input handled deterministically by the engine (`take lamp`, `/save`). |
| **Minigame** | A self-contained sub-loop with its own input and rendering. It returns a result. |
| **Tool** | A function an agent may call. Validated, permissioned and logged. |
| **Agent** | The **main agent** runs the game (and plays NPCs). **Sub-agents** are extra agents that run only when specified (§10). |
| **Context** | Everything sent to one agent on one call, built from named, editable layers (§14). |
| **Branch** | One path through the story. Retry, alternatives and rewinds create branches (§9). |
| **Mode** | A permission set that decides what players and agents may change (§17). |
| **Provider** | A backend for text or image generation (local or API). |
| **MCP server** | An external tool/resource server speaking the Model Context Protocol (§16). |
| **Session** | One running game: a scenario, its state, its players and its agents (§12). |
| **View** | What one player sees: the shared table or their own story (§12.3). |

## 4. Architecture

```
       ┌─────────────── Scenario folder ───────────────┐
       │ *.md docs · *.lua scripts · *.walk tests ·    │
       │ assets/* · (optional) scenario.toml           │
       └───────────────────────┬───────────────────────┘
                               │ load / hot-reload
┌──────────────────────────────▼──────────────────────────────────────────┐
│                             TALECRAFT CORE                              │
│  Session (players, roles, views, turns) ── State ── Event log / branches│
│  Doc index ── Script runtime (Lua) ── Mixin registry                    │
│  Mechanics ── Command parser ── Minigame runner ── Story systems        │
│  Agent orchestrator ── Context builder ── Tool registry + permissions   │
│        │                                   │                            │
│  Providers: text / image (local, API)      MCP client ──► MCP servers   │
└──────┬──────────────────────────┬──────────────────────┬────────────────┘
       │ Talecraft Protocol       │                      │ MCP (server side)
   in-process              WebSocket (remote)     talecraft mcp serve
       │                    │          │                 │
   ┌───▼───┐          ┌─────▼─┐   ┌────▼──┐     external agents
   │  TUI  │          │  TUI  │   │ Godot │     (Claude Code, etc.)
   └───────┘          └───────┘   └───────┘
```

**Decision (recorded in ADR-0001):** everything is written in **Rust**, as one Cargo
workspace:

| Crate | Role |
|---|---|
| `talecraft-core` | State, events, branches, scenario loader, doc index, mechanics, parser, modes, sessions. No model I/O, no UI. |
| `talecraft-protocol` | Serde message types plus transports: in-process channel and WebSocket. |
| `talecraft-ai` | Provider trait, providers, agent orchestrator, context builder, tool registry (tokio). |
| `talecraft-script` | Embedded **Lua** (via `mlua`, sandboxed) for scripts and mixins. |
| `talecraft-mcp` | MCP client and server (official Rust SDK `rmcp`). |
| `talecraft-tui` | **ratatui** + crossterm renderer; images through `ratatui-image`. |
| `talecraft-session` | A game as a player has it, for any frontend: the library, saves, narrator turns and `!` commands; typed lines in, what to show out. Its `worker` runs one on a thread and speaks JSON. |
| `talecraft-godot` | **godot-rust (gdext)** GDExtension `cdylib` that links the core into Godot 4. |
| `talecraft-cli` | The `talecraft` binary: `play`, `host`, `join`, `serve`, `mcp`, `new`, `check`, `test`. |

Both frontends can embed the core in-process, or connect to a remote core over
WebSocket, which is how friends join.

### 4.1 The Talecraft Protocol

The core sends **render state per view**. Frontends send **input**. Frontends hold no
game logic.

Core → frontend (notifications):
- `transcript.append` `{id, role, speaker?, text, style?, visibility, branch}` (streamed in chunks)
- `transcript.replace` `{id, text}` (retry, alternatives, edits)
- `panels.update` `[{id, title, kind: list|bars|kv|text|map, data}]`
- `canvas.update` `{layers: [...]}` (see 4.2)
- `asset.offer` `{id, path, mime, size, hash}` (fetched with `asset.get`, cached by hash)
- `input.request` `{kind: text|choice|keys, prompt, choices?, deadline?}`
- `input.completions` `{items: [{text, hint}]}` (answer to `input.complete`)
- `check.show` `{skill, difficulty, chance, roll?, modifiers?, outcome?}` (§11.5)
- `session.players`, `turn.state`, `mode.changed`, `diff.proposed`, `branch.tree`, `error`, `status`

Frontend → core (requests):
- `session.create|join|leave|load|save`, `player.set_character`, `player.ready`
- `input.submit` `{text}` (raw text, prefix included: **the core** parses prefixes, so every frontend behaves the same) · `input.complete` `{text, cursor}` · `input.choice` `{id}` · `input.key` `{key}`
- `diff.accept|reject`, `asset.get`, `context.set` (for the editor overlay)
- Everything else (story control, modes, saves, chat...) is a typed command sent with `input.submit`. Frontend shortcuts just submit the command text.

Message types are defined once in `talecraft-protocol` (serde). `protocol/schema.json` is
generated from them (`schemars`) for non-Rust clients. Both frontends are tested against
the same conformance suite.

### 4.2 Drawing: one model for both screens

| Layer kind | TUI rendering | Godot rendering |
|---|---|---|
| `text` (styled lines) | Styled text | RichTextLabel |
| `grid` (cells: char, fg, bg) | Character grid (maps, ASCII art) | TileMap / monospace grid |
| `image` (asset or generated) | Kitty/Sixel if supported, otherwise half-blocks, otherwise alt text | TextureRect |
| `sprite` (image at a grid position) | Glyph fallback | Sprite2D |

Every visual has a **text fallback** (`alt`). A scenario that draws an image still plays
fine in a plain terminal or with a screen reader.

## 5. The scenario folder

A scenario is **just a folder**, with no required file and no required layout.

```
night-heist/
  scenario.toml          optional manifest
  cover.webp             optional: shown in the scenario library
  story.md               docs: any number, any names, any subfolders
  map.md
  characters/vex.md
  hints.md
  ai/narrator-style.md   instructions for agents are docs too
  scripts/lockpick.lua   scripts: commands, tools, minigames, mixins
  tests/main.walk        walkthrough tests
  assets/vault.webp      assets: anything else
```

Discovery rules:
- `*.md` files are **docs**.
- `*.lua` files are **scripts**.
- `*.walk` files are **walkthrough tests** (§5.5).
- `scenario.toml` is the **manifest**.
- `cover.(png|webp|jpg)` at the root is the **cover image**.
- **Every other file** is an **asset**.
- Files and folders starting with `.` or `_` are ignored, as is anything matched by
  `.talecraftignore` (gitignore syntax).

### 5.0 New scenarios, made in the game

**New game** starts with **+ New scenario** (`/new scenario [what]` in the main menu, `talecraft
new [what]`). It opens the same screen a game is played in, with nothing in it but a question:
what should it be? The player says so, the narrator makes it, and it is played right there. What
is typed into the New game list and names nothing in it is taken as the idea.

- It is an **open game**: `open: true` in a scenario's data (`/world/open`). Any scenario can be
  one, also a half-finished one.
- **The player is author and player at once.** The narrator has `edit_state` and `mechanic` on
  every line, not only after `@`. Plain text can be a move or change the game itself.
- **The instructions name no kind of game**: make what the player describes, as far as it needs
  places, people, things or rules; ask at most one short question; don't steer it to rooms, items
  or quests; use whatever form fits; make what counts real with a mechanic instead of claiming it.
- No say/do reading (§8.0). The game's commands are in each turn's message, not in the
  instructions, so a new command doesn't restart a running narrator session.
- The narrator names it (`/world/title`): the header and its saves show that.
- **Saving it:** the narrator's `save_scenario` tool, or the player's `!keep`, writes it into its
  folder as it stands then: `world.md` (the state, with the player where they are and what they
  carry lying there), `about.md` (the narrator's notes for the next one), `scripts/`, and the
  title. A new game of it begins there. If the author has docs with data of their own, the world
  is left to those.
- Until it is saved it is tagged `open`, and is found under the saves instead of in the library.
- It needs a narrator: without one, the menu asks to choose one first.

### 5.0.1 With Claude Code

`!claude [what to do]` opens the game's scenario folder in Claude Code, and `talecraft claude
<scenario> [what]` does so from outside. It is told what the folder is and where the docs and
checks are, and asks for permissions as usual.

- In the terminal it takes over the screen; leaving it returns to the game and loads the changes.
- In Godot it opens in a terminal window (`$TERMINAL`, or one that is found). Each time Claude has
  finished answering and files are different, the changes are loaded without leaving it.
- **The game shows what happened:** Claude's last message, the files that changed with how many
  lines came and went, the commands and narrator tools that are new or gone, and what keeps it from
  loading, if anything. `!changes` shows it line by line. `!reload` tells the same after changes
  made any other way. None of it is part of the story or sent to the narrator.
- Claude's last message comes from a `Stop` hook that is passed with `--settings` for that run only
  and writes it into a hidden file in the data folder, removed after. Without it (hooks turned off), the rest is still shown, and
  Godot needs `!reload`.
- A scenario that was never saved is written into its folder first.

### 5.1 Docs

Docs are plain markdown. Optional YAML **frontmatter** tells the engine how to use one:

```markdown
---
kind: character          # see the table below
audience: ai             # ai | players | both     (default: ai)
load: auto               # auto | always | on_demand | keys | when
keys: [vex, smuggler]    # with load: keys; inject when these words appear in recent text
when: "flags.met_vex"    # with load: when; an expression over state
for: [narrator, vex]     # which agents receive it (default: all)
priority: 10             # ordering within a context layer
data:                    # optional structured data, merged into /world at start
  npcs:
    vex: { trust: 0, location: docks }
---
# Vex
A smuggler who owes the player a favour, and hates the guard captain...
```

| `kind` | Purpose |
|---|---|
| `lore` | World background (the default) |
| `map` | Places; its `data:` seeds the `rooms` mechanic |
| `items` | Objects; its `data:` seeds item definitions |
| `character` | People and creatures; its `data:` seeds NPCs |
| `rules` | House rules the referee and narrator follow |
| `instructions` | Style and behaviour for agents (tone, what never to reveal) |
| `agent` | Defines an agent (§10.2) |
| `beats` | Plot beats the director steers toward (§11.1) |
| `hints` | Tiered hints (§11.3) |
| `handout` | A player-facing letter or map shown in the Journal (implies `audience: players`) |
| `character_template` | Questions asked during character creation (§12.2) |
| `notes` | Author notes, never sent to any agent |

Rules:
- **No frontmatter:** `kind` is guessed from the path (`map.md` is `map`,
  `characters/*` is `character`, `hints.md` is `hints`), with `lore` as the fallback.
- **`load: auto`** puts short docs in context every turn. Long docs are indexed, and
  agents read them on demand (`doc.read` / `doc.search`).
- **`load: keys`** works like a lorebook entry in AI story games: it is injected only
  when one of its `keys` appears in the last few turns. Many small keyed docs keep
  context small and relevant.
- **`audience: players`** docs appear in the Journal. **`ai`** docs are never shown to
  players, except in `context` or `debug` mode.
- **`data:`** gives the engine structured facts. This is how a doc-only scenario still
  gets a real map and inventory. Every doc's `data:` is **deep-merged into `/world`**:
  maps from different docs combine, so `map.md` can define `rooms.hall.exits` and
  `hall.md` can add `rooms.hall.desc`. The same value twice is fine. Two different
  values for the same path are an error naming both docs. Use maps keyed by id
  (`rooms: { hall: ... }`, `npcs: { vex: ... }`), not lists, so docs can combine.
- **`keys:` alone implies `load: keys`**, and **`when:` alone implies `load: when`**.
  `load: keys` without keys, or `load: when` without a condition, is an error. Keys or a
  condition next to a different explicit `load` produce a warning.
- **Frontmatter is strict:** an unknown field is an error that names the file, line and
  column, so typos never pass silently. The agent fields (`name`, `description`, `profile`, `speaks`,
  `tools`, `sees`) are only allowed in agent docs.
- **The title** is the doc's first `# heading`, or else its file name.
- A doc with an error is reported, and the rest of the scenario still loads, so
  `talecraft check` shows every problem at once. A scenario with errors is not
  playable.

### 5.2 Scripts

Lua files that register things with the engine. See §6.

### 5.3 Assets

Any file (`png`, `webp`, `jpg`, `gif`, `svg`, `ogg`, `wav`, `mp3`, `ttf`, `json`,
`csv`...). Referenced by relative path. Sent to frontends on demand, cached by hash.
Agents see the list of images with their alt text, so they can `scene.show_asset` them
instead of generating new ones.

### 5.4 Manifest (optional)

```toml
[scenario]
title = "Night Heist"          # default: folder name
summary = "Rob the Duke's vault before dawn."
tags = ["heist", "fantasy", "stealth"]
length = "1-2h"
rating = "teen"                # everyone | teen | mature   (§11.4)
extends = ["../base-fantasy"]  # inherit docs/scripts/assets (later wins)

[style]
person = "second"              # first | second | third
tense = "present"
brevity = "short"              # short | medium | long narration

[play]
players = { min = 1, max = 4 }
view = "shared"                # shared | private   (§12.3)
turns = "round"                # free | round | gm  (§12.4)
checks = "visible"             # visible | hidden   (§11.5)
allow_improvise = true         # may agents create items/rooms in play mode?

[modes]
allowed = ["play", "context", "debug"]

[context]
always_load_tokens = 1500

[agents.vex]
profile = "local-small"

[mcp]
wants = ["dice", "wiki"]
```

### 5.5 Walkthrough tests

Like Inform's `test me`, a `.walk` file replays typed lines and checks the state, so a
scenario's puzzles stay solvable as it changes:

```text
# tests/solution.walk
> /take lamp
expect inventory has lamp
> /n
expect room is hall
expect output contains "pitch black"
> /light lamp
> /e
> /take key
expect inventory has iron_key
expect flag escaped is false
```

- `> ` starts a line typed exactly as a player would, prefix included.
- Checks: `inventory has <item>`, `inventory lacks <item>`, `room is <room>`,
  `flag <name> is <JSON value>`, `state <JSON Pointer> is <JSON value>`, and
  `output contains "<text>"` (about the last line's reply).
- `> !raise_alarm smoke` runs one of the scenario's narrator tools, so what words should
  solve (a guard, a bribe) can be played too.
- Lines meant for the AI go to a mock narrator that changes nothing, so walkthroughs are
  deterministic.
- `talecraft test <scenario>`, or `talecraft test <folder of scenarios>`, runs them and
  reports `file:line` for each failed check. The gauntlet runs the examples in
  `scenarios/`.

## 6. Scripts, mechanics and mixins

### 6.1 What a script can register

```lua
-- scripts/lockpick.lua
local tc = require("talecraft")

tc.command {
  name = "pick", syntax = "pick <target>", aliases = { "lockpick" },
  run = function(ctx, args)
    if not ctx.player:has("lockpick") then return ctx.fail("You have nothing to pick it with.") end
    return ctx.minigame("lockpick", { target = args.target, pins = 4 })
  end,
}

tc.tool {
  name = "alarm.raise", description = "Raise the vault alarm.",
  params = { reason = "string" }, modes = { "play" },
  run = function(ctx, p) ctx.state.flags.alarm = true; ctx.emit("sound", "assets/alarm.ogg") end,
}

tc.mechanic { name = "stealth", state = { noise = 0 }, panel = "bars", ... }
tc.minigame { name = "lockpick", input = "keys", ... }
tc.alias { "steal", "take" }                -- extra parser synonyms
tc.on("turn_end", function(ctx) ... end)    -- hooks: turn_start, turn_end, command, tool, enter_room, check...
```

### 6.2 Standard mechanics

`rooms` (with an automap panel), `inventory`, `stats`, `flags`, `clock`, `dice` (with
checks, §11.5), `journal`, `relationships`, `party`, `score`, `achievements`, `canon`
(§11.2). Each has a **scope**: `player` (one per character), `shared` (the party's) or
`world`.

**Built so far:** `rooms`, `inventory`, `light` and `time`, as Lua scripts that a scenario has
a copy of (§8.1). The engine itself only keeps the facts and helps scripts read them: what a
room looks like, which exit or item someone means, the way to a known place.

The world's facts are at these paths, so a scenario's `data:` sets them up:

| Path | Shape |
|---|---|
| `/world/start` | The room players start in (optional when there is only one room) |
| `/world/rooms/<id>` | `{ name?, desc?, exits?: { <direction>: <room id> }, ways?: { <direction>: <text> }, items?: [<item id>], dark? }` |
| `/world/items/<id>` | `{ name?, aliases?: [...], desc?, portable? (default true), light?, lit? }` |
| `/players/<id>` | `{ location: <room id>, inventory: [<item id>] }` |
| `/world/flags/<name>` | Any value |

- An exit's name is a direction (`north` or `n`) or any other word, best the place it
  leads to: `exits: { field: cairn_field, bridge: far_side }`. Compass directions suit
  places to find your way in; elsewhere, named exits tell the player where they are going.
- `/go` (in `rooms.lua`) takes a direction, an exit's name, or words from its `ways` text or from the name of
  the room it leads to: `/go to the field`, `/go harrowmere`. What isn't there is answered
  with what is.
- `/travel` walks its route one `/go` at a time, so a mixin that guards a way on `go` guards
  it there too. It stops where a step is refused.
- A room ends with its ways out as a sentence, not a bare list: "You can go north, into
  the dark hall; or east (Ledge)." Compass order comes first. Each exit's `ways` text (a
  short phrase, e.g. `over the rope bridge to Harrowmere`) describes it; a direction
  without one shows the name of the room it leads to. For an exit named after a place,
  the text stands alone: "You can go to the field of stones; or towards the bridge." `/exits` (`/ways`) says the same sentence again. The side panel keeps a
  compact list.
- `talecraft check` fails a scenario nobody can start (no start room, or one that doesn't
  exist). It warns about exits to missing rooms, items nobody described, fields one typo
  away from a known one (`drak`; other extra fields are the scenario's own), things no script
  has commands for, and, when there are no scripts but the standard ones, rooms no way leads to and items that are in no room.
- `talecraft check` warns when a room's `desc` names a compass direction the room has
  no exit for (whole words only: "eastward" doesn't count), and when `ways` describes a
  direction that isn't an exit.
- A `dark` room hides its items until a lit light (`light: true, lit: true`) is carried
  or lying there.
- Nouns match when every word typed is in the item's name, aliases or id. Articles are
  ignored. Two matches ask "Which do you mean, the brass key or the iron key?".

### 6.3 Mixins: changing what already exists

```lua
tc.mixin("tool:inventory.add", {
  before = function(ctx, p)
    if ctx.player.stats.carry + p.item.weight > 20 then return false, "Too heavy." end
  end,
  after = function(ctx, p, result) ctx.player.stats.carry = ctx.player.stats.carry + p.item.weight end,
})
tc.mixin("command:look", { replace = function(ctx, args) ... end })
tc.mixin("context:instructions", { append = "Never let NPCs reveal the vault code." })
tc.mixin("panel:inventory", { columns = { "item", "weight" } })
tc.mixin("agent:narrator", { tools_add = { "alarm.raise" } })
```

- **Targets:** `command:*`, `tool:*`, `mechanic:*`, `minigame:*`, `context:<layer>`,
  `panel:*`, `agent:*`.
- **Operations:** `before`, `after`, `replace`, `append`/`prepend`, and field overrides.
- **Order:** load order (`extends` first, then files alphabetically). `priority = n`
  overrides it. `/debug mixins <target>` shows the effective chain.
- A scenario made only of mixins is a **mod**, added to others via `extends`.

### 6.3.1 As built

- **Built so far:** `tc.command{ name, aliases, syntax, help, run = function(ctx, args) }`,
  `tc.tool{ name, description, params = { reason = "string" }, run = function(ctx, p) }`
  (a tool the narrator can call; `params` becomes its JSON Schema; the narrator's own
  tool names are reserved), and `tc.mixin("command:<name>", { before, replace, after })`. Aliases reach a mixin
  through their command.
- **Return values:**
  - `run` returns the reply text, or `ctx.fail(message)` to refuse. A refusal rolls
    back the changes the script made.
  - `before` returns nothing to continue, `false, message` to block the command, or a
    string to replace its reply. `replace` is the same, as its own field.
  - `after(ctx, args, text)` returns new reply text, or nothing to keep it.
- **`ctx`:** `ctx.player`, `ctx.get(path)` / `ctx.set(path, value)` (JSON Pointer paths;
  Lua tables convert to and from JSON; every write is undoable), `ctx.location()`,
  `ctx.has(item_id)`, `ctx.fail(message)`.
  `ctx.set(path, nil)` removes a value, and `{}` stays a list where a list was.
  `ctx.move_item(item, where)` moves an item from wherever it is to `"player"`, to a room
  id, or out of the world (no `where`).
- **Beyond commands**, so a script can be a whole mechanic (hunger, poison, a clock):
  - `tc.on("turn", function(ctx) ... end)` runs when a turn ends. Text it returns is
    shown to the player, and its changes undo with the turn. A turn is a story line
    (plain text or `~`), a command that changed something, or `/wait` (`/z`). Looking
    around, `@` and `?` take no time, and the narrator's commands inside a story turn
    count as that one turn.
  - `tc.panel{ title, order, lines = function(ctx) return { "Health 7/10" } end }` adds a side
    panel. No lines, no panel.
  - `tc.context(function(ctx) return "The player is poisoned." end)` adds to what the
    narrator is told about the situation.
  - Panels and context work on a copy of the game: they can't change it.
- **Any command name is yours**, except the game's own (`/undo`, `/save`, `/help`, `/actions`...):
  the game defines no world command itself (§8.1). Two scripts can't define the same one.
- **What a command takes:** `takes` is `"exit"`, `"place"`, `"here"`, `"carried"`, `"item"`, or a
  function returning a list of names; completion and `/actions` use it. With `"exit"`, mixins
  and the command see the exit's full name. `shortcuts = { n = "north" }` makes `/n` run it with
  that argument, and `takes_time = true` lets a turn pass even if nothing changed.
- **Helpers on `ctx`** for commands on places and things: `items`, `find_item`, `find_items`
  (`all except ...`), `exits`, `find_exit`, `find_route`, `ways`, `describe`, `name`, `can_see`,
  `move_player`, and `run` (another command, with its mixins; at most 8 deep). The standard
  rules are written with them. [SCRIPTING.md](SCRIPTING.md) describes each.
- **Not yet:** `tc.mechanic`, `tc.minigame`, `tc.alias`, other `tc.on` events, and
  mixins on `tool:`, `context:`, `panel:` and `agent:` targets.
- Scripts load in path order. A load problem is reported by `talecraft check` (and
  `talecraft test`), naming the file; the other scripts still load.

### 6.4 Sandbox

Lua 5.4 runs with only the `table`, `string`, `math` and `utf8` libraries: no `io`,
`os`, `debug` or `package`, and no `load`, `loadfile`, `dofile` or `string.dump`.
`require` only returns `"talecraft"`. Scripts get 32 MiB of memory, and each call about a
million instructions. Scripts cannot read API keys or files outside
their scenario. A script that errors is disabled with a clear message, and the game
keeps running.

### 6.5 Mechanics written while playing

The game can gain any mechanic without leaving it: `@ add hunger`, `@ the guard wants a
bribe`, `@ I want to cast spells`.

- The narrator has a director-only tool, `mechanic` (`list`, `read`, `write`, `standard`, `remove`).
  It writes a whole Lua script (§6.3.1); the tool's description holds the reference.
- **Checked before it counts:** it must load without errors or name clashes, and its turn
  hooks, panels and context must run on a copy of the game as it is now. If not, nothing
  changes, and the model gets the reason and tries again.
- **Part of the state:** the source is kept at `/world/scripts/<name>`, and the game
  rebuilds its mechanics whenever that changes. So `/undo`, branches and saves carry live
  mechanics too.
- A live mechanic named like a scenario script (`guard` for `scripts/guard.lua`) replaces
  it in this game, and `remove` turns it off. The files stay as they are.
- `!mechanics` lists them, with what broke. `!keep` writes this game's mechanics into the
  scenario's `scripts/`, so that new games have them.
- Mixins on `go` get the exit's name in full (`east`, `bridge`), however it was typed.
- Live mechanics run in the same sandbox as scenario scripts (§6.4).

### 6.6 Screens

`tc.screen{ draw, keys, key, every, tick }` gives a script a screen: text in a fixed-width font with
eight named colours, the keys it takes, and a clock if it wants one. With it a game can be
played and not only told: a board, a fight, an arcade game.

- The first script (in load order) whose `draw` returns something is shown, above the transcript,
  in the place of the scene picture. `draw` works on a copy of the game.
- **Keys:** in the terminal they go to the screen while nothing is typed; `Esc` switches between
  the keys and typing. Any other key starts typing. In Godot they are buttons too.
- **Time** stands still while the player types or the narrator writes. No faster than 20 ticks a
  second.
- **The log:** keys and ticks in a row are one turn (`!keys`), until the screen says something or
  anything else happens. Writes to the same place are joined, so it stays small. It is saved every
  few seconds and when the game is left.
- `!keys <key...>` and `!tick [n]` play it in line mode and in walkthroughs.
- Not yet: pictures or sound on it, the mouse, and several players.

## 7. The simple-to-complex ladder

| Level | What the author writes | What you get |
|---|---|---|
| 0 | One `story.md` | A free-form AI story |
| 1 | Several docs + `data:` frontmatter | A Zork-like game with a real map and inventory |
| 2 | + small scripts, keyed lore, hints, walkthrough tests | Puzzles with guaranteed solutions |
| 3 | + mechanics, minigames, mixins, assets, agents, beats | Full games with systems |
| 4 | + `extends`, MCP servers, multiplayer settings | Shared worlds, mods, campaigns with friends |
| ∞ | Author mode | Agents extend the scenario with you, every change reviewed |

## 8. Input: everything goes through the terminal

There is **one input line**, in the TUI and in Godot, on every screen. What you type is
decided by its **first character**:

| Prefix | Meaning | Examples |
|---|---|---|
| *(none)* | **Say or do**, in the story, as your character. Context decides which (§8.0). | `We're not here to fight.` · `I cower.` · `"Run!" I grab the lamp.` |
| `/` | **Command**: deterministic game and system commands | `/inventory` · `/map` · `/travel docks` · `/take lamp` · `/save` |
| `@` | **Direct an agent**, outside the story: change, steer or fix the story | `@ make it start raining` · `@ change the story so Vex is the traitor` · `@author add a sewer under the docks` |
| `?` | **Ask**: an out-of-story question; changes nothing | `? what exits are there` · `? who is Marla again` |
| `~` | **Narrate**: write a narration line yourself; agents continue from it | `~ Thunder rolls over the docks.` |
| `#` | **Table chat**: out-of-character chat with other players, never sent to agents | `# brb, pizza` |
| `!` | **Developer commands**, never part of the story or sent to agents: `!usage` (tokens per model this session), `!logs [n]` (the narrator's last turns: time, tokens, tools, errors), `!state [pointer]`, `!history` (event log), `!mechanics`, `!keep` (§6.5), `!tool [name] [args]` (runs one of the narrator's tools yourself, or lists them; `!raise_alarm smoke` is short for `!tool raise_alarm smoke`; arguments are `name=value` pairs, a JSON object, or just the value when the tool needs one; works without a model, undoes like a turn, and the narrator is told), `!paths`, `!open [scenario\|saves\|config\|data]` (`TALECRAFT_OPEN` overrides the opener), `!help` | `!usage` · `!state /players/ana` |
| `\` | **Escape**: send the rest literally as speech | `\/shrug, whatever you say` |

### 8.0 Say or do: decided by context

You never mark whether you are speaking or acting. The core classifies each plain input
as **say**, **do**, or **both**, using the scene:

| Situation | You type | Read as |
|---|---|---|
| *The troll swings its club at you.* | `I cower` | do |
| *The troll swings its club at you.* | `duck!` | do (an action in reply to an attack) |
| *Vex: "Are you in or not?"* | `I'm in.` | say (an answer to a question) |
| *Vex: "Are you in or not?"* | `I nod and pocket the map` | do |
| anywhere | `"Get down!" I pull Ana behind the crates` | both: the quoted part is said, the rest is done |

How it works:
1. **Cheap rules first:** quoted text is speech. A first-person verb ("I ...", "we ...")
   is an action. A reply to a question an NPC just asked leans toward speech.
2. **The narrator decides the rest** in the same call that handles the turn (no extra
   model call). It returns the classification along with its reply.
3. **The transcript shows the result:** speech appears as dialogue (`Ana: "I'm in."`),
   actions as an action line (`Ana cowers.` style, or your words in italics). If it read
   you wrong, `/retry` or `/edit` fixes it, like any other line.

Rules:
- **No prefix is never a command.** `take lamp` is your character *saying or doing*
  "take lamp", and the narrator handles it (and may call `inventory.add`, validated as
  usual). `/take lamp` is the deterministic command. Ambiguity is impossible.
- **Tab completes**: command names, arguments (`/travel <Tab>` lists places you know,
  `/take <Tab>` lists items here), agent names after `@`, and player names in
  multiplayer. `↑`/`↓` walk the input history.
- **Prefix hints:** the input line shows the meaning of the current prefix as you type
  (`/ command`, `@ direct the narrator`...), so new players learn by typing.

### 8.1 Commands (`/`)

**World commands belong to the scenario.** The game has none: every one is defined by a
script in the scenario's folder. A scenario without scripts is a pure story, where you say
what you do. The game never adds a command because of what the world contains.

Talecraft ships **standard rules**, Lua scripts to copy into a scenario, where they are the
author's to change or delete (`crates/talecraft-script/rules/`):

| Script | Commands |
|---|---|
| `rooms.lua` | `/look` `/exits` `/go` `/travel` (and `/n`, `/s`...), and the Location panel |
| `inventory.lua` | `/inventory` `/take` `/drop` `/examine`, and the Inventory panel |
| `light.lua` | `/light` `/extinguish` |
| `time.lua` | `/wait` |

- `talecraft rules` lists them, and `talecraft rules add <scenario> [names]` copies them
  (without names: those its world has a use for and no script covers). It never overwrites.
- `talecraft check`, and a new game, point out when a world has rooms, items, lights or
  clocks but no script with commands for them. Nothing is added.
- The narrator's `mechanic` tool can
  add one while playing (`standard`).
- Scenarios in the player's folder from before this existed got the rules they were played
  with, once (`.rules-are-scripts` in the data folder marks it as done).

`/help`, `/actions`, completion and the narrator's instructions are made from the scripts.

Commands share one namespace. Scenario scripts and mechanics add their own. `/help`
lists everything available right now, grouped like this:

| Group | Commands |
|---|---|
| **World** (from scripts) | `/look` (`/l`), `/examine <thing>` (`/x`), `/take <item>`, `/drop <item>`, `/use <item> [on <thing>]`, `/go <dir>` (`/n`, `/s`, `/e`, `/w`, `/u`, `/d`), `/travel <place>` |
| **You** | `/inventory` (`/i`), `/stats`, `/map`, `/journal`, `/party`, `/hint` |
| **Story** | `/retry`, `/alt [n]`, `/continue`, `/edit [line]`, `/undo`, `/rewind <n>`, `/branches`, `/recap`, `/steer <text>`, `/x` (X-card) |
| **Game** | `/save [name]`, `/load [name]`, `/transcript [md\|html]`, `/settings`, `/menu`, `/quit` |
| **Table** | `/who`, `/w <player> <text>` (whisper), `/ready`, `/kick <player>` (host) |
| **Modes** | `/mode play\|context\|author\|debug`, `/context [agent]`, `/debug <what>` |
| **Directed story** | `/choices on\|off`: the narrator ends every turn with 2–4 numbered choices (its `offer_choices` tool, which it may also use in free play); type a number to pick one, or anything else. Stored at `/world/settings/choices`, so it's saved and undoable, and a scenario starts directed by setting it in its data |
| **Actions** | `/actions`: the scenario's commands with their help, then what can be done here and now, ready to type (from what each command `takes`). A new game names the commands beyond the standard rules, and `/help` lists them all first. Takes no time |
| **Narrator** | `/model` lists the narrator profiles (`*` marks the one in use); `/model <profile>` or `/model <provider> <model>` (e.g. `/model claude_code sonnet`) switches mid-game, keeping the story; the footer shows the new model |

IF conveniences apply to world commands: `all` and `except` (`/take all except sword`),
pronouns (`/x it`), `/g` repeats the last command, `/oops <word>` fixes a typo, and
**disambiguation** ("Which key, the brass key or the iron key?") is answered by typing
just `brass`.

`/travel <place>` moves you along known paths to a place you have already visited. Each step still happens in the story, and travel stops
if something interrupts.

### 8.2 Directing agents (`@`)

`@` talks *to* the AI, not *in* the story:
- `@ <text>` goes to the **narrator** (or to the **author** agent in author mode).
- `@<agent> <text>` goes to a named agent, for example `@director slow the pacing down`.
  Talking out of character to an NPC agent (`@vex ...`) is allowed only in debug mode,
  so NPC secrets stay secret in play.
- What `@` can change depends on the **mode** (§17):
  - **play:** **you are the director, and your word is final.** `@` can change anything,
    rules included: "give me a gun" gives you a gun. The narrator may warn in one short
    sentence when a change spoils the scenario (its tone, a puzzle), then does it
    anyway. The narrator's director-only `edit_state` tool makes changes real in the game:
    set, append or remove on JSON Pointers under `/world/` or `/players/`, all or nothing
    per call, shown as a ✎ line with `--show-tools`, and undone with the turn.
  - **context:** also edits context layers (memory, summary, steer).
  - **author:** also edits docs and scripts, as diffs you approve.
- In multiplayer, `@` is limited to the host (or GM) by default. The host can allow it
  for everyone, in which case each `@` request is shown to the table.

### 8.3 Routing

1. A prefixed input goes to its handler (table above).
2. **Say** and **Do** go to the agents, through the narrator, who may run the matching
   command internally (`I take the lamp` leads to `inventory.add`, validated like
   `/take lamp`).
3. A command result can be narrated (optional per command): `/take lamp` gives
   "Taken." plus, if the scenario wants, a line of narration.
4. `choice.offer` shows numbered choices. Typing the number picks one; free input is
   always still allowed.

### 8.4 While the narrator writes

- **Streaming:** the narration is shown as it is written, with all providers (server-sent events;
  Claude Code's partial messages). A server that can't stream is asked for the whole reply.
  Say/do tags and tool calls are never shown. Text the model writes before a tool call
  stays, above what follows.
- **Stopping:** `Esc` stops the turn. What it had changed is taken back and nothing is logged. A
  stopped `/retry` leaves the turn as it was.
- A reply that breaks off halfway is an error, never half a turn.
- Not yet: line mode (`--plain`) shows each reply when it's complete.

## 9. Story control

**Built so far:** `/retry` and `/alt` (without its shortcuts), `/undo`, `/rewind`. `/retry` sends the
model the earlier version and the player's wish. Dice come out as they did: telling it again
isn't a second roll. If the model fails, the old version is back. `/alt` without a number goes
to the next version; the world and the narrator's memory follow. A command's turn can't be
retried: it would come out the same.

The player is always in control of the AI's output:

| Command | Shortcut | What it does |
|---|---|---|
| `/retry [how]` | `Ctrl+R` | Tell the last turn again (state changes from it are undone first), e.g. `/retry shorter` |
| `/alt [n]` | `Alt+←` / `Alt+→` | Browse the generated versions of the last narration, keep one |
| `/continue [how]` | `Ctrl+Enter` on an empty line | The story goes on without the player doing anything, e.g. `/continue until morning`. Time passes; `/retry` and `/undo` work |
| `/edit [line]` | — | Rewrite a narration line by hand; the canon follows |
| `/undo`, `/rewind <n>` | `Ctrl+Z` | Go back one or n turns |
| `/branches` | `F4` | Every retry, rewind or edit fork is kept as a branch you can switch to |
| `/steer <text>` | — | A short note (like an *author's note*) placed near the end of the narrator's prompt, e.g. "build tension, the guards are close". It persists until changed. `@` is the one-off version. |
| `/recap` | — | What happened so far, in short |
| `/transcript [md\|html]` | — | Write the current branch to a new file in `<data>/transcripts/`: Markdown, or one web page. Without `!` lines and settings like `/steer` |

In multiplayer, only the host (or GM) can retry, edit or rewind in a shared view. In a
private view, each player can retry their own last narration if the host allows it.

## 10. Agents: one main agent, like Claude Code

### 10.1 The model

Talecraft works like Claude Code: **one main agent** runs the game. It reads your
input, looks at the scenario and the state, uses tools, and writes the narration. It
plays **every NPC itself** by default, the way a human game master voices all the
characters. Like a GM, it knows everything, and it keeps secrets because its
instructions say so.

**Other agents (sub-agents) run only when you specify them.** Nothing is spawned on its
own.

In this spec, "the narrator" means the main agent.

### 10.2 The turn loop, step by step

When an input arrives, the core does exactly this, in this order:

- **A. Parse the prefix** (§8). `#` is table chat: deliver it, and the turn ends. `/` goes
  to B. Everything else goes to C.
- **B. Run the command** deterministically, and record its state changes in the event
  log. If the command doesn't ask for narration, the turn ends here. Otherwise the
  command result becomes part of the input, and the turn continues at C.
- **C. Build the main agent's context** from its layers (§14).
- **D. Call the model** with that context and the tools allowed in the current mode
  (§13).
- **E. If the model calls tools,** handle each call in order:
  1. check permission (mode, scenario locks, allowlist);
  2. validate the arguments against the tool's schema;
  3. run `before` mixins (they may block the call, with a reason);
  4. run the tool, recording every state `Change` in the event log;
  5. run `after` mixins;
  6. give the result, or the error and its reason, back to the model.

  Then go back to D, with the results added to the conversation.
- **F. Stop** when the model replies with narration and no tool calls. If the turn
  reaches its budget (by default 8 model calls, or the token limit), the core makes one
  last call with no tools, asking for narration only.
- **G. Finish:** store the say/do classification (§8.0), stream the narration to each
  view (filtered by visibility), append the turn to the event log, and autosave.

Variants of the same loop:
- `?` questions use read-only tools and change nothing.
- `@` directions in play mode use story tools only: steer, retcon narration, pacing.
- `~` narration is stored as written, then the loop runs from C to continue it.

Every step is visible in debug mode. Tool calls can also be shown in the transcript as
compact lines (`⚙ inventory.add lamp`), the way Claude Code shows its tool use
(`/tools on|off`; off by default in play).

### 10.3 NPCs

By default, every NPC is played by the main agent. Character docs (§5.1) go into its
context like any other doc. Keyed docs (`load: keys`) come in when the NPC comes up.
This is the cheapest and most coherent option, and it's how most scenes should work.

### 10.4 Sub-agents: only when specified

A sub-agent is a separate run with its own instructions, context, tools and,
optionally, its own model. It does one task and returns the result to the main agent,
which decides what to do with it, like Claude Code's subagents.

Sub-agents exist only when one of these specifies them:

| Who | How | Example |
|---|---|---|
| The scenario | A `kind: agent` doc (§10.5), or `[agents] enable = [...]` for a built-in one | Vex runs as her own agent, so she truly doesn't know the vault code |
| The host or player | Settings → Agents, or `/agents enable <name>` | Try a different model for one character |
| The mode | Author mode adds the built-in `author` sub-agent | Scenario edits with diffs |

The main agent uses a sub-agent with the tool `agent.run(name, task)`. It cannot create
new sub-agents itself, unless the scenario sets `[agents] allow_create = true`.

Each sub-agent:
- sees only its own agent doc (as instructions), the docs listed in its `sees`, its own
  memory, and the task text the main agent sends;
- can use only the tools in its `tools` list, and never more than the main agent may
  use in the current mode;
- returns its result to the main agent. It never writes to the transcript itself,
  unless its doc says `speaks: direct`, in which case its line appears under its name;
- counts against the turn budget.

Specify a sub-agent when:
- a character must not know what the GM knows (secrets, bluffing, deception games);
- a character should use another model or a very different voice;
- a side task is large (image prompts, writing a handout, reviewing a scenario edit).

### 10.5 Defining a sub-agent

An agent doc has the same shape as a Claude Code subagent file: markdown with
frontmatter.

```markdown
---
kind: agent
name: vex
description: Plays Vex whenever she speaks or acts. Use it for every Vex line.
profile: local-small       # optional provider profile (default: the main agent's)
speaks: via_main           # via_main (default) | direct
tools: [memory.add, relationships.adjust]
sees: [characters/vex.md, story.md]
---
You are Vex. Speak in short, clipped sentences. You don't know the vault code...
```

`description` tells the main agent **when** to use it, exactly as in Claude Code.

**Built-in sub-agents** are available but off until specified:

| Name | Job | Enabled by |
|---|---|---|
| `author` | Edits docs and scripts as diffs | Author mode |
| `referee` | Checks flagged state changes against `rules` docs | `[agents] enable = ["referee"]` |
| `director` | Watches pacing and `beats`; sends private notes to the main agent | `[agents] enable = ["director"]` |
| `artist` | Turns scenes into image prompts; picks existing assets first | `[agents] enable = ["artist"]` (otherwise the main agent calls `image.generate` itself) |

### 10.5.1 As built

- A sub-agent's name is its `name`, or else its file name.
- It gets, in order:
  - its doc body as instructions;
  - the bodies of the docs in `sees`;
  - its own memory (the last 3 tasks and answers);
  - the task.
- It may use only the read-only tools listed in `tools` (`get_state`, `doc_search`,
  `doc_read`), and its doc tools only see its `sees` docs.
- Only the main agent changes the world.
- `speaks: direct` lines are shown under the agent's name; `via_main` results only go
  back to the main agent.
- Not yet: `profile` (a separate model per sub-agent) and the built-in
  `referee`/`director`/`artist`.

### 10.6 Budgets and logs

- A per-turn budget covers model calls (default 8), sub-agent runs (default 3) and
  tokens. The host can change it.
- Every main and sub-agent call is logged with its context and result. `/debug agents`
  shows them.

## 11. Story systems

### 11.1 Beats

`kind: beats` docs list plot points the story *can* hit, with optional conditions. The
the main agent (or the `director` sub-agent, if specified) nudges toward the next open beat
without forcing it:

```markdown
---
kind: beats
---
- **The fence** — the player learns the vault has a second lock. *(after: met_vex)*
- **The double-cross** — Vex sells them out unless trust ≥ 3. *(after: vault_open)*
- **Dawn** — the guards change shift; time is up. *(at: clock ≥ 06:00)*
```

### 11.2 Canon

When an agent improvises a fact ("the innkeeper's name is Marla"), the `canon`
mechanic records it with `canon.add`. Canon facts go into the narrator's context
(keyed by name), so improvisation stays consistent. Players can view canon in the
Journal, and edit it in context mode.

### 11.3 Hints

In the style of Invisiclues: `kind: hints` docs hold tiered hints per puzzle. `/hint`
gives the next tier for the puzzle you're stuck on (the narrator picks the puzzle from
state). With no hint docs, `/hint` asks the narrator for a gentle nudge that is
grounded in state.

### 11.4 Content and safety

- **Rating** per scenario (`everyone`, `teen`, `mature`) is shown in the library and
  sent to agents as an instruction.
- **Content preferences** per player (Lines & Veils, from tabletop RPGs): *lines* are
  never included; *veils* happen off-screen. They are set in Settings, and merged in the
  lobby for multiplayer (anonymously).
- **`/x`** (the X-card): rewinds the last narration and steers away from it, with no
  explanation needed. In multiplayer, any player can use it, anonymously.

### 11.5 Checks

The `dice` mechanic provides skill checks in the style of Disco Elysium and Baldur's
Gate 3:
- With `checks = "visible"`, a choice shows its odds before you commit (`[Sneak 65%]`).
  Then the roll, modifiers and outcome appear (`check.show`).
- Checks can be **retryable** or **one-shot** (`retry = false`).
- Rolls use the seeded RNG, so walkthrough tests are deterministic.
- As built: `/roll [dice]` (`2d6+1`, default `1d20`) and `ctx.roll("1d20")` in scripts. The
  RNG is `/world/seed` (fresh for each new game unless the scenario sets one) plus
  `/world/rng` (numbers drawn), so every roll is a state change: saved, and rewound by
  `/undo`.
- Checks as built: the narrator's `skill_check(skill, chance)` tool and `ctx.check(skill,
  chance)` in scripts roll d100 against 1–99 %. The result is always shown
  (`🎲 Sneak 65%: rolled 41 → success`) and is part of the turn's undo. Odds shown on
  choices before rolling come with `choice.offer`.

## 12. Playing with friends

### 12.1 Sessions and roles

- **The host** runs the core (`talecraft host <scenario>`, or **Host** in the menu). The
  host's machine holds the scenario, state, agents and **API keys**. Friends never see
  the keys or `ai` docs.
- **Friends join** with `talecraft join <address> --code <code>`, or **Join** in the
  menu, from the TUI or Godot.
- **Roles:**
  - `host`: everything, including mode changes and kicking players.
  - `player`: plays a character.
  - `spectator`: watches. In a private view, a spectator follows one player at a time.
  - `gm`: optional. A human game master with author and context powers.
- Players can reconnect into the same seat. Saves live on the host.

### 12.2 Character creation

If the scenario has `kind: character_template` docs, each player answers their questions
in the lobby (name, background, a stat spread...), as AI story games prompt for a
character name. Answers are seeded into `player`-scope mechanics. Without templates,
players just pick a name.

### 12.3 Views: shared table or separate stories

The host picks the **view** for the session (the scenario sets the default with
`[play] view`):

| | **Shared** (one table) | **Private** (separate stories) |
|---|---|---|
| Actions | Everyone sees everyone's actions as they're submitted | You see only your own actions |
| Narration | One story feed, the same for everyone | Each player gets their own feed, told from their character's point of view |
| Chat | One table; everyone sees all `#` table chat and in-character speech | Your own conversation with the narrator; party chat is optional (host setting), and characters in the same place hear each other's in-character speech |
| Checks & rolls | Shared dice log | Only the roller (and whoever their character is with) sees them |
| Secrets | Possible only with whispers (`/w`, `player.whisper`) | Built in: a player sees only what their character perceives |
| Same world? | Yes | Yes. One world state; if your actions affect someone else's character, they find out the way their character would |
| Feels like | A tabletop group around one GM | A shared world where everyone lives their own story, then compares notes |
| Good for | Co-op puzzles, small groups, streaming | Intrigue, betrayal, larger groups |

Implementation: every transcript line carries a `visibility` (`all`, `player:<id>`,
`players:[...]`, `gm`). In a shared view, almost everything is `all`. In a private view,
the narrator writes per-player narration (one call per affected player per turn, within
the budget), and the engine filters lines per connection. The same engine and the same
leak tests cover both.

### 12.4 Turn styles

| Style | How it works | Good for |
|---|---|---|
| `free` | Anyone acts any time. Inputs arriving within a short window (default 3 s) are resolved together. | Casual play, private view |
| `round` | Each player submits an action (with an optional timer); then the round resolves. Variant `resolve = "vote"`: players propose, the party votes, the winning action happens. | Fair, tactical play |
| `gm` | A human GM approves, edits or writes each narration before players see it. Agents assist. | Tabletop-style campaigns |

### 12.5 Networking and safety

- WebSocket with TLS (self-signed by default, with the fingerprint shown). Join codes are
  short (`K7-QX`) and short-lived.
- LAN works out of the box. Over the internet, use port forwarding or a tunnel
  (Tailscale, etc.).
- Rate limits per player. The host sets a token and cost budget for the session.

## 13. AI tools

Each mode and agent allows a subset. Every call is validated, logged and can be undone.

| Group | Tools | Notes |
|---|---|---|
| state | `state.get`, `state.patch`, plus mechanic tools (`inventory.add`...) | `state.patch` is author-mode only |
| docs | `doc.list`, `doc.read`, `doc.search` | Agents only see docs addressed to them |
| world | `room.create`, `npc.create`, `item.create` | Author mode, or play if `allow_improvise = true` |
| canon | `canon.add`, `canon.get` | Allowed in play |
| scenario | `scenario.edit_doc`, `scenario.edit_script`, `scenario.add_asset` | Author mode; every change is a diff |
| context | `context.read`, `context.edit_layer`, `memory.add` | Layer edits need author mode |
| display | `scene.draw`, `scene.show_asset`, `panel.show`, `transcript.style` | Always allowed |
| media | `image.generate`, `sound.play` | Only if a capable provider exists |
| flow | `minigame.start`, `choice.offer`, `check.roll`, `game.end` | Allowed in play |
| agents | `agent.run(name, task)` | Run a specified sub-agent (§10.4) |
| players | `player.whisper`, `player.list`, `narrate.to(player, text)` | Multiplayer and private views |
| mcp | `mcp.<server>.<tool>` | Approved servers only (§16) |
| script | anything from `tc.tool` | Same rules |

Text a model writes beside its tool calls is part of the turn's narration: a reply that
narrates and then calls a tool (e.g. `offer_choices`) keeps its narration, joined in order
with the final reply.

Models without native tool calling get a JSON-in-text fallback with strict parsing and a
retry.

As built (OpenAI-compatible providers; profile `tools = "auto" | "native" | "text"`):
- In text mode, the tools and their schemas are described in the system prompt. The
  model writes `<tool_call>{"name": ..., "arguments": {...}}</tool_call>`, and code
  fences inside are tolerated. Results come back as `<tool_result name="...">` user
  messages, and earlier calls are replayed in the same form.
- New lines and tabs inside JSON strings, one bracket too many at the end and a missing
  `</tool_call>` are understood.
- A `<tool_result>` or `<tool_error>` the model writes itself is made up: it is never shown (also
  not while the reply streams), and one without its end is cut to the end.
- A block that still can't be read is not run and never shown. The model gets it back with what
  is wrong, and can write it again (a call like any other in the turn's budget). The same goes
  for native calls whose arguments aren't valid JSON.
- `auto` (the default) tries native calls first. When the server answers that the model
  doesn't support tools (e.g. OpenRouter's "No endpoints found that support tool use"),
  it switches to text mode for the rest of the session.

## 14. Context, made explicit

The main agent's context is built from **named layers**, in order. You can view and
edit each one in context mode. (A sub-agent's context is smaller: its agent doc, the
docs in its `sees`, its memory, and the task; see §10.4.)

1. `system`: engine rules and tool instructions (core-owned; read-only unless in debug)
2. `instructions`: `kind: instructions` and `rules` docs for this agent, plus its agent doc
3. `scenario`: always-loaded docs (on-demand docs are listed by title)
4. `lore`: `load: keys` docs whose keys appear in recent turns, plus keyed canon facts
5. `mechanics`: each mechanic's live state summary, scoped to what this agent may know
6. `memory`: this agent's long-term journal (`memory.add`, user-editable)
7. `summary`: a rolling summary of older turns (auto-generated, editable)
8. `recent`: the last N turns, verbatim, filtered by visibility
9. `steer`: the current `/steer` note and director notes (near the end, so they weigh most)
10. `turn`: the current input(s), with their kind (say, do, narrate), plus command results

Each layer has a token budget. `/context [agent]` shows exactly what will be sent, with
token counts per layer. No hidden prompts.

As built so far:
- **System prompt:** the `system` + `instructions` + `scenario` layers. It is the same
  on every turn, which keeps prompt caching effective and satisfies providers that check
  the conversation history. It also lists the on-demand docs by title.
- **Per-turn message:** the `lore` layer (keyed docs whose keys appear in the input or
  the last few messages), then the situation (room, inventory) and the input.
- **`summary` and `recent`:** the last turns are sent word for word. When 24 have passed since
  the last notes, the narrator's model turns all but the last 12 into notes of at most 300 words,
  from the notes before and those turns. This is one extra request, outside the story. Notes go in
  front of the oldest turn that is kept, so the start of the conversation stays the same for
  about 12 turns (prompt caching).
  - They are stored in the log at the turn they reach up to. So they are saved with the game and
    belong to their branch: undo past that turn, and the notes before it count again.
  - An old save without notes is caught up with, 24,000 characters at a time.
  - If no notes come back (an error, or the player stops it), the turn counts anyway, and it is
    tried again four turns later.
  - Not yet: editing the notes.
- **`steer`:** the `/steer` note (`/world/settings/steer`, so it is saved and can be undone) comes
  after the input in every turn except questions. `/steer` shows it, `/steer off` ends it.
- **`/recap`** has the model remind the player of the story, from the notes and the last turns. It
  isn't part of the story. Without a model it shows the notes and the last turn.
- **`doc_search` / `doc_read`** let the narrator read on-demand and long docs. Author
  `notes`, agent definitions and character templates are never readable.

## 15. Providers

**Text:** local (Ollama, llama.cpp server, KoboldCpp, LM Studio, any OpenAI-compatible
endpoint) or API (Anthropic, OpenAI, OpenRouter, Google, any OpenAI-compatible service).

**Image (optional):** local (ComfyUI, AUTOMATIC1111/Forge, stable-diffusion.cpp), API
(OpenAI images, Replicate, fal...), or any image-generation MCP server. Perchance has no
official API, so support is only an optional community adapter, off by default and
respecting its terms of service.

As built (opt-in, `[image]` in the config, set with `/images <provider|off>`):
- `pollinations`: pollinations.ai. Without a key, its free service (`image.pollinations.ai`):
  one small model (sana), one picture every 45 seconds. With a key (`POLLINATIONS_API_KEY`, from
  the environment or the key store), its current service (`gen.pollinations.ai/image/…`, key in
  the `Authorization` header, never in the address), 1152×768, and any of its models with
  `/images pollinations <model>`; paid per picture from the key's balance. What is drawn is sent
  to them, and `/images` says so when turning it on.
- `automatic1111`: a local AUTOMATIC1111/Forge with `--api`, free and private.
- Images are cached in `<data>/images/`, keyed by provider, model, size and prompt. The
  same prompt gets the same seed, so a scene keeps its picture.
- **Art direction, kept per game:** one style for all its pictures, and how each person, creature
  and recurring place looks, by name. They are chosen with the first picture that needs them, by
  the narrator's model acting as art director (one request outside the story, with the scenario's
  text and the moment), and saved with the game (in the log, untouched by undo). A scenario can
  set the style with `art = "..."` under `[style]`; `/illustrate style [what|auto]` shows, sets or
  resets it. The prompt for the image model is the style, then one short concrete picture (one
  subject, faces visible, no names or text), then the looks of at most two who are in it: the
  way small models follow best.
- With images on, the narrator gets an `illustrate(picture, shows)` tool for new places and
  striking moments. It goes through the same art direction; once the style and everyone in
  `shows` have a look, no request is needed.
- **`/illustrate` draws from the context:** what happened in the last 6 messages; `last 12` (or
  `12`) takes the last 12, `scene` takes the place the player is in. The narrator's model turns
  that into a picture through the art direction, outside the story. Anything else typed after it
  is drawn as typed, in the game's style. If the model doesn't answer, the last message is drawn.
- Every image carries what it shows as alt text (the text fallback), without the style.
- **Closing the window** ends the game, saved, and waits up to 3 s for its thread: a program that
  exits while it runs can crash.
- **Nothing waits for a picture.** Working one out (the art direction's request) can be stopped
  like a turn (`Esc`, Stop). Drawing it can take a minute, so the terminal and the Godot client
  draw in the background: `(Drawing: …)` shows at once, play goes on, and the picture appears
  when it is ready. The narrator's `illustrate` tool only plans the picture; its turn doesn't wait
  either. Line mode (`--plain`) waits, as there is nowhere to show it later.

**Claude Code sessions.** The narrator keeps **one Claude Code session per game**:
- The first turn starts `claude -p --input-format stream-json --output-format stream-json`
  (with `--tools "" --strict-mcp-config --setting-sources project
  --no-session-persistence --system-prompt-file ...`, in an empty folder) and keeps it
  running. Talecraft's tools are text tool calls.
- Each turn sends only what is new: the player's line and the situation, tool results, what
  happened in between (tools run by hand, end-of-turn events), and a note when the tools on
  offer change. The transcript stays in the session and its prompt cache, so the narrator
  remembers the whole game word for word while it runs.
- It starts over, from the notes and the recent turns (§14), when it no longer matches the story: after an
  undo, a load, an edited scenario or new commands, or if the process stopped.
- Sub-agents run `claude -p --output-format json` once per request.
- `/undo` and `/rewind` also take turns out of what every other provider is sent.

**Config:** `~/.config/talecraft/config.toml` holds named provider profiles
(`[text.<name>]` with `provider`, `model`, and optional `base_url`, `api_key_env`,
`temperature`, `max_tokens`, `timeout_secs`) and MCP servers. Presets: `ollama`,
`lmstudio`, `llamacpp`, `koboldcpp`, `openai`, `openrouter`, `gemini` (Google's
OpenAI-compatible endpoint, `GEMINI_API_KEY`), `groq` (`GROQ_API_KEY`), `openai_compat`,
`anthropic` (the native Messages API, with `effort` and `fallbacks` settings), and
`claude_code` (your installed Claude Code, headless, on its login and plan; `model` is
`default`, `opus`, `sonnet` or `haiku`, and `command` overrides the program) and `mock` (a stand-in narrator for tests and demos). `talecraft models <provider>` lists
a provider's models live (free OpenRouter models first, marked `free`; `--free` keeps
only those).

The Anthropic provider follows the Messages API rules:
- It replays the assistant's raw content blocks unchanged within a turn's tool loop.
- Earlier turns are sent as plain text, with no thinking blocks, which keeps the
  history-editing check satisfied.
- It sends all tool results of a turn in one user message.
- It never sends `temperature`.
- It sets `effort` explicitly (default `medium`).
- It enables server-side refusal fallbacks for the models that support them. A
  refusal that still happens tells the player to steer elsewhere or `/undo`.
- It retries 429, 5xx and 529 responses. Keys come from environment variables or the OS keyring. They are never stored
in scenarios, saves or logs, and never sent to other players. The core probes
capabilities (tool calling, streaming, context size, images) and adapts.

## 16. MCP support

**As a client:** MCP servers come from user config (stdio or HTTP). Scenarios can only
*request* servers by name (`[mcp] wants`), and the user approves each one per scenario.
MCP tools appear as `mcp.<server>.<tool>` under the usual mode and agent allowlists. MCP
resources can be read like docs.

**As built (client):**
- `[mcp.<name>] command = "...", args = [...]` in the config starts a stdio server when
  a game starts.
- Its tools are offered to the narrator as `mcp_<server>_<tool>`, with the server's
  description and input schema. They are called inside the turn loop, and shown as
  ⚙ lines with `--show-tools`. A server that fails to start is reported at game start
  and skipped.
- `talecraft mcp add <name> <command> [args...]` starts the server once to check it
  (listing its tools) and, only if it works, writes `[mcp.<name>]` to the config.
  `talecraft mcp list` and `talecraft mcp remove <name>` manage the list.
- Not yet: HTTP servers, scenario `[mcp] wants` with per-scenario approval, resources
  as docs, and sub-agent access.

**As a server (`talecraft mcp serve`):** an external agent can play, run or author a session:
- **Tools:** `submit_input`, `get_state`, `list_docs`, `read_doc`, `edit_doc`,
  `edit_script`, `run_walkthroughs`...
- **Resources:** docs, assets, the transcript, state.

It is localhost-only (stdio by default). Author edits are still diffs a human approves,
unless the host opts out.

## 17. Modes

| Mode | Players can | Agents can | Purpose |
|---|---|---|---|
| **play** (default) | Play, use story control, steer | Narrate; gameplay tools only | Normal game |
| **context** | View and edit context layers | Same as play | Steer the story by hand |
| **author** | Everything above, plus edit docs, scripts, assets | Scenario and context tools; every change is a diff | Build the world with the AI |
| **debug** | Inspect state, the event log, mixin chains, raw prompts per agent | Same as the base mode | Development |

Switch with `/mode <name>` or the UI toggle. In multiplayer, only the host or GM can.
Scenarios can lock modes.

## 18. State, saves, branches, determinism

- **State is a JSON tree** with two fixed containers: `/world` (rooms, items, NPCs,
  flags, anything mechanics and scripts add) and `/players/<id>` (per-character state).
  It is dynamic, because Lua mechanics add their own fields. Each mechanic validates
  its part.
- **Paths are JSON Pointers** (`/world/rooms/hall/dark`). The root and the two
  containers cannot be replaced.
- **Every write is a reversible `Change`** `{path, before, after}`. Reverting changes in
  reverse order restores the earlier state exactly, and re-applying them redoes. A
  write that creates missing parents is recorded at the highest created parent, so
  undo removes them too.
- Object keys are sorted, so the same state always serializes identically.

- Every action is an **event** in an append-only log, tagged with player, agent and
  branch. The log is a **tree**: retry, edit and rewind create forks, and nothing is lost.
  Turns that change state (and, with the agent layer, story turns) are logged.
  Read-only commands (`/look`, `/inventory`) and refusals are not, so `/undo` always
  takes back something that happened.
- **Undo** reverts the head turn's changes. **New input after an undo starts a branch**
  next to the old one. **Switching branches** reverts back to the common ancestor, then
  re-applies the other branch's changes.
- **Autosave** after every turn that changes something (crash-safe: written to a temp
  file, then renamed). `/save [name]` makes a named slot; `/load` lists them, and
  `/load <name>` loads one. A save holds the scenario, state, the **whole log with every
  branch** (so undo keeps working), a timestamp and a recap (the last thing shown). Saves
  live in `<data>/saves/<scenario>/<name>.json`. Thumbnails come with images (M11).
- `Game::submit` returns `Reply::Save` / `Reply::Load`: the core decides what the
  command means, and the frontend does the file input/output with the core's `save`
  module.
- After a load, the narrator's memory (notes and recent turns, §14) is rebuilt from the log, and so
  is the transcript on screen (line mode repeats the last three turns). Numbered choices
  are saved and offered again.
- The autosave follows every turn **and every undo**. Loading writes nothing. The first
  autosave of a new game, or after loading another save, first moves the old one to
  `previous`, and the `previous` before it to `previous-2`, `previous-3`... (unless the new one
  is the same game, played on). So starting over, even several times, never destroys a longer
  game. Nine are kept besides `previous`; after that the shortest goes.
- **Continue** (the menu, or `talecraft continue`) takes the newest save whose scenario
  still exists. Saves of missing scenarios are listed with that reason.
- Mechanics, scripts and commands are deterministic given a seed, so walkthroughs and
  replays are reproducible with a **mock provider**.

## 19. Interface

Every screen, layout, flow and keybinding is defined in [`UI.md`](UI.md). The rules:
- **Good and simple:** one main screen while playing; everything else is a short menu
  or an overlay.
- **Same structure in both frontends:** the same screens, the same names, the same
  shortcuts where possible.
- **Protocol-only:** if a feature cannot be expressed in the protocol, it does not exist.

## 20. Non-goals (for now)

- Voice, mobile builds.
- A hosted relay or matchmaking service.
- Native (Rust) plugins loaded at runtime.
- A visual scenario editor beyond the Create screen (UI.md §4.8).

## 21. Open questions

- Lua (`mlua`) or Rhai? Current answer: Lua. Rhai is the fallback.
- Provider HTTP layer: in-house over `reqwest`, or `genai`/`async-openai`? Start
  in-house and thin.
- Private view cost: one narrator call per affected player per turn. Should a cheap
  model handle "what does each player perceive" splitting? Measure first.
- Living-world ticks (NPCs acting between inputs)? Off until we see the costs.
- Referee on every change or flagged ones? Flagged ones first.
