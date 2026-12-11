# Talecraft — Interface Specification

This document defines every screen, how it looks and how it behaves, in both frontends.
The TUI and the Godot client share the same **screens, names, flows and shortcuts**.
Only the drawing differs. Section numbers in [`SPEC.md`](SPEC.md) are written as
"SPEC §n".

---

## 1. Principles

1. **One main screen while playing.** Everything else is a short menu or an overlay
   that closes with `Esc`.
2. **Keyboard first, mouse welcome.** Every action has a key. In Godot every action is
   also clickable, and menus work with a gamepad.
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
- **Input modes have glyphs:** `>` Do, `"` Say, `~` Story, `?` Ask.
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
│                  ▸ Continue      Night Heist · 14 min ago                    │
│                    New game                                                  │
│                    Load game                                                 │
│                    Join game                                                 │
│                    Create                                                    │
│                    Settings                                                  │
│                    Quit                                                      │
│                                                                              │
│                                                                              │
│  ollama · qwen3:14b                                          v0.1.0 · ? help │
└──────────────────────────────────────────────────────────────────────────────┘
```

| Item | Does |
|---|---|
| **Continue** | Resumes the most recent autosave. Hidden if there is none. Shows the scenario and time. |
| **New game** | Opens the Library (4.3). |
| **Load game** | Opens Load game (4.7). |
| **Join game** | Opens Join (4.6). |
| **Create** | Opens the Library filtered to your own scenarios, with **New scenario** on top (4.8). |
| **Settings** | Opens Settings (4.9). |
| **Quit** | Exits. Asks first only if something is unsaved. |

- The footer shows the active text provider and model. Selecting it jumps to
  Settings → Providers. It turns red if the last connection test failed.
- **Godot:** the same list on the left third. The right side shows the cover art of the
  Continue scenario (or a slow animated title if there is none). Gamepad: d-pad and A/B.

### 4.3 Library

```
┌─ Library ─────────────────────── / search ── tags: all ▾ ── players: any ▾ ──┐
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
│ Enter play solo · h host · e edit · o open folder · i import · Esc back      │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Sources:** the bundled examples, `~/.local/share/talecraft/scenarios/`, and any
  folder you add (**Import** takes a folder, a `.zip`, or a git URL).
