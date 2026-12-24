# Talecraft — Interface Specification

This document defines every screen, how it looks and how it behaves, in both frontends.
The TUI and the Godot client share the same **screens, names, flows and shortcuts**.
Only the drawing differs. Section numbers in [`SPEC.md`](SPEC.md) are written as
"SPEC §n".

---

## 1. Principles

1. **One main screen while playing.** Everything else is a short menu or an overlay
   that closes with `Esc`.
2. **Everything goes through the terminal.** Every screen has the same input line, and
   every action is a typed command (SPEC §8). Menus, keys and buttons are
   **shortcuts**: picking one runs its command and adds it to the input history, so
   players learn the commands by using the UI. In Godot everything is also clickable,
   and menus work with a gamepad.
3. **Show the story, hide the machinery.** Panels, tokens and models are one key away,
   never in the way.
4. **Never lose work.** Autosave every turn. Leaving a screen with unsaved edits asks
   first.
5. **Same words everywhere.** A screen or action has one name in the TUI, Godot, the
   docs and the protocol.
6. **Text fallback for everything.** Any image, map or animation also has a text form,
   so the game works in a plain terminal and with a screen reader.

## 2. Navigation map

```
                 ┌──────────────┐
  first launch ─►│  First run   │ (only if no provider is configured)
                 └──────┬───────┘
                        ▼
                 ┌──────────────┐
                 │  Main menu   │◄──────────────────────────────┐
                 └──┬──┬──┬──┬──┘                               │
     Continue ──────┘  │  │  └─────────── Settings              │
   (last autosave)     │  └── Join ──► Lobby ──┐                │
                       ▼                       │                │
                 ┌──────────────┐              │                │
                 │   Library    │── Create ──► Create workspace │
                 └──┬────────┬──┘              │                │
          Play solo │        │ Host            │                │
                    ▼        ▼                 ▼                │
              New game    Host setup ──► Lobby ─► Game screen ──┘
              setup ──────────────────────────► (pause menu: Quit to menu)
                    ▲
       Load game ───┘ (from Main menu or pause menu)
```

## 3. Visual language

- **Speakers have colours.** The narrator uses the default text colour. Each NPC agent
  and each player gets a stable colour from the theme palette, so the transcript is
  readable at a glance. Colour is never the only signal: names are always shown too.
- **The input line reads the prefix as you type** and shows a hint on the right:
  *(none)* say/do · `/` command · `@` direct the narrator · `?` ask · `~` narrate ·
  `#` table chat. The text is tinted to match (for example, commands in the accent
  colour, `@` in amber), so you always know what Enter will do.
- **On menu screens**, plain text **filters** the list (in New game, text that names nothing there
  becomes the idea for a new scenario, SPEC §5.0), `/` runs a command, `↑`/`↓` and
  Enter pick an item, and `Esc` goes back.
- **Themes:** `dusk` (default dark), `parchment` (light), `terminal` (green on black),
  `high-contrast`. A scenario can suggest a Godot theme and accent colour. The player's
  choice always wins.
- **TUI typography:** box-drawing borders, which become ASCII borders if the terminal
  lacks them. **Godot:** a serif font for narration, a sans-serif font for the UI, and a
  monospace font for grids. All three are user-scalable.
- **Motion (Godot):** subtle and fast (≤ 150 ms). Narration streams in. Dice rolls
  animate. "Reduce motion" turns it all off.

## 4. Screens

Wireframes show the TUI at 80×24. Godot uses the same structure at 1280×720 and up.

### 4.1 First run

Shown only when no text provider is configured.

```
┌─ Welcome to Talecraft ───────────────────────────────────────────────────────┐
│                                                                              │
│  Talecraft needs a language model to narrate. We looked for local ones:     │
│                                                                              │
│    ✔ Ollama            localhost:11434   llama3.1:8b, qwen3:14b              │
│    ✗ LM Studio         localhost:1234    not running                         │
│    ✗ KoboldCpp         localhost:5001    not running                         │
│                                                                              │
│  ▸ Use Ollama (qwen3:14b)                                                    │
│    Add an API key (Anthropic, OpenAI, OpenRouter...)                         │
│    Enter a custom OpenAI-compatible URL                                      │
│    Skip: try the demo without AI                                             │
│                                                                              │
│  Keys are stored in your OS keyring, never in files you might share.        │
└──────────────────────────────────────────────────────────────────── Enter ───┘
```

