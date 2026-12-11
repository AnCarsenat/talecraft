# Talecraft

**An AI-narrated text adventure engine where the story is free, but the rules are real.**

Talecraft is a modern take on Zork-style games. An AI narrator answers anything you type,
while a deterministic engine keeps track of the truth: your inventory, the map, stats,
flags. The AI changes the world only through validated **tools**, so it can't forget
your lamp or make up a key you never found.

> **Status: pre-alpha, design stage.** This repo currently holds the spec and the plan.
> See [`TODO.md`](TODO.md) for the roadmap and [`docs/SPEC.md`](docs/SPEC.md) for the
> full design.

---

## Features (planned)

- **A scenario is a folder.** Markdown docs (story, map, items, characters, instructions
  for the AI), Lua scripts, and any assets (png, webp, ogg...). No required layout.
- **Scripts and mixins.** Scripts add commands, tools, mechanics and minigames. Mixins
  change existing ones (wrap, extend or replace), so mods stack cleanly.
- **Custom mechanics.** Inventory, stats, map, clock, relationships, or your own. Each
  one adds state, commands, AI tools and UI panels.
- **Scenarios from tiny to huge.** Start with one markdown file. Add docs, scripts,
  minigames and art only when you want them.
- **Minigames.** Lockpicking, dice duels, riddles: small sub-games with their own input
  and screen.
- **Local or API models.** Ollama, llama.cpp, KoboldCpp, LM Studio, or Anthropic,
  OpenAI, OpenRouter and any OpenAI-compatible endpoint.
- **Two frontends, one core.** A keyboard-first **TUI** and a **Godot 4** client,
  rendering the same game through the same protocol.
- **The AI can draw.** ASCII maps and scenes in the terminal, real images in Godot, and
  generated images when an image model is configured.
- **Multiple agents.** Narrator, NPCs with private memory, referee, director, artist.
  Each one can use its own model: local for NPCs, an API model for the narrator.
- **MCP both ways.** Agents can use tools from any MCP server you approve, and
  `talecraft mcp` lets external agents play or author a session.
- **Play with friends.** Host a session; friends join from the TUI or Godot. Per-player
  characters and inventories, whispers, free, round-based or human-GM turns. Keys stay on
  the host.
- **Editable context.** See exactly what the AI receives, and edit it yourself or let
  the AI edit it in **author mode**, with a diff to approve for every change.

## How it works

```
Scenario folder ──► CORE  (Rust: state · docs · scripts/mixins · agents · tools · sessions)
 (*.md, *.lua,        │  Talecraft Protocol         │ MCP client ──► MCP servers
  assets)             │  (in-process / WebSocket)   │ MCP server ◄── external agents
              ┌───────┴───────────┐
       TUI (ratatui)      Godot 4 (gdext GDExtension)
       host or join       host or join
```

1. **You type something.**
2. **Meta commands** (`/save`, `/mode author`, `/context`) are handled by the engine.
3. **Game commands** (`take lamp`, `go north`) are run deterministically by the
   mechanics, and the AI then narrates the result.