- The detail pane comes from the manifest and from discovery: mechanics, agents, assets,
  requested MCP servers, and missing requirements (shown in yellow, e.g. "wants an image
  provider; images will be skipped").
- Scenarios that fail to load still appear, with the error and its file and line.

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
│ Chloé: one sec, picking a name                                               │
│ > _                                                                          │
├──────────────────────────────────────────────────────────────────────────────┤
│ r ready · c character · Tab chat · k kick (host) · s start (host) · Esc leave│
└──────────────────────────────────────────────────────────────────────────────┘
```

- Everyone sees the join code, the players, their ready state and the session settings.
- **Start** is enabled when every player is ready. The host can force-start.
- Content preferences are merged **anonymously**: the lobby shows how many apply, never
  who set them.
- The lobby chat is `/ooc` and is never sent to agents.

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
│ author> add a sewer entrance under the docks that leads to the vault         │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Files:** the scenario tree. `n` creates a doc from a template (lore, map, character,
  hints...).
- **Editor:** a simple markdown and Lua editor, or `o` to open the file in your
  `$EDITOR` / OS editor. The engine hot-reloads on save.
- **Checks:** live results of `talecraft check` (discovery, frontmatter, script errors)
  and the walkthrough tests.
- **Author bar:** ask the author agent for changes. Each change opens the **Diff review**
  overlay (6.4).
- **Playtest** (`F5`) starts a solo game in a split, with debug mode available.

### 4.9 Settings

A two-column screen: categories on the left, options on the right. Changes apply
immediately. `Esc` goes back.

| Category | Contains |
|---|---|
| **Providers** | Text and image profiles: add, edit, **Test**, set as default. Keys go to the OS keyring. |
| **Agents** | Default profile per role (narrator, NPCs, referee, director, artist); per-turn budget. |
| **MCP servers** | Add (stdio command or URL), test, see which tools each one exposes, revoke scenario approvals. |
| **Display** | Theme, font sizes, image protocol (auto, kitty, sixel, half-blocks, off), panel side, transcript width. |
| **Gameplay** | Default input mode, autosave interval, visible checks, streaming speed, recap on load. |
| **Content** | Your lines and veils, maximum rating. |
| **Accessibility** | Screen-reader mode, reduce motion, high contrast, dyslexia-friendly font (Godot), text speed. |
| **Controls** | Keybindings (rebindable), gamepad layout (Godot). |
| **Data** | Folders for scenarios, saves and logs; clear the image cache. |

## 5. Game screen

The heart of Talecraft. One screen, four regions.

### 5.1 TUI layout

```
┌─ Night Heist ─────────────────────────────────── play · round 3 · Ana ───────┐
│ ┌─ canvas (when used) ──────────────────────┐ │ Inventory              (i)  │
│ │   ~~~~~ the vault door ~~~~~               │ │  lockpick                    │
│ │   [####]  (image or ASCII art)             │ │  lantern (lit)               │
│ └───────────────────────────────────────────┘ │ Stats                        │
│ The corridor smells of oil and old coins. A   │  Stealth ████████░░ 8        │
│ guard snores against the far wall.            │ Map                    (m)   │
│                                               │   [docks]─[alley]            │
│ Vex  "Two minutes. Then the shift changes."   │      │                       │
│                                               │   [sewer]─[VAULT]●           │
│ > pick the lock   [Lockpicking 65%]           │ Party                        │
│ 🎲 Lockpicking: 41 + 10 vs 50 → success       │  Ana ●  Ben ●  Chloé ○       │
├───────────────────────────────────────────────┴──────────────────────────────┤
│ > _                                                     Do · Tab to change   │
├──────────────────────────────────────────────────────────────────────────────┤
│ qwen3:14b · 2.1k/8k ctx · 0.4 s       ^K palette · F1 help · Esc menu        │
└──────────────────────────────────────────────────────────────────────────────┘
```

| Region | Content |
|---|---|
| **Header** | Scenario title · mode · turn/round · your player name. In author or debug mode the mode is highlighted. |
| **Transcript** (left) | Narration, speech (speaker name in colour), your inputs with their mode glyph, inline choices, check results. Scrolls with `PgUp`/`PgDn`; `Home` jumps to the start of the branch. |
| **Canvas** (top of transcript) | Appears when a scene draws something; `v` collapses it. |
| **Panels** (right) | Stacked panels from mechanics: inventory, stats, map (automap), party, journal. `Tab` focuses them; each has a hotkey; `]` hides the whole column. |
| **Input bar** | The current input mode glyph, then text. Shows "waiting for 2 players" or a round timer in multiplayer. |
| **Status bar** | Model · context used/limit · last latency (and cost for API models) · key hints. |

- **Below 80 columns**, panels move to a tab strip under the header (`1..5` switches).
  **Below 60 columns**, panels are reachable only by hotkey, as overlays.
- **Choices** appear as numbered lines in the transcript. Press `1`–`9`, or keep typing
  freely.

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
│ [ Do ▾ ]  type here…                                       [ Send ]  ⟲ ⇆ │
└──────────────────────────────────────────────────────────────────────────┘
```

- The same regions as the TUI. The canvas is larger and shows real images.
- Choices are buttons. Checks show the odds on the button, then an animated dice roll.
- `⟲` is Retry and `⇆` is Alternatives, next to the input.
- Panels collapse individually. On narrow windows, the panel column becomes a drawer.
- Optional **portraits**: if a character doc has an image, it is shown next to that
  speaker's lines.

### 5.3 Multiplayer differences

- **Shared view:** one transcript. Other players' inputs show their names
  (`Ben > search the desk`). In `round` turns, the input bar shows who has submitted
  (`Ana ✔ Ben … Chloé ✔`). Submitted actions stay hidden until the round resolves.
- **Private view:** your transcript shows only your story. A small **Party** panel shows
  who's online and where their character is (if your character would know). Party chat
  (if enabled) opens with `Tab` into a chat line, separate from the story.
- **GM** (in `gm` turns): a **Pending** panel shows the drafted narration with
  **Approve**, **Edit** and **Regenerate**, before players see it.

## 6. Overlays

All overlays open over the game screen and close with `Esc`.

| # | Overlay | Opens with | Purpose |
|---|---|---|---|
| 6.1 | **Pause menu** | `Esc` | Resume · Save · Load · Settings · Transcript export · Quit to menu |
| 6.2 | **Command palette** | `Ctrl+K` | Fuzzy search over every action and meta command, with its key shown |
| 6.3 | **Context editor** | `F2` (context mode) | Pick an agent; see each layer with its token count; edit layers inline; reset to automatic |
| 6.4 | **Diff review** | Automatic in author mode | Per-file diff of proposed changes; accept or reject each hunk or all; `e` edits before accepting |
| 6.5 | **Branches** | `F4` | A tree of the story; each node shows the turn and its first line; Enter switches; `n` names a branch |
| 6.6 | **Journal** | `j` | Handouts, quests/beats revealed, canon facts, hints used |
| 6.7 | **Minigame** | Started by the game | Takes the canvas and input until it ends; its own key help in the footer |
| 6.8 | **Help** | `F1` or `?` on empty input | Keys, input modes, current scenario's commands |
| 6.9 | **Debug** | `F12` (debug mode) | State tree, event log, mixin chains, raw prompts and replies per agent |

## 7. Keybindings (defaults, all rebindable)

| Key | Action |
|---|---|
| `Enter` | Send input |
| `Tab` | Cycle input mode (Do → Say → Story → Ask) |
| `Shift+Tab` | Cycle focus: input → transcript → panels |
| `Ctrl+K` | Command palette |
| `Ctrl+R` | Retry last narration |
| `←` / `→` (transcript focus, last narration) | Previous / next alternative |
| `Ctrl+Enter` (empty input) | Continue |
| `Ctrl+Z` | Undo one turn |
| `e` (transcript focus) | Edit selected line |
| `1`–`9` | Pick a choice |
| `↑` / `↓` (input) | Input history |
| `PgUp` / `PgDn` | Scroll the transcript |
| `i` `m` `j` `p` | Inventory · Map · Journal · Party (when input is empty) |
| `]` | Show or hide the panel column |
| `v` | Show or hide the canvas |
| `F1` | Help |
| `F2` | Context editor (context mode) |
| `F4` | Branches |
| `F5` | Playtest (Create screen) |
| `F12` | Debug overlay (debug mode) |
| `Esc` | Close the overlay, or open the pause menu |

Single-letter keys work only when the input line is empty, so typing is never hijacked.
In Godot, the same shortcuts apply, and every action is also a button or a menu item.

## 8. Accessibility

- **Screen-reader mode (TUI):** a linear layout with no borders, no panels beside the
  transcript, and no cursor tricks. Panels are read on demand (`i`, `m`...). New
  narration is announced as plain lines. Turned on by `--screen-reader` or in Settings.
- **Godot:** all controls have accessible names. Narration can be read by the OS screen
  reader. The UI scales from 75 % to 200 %.
- **Colour:** never the only signal (names, glyphs and labels are always shown). The
  high-contrast theme meets WCAG AA contrast.
- **Motion:** "Reduce motion" disables streaming animation, dice animation and
  transitions.
- **Time pressure:** round timers can be turned off per player, or set to "pause for
  me".
- **Maps:** the automap is also available as a text list of rooms and exits (`m` then
  `t`).

## 9. Sizes and scaling

| Frontend | Minimum | Designed for | Notes |
|---|---|---|---|
| TUI | 60×20 | 80×24 and up | Panels collapse to tabs below 80 columns, and to overlays below 60 |
| Godot | 1024×600 | 1280×720 and up | UI scale setting; panels become a drawer below 1100 px wide |

## 10. Acceptance checks for the UI

- Every screen in §4 is reachable by keyboard alone, in both frontends.
- Every action in §7 also appears in the command palette.
- TUI snapshot tests cover each screen at 80×24 and 160×48, plus screen-reader mode.
- Godot headless tests open each screen and verify it renders the same protocol state as
  the TUI snapshot.
