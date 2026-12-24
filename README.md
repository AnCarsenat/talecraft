<div align="center">

# Talecraft

### The story is free. The rules are real.

**Say what you want to play. An AI narrates it, while a real game engine keeps track of
what's true.** A romance, a role-playing game, a fight, an adventure. Write a world in markdown, add rules when you want them,
and play it in your terminal or in Godot, alone or with friends.

[Why](#why-talecraft) · [Features](#features) · [Install](#install) ·
[Play](#play) · [Make a scenario](#make-your-own-scenario-in-two-minutes) ·
[Friends](#play-with-friends) · [Contribute](#contributing) · [Docs](#documentation)

`Rust` · `ratatui` · `Godot 4` · `local or API models` · `MCP` · `MIT`

</div>

> [!WARNING]
> **Talecraft is pre-alpha.** The design is complete ([SPEC](docs/SPEC.md),
> [UI](docs/UI.md)) and the engine is being built in the open, milestone by milestone
> ([TODO](TODO.md)). Things below marked 🚧 are not there yet. Star or watch the repo to
> follow along, and [contributions are welcome](#contributing).

---

## What it feels like

*(Design target. This is what the TUI is being built to do.)*

```
┌─ The Lamp and the Key ───────────────────────────────── play · turn 6 ───────┐
│ The hall swallows the lamplight a few steps in. Something      │ Inventory   │
│ drips. On a stone ledge, a small iron key glints.              │  lamp (lit) │
│                                                                │  iron key   │
│ > /take key                                                    │ Map         │
│ Taken. It's colder than it should be.                          │ [mouth]     │
│                                                                │   │         │
│ > I hum to keep my nerve                                       │ [hall]●     │
│ Your humming echoes back wrong, half a beat late, as if        │             │
│ someone further in is humming along. The dripping stops.       │             │
│                                                                │             │
│ > hello? who's there?                                          │             │
│ You: "Hello? Who's there?" Silence. Then, close: "Here."       │             │
│                                                                │             │
│ > @ make whatever this is curious, not hostile                 │             │
│ (narrator) Noted. It's curious about you.                      │             │
├────────────────────────────────────────────────────────────────┴─────────────┤
│ > _                                 say/do · / command · @ narrator · ? ask  │
└──────────────────────────────────────────────────────────────────────────────┘
```

- No prefix means you **say or do** something. Talecraft works out which from context:
  `I hum` is an action, `hello? who's there?` is speech.
- `/take key` is a **real command**: the key is now in your inventory, and no AI can
  make you forget it.
- The humming is **pure improvisation**.
- `@` talks **to the narrator itself**, outside the story, to steer or change it.

## Why Talecraft

AI story games are wonderfully open, but the AI forgets your inventory, invents keys you
never found, and has no idea what a puzzle is. Classic text adventures have real puzzles
and real rules, but `I don't understand that` the moment you get creative.

Talecraft is both:

| | Classic IF | AI story games | **Talecraft** |
|---|---|---|---|
| Type anything and get a real answer | ✗ | ✔ | ✔ |
| Inventory, map and rules that can't drift | ✔ | ✗ | ✔ |
| Puzzles with guaranteed solutions | ✔ | ✗ | ✔ |
| Write a world without coding | ~ | ✔ | ✔ (markdown) |
| Extend anything with scripts | ✔ | ~ | ✔ (Lua + mixins) |
| Runs offline on your own model | ✔ | ~ | ✔ |
| Several AI characters with their own minds | ✗ | ~ | ✔ |
| Play with friends | ✗ | ~ | ✔ |

It borrows the best ideas from parser IF, AI story games, tabletop RPGs and virtual
tabletops. See [`docs/INSPIRATION.md`](docs/INSPIRATION.md) for what came from where.

## Features

**Write worlds like notes**
- A scenario is **just a folder**: markdown docs for the story, map, items, characters
  and AI instructions; Lua scripts for rules; any images or sounds.
- Grow from **one markdown file** to full games with mechanics, minigames and art, one
  optional step at a time.
- **Lorebook-style docs** load only when their keywords come up, so big worlds stay
  cheap.
- **Walkthrough tests** (`*.walk`) prove your puzzles are still solvable.

**Rules that hold**
- The engine owns the truth. AI agents change the world only through **validated
  tools**.
- Built-in **mechanics**: rooms with an automap, inventory, stats, dice checks with
  visible odds, clock, relationships, score, canon.
- **Scripts** add commands, tools and minigames. **Mixins** change existing ones
  without forking them, so mods stack cleanly.

**You direct the story**
- **Just type.** Plain text is speech or action, decided by context. `/` runs commands,
  `@` talks to the narrator about the story, `?` asks questions, `~` lets you narrate.
- **Retry**, browse **alternatives**, **edit** any line, **rewind**, and keep every
  **branch**.
- **Steer** with a short note, and see the full **context** with token counts. No
  hidden prompts.
- **Author mode**: the AI co-writes your scenario, and you approve every change as a
  diff.

**Many minds, many players**
- **One agent, like Claude Code**: a main agent runs the game with tools and plays every
  NPC itself. Specify sub-agents only when you want them: an NPC with real secrets, a
  different model for one character, a director that paces the plot, an artist.
- **Play with friends** from the TUI or Godot. Either everyone shares one table, or each
  player lives their own story in a shared world.
- Safety tools from tabletop play: **lines & veils** and the **X-card**.

**Your hardware, your models**
- **Local**: Ollama, llama.cpp, KoboldCpp, LM Studio. **API**: Anthropic, OpenAI,
  OpenRouter, Google Gemini, Groq, any OpenAI-compatible endpoint. Mix them, e.g. a local model for NPCs and
  an API model for the narrator.
- **Images** when you have an image model (ComfyUI, Forge, APIs, MCP). Without one,
  everything still works in text.
- **Any mechanic, any time**: type `@ add hunger`, `@ let me cast spells` or `@ the guard
  wants a bribe`, and the narrator writes a rule the game itself enforces from then on:
  commands, side panels, things that happen over time. Undo and saves include it, and
  `!keep` makes it part of the scenario.
- **MCP both ways**: `talecraft mcp add <name> <command>` gives the narrator a
  server's tools (checked on the spot), and `talecraft mcp serve` 🚧 will let external
  agents play or author.
- **Two frontends, one core**: a fast keyboard-first **TUI** and a **Godot 4** client.
  Same game, same saves.

## Install

**One line** (Linux x86_64, macOS Apple Silicon):

```sh
curl -sSfL https://raw.githubusercontent.com/AnCarsenat/talecraft/main/install.sh | sh
```

It downloads the latest nightly `talecraft`, checks it against `SHA256SUMS.txt`, and
puts it in `~/.local/bin`. On Linux it also adds **Talecraft (terminal)** to your start
menu (`talecraft menu` adds it any time, `talecraft menu --remove` takes it away). On
other systems it builds from source with `cargo`. Run it again to update. To uninstall,
run `talecraft menu --remove`, then delete `~/.local/bin/talecraft`. Windows: download the
zip below.

### Nightly builds

Every night, `main` is built and tested on Linux, macOS and Windows and published to
the **[`nightly` pre-release](https://github.com/AnCarsenat/talecraft/releases/tag/nightly)**:

| Platform | Download |
|---|---|
| **Linux: Godot client (AppImage)** | `Talecraft-nightly-x86_64.AppImage` |
| Linux x86_64 | `talecraft-nightly-x86_64-unknown-linux-gnu.tar.gz` |
| macOS (Apple Silicon) | `talecraft-nightly-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `talecraft-nightly-x86_64-pc-windows-msvc.zip` |

The archives contain the `talecraft` command-line tool. Check your download against
`SHA256SUMS.txt` on the same page. Nightlies are pre-alpha and can break at any time.

**The AppImage** is the Godot client in one file:

```sh
chmod +x Talecraft-nightly-x86_64.AppImage
./Talecraft-nightly-x86_64.AppImage
```

The first run adds **Talecraft** to your start menu, with its icon. Move the file and run
it again, and the menu entry follows. To remove the entry, run it with
`--remove-desktop-integration`. To run it without touching the menu, set
`TALECRAFT_NO_INTEGRATION=1`. Build it yourself with `scripts/build-appimage.sh` (needs
Godot 4.7+ with export templates). It uses the same scenarios, saves and narrator as the
terminal client, and can set up a narrator by itself.

**On an Android phone** (64-bit, Android 7 or newer), open `Talecraft-nightly-android-arm64.apk`
and allow installing it. It narrates with an online service (your key stays in the app's own
storage), or with Ollama on a computer in your network. Claude Code and MCP servers need a
computer. Each nightly is signed with a new key: to install a newer one, remove the old one
first, which deletes its games. Build it with `scripts/build-android.sh`.

### Stable releases 🚧

Versioned releases start at v0.1. The Godot client will ship as a separate download.

### From source

You need [Rust](https://rustup.rs) (stable) and a C compiler.

```sh
git clone https://github.com/AnCarsenat/talecraft.git
cd talecraft
cargo build --release
./target/release/talecraft --help
```

Or install the CLI directly:

```sh
cargo install --locked --git https://github.com/AnCarsenat/talecraft talecraft-cli
```

### A model to narrate

Run **`talecraft setup`**. It asks who should narrate: a local server it found, or
Anthropic, OpenRouter, OpenAI, Gemini or Groq. If a key is needed, it asks for it
(hidden, checked with the provider, then stored in your system keyring). Then you pick
a model from the provider's live list. Free OpenRouter models come first:

```sh
talecraft setup                     # asks everything
talecraft setup openrouter          # free models listed first
talecraft models gemini             # just list a provider's models
```

Talecraft works with whatever you have:

| You have | Do this |
|---|---|
| **Claude Code** (a Claude Pro/Max plan) | `talecraft setup claude_code`: Claude narrates through your installed Claude Code (`claude -p`), on your plan's usage, no API key |
| A decent GPU, want free and offline | Install [Ollama](https://ollama.com), then `ollama pull qwen3:14b` (or any model that fits your hardware) |
| A Claude account | `ant auth login`, then `export ANTHROPIC_AUTH_TOKEN=$(ant auth print-credentials --access-token)`; or an API key: `talecraft key set ANTHROPIC_API_KEY` |
| Another API key | `talecraft key set OPENAI_API_KEY` (or `OPENROUTER_API_KEY`); stored encrypted in your system keyring |
| Nothing yet | 🚧 Play the demo without AI: the parser and scripts still run |

On first launch, `talecraft` looks for model servers on this computer (Ollama, LM Studio,
llama.cpp, KoboldCpp) and lets you pick a model. **Settings** in the main menu brings this
back any time.

## Play

```sh
talecraft                                   # the main menu: New game → + New scenario, or pick one
talecraft list                              # the scenarios you have: bundled examples and your own
talecraft play lamp-and-key                 # by name, from any folder; full-screen terminal UI
talecraft play ./my-world                   # or by folder
talecraft new a dating sim set in Lisbon    # make a scenario by saying what it should be
talecraft claude my-world                   # work on a scenario in Claude Code
talecraft play                              # no name: pick one in the library
talecraft continue                          # go on with your last game
talecraft play --plain lamp-and-key         # plain line mode (automatic when piped)
talecraft play --show-tools lamp-and-key   # also show the narrator's ⚙ tool calls
talecraft check path/to/scenario            # validate a scenario: docs, scripts, assets
talecraft test scenarios                    # run the walkthrough tests of every example
```

**Images:** in a game, `/images pollinations` turns on pictures from pollinations.ai (what is drawn
is described to them). Free without a key, but slow and plain; with a key from
[enter.pollinations.ai](https://enter.pollinations.ai) (`talecraft key set POLLINATIONS_API_KEY`)
better models draw, for about $0.002 to $0.005 a picture. `/images automatic1111` uses a local
Forge/A1111. Each game keeps one style and how its people look, so its pictures belong
together: `/illustrate style` shows or changes it. `/illustrate` draws what just happened, `/illustrate last 12` takes
the last 12 messages, `/illustrate scene` the place you're in. The narrator draws new places on
its own. Images are off until you turn them on. They show in a box above the story, or
in the story itself with `/images inline`. `Esc` closes one, `F3` brings it back.

In the game:
Not sure what you can do? `/actions` lists the commands only this scenario has, and what is
possible right here.

Everything goes through one input line:

| Type | What happens | Example |
|---|---|---|
| plain text | Your character says or does it; context decides which | `I cower` · `We come in peace.` |
| `/` | A game or system command | `/inventory` · `/map` · `/travel docks` · `/take lamp` · `/save` |
| `@` | Talk to the narrator (or another agent) about the story | `@ change the story so it's raining` |
| `?` | Ask a question that changes nothing | `? what exits are there` |
| `~` | Write a line of narration yourself | `~ Thunder rolls over the docks.` |
| `#` | Chat with other players | `# brb` |
| `!` | Developer commands: usage, logs, state, folders, and any tool only the narrator can use | `!usage` · `!open saves` · `!tool` · `!raise_alarm smoke` |

Your game saves itself after every turn: **Continue** on the main menu picks up where you
left off. `/save before-the-hall` keeps a named save, `/load` lists your saves, and
`/load before-the-hall` loads one. Every branch of the story is saved, so `/undo` keeps
working after a load.

Like Claude Code, typing `/` opens a menu of commands under the input box, and after a
command it suggests what fits: items here for `/take`, what you carry for `/drop`, exits
for `/go`. `↑`/`↓` pick, `Tab` completes, `Enter` runs. `Shift+Enter` starts a
new line (`Alt+Enter` or `Ctrl+J` in terminals that can't tell), `Ctrl+Backspace`
deletes a word, `Ctrl+←`/`→` jump by word. What you paste arrives as one message, however
many lines it has. `Ctrl+Z` runs `/undo`, `Ctrl+R` `/retry`, `F1` is
`/help`, and `Ctrl+C` quits. The wheel or touchpad scrolls the story, as do
`PageUp`/`PageDown`; hold `Shift` to select text with the mouse.

Every game runs from your own folder, `~/.local/share/talecraft/scenarios/`. The bundled
examples are a catalog: the first time you play one, it is copied there, and from then
on you play (and can change) your copy. New Talecraft versions refresh the catalog but
never touch your copy.

Change a scenario **while you play it**:

```
!edit                    list its files
!edit rooms/attic.md     open one in your editor (a new name creates it)
!reload                  bring the changes into this game: new rooms and items appear,
                         descriptions update, the story and where things are stay
```

The full interface is described in [`docs/UI.md`](docs/UI.md).

## Make your own scenario in two minutes

**1. A folder and one file is a game:**

```sh
mkdir -p my-world && cat > my-world/story.md <<'EOF'
You wake in a lighthouse whose lamp went dark last night. Ships are due at dawn.
The keeper is gone. Tone: quiet, eerie, a little hopeful.
EOF
talecraft check my-world
```

**2. Add structure when you want it.** A map doc with `data:` gives you a real map the
AI can't forget:

```markdown
---
kind: map
data:
  rooms:
    lantern_room: { exits: { down: stairs }, items: [matches] }
    stairs:       { exits: { up: lantern_room, down: keepers_room } }
    keepers_room: { exits: { up: stairs }, items: [logbook], dark: true }
---
# The lighthouse
A spiral of iron stairs. The lantern room smells of cold oil...
```

**3. Give it its rules.** A scenario has no commands but those its own scripts define. Start
with copies of the standard ones, and change them as you like:

```sh
talecraft rules add my-scenario rooms inventory   # /go, /look... and /take, /drop...
```

**4. Add your own with a few lines of Lua** (`scripts/*.lua`, sandboxed):

```lua
-- scripts/door.lua: a locked door, and a command to unlock it
local tc = require("talecraft")

tc.command {
  name = "unlock", syntax = "unlock <door>", help = "Unlock a door with a key you carry.",
  run = function(ctx, args)
    if not ctx.has("iron_key") then return ctx.fail("You have no key that fits.") end
    ctx.set("/world/flags/door_open", true)
    return "The iron key turns with a shriek."
  end,
}

tc.mixin("command:go", {
  before = function(ctx, args)
    if args == "up" and not ctx.get("/world/flags/door_open") then
      return false, "The iron door is locked."
    end
  end,
})
```

`scenarios/02-locked-tower` is a complete example, with walkthrough tests.

**5. Add images, NPC agents, minigames, hints and tests** when you're ready. Or open it
in **Create** and ask the author agent to build it with you. 🚧

More in [How it works](docs/HOW-IT-WORKS.md#scenarios) and [Scripting in Lua](docs/SCRIPTING.md)
(also as `talecraft docs` and `talecraft docs scripting`). The full format is in
[`docs/SPEC.md` §5–§7](docs/SPEC.md#5-the-scenario-folder).

## Play with friends 🚧

```sh
talecraft host scenarios/night-heist      # prints a join code, e.g. K7-QX
talecraft join 192.168.1.20 --code K7-QX  # your friends, from TUI or Godot
```

- **Shared table:** everyone sees every action and all chat. Think of a tabletop group.
- **Separate stories:** everyone lives their own story in the same world. Great for
  intrigue.
- Turn styles: free, round-based, party vote, or a human GM.
- Your API keys and the scenario's secrets never leave the host.

## Configuration

```toml
# ~/.config/talecraft/config.toml
default = "local"

[text.local]
provider = "ollama"             # also: lmstudio, llamacpp, koboldcpp (local presets)
model = "qwen3:14b"

[text.cloud]
provider = "openrouter"         # also: openai, gemini, groq, or openai_compat with base_url
model = "some/model:free"       # `talecraft models openrouter --free` lists them
                                # key from OPENROUTER_API_KEY (api_key_env to change it)
# tools = "text"                # for models without tool calling ("auto" finds out itself)

[text.claude]
provider = "anthropic"          # Anthropic's native Messages API
model = "claude-opus-5-5"
effort = "medium"               # low | medium | high | xhigh | max
# Credentials: ANTHROPIC_API_KEY (from the Claude Console), or
# ANTHROPIC_AUTH_TOKEN, e.g. from `ant auth print-credentials --access-token`.

[text.demo]
provider = "mock"               # no model: a stand-in narrator, to try things out

[image.default]
provider = "comfyui"            # optional
url = "http://127.0.0.1:8188"

[mcp.dice]
command = "dice-mcp"            # MCP servers: scenarios can ask, you approve
```

Store a key once with `talecraft key set ANTHROPIC_API_KEY` (asked for hidden, like
`sudo`), or directly with `talecraft key set sk-ant-...` (the name is guessed from the
key's prefix; the key then stays in your shell history). It goes
into your system's encrypted keyring: Secret Service on Linux, Keychain on macOS,
Credential Manager on Windows. `talecraft key status` shows where each key comes from,
without printing it. An environment variable with the same name wins over the
keyring. Keys are never stored in the config, scenarios, saves or logs.

No profile configured? A stored Anthropic key (or `ANTHROPIC_AUTH_TOKEN`) is enough:
Talecraft then narrates with Claude Opus 5.5 (`claude-opus-5-5`). Any profile you add
takes over. `TALECRAFT_KEYRING=off` makes Talecraft ignore the keyring (for scripts
and CI).

## Status

| Milestone | State |
|---|---|
| Design (spec, UI, inspiration) | ✅ done |
| M0 Foundations: workspace, gauntlet, CI | ✅ done |
| M1 Core engine: scenarios, state, world commands, undo and branches, walkthroughs | 🚧 nearly done |
| M3 + M8 AI: providers and the main agent loop | 🚧 working: `talecraft play` is narrated by any OpenAI-compatible model |
| M5 Godot client (first screen) and AppImage | 🚧 started |
| M2–M12: protocol, AI, TUI, Godot, scripts, agents, MCP, multiplayer, media, examples | ⏳ planned |

Details in [`TODO.md`](TODO.md).

## Documentation

| Doc | What's in it |
|---|---|
| [`docs/HOW-IT-WORKS.md`](docs/HOW-IT-WORKS.md) | **Start here:** playing, directing, saving, narrators, and writing a scenario |
| [`docs/SCRIPTING.md`](docs/SCRIPTING.md) | The Lua library for rules of your own, with recipes: locks, guards, health, shops, clocks, magic |
| [`docs/SPEC.md`](docs/SPEC.md) | The full design: scenarios, scripts, mixins, agents, story control, multiplayer, MCP, providers |
| [`docs/UI.md`](docs/UI.md) | Every screen, layout, flow and keybinding |
| [`docs/INSPIRATION.md`](docs/INSPIRATION.md) | What similar games do well, and what Talecraft takes from them |
| [`TODO.md`](TODO.md) | The roadmap, milestone by milestone |
| [`AGENTS.md`](AGENTS.md) | How to contribute: GitHub flow and the gauntlet loop |

## Contributing

Talecraft is built in the open and you're welcome to help: code, scenarios, docs, art,
or ideas.

**Good first steps**
- **Write a scenario.** It's just markdown. Scenarios make the best bug reports.
- **Pick a TODO item.** Every [`TODO.md`](TODO.md) line is sized for one pull request.
  Comment on or open an issue to claim it.
- **Report bugs and ideas** in [Issues](https://github.com/AnCarsenat/talecraft/issues).

**How we work** (details in [`AGENTS.md`](AGENTS.md); it applies to humans and AI
coding agents alike):
1. Branch from `main`: `feat/…`, `fix/…`, `docs/…`.
2. Write the test first, then the code.
3. Run the **gauntlet** until it's all green: `scripts/gauntlet.sh` (format, clippy,
   build, tests, scenario walkthroughs, snapshots, supply chain, secrets).
4. Open a PR with a [Conventional Commit](https://www.conventionalcommits.org) title.
   It is reviewed and squash-merged.

```sh
git clone https://github.com/AnCarsenat/talecraft.git && cd talecraft
scripts/gauntlet.sh --fast    # format, lint, build, unit tests
scripts/gauntlet.sh           # everything, before opening a PR
```

## License

[MIT](LICENSE). Scenarios you write are yours. License them however you like.
