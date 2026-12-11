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

- **Custom mechanics.** Inventory, stats, map, clock, relationships, or your own. Each
  one adds state, commands, AI tools and UI panels.
- **Scenarios from tiny to huge.** Start with one paragraph of lore. Add mechanics,
  puzzles, minigames and art only when you want them.
- **Minigames.** Lockpicking, dice duels, riddles: small sub-games with their own input
  and screen.
- **Local or API models.** Ollama, llama.cpp, KoboldCpp, LM Studio, or Anthropic,
  OpenAI, OpenRouter and any OpenAI-compatible endpoint.
- **Two frontends, one core.** A keyboard-first **TUI** and a **Godot 4** client,
  rendering the same game through the same protocol.
- **The AI can draw.** ASCII maps and scenes in the terminal, real images in Godot, and
  generated images when an image model is configured.
- **Editable context.** See exactly what the AI receives, and edit it yourself or let
  the AI edit it in **author mode**, with a diff to approve for every change.

## How it works

```
Scenario pack ──► CORE  (Rust library: state · mechanics · commands · AI + tools · saves)
                    │   Talecraft Protocol (serde messages)
            ┌───────┴──────────────┐
     TUI (ratatui)        Godot 4 (GDExtension via gdext)
   core in-process         core in-process, or remote via WebSocket
```

1. **You type something.**
2. **Meta commands** (`/save`, `/mode author`, `/context`) are handled by the engine.
3. **Game commands** (`take lamp`, `go north`) are run deterministically by the
   mechanics, and the AI then narrates the result.
4. **Anything else** (`I sing to the troll`) goes to the AI narrator. It writes prose
   and may call tools such as `inventory.add`, `scene.draw` or `minigame.start`. The
   engine validates each call against the rules.
5. **The core sends render state** (transcript, panels, canvas) to whichever frontend
   you use.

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
| 0 | `scenario.toml` + `lore.md` | A free-form AI story |
| 1 | + built-in mechanics + `state.yaml` | A Zork-like game with a real inventory and map |
| 2 | + custom commands and YAML mechanics | Puzzles with guaranteed solutions |
| 3 | + Lua hooks, minigames, art | Full games with systems |
| ∞ | Author mode | The AI co-writes the world with you |

### A minimal scenario (level 1)

```toml
# scenarios/01-lamp-and-key/scenario.toml
[scenario]
name = "The Lamp and the Key"
tone = "Dry humour, classic cave crawl, second person."
mechanics = ["rooms", "inventory"]
start_room = "cave_mouth"

[modes]
allowed = ["play", "context", "debug"]
```

```yaml
# state.yaml
rooms:
  cave_mouth: { desc: "A cold wind blows from the dark.", exits: { north: hall }, items: [lamp] }
  hall:       { desc: "Pitch black without light.",       exits: { south: cave_mouth }, items: [key], dark: true }
inventory: { max_items: 5, items: [] }
```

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
```

API keys come from environment variables or the OS keyring, never from scenario files,
saves or logs.

## Planned usage

```sh
talecraft play scenarios/01-lamp-and-key        # TUI
talecraft serve scenarios/01-lamp-and-key       # start the core for the Godot client
talecraft new my-world --level 0                # scaffold a scenario
talecraft test scenarios/                       # replay scenario tests with a mock model
```

## Tech

- **Language:** Rust (stable), one Cargo workspace
- **Core:** `serde`, `tokio`, `reqwest`; scripted mechanics in sandboxed Lua (`mlua`)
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