- Detection checks the default local ports. Nothing is sent anywhere.
- **As built:**
  - The screen lists every model of every server found, the stand-in narrator, and each
    hosted provider (Anthropic, OpenRouter, OpenAI, Gemini, Groq), marked "key stored" or
    "needs a key".
  - Picking a hosted provider steps out of the full-screen view for `talecraft setup`'s
    plain prompts: the key if missing (hidden, checked with the provider, then stored in
    the system keyring, never the config), then a model from the provider's live list.
    The result shows in the menu's status line.
  - Picking a local model writes it as profile `local` (the stand-in as `demo`) in
    `~/.config/talecraft/config.toml`, and makes it the default.
  - The screen opens by itself on the first launch without a config file, and from
    **Settings** at any time.
- **"Try the demo without AI"** runs the demo scenario with only the parser and
  scripts (a mock narrator), so anyone can see what Talecraft is in 30 seconds.
- A **Test** step sends one short prompt and shows the reply and latency, so a broken
  setup is caught here, not mid-game.

### 4.2 Main menu

```
┌──────────────────────────────────────────────────────────────────────────────┐
│                                                                              │
│                      T A L E C R A F T                                       │
│              the story is free, the rules are real                           │
│                                                                              │
│      ▸ Continue      /continue    Night Heist · 14 min ago                   │
│        New game      /new                                                    │
│        Load game     /load                                                   │
│        Join game     /join                                                   │
│        Create        /create                                                 │
│        Settings      /settings                                               │
│        Quit          /quit                                                   │
│                                                                              │
├──────────────────────────────────────────────────────────────────────────────┤
│ > /new night_                                    Tab: night-heist, nightfall │
├──────────────────────────────────────────────────────────────────────────────┤
│  ollama · qwen3:14b                                          v0.1.0 · /help  │
└──────────────────────────────────────────────────────────────────────────────┘
```

Status: Continue (once an autosave exists), New game, Load game and Quit work. Join
game, Create and Settings are listed and answer "coming soon" until their milestones
land.
In a game started from the menu, `/menu` (or `/quit`) returns here, and Ctrl+C leaves
Talecraft.

| Item | Command | Does |
|---|---|---|
| **Continue** | `/continue` | Resumes the newest save that can still be played. Hidden if there is none. Shows the scenario and time. |
| **New game** | `/new [scenario]` | Opens the Library (4.3); with a name, goes straight to New game setup. |
| **Load game** | `/load [save]` | Opens Load game (4.7). |
| **Join game** | `/join [address] [code]` | Opens Join (4.6); with both arguments, connects directly. |
| **Create** | `/create [scenario]` | Opens the Library filtered to your scenarios, or the Create workspace for one (4.8). |
| **Settings** | `/settings [category]` | Opens Settings (4.9). |
| **Quit** | `/quit` | Exits. Asks first only if something is unsaved. |

Selecting an item with the arrows and Enter runs the same command.

- The footer shows the active text provider and model. Selecting it jumps to
  Settings → Providers. It turns red if the last connection test failed.
- **Godot:** the same list on the left third. The right side shows the cover art of the
  Continue scenario (or a slow animated title if there is none). Gamepad: d-pad and A/B.

### 4.3 Library