4. **Anything else** (`I sing to the troll`) goes to the narrator agent. It writes
   prose, asks NPC agents to speak, and calls tools such as `inventory.add`,
   `scene.draw`, `minigame.start` or an MCP tool. The engine validates each call against
   the rules (and your scripts' mixins).
5. **The core sends render state** (transcript, panels, canvas) to each player's
   frontend, showing only what that player is allowed to see.

### Modes

| Mode | What changes |
|---|---|
| `play` | Normal game. The AI narrates and uses gameplay tools only. |
| `context` | You can view and edit every context layer sent to the AI. |
| `author` | The AI (and you) can edit the scenario, lore and mechanics. Each change is shown as a diff to accept or reject. |
| `debug` | Inspect state, the event log and raw prompts. |

### The simple-to-complex ladder

| Level | You write | You get |
|---|---|---|
| 0 | One `story.md` | A free-form AI story |
| 1 | Several docs + `data:` frontmatter | A Zork-like game with a real map and inventory |
| 2 | + small scripts (commands, win flags) | Puzzles with guaranteed solutions |
| 3 | + mechanics, minigames, mixins, assets, extra agents | Full games with systems |
| 4 | + `extends`, MCP servers, multiplayer | Shared worlds, mods, campaigns with friends |
| ∞ | Author mode | The AI co-writes the world with you |

### A small scenario

```
lamp-and-key/
  story.md        # tone, premise, goal
  map.md          # rooms, with optional data: frontmatter
  items.md
  scripts/
    dark.lua      # mixin: can't see in dark rooms without a lit lamp
  assets/
    cave.webp
```

```markdown
<!-- map.md -->
---
kind: map
data:
  rooms:
    cave_mouth: { exits: { north: hall }, items: [lamp] }
    hall:       { exits: { south: cave_mouth }, items: [key], dark: true }
---
# The cave
The mouth of the cave breathes cold air. Beyond it, the hall is pitch black...
![cave mouth](assets/cave.webp)
```

```lua
-- scripts/dark.lua
local tc = require("talecraft")
tc.mixin("command:look", {
  before = function(ctx)
    if ctx.room.dark and not ctx.player:has("lamp", { lit = true }) then
      return false, "It is pitch black. You might be eaten by something."
    end
  end,
})
```

See [`docs/SPEC.md`](docs/SPEC.md) §5–§6 for the full scenario format, scripts and
mixins.

## Configuration (planned)

```toml
# ~/.config/talecraft/config.toml
[text.default]
provider = "ollama"              # or anthropic, openai, openrouter, openai_compat
model = "llama3.1:8b"

[text.claude]
provider = "anthropic"
model = "claude-sonnet-5-5"      # key read from ANTHROPIC_API_KEY

[image.default]
provider = "comfyui"             # optional; image tools stay hidden without one
url = "http://127.0.0.1:8188"

[mcp.dice]                       # MCP servers; scenarios can ask for them, you approve
command = "dice-mcp"             # stdio server
[mcp.wiki]
url = "http://127.0.0.1:9000/mcp"
```

API keys come from environment variables or the OS keyring, never from scenario files,
saves or logs.

## Planned usage

```sh
talecraft play scenarios/01-lamp-and-key        # play solo in the TUI
talecraft host scenarios/03-night-heist         # host a game; prints a join code
talecraft join 192.168.1.20 --code K7-QX        # join a friend's game
talecraft serve scenarios/01-lamp-and-key       # headless core for a separate Godot client
talecraft mcp scenarios/01-lamp-and-key         # expose a session as an MCP server
talecraft new my-world --level 0                # scaffold a scenario folder
talecraft test scenarios/                       # replay scenario tests with a mock model
```

## Tech

- **Language:** Rust (stable), one Cargo workspace
- **Core:** `serde`, `tokio`, `reqwest`; scripts and mixins in sandboxed Lua (`mlua`); MCP via `rmcp`
- **TUI:** `ratatui` + `crossterm`, images via `ratatui-image`
- **Godot:** Godot 4.x with a `gdext` GDExtension that embeds the core; GDScript for layout only
- **Remote:** `talecraft serve` exposes the protocol over WebSocket
- **Tests:** `cargo test`/`nextest`, scenario replay with a mock provider, `insta`
  snapshots of the TUI, Godot headless tests

## Security note

Scenario scripts (level 3) are Lua running in a **sandbox**: no file, OS or network
access, plus memory and time limits. API keys are never readable from scripts.

## Contributing

Read [`AGENTS.md`](AGENTS.md). It covers the GitHub flow, branch and commit rules, and
the gauntlet loop that every change must pass. This applies to humans and AI agents
alike.

## License

MIT. See [`LICENSE`](LICENSE).