```
┌─ Library ──────────────────── type to filter ── tags: all ▾ ── players: any ▾ ┐
│ ▸ Night Heist           heist·stealth   1-4p  1-2h  teen │ ┌──────────────┐  │
│   The Lamp and the Key  classic·cave    1p    20m   all  │ │  (cover art) │  │
│   Locked Tower          puzzle          1p    45m   all  │ └──────────────┘  │
│   Hello Cave            tutorial        1p    5m    all  │ Night Heist       │
│   my-world  (yours)     —               1p    —     —    │ Rob the Duke's    │
│                                                          │ vault before dawn.│
│                                                          │ Mechanics: stealth│
│                                                          │ inventory, dice   │
│                                                          │ Agents: narrator, │
│                                                          │ vex, director     │
│                                                          │ Needs: images     │
│                                                          │ (optional), MCP:  │
│                                                          │ dice (approve)    │
├──────────────────────────────────────────────────────────┴───────────────────┤
│ Enter /play · /host · /edit · /open · /import <path|zip|git url> · Esc back  │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Sources:** the bundled examples, `~/.local/share/talecraft/scenarios/`, and any
  folder you add (**Import** takes a folder, a `.zip`, or a git URL).
- **As built:** games always run from `scenarios/`. Examples are a catalog: playing one
  copies it there first, and the list then shows only your copy. Updates refresh the
  catalog and never touch copies. While playing, `!edit [file]` opens a scenario file
  (new names are created), and `!reload` re-reads docs and scripts. New rooms and items
  are added, and described fields update. Room `items`, item `lit`, players and flags
  are kept. The reload is one undoable turn, and the narrator gets the new docs while
  keeping the story.
- The detail pane comes from the manifest and from discovery: mechanics, agents, assets,
  requested MCP servers, and missing requirements (shown in yellow, e.g. "wants an image
  provider; images will be skipped").
- Scenarios that fail to load still appear, with the error and its file and line.

### 4.3b Scene images

- **As built:** the newest image (from `/illustrate` or the narrator's `illustrate` tool)
  shows in a **scene** box above the transcript: up to 40% of the height, at most 14 rows.
  It only appears when the transcript area is at least 40×16.
- At startup the TUI asks the terminal which graphics it supports: kitty, sixel or
  iTerm2. Otherwise it draws coloured half-blocks, which any colour terminal can show.
- **Closing:** `Esc` on an empty line closes the picture, `F3` closes it or brings it back,
  and the next picture opens by itself. Its alt text stays in the story.
- **In the story instead:** `/images inline` puts each picture into the transcript where it
  came up, scrolling with the text (cut off at the edges), as wide as fits and at most half
  the height. `/images box` goes back. The choice is kept in the config (`[image] show`).
- The box always holds the image's prompt as alt text. That is what shows when the file
  can't be decoded, and the text fallback. Line mode prints the alt text and the file path.

### 4.4 New game setup (solo) and Host setup

One screen with sensible defaults. **Enter** starts with the defaults.

```
┌─ New game · Night Heist ─────────────────────────────────────────────────────┐
│  Character      ▸ Create (template: 4 questions)                             │
│  Narrator       qwen3:14b (ollama)                    change ▸               │
│  NPC agents     on · local-small                      change ▸               │
│  Images         off (no provider)                     set up ▸               │
│  Checks         visible                                                      │
│  Content        teen · your lines & veils apply       edit ▸                 │
│  Seed           random                                                       │
│                                                                              │
│                              [ Start ]                                       │
└──────────────────────────────────────────────────────────────────────────────┘
```

**Host setup** adds:
- **View:** `shared` (one table) or `private` (separate stories), with a one-line
  explanation of each (SPEC §12.3)
- **Turns:** `free`, `round`, `round (vote)`, `gm`
- **Seats:** max players; whether spectators are allowed
- **Budget:** a token or cost limit for the session
- **Network:** LAN address, port, TLS fingerprint

**Character creation** asks the `character_template` questions one at a time. There is
a *Randomize* button and a short preview of the resulting character sheet.

### 4.5 Lobby (multiplayer)

```
┌─ Lobby · Night Heist ─────────────────────── code: K7-QX  · 192.168.1.20 ────┐
│ Players (3/4)                     │ Settings (host)                          │
│  ★ Ana      host   Vex's cousin ✔ │  View    private  (separate stories)     │
│    Ben      player Sly          ✔ │  Turns   round · 60 s timer              │
│    Chloé    player (creating…)  … │  Content teen · merged lines & veils (2) │
│    — empty seat —                 │  Budget  200k tokens                     │
├───────────────────────────────────┴──────────────────────────────────────────┤
│ # Chloé: one sec, picking a name                                             │
│ > _                                                                          │
├──────────────────────────────────────────────────────────────────────────────┤
│ /ready · /character · # chat · /kick (host) · /start (host) · /leave         │
└──────────────────────────────────────────────────────────────────────────────┘
```

- Everyone sees the join code, the players, their ready state and the session settings.
- **Start** is enabled when every player is ready. The host can force-start.
- Content preferences are merged **anonymously**: the lobby shows how many apply, never
  who set them.
- Lobby chat uses `#` (table chat) and is never sent to agents.

### 4.6 Join

Fields: **address** (or a recent host from the list), **join code**, **your name**.
Before connecting, it shows the host's TLS fingerprint, so you can compare it with what
the host sees. On success, it opens the Lobby. Errors are written in plain language
("Wrong code", "Host is full", "Host not reachable: is it on the same network?").

### 4.7 Load game

```
┌─ Load game ──────────────────────────────────────────────────────────────────┐
│ ▸ Night Heist   autosave   today 21:04   ┌───────────────────────────────┐   │
│   Night Heist   "before the vault"  20:41│ (thumbnail)                   │   │
│   Lamp & Key    autosave   yesterday     └───────────────────────────────┘   │
│                                          Previously: You talked Vex into     │
│                                          helping, but the guard captain      │
│                                          saw you leave the docks...          │
│                                          Branches: 3 · Turn 42 · 2 players   │
├──────────────────────────────────────────────────────────────────────────────┤
│ Enter load · b browse branches · r rename · d delete · Esc back              │
└──────────────────────────────────────────────────────────────────────────────┘
```

Deleting asks for confirmation and names the save.

### 4.8 Create (scenario workspace)

For building scenarios with or without the AI. It opens a scenario in **author mode**.

```
┌─ Create · night-heist ─────────────────────────────────────── author mode ───┐
│ Files              │ map.md                                │ Checks          │
│  scenario.toml     │ ---                                   │ ✔ 9 docs        │
│ ▸ map.md           │ kind: map                             │ ✔ 2 scripts     │
│  story.md          │ data:                                 │ ✖ lockpick.lua  │
│  characters/       │   rooms:                              │   line 12: nil  │
│  scripts/          │     docks: { exits: { n: alley } }    │ ✔ walk: 3/3     │
│  assets/ (4)       │ ---                                   │                 │
│                    │ # The docks                           │ [Playtest]      │
├────────────────────┴───────────────────────────────────────┴─────────────────┤
│ > add a sewer entrance under the docks that leads to the vault   → author    │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Files:** the scenario tree. `/new-doc <kind> <name>` creates a doc from a template (lore, map, character,
  hints...).
- **Editor:** a simple markdown and Lua editor (`/open <file>`), or `/edit-external` to open the file in your
  `$EDITOR` / OS editor. The engine hot-reloads on save.
- **Checks:** live results of `talecraft check` (discovery, frontmatter, script errors)
  and the walkthrough tests.
- **Input line:** here there is no story, so plain text goes to the **author** agent
  (the same as `@author`). Commands work as usual (`/check`, `/test`, `/playtest`).
  Ask the author agent for changes. Each change opens the **Diff review**
  overlay (6.4).
- **Playtest** (`/playtest`, `F5`) starts a solo game in a split, with debug mode available.

### 4.9 Settings

A two-column screen: categories on the left, options on the right. Changes apply
immediately. `Esc` goes back.

| Category | Contains |
|---|---|
| **Providers** | Text and image profiles: add, edit, **Test**, set as default. Keys go to the OS keyring. |
| **Agents** | Default profile per role (narrator, NPCs, referee, director, artist); per-turn budget. |
| **MCP servers** | Add (stdio command or URL), test, see which tools each one exposes, revoke scenario approvals. |
| **Display** | Theme, font sizes, image protocol (auto, kitty, sixel, half-blocks, off), panel side, transcript width. |
| **Gameplay** | Autosave interval, visible checks, streaming speed, recap on load. |
| **Content** | Your lines and veils, maximum rating. |
| **Accessibility** | Screen-reader mode, reduce motion, high contrast, dyslexia-friendly font (Godot), text speed. |
| **Controls** | Keybindings (rebindable), gamepad layout (Godot). |
| **Data** | Folders for scenarios, saves and logs; clear the image cache. |

## 5. Game screen

The heart of Talecraft. One screen, four regions.

### 5.1 TUI layout

```
┌─ Night Heist ─────────────────────────────────── play · round 3 · Ana ───────┐
│ ┌─ canvas (when used) ──────────────────────┐ │ Inventory                   │
│ │   ~~~~~ the vault door ~~~~~               │ │  lockpick                    │
│ │   [####]  (image or ASCII art)             │ │  lantern (lit)               │
│ └───────────────────────────────────────────┘ │ Stats                        │
│ The corridor smells of oil and old coins. A   │  Stealth ████████░░ 8        │
│ guard snores against the far wall.            │ Map                          │
│                                               │   [docks]─[alley]            │
│ Vex  "Two minutes. Then the shift changes."   │      │                       │
│                                               │   [sewer]─[VAULT]●           │
│ Ana  I pick the lock  [Lockpicking 65%]       │ Party                        │
│ 🎲 Lockpicking: 41 + 10 vs 50 → success       │  Ana ●  Ben ●  Chloé ○       │
├───────────────────────────────────────────────┴──────────────────────────────┤
│ > I'd better hurry_                    say/do · / command · @ narrator · ? ask│
├──────────────────────────────────────────────────────────────────────────────┤
│ qwen3:14b · 2.1k/8k ctx · 0.4 s       ^K palette · F1 help · Esc menu        │
└──────────────────────────────────────────────────────────────────────────────┘
```

| Region | Content |
|---|---|
| **Header** | Scenario title · mode · turn/round · your player name. In author or debug mode the mode is highlighted. |
| **Transcript** (left) | Narration, speech (speaker name in colour), your inputs with their mode glyph, inline choices, check results. Scrolls with `PgUp`/`PgDn`; `Home` jumps to the start of the branch. |
| **Canvas** (top of transcript) | Appears when a scene draws something; `/canvas` (`F7`) collapses it. |
| **Panels** (right) | Stacked panels from mechanics: inventory, stats, map (automap), party, journal. Each panel has a command (`/inventory`, `/map`...) that opens it full-size; `/panels` (`F6`) hides or shows the column. |
| **Input bar** | The one input line, with the live prefix hint on the right. Shows "waiting for 2 players" or a round timer in multiplayer. |
| **Status bar** | Model · context used/limit · last latency (and cost for API models) · key hints. |

- **Below 80 columns**, panels move to a tab strip under the header (`1..5` switches).
  **Below 60 columns**, panels open only by command (`/inventory`...), as overlays.
- **Choices** appear as numbered lines in the transcript. Type the number and Enter, or
  type anything else.

### 5.1.1 The bottom bar (like Claude Code)

The input sits in a rounded box at the bottom. One dim footer line sits under it: what
Enter will do on the left, the model on the right.

```text
╭──────────────────────────────────────────────────────────────────────────────╮
│ > /ta                                                                        │
╰──────────────────────────────────────────────────────────────────────────────╯
  /take <item>      Pick something up.
```

- **Autocompletion** opens under the box as you type, the way Claude Code's slash
  menu does:
  - After `/`, it lists commands with their descriptions.
  - After a command, it lists its arguments from the game: items here for `/take`,
    items carried for `/drop`, both for `/x` and `/light`, exits for `/go`, commands
    for `/help`.
  - After `@`, it offers the narrator.
- **Keys:**
  - `↑`/`↓` move through the menu.
  - `Tab` completes.
  - `Enter` runs a complete command, or fills in one that still needs an argument.
  - `Esc` closes the menu (a second `Esc` clears the line).
- The menu shows 8 rows and scrolls with the selection.
- Long input wraps inside the box, which grows up to 5 lines.
- Suggestions come from the core (`Game::complete`), so the Godot client offers the
  same ones.

### 5.2 Godot layout

```
┌──────────────────────────────────────────────────────────────────────────┐
│ Night Heist                         play · round 3 · Ana          ☰     │
├───────────────────────────────────────────────────────┬──────────────────┤
│                                                       │ ▾ Inventory      │
│          CANVAS / SCENE IMAGE (large)                 │   [icon] lockpick│
│                                                       │ ▾ Stats          │
├───────────────────────────────────────────────────────┤ ▾ Map (zoomable) │
│  Transcript (serif, wide margins, speaker portraits   │ ▾ Party          │
│  for NPC agents when the scenario has them)           │ ▸ Journal        │
│                                                       │                  │
│  [1] Sneak past   [Sneak 65%]   [2] Bribe   [3] Run   │                  │
├───────────────────────────────────────────────────────┴──────────────────┤
│ [say/do] type here…   (chip shows the prefix meaning)      [ Send ]  ⟲ ⇆ │
└──────────────────────────────────────────────────────────────────────────┘
```

**As built:**
- **Screens:** the menu (go on, a new scenario, the others, saved games), choosing the narrator (who,
  key, model), the game, and the look (text size, dusk or parchment, motion).
- **Tap instead of typing:** a row above the input shows what can be done here and now, from what
  each command `takes`: `→ The hall`, `Take brass lamp`, `Examine…` (which opens its items).
  Choices are buttons.
- **On a computer, everything works with the keyboard alone.** Every screen opens with something
  chosen or the line ready to type in, the view follows the choice, and the bottom line says which
  keys work now. What opens over a screen keeps the focus until it closes, then gives it back.
  - *Menu:* arrows choose, `Enter` opens, typing looks for a scenario (with none like it, `Enter`
    makes a new one from what was typed), `Ctrl+N` is a new scenario. `Esc` clears the search; it
    doesn't quit (`Ctrl+Q` does).
  - *Game:* `↑`/`↓` pick a suggestion while there are some, and else walk through earlier lines.
    `Tab` completes; without suggestions it goes to the next part (below). In the choices and
    actions arrows move and `Enter` does it. Typing goes back to the line from there. `Alt+1`–`9` pick a choice.
  - *Pictures* are never cropped and never shown twice. The newest goes beside a script's screen
    when that doesn't make the screen's text smaller, and else into the story, at most 42 % of the
    window high. Click or `F2` shows one large. `F3`, the × on it, or *Hide pictures* in More hides
    them all: each is then one line in the story. `F3` shows them again, and so does a new picture.
    The terminal does the same; there `Esc` closes it too.
  - *A script's screen* takes its keys while it has the focus; `Tab` goes to the line, where the
    same letters are letters, and `Esc` goes back to playing. After a line, the focus stays in it.
    The screen is as large as fits, and follows the size of the window; the story keeps at least a
    third of the height unless the screen's text would get smaller than three quarters of the usual
    size. With a keyboard its keys are one line of hints that can be clicked; on a phone, buttons.
  - *The parts of the game screen:* `Tab` (or `F6`) goes from part to part, `Shift+Tab` back: the
    line, the actions and choices, a script's screen, the picture, the story, the side panels, the
    title bar, and round again. Parts that aren't there are skipped; on a narrow window the panels'
    drawer opens. Arrows move inside a part: the story scrolls (`Home`/`End` too), the panels go line
    by line and `Enter` on one lists what can be done with it (`Ctrl+K` with its name typed), `Enter`
    on the picture shows it large, the bar goes button to button. A ring shows where the keys are,
    the bottom line what they do there, and typing or `Esc` goes back to the line. `Tab` completes
    instead while suggestions are open.
  - *`Esc`* goes back one step: the suggestions or the actions, what is typed, the turn being
    told, then the game (it is saved).
  - *`Ctrl+K`* lists everything that can be done now, with its keys; type to find it. `Ctrl+L` is
    the look.
- **The chip** beside the input (Act, Direct, Ask, Narrate) puts the prefix before the line. A line
  that brings its own prefix keeps it.
- **More** has go on, what happened so far, retry, other version, undo, hint, draw, all commands and the look.
- The story appears as it is written; **Stop** takes the turn back. The view follows the text
  unless you scrolled up.
- **Who gets the room.** Several things want the same screen. They give way in this order, the
  first one first; the rest keeps its size:

  | Gives way | How |
  |---|---|
  | 1. The panels (where you are, what you carry) | Below 760 points wide they leave the side and slide in from **You**. |
  | 2. The newest picture | It sits beside a script's screen only when that makes the screen's text no smaller; else it goes into the story. In the story a picture is at most 42 % of the window high, and only one picture is ever beside the screen. Never cropped, never shown twice. |
  | 3. A script's screen | As large as fits, up to twice the usual text, while the story keeps a third of the height (at least 120 points). It shrinks down to three quarters of the usual text, and no further. |
  | 4. The story | Gets what is left; below that, it scrolls. With a tall script's screen on a short window, it may get less than a third. |
  | 5. The actions | One row that scrolls sideways; a command with several things opens them in place. |
  | never | The title bar, the choices (they are the next move), the line you type in, and the keys at the bottom. |

  The terminal follows the same order in cells.
- **Size.** On a computer, things are denser than on a phone: what can be clicked is 34 points high
  (48 on a phone, for a finger), there is less room around things, and text is 16 points (18 on a
  phone). The look (`Ctrl+L`) makes text larger or smaller.
- **Phones and narrow windows** (below 760 points): one column, pictures in the story, and the
  panels slide in from **You**. Everything to press is at least 48 points there. The layout keeps
  clear of notches and the keyboard; back closes what is open, then leaves the game.
- The game runs on a thread of its own (`talecraft_session::worker`), so the window never
  waits. Asks and events are JSON.
- Not yet: grid layers, odds on choices and dice animation, portraits, collapsing panels,
  multiplayer screens.

**The full design:**

- The same regions as the TUI. The canvas is larger and shows real images.
- Choices are buttons. Checks show the odds on the button, then an animated dice roll.
- `⟲` runs `/retry` and `⇆` runs `/alt`. Clicking the prefix chip lists the prefixes
  and inserts one.
- Panels collapse individually. On narrow windows, the panel column becomes a drawer.
- Optional **portraits**: if a character doc has an image, it is shown next to that
  speaker's lines.

### 5.3 Multiplayer differences

- **Shared view:** one transcript. Other players' inputs show their names
  (`Ben > search the desk`). In `round` turns, the input bar shows who has submitted
  (`Ana ✔ Ben … Chloé ✔`). Submitted actions stay hidden until the round resolves.
- **Private view:** your transcript shows only your story. A small **Party** panel shows
  who's online and where their character is (if your character would know). Party chat
  (if enabled) uses `#`, shown in a separate chat strip, not in the story.
- **GM** (in `gm` turns): a **Pending** panel shows the drafted narration with
  **Approve**, **Edit** and **Regenerate**, before players see it.

## 6. Overlays

All overlays open over the game screen and close with `Esc`.

| # | Overlay | Opens with | Purpose |
|---|---|---|---|
| 6.1 | **Pause menu** | `/menu`, `Esc` | Resume · Save · Load · Settings · Transcript export · Quit to menu (each item shows its command) |
| 6.2 | **Command palette** | `Ctrl+K` | Fuzzy search over every command available right now, with its shortcut; Enter inserts it into the input line |
| 6.3 | **Context editor** | `/context [agent]`, `F2` (context mode) | Pick an agent; see each layer with its token count; edit layers inline; reset to automatic |
| 6.4 | **Diff review** | Automatic in author mode; `/diff` reopens it | Per-file diff of proposed changes; accept or reject each hunk or all; `e` edits before accepting |
| 6.5 | **Branches** | `/branches`, `F4` | A tree of the story; each node shows the turn and its first line; Enter switches; `n` names a branch |
| 6.6 | **Journal** | `/journal` | Handouts, quests/beats revealed, canon facts, hints used |
| 6.7 | **Minigame** | Started by the game | Takes the canvas and input until it ends; its own key help in the footer |
| 6.8 | **Help** | `/help [command]`, `F1` | Prefixes, keys, and the commands available right now |
| 6.9 | **Debug** | `/debug [what]`, `F12` (debug mode) | State tree, event log, mixin chains, raw prompts and replies per agent |

## 7. Keybindings (defaults, all rebindable)

Every shortcut runs a typed command, and the command appears in the input history.
There are **no single-letter shortcuts**, so typing is never hijacked.

| Key | Runs / does |
|---|---|
| `Enter` | Send the input line |
| `Tab` | Complete the command, argument, agent or player name |
| `↑` / `↓` | Input history (in menus: move the selection) |
| `Shift+Tab` | Move focus: input → transcript → panels (for scrolling and selecting) |
| `PgUp` / `PgDn` | Scroll the transcript |
| `Ctrl+K` | Command palette (Godot) |
| `Ctrl+L`, `Ctrl+N`, `Ctrl+Q` | Godot: the look, a new scenario (in the menu), quit |
| `Alt+1`–`Alt+9` | Godot: pick a choice |
| `Ctrl+R` | `/retry` |
| `Alt+←` / `Alt+→` | `/alt` previous / next |
| `Ctrl+Enter` on an empty line | `/continue` |
| `Ctrl+Z` | `/undo` |
| `Esc` while the narrator writes | Stop: the turn is taken back. Other keys wait until it's done |
| `F1` | `/help` |
| `F2` | `/context` (context mode) |
| `F4` | `/branches` |
| `F5` | `/playtest` (Create workspace) |
| `F6` | `/panels` |
| `F7` | `/canvas` |
| `F12` | `/debug` (debug mode) |
| `Esc` | Close the overlay, or `/menu` |

In Godot, the same shortcuts apply, and every command is also reachable from a button or
menu item that shows its command in a tooltip.

## 8. Accessibility

- **Screen-reader mode (TUI):** a linear layout with no borders, no panels beside the
  transcript, and no cursor tricks. Panels are read on demand (`/inventory`, `/map`...). New
  narration is announced as plain lines. Turned on by `--screen-reader` or in Settings.
- **Godot:** all controls have accessible names. Narration can be read by the OS screen
  reader. The UI scales from 75 % to 200 %.
- **Colour:** never the only signal (names, glyphs and labels are always shown). The
  high-contrast theme meets WCAG AA contrast.
- **Motion:** "Reduce motion" disables streaming animation, dice animation and
  transitions.
- **Time pressure:** round timers can be turned off per player, or set to "pause for
  me".
- **Maps:** the automap is also available as a text list of rooms and exits
  (`/map text`).

## 9. Sizes and scaling

| Frontend | Minimum | Designed for | Notes |
|---|---|---|---|
| TUI | 60×20 | 80×24 and up | Panels collapse to tabs below 80 columns, and to overlays below 60 |
| Godot | 1024×600 | 1280×720 and up | UI scale setting; panels become a drawer below 1100 px wide |

## 10. Acceptance checks for the UI

- Every screen in §4 is reachable by keyboard alone, in both frontends.
- Every action on every screen is a typed command, and every shortcut and button runs
  one (no action exists only as a key or a click).
- TUI snapshot tests cover each screen at 80×24 and 160×48, plus screen-reader mode.
- Godot headless tests open each screen and verify it renders the same protocol state as
  the TUI snapshot.
