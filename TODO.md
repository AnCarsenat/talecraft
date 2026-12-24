# TODO / Roadmap

Each item is a `feat:` (or `chore:`/`test:`) sized for one PR. Check items off in the PR
that completes them. Milestones are ordered; items inside a milestone mostly are too.

## M0 — Foundations
- [x] chore: Cargo workspace skeleton (`crates/talecraft-{core,protocol,ai,script,tui,godot,cli}`), `rust-toolchain.toml`, `rustfmt.toml`, clippy lints in `[workspace.lints]`
- [x] chore: `cargo-deny` config (licenses, advisories, bans, sources)
- [x] chore: `scripts/gauntlet.sh` + CI workflow running it on every PR
- [x] feat(godot): hide pictures (F3, the × on one, More), as in the terminal
- [x] ci: macOS builds in a workflow of their own (`macos.yml`), so pull requests don't wait for a macOS machine
- [x] chore: nightly builds (test + build on Linux, macOS, Windows; rolling `nightly` pre-release with SHA256SUMS)
- [x] chore: one-line installer (`install.sh`: nightly binary, checksum-verified, into ~/.local/bin; cargo fallback)
- [x] feat: `talecraft menu [--remove]`: start menu entry for the terminal version (Linux); the installer adds it
- [ ] chore: Windows installer (`install.ps1`)
- [ ] chore: lint workflow files (`actionlint`) in the gauntlet
- [ ] chore: branch protection on `main`, PR template, issue templates
- [x] docs: ADR folder (`docs/adr/`) + ADR-0001 "Rust workspace, embedded core, serde protocol"

## M1 — Core engine (no AI)
- [x] feat: state store (JSON tree, JSON Pointer paths, reversible changes, snapshot via serde)
- [x] feat: append-only event log as a branch tree + undo/rewind + branch switching (`Game`)
- [x] fix: loading restores the story on screen and the choices; undo is autosaved; a new game or a load keeps the last autosave as `previous`; `talecraft continue`
- [x] feat: crash-safe autosave every turn; named saves with recap (`/save`, `/load`); Continue and Load game in the menu
- [ ] feat: save thumbnails (with images, M11)
- [x] feat: scenario folder discovery (`*.md` docs, `*.lua` scripts, `*.walk` tests, `cover.*`, everything else is an asset; `.`/`_`/`.talecraftignore` skipped)
- [x] feat: `check` finds worlds that can't be played as written: start room, dangling exits, undescribed items, typos, unreachable rooms
- [x] feat: `talecraft check <scenario>`: report docs, scripts, assets and errors (first usable command)
- [x] feat: optional `scenario.toml` manifest with defaults; validation errors that point to file:line (`[scenario]` parsed; other sections kept raw until their milestones)
- [x] feat: doc parsing: frontmatter (`kind`, `audience`, `load`, `keys`, `when`, `for`, `priority`, `data`), kind guessing from path
- [x] feat: seed state from doc `data:` blocks (deep merge into `/world`, clashes reported with both docs)
- [ ] feat: doc index for on-demand docs (`doc.list`, `doc.read`, `doc.search`; BM25 first, embeddings later)
- [ ] feat: asset registry (path, mime, hash, alt text from docs)
- [ ] feat: `extends` (scenario inheritance, later wins)
- [x] feat: mechanic interface, first cut (Rust `Mechanic` trait: commands; tools, hooks, panels and context snippets come with their milestones)
- [x] feat: standard mechanics: `rooms`, `inventory`, `flags` (rooms/items in `/world`, inventory per player)
- [x] feat: world commands with synonyms and noun matching: look, go + directions, take, drop, inventory, examine, light, extinguish
- [x] docs: how it works, and the Lua library, with tested examples (`docs/HOW-IT-WORKS.md`, `docs/SCRIPTING.md`, `talecraft docs`)
- [x] feat: walkthroughs can run the narrator's tools (`> !raise_alarm smoke`)
- [x] feat: every world command is a script in the scenario's folder; the game has none and adds none (`talecraft rules`)
- [x] feat: `/actions`: the scenario's own commands and what can be done here; named when a game starts
- [x] feat: exits named after places (`/go to the bridge`), destinations shown, `/travel` guarded like `/go`
- [x] feat: exits in words: `ways` text per exit, a sentence instead of `Exits:`, `/exits`, check warns when a description promises a missing way
- [x] feat: IF conveniences: `x`/`i`/`l`/`n,s,e,w,u,d`/`g`, pronouns, disambiguation answers
- [x] feat: IF conveniences: `all`/`except` (item by item), `/oops`
- [x] feat: input prefix parser in the core: none (say/do), `/` command, `@` direct agent, `?` ask, `~` narrate, `#` table chat, `\` escape
- [x] feat: say/do classification: cheap rules (quotes, first-person verbs, reply-to-question), narrator decides the rest in the same call
- [x] feat: `/travel` with route finding over visited rooms (and completion of visited places)
- [x] feat: autocompletion (`Game::complete`): commands, their arguments (items, exits), agents; Claude Code–style menu in the TUI
- [ ] feat: completion of player names (multiplayer)
- [x] feat: walkthrough tests (`*.walk`) + `talecraft test`
- [x] feat: `talecraft play` in the terminal (commands only until the narrator lands)
- [x] feat: scenario library: bundled examples unpacked to the data folder, your own in `scenarios/`, `talecraft play <name>` from anywhere, `talecraft list`
- [x] feat: meta commands: `/help`, `/undo`, `/rewind`, `/again`, `/quit`
- [ ] feat: meta commands: `/mode`, `/context`
- [x] feat: seeded RNG in the state + `/roll` + `ctx.roll` (undo rewinds the dice)

## M2 — Protocol
- [ ] feat: protocol message types in `talecraft-protocol` (serde) + generated `protocol/schema.json` (schemars)
- [ ] feat: player ids, speaker and per-line visibility in messages from day one (multiplayer-ready even when solo)
- [ ] feat: asset transfer (`asset.offer`, `asset.get`, hash cache)
- [ ] feat: in-process transport (tokio channels)
- [ ] feat: WebSocket transport (`talecraft serve`, tokio-tungstenite)
- [ ] test: protocol conformance suite, reusable by any frontend

## M3 — AI layer
- [x] feat: provider layer over `reqwest`: chat with tools (streaming and capability probe later)
- [x] feat: providers: OpenAI-compatible with presets (Ollama, LM Studio, llama.cpp, KoboldCpp, OpenAI, OpenRouter, Gemini, Groq)
- [x] feat: `talecraft models <provider>` lists models live (OpenRouter free ones marked)
- [x] feat: `claude_code` provider: Claude through the user's installed Claude Code (`claude -p`), no API key
- [x] feat: one Claude Code session per game: one running process, each turn sends only what is new (faster than `--resume`, same cache)
- [x] fix: undone turns leave the narrator's memory
- [ ] feat: pick the Claude Code session up again after quitting (now: from the recent transcript)
- [x] feat: `talecraft setup`: pick provider, key (hidden, checked before storing), model; writes the default profile
- [x] feat: the same setup in the TUI Settings screen (hosted providers listed; steps out for the prompts)
- [ ] feat: key and model prompts drawn inside the TUI instead of stepping out
- [ ] test: drive the TUI in a pseudo-terminal in the gauntlet (menus, settings, suspend and resume)
- [x] feat: provider: Anthropic (native Messages API: raw block replay, grouped tool results, effort, refusal fallbacks, caching, retries)
- [x] feat: mock provider (scripted replies, records requests) for tests
- [x] feat: config file + profiles + keys from env (never written to disk by us)
- [x] feat: keys from the OS keyring (`talecraft key set|remove|status`; env var wins)
- [ ] feat: tool registry with JSON schemas, validation, permissions per mode
- [x] feat: JSON-in-text tool fallback for models without native tool calling (`tools = auto|native|text`; auto switches on refusal)
- [x] feat: retry a malformed text tool call with a correction message
- [x] feat: games run from the user's folder; examples copied on first play; `!edit` and `!reload` mid-game
- [ ] feat: online scenario catalog in the browser (`/import <git url|zip>`), and "reset to the original" for copied examples
- [x] feat: `!tool`: run the narrator's tools by hand
- [x] feat: `!` developer commands: usage, logs, state, history, paths, open folders
- [x] feat: directed stories: `offer_choices` tool, `/choices on|off`, numbers pick
- [x] feat: choices as buttons in the Godot client
- [ ] feat: odds shown on choices
- [x] feat: `/model`: switch the narrator's profile or provider mid-game, keeping the story
- [x] feat: `@` is the director: anything goes (a one-line warning at most); `edit_state` tool, undoable
- [ ] feat: scenario option to lock the director (`director = false`) and multiplayer host-only `@`
- [ ] feat: context builder with named layers + per-layer token budgets
- [x] feat: rolling summary: notes of older turns, kept in the log (`/context` shows them)
- [ ] feat: edit the notes; `memory.add` journal
- [x] feat: `lore` layer: keyword-triggered docs (`load: keys`), in the per-turn message
- [x] feat: `/context` shows what the narrator receives, per layer, with token estimates
- [x] feat: narrator tools `doc_search` and `doc_read` (word scoring; BM25 or embeddings later)
- [x] feat: `steer` layer + `/steer`
- [x] feat: `/retry [how]` (`Ctrl+R`) tells the last turn again, `/alt` switches between versions
- [x] feat: `/continue`
- [ ] feat: story control: edit, branch switch
- [x] feat: `/recap`
- [x] feat: transcript export (`/transcript md|html`)
- [ ] feat: recap on load
- [x] feat: input routing (meta, then command, then narrator)
- [ ] feat: main agent context layers (SPEC §14); sub-agent context (agent doc, `sees`, memory, task)

## M4 — TUI (ratatui), per docs/UI.md
- [ ] feat: app shell, screen router, theme system (`dusk`, `parchment`, `terminal`, `high-contrast`)
- [x] feat: first-run screen and Settings → narrator: detect local servers and their models, write the profile, stand-in narrator, API help
- [ ] feat: test the connection with one short prompt before saving
- [x] feat: main menu (UI.md §4.2) and library (§4.3) with the shared input line; `talecraft` opens the menu, `/menu` returns to it
- [ ] feat: new game setup, load game, settings screens
- [x] feat: game screen: transcript (wrapped, scrollable), Location/Inventory panels from the core, input line with live prefix hint, status bar; `talecraft play` opens it in a terminal (`--plain` for line mode)
- [x] feat: input editing: Ctrl+Backspace (a word), Shift+Enter (a new line), Ctrl+arrows
- [x] feat: paste several lines at once into the input (bracketed paste; the Godot box grows with them)
- [x] feat: touchpad and wheel scrolling; resizing redraws at once
- [x] feat: streaming narration: text appears as it is written, `Esc` stops a turn
- [ ] feat: streaming in line mode (`--plain`) and the Godot client
- [ ] feat: canvas: text + grid layers
- [ ] feat: image layer via `ratatui-image` (kitty/sixel, then half-blocks, then alt text)
- [ ] feat: one input line on every screen with live prefix hint + tint; command palette (`Ctrl+K`); choices by number; shortcuts run typed commands; keybinding config
- [ ] feat: overlays: pause, help, branches (`F4`), journal, debug (`F12`)
- [ ] feat: responsive layout (tabs below 80 cols, overlays below 60)
- [ ] feat: screen-reader mode (`--screen-reader`)
- [ ] feat: context mode editor (`F2`), diff review dialog for author mode
- [x] test: `insta` snapshot tests (ratatui `TestBackend`) at 80×24, 160×48 and 60×20

## M5 — Godot client
- [x] feat: `talecraft-godot` GDExtension (gdext) linking the core (`TalecraftCore`: version, input placeholder)
- [x] feat: the game session as a crate for every frontend (`talecraft-session`), with a worker thread that speaks JSON
- [x] feat(godot): Tab and F6 go from part to part of the game screen; arrows inside each
- [x] fix(godot): closing the window ends the game properly (no crash on exit)
- [x] fix: tool results a model makes up are never shown
- [x] fix(godot): denser on a computer; who gives way to whom is written down (UI.md §5.2)
- [x] fix: pictures are drawn in the background; working one out can be stopped
- [x] feat: art direction per game (one style, kept looks); Pollinations key and models
- [x] fix: pictures beside a script's screen, never cropped or shown twice, sized to the window (both clients)
- [x] feat: the Godot client is made for the keyboard on a computer: selection, search, palette, key hints
- [x] feat: playable Godot client: menu, stories, saves, improvise, narrator setup, game, look; streaming and stop
- [x] feat: phone layout: one column, actions to tap, panels that slide in, notches and keyboard
- [x] feat: Godot 4 project in `godot/` loading the extension, first screen, headless tests in the gauntlet
- [x] chore: AppImage for the Godot client; adds itself to the start menu on run (`scripts/build-appimage.sh`, nightly)
- [ ] feat: optional WebSocket mode for a remote core
- [x] feat: Android app (arm64), built nightly and started in an emulator
- [ ] chore: a lasting key to sign the Android app with, so updates keep games
- [ ] feat: iPhone app (needs a Mac and an Apple developer account)
- [ ] feat: share scenarios and saves between a phone and a computer
- [ ] chore: Windows and macOS Godot client builds
- [ ] feat: the other screens from docs/UI.md §4 (lobby, join, create, all settings)
- [ ] feat: game screen: canvas, odds on choices, portraits, collapsing panels
- [ ] feat: dice roll animation, reduce-motion, UI scale, gamepad navigation
- [ ] feat: render text, grid, image and sprite layers
- [ ] feat: context editor + diff review
- [ ] feat: optional per-scenario theme
- [ ] test: headless Godot run (`godot --headless`) against the protocol conformance suite
- [ ] chore: CI builds the GDExtension for Linux, Windows, macOS

## M6 — Authoring & modes
- [ ] feat: `author` mode: scenario tools (`scenario.edit_doc`, `scenario.edit_script`, `scenario.add_asset`)
- [ ] feat: diff proposal, accept, reject flow; edits saved as snapshots
- [ ] feat: hot reload of scenario files
- [ ] feat: `debug` mode: state inspector, event log viewer, raw prompt viewer per agent, `/debug mixins <target>`
- [ ] feat: scenario mode locks (`[modes] allowed = [...]`)
- [x] feat: + New scenario: made in the game screen by saying what it should be, any kind of game (replaces Improvise)
- [x] feat: `/illustrate` draws from the context: the last n messages, or the scene
- [x] feat: after `!claude` and `!reload` the game shows what changed (`!changes`: line by line)
- [x] feat: `!claude` and `talecraft claude`: work on a scenario in Claude Code
- [x] feat: scripts can have a screen with keys and a clock (`tc.screen`), in the terminal and Godot
- [x] feat: a scenario made in a game is saved whole: world, notes, scripts, title (`save_scenario`, `!keep`)
- [x] feat: Improvise writes mechanics too: guards, locks, danger, tools for the narrator (tried before they are written)
- [x] feat: Improvise: no scenario, the narrator builds one (`create_scenario`, checked, written as a normal folder)
- [ ] feat: `talecraft new <name> --level N` scaffolder
- [ ] feat: Create workspace screen (file tree, editor or `$EDITOR`, live checks, author bar, playtest)

## M7 — Scripts, mixins & minigames
- [x] feat: Lua runtime (`mlua`, Lua 5.4 vendored): sandbox (no io/os/load, 32 MiB, ~1M instructions per call), error isolation (a failing file is disabled, the game goes on)
- [x] feat: script API, first part: `tc.command`; `ctx.player/get/set/location/has/fail`
- [x] feat: `tc.tool`: scenario tools for the narrator (JSON Schema from `params`; changes undo with the story turn)
- [x] feat: script API for whole mechanics: `tc.on("turn")`, `tc.panel`, `tc.context`, `ctx.move_item`; `/wait`
- [ ] feat: script API: `tc.mechanic`, `tc.minigame`, more `tc.on` events, `tc.alias`; `ctx.emit`
- [x] feat: mixins on `command:` targets (`before`, `replace`, `after`), in load order
- [x] feat: mechanics written while playing: director `mechanic` tool (checked, undoable, saved), `!mechanics`, `!keep`
- [ ] feat: mixins on `tool:`, `mechanic:`, `minigame:`, `context:`, `panel:`, `agent:`; `append`, overrides, `priority`
- [ ] feat: mixin-only scenarios as mods via `extends`
- [ ] feat: built-ins: `stats`, `clock`, `journal`, `relationships`, `score`, `achievements`
- [x] feat: visible skill checks: narrator `skill_check` tool and `ctx.check` (always shown, undoable)
- [ ] feat: odds shown on choices before rolling; retryable vs one-shot checks
- [ ] feat: `canon` mechanic (`canon.add`, keyed canon in context)
- [ ] feat: `beats` docs + director nudging
- [x] feat: tiered `hints` docs + `/hint` (seen tiers in state: saved and undoable; completion of puzzle titles)
- [ ] feat: `/hint` with no hints docs asks the narrator for a nudge
- [ ] feat: minigame runner (pause main loop, own input mode + canvas, return `{outcome, data}`)
- [ ] feat: example minigames in Lua: lockpick (keys), riddle (text), dice duel (choice)
- [ ] feat: world tools: `room.create`, `npc.create`, `item.create` (author mode, or `allow_improvise`)

## M8 — Agent loop & sub-agents (like Claude Code)
- [x] feat: main agent turn loop as SPEC §10.2 (steps A–G), with `?`/`@`/`~` variants; `run_command` + `get_state` tools; one story turn = one undo step
- [x] feat: `talecraft play` narrated by a text profile (`--profile`, `--config`, `--show-tools`)
- [x] feat: per-turn model-call budget with a final no-tools narration call
- [ ] feat: token budget per turn and per session
- [ ] feat: tool activity lines in the transcript (`/tools on|off`)
- [x] feat: sub-agents: `kind: agent` docs (`name`, `description`, `speaks`, `tools`, `sees`), `agent_run(name, task)`, only when specified; isolated context, read-only tools, own memory, 3 runs per turn
- [ ] feat: sub-agent `profile` (a different model per agent)
- [ ] feat: `[agents] enable` / `allow_create`, `/agents enable <name>`, Settings → Agents
- [ ] feat: built-in sub-agents `referee` and `director` (off until enabled)
- [ ] feat: built-in `artist` sub-agent (off until enabled; prefers existing assets)
- [x] test: knowledge isolation (a sub-agent sees only its doc, `sees`, memory and task)

## M9 — MCP
- [x] feat: MCP client (`rmcp`): stdio servers from user config, tools offered as `mcp_<server>_<tool>`
- [ ] feat: MCP over HTTP
- [ ] feat: scenario `[mcp] wants` matching + one-time per-scenario user approval
- [ ] feat: MCP tools as `mcp.<server>.<tool>` under mode/agent allowlists; MCP resources readable as docs
- [ ] feat: `talecraft mcp serve` server: play/author tools and resources, filtered by mode; author edits still diffs
- [x] test: mock MCP server in tests (Python stdio fixture)
- [x] feat: `talecraft mcp add|list|remove` (checks the server starts before saving)
- [ ] chore: keep comments when writing the config (`toml_edit`)

## M10 — Playing with friends
- [ ] feat: session model: players, roles (`host`, `player`, `spectator`, `gm`), characters, seats + reconnect
- [ ] feat: `talecraft host` / `talecraft join` (WebSocket + TLS, short-lived join codes)
- [ ] feat: per-player render state and visibility filtering (whispers, perception, `ai` docs never sent)
- [ ] feat: views: `shared` (one table) and `private` (separate stories, per-player narration)
- [ ] feat: character creation from `character_template` docs
- [ ] feat: content preferences (lines & veils, merged anonymously), `/x` card
- [ ] feat: turn styles: `free` (batching window), `round` (with timer, optional vote), `gm` (human approves narration)
- [ ] feat: `/ooc`, `/w`, `/who`; party panel
- [ ] feat: host controls: mode changes, kick, per-session token/cost budget, rate limits
- [ ] feat: TUI + Godot lobby screens (host, join, pick character)
- [ ] test: leak tests (keys, hidden docs, whispers never reach other clients)

## M11 — Media
- [x] feat: image providers: pollinations (free, online) and AUTOMATIC1111/Forge (free, local), cached; `/images`, `/illustrate`, narrator `illustrate` tool
- [x] feat: pictures in the story (`/images inline`), closing them (Esc, F3)
- [ ] feat: pictures come back when a save is loaded
- [x] feat: images shown in the TUI: a scene box above the transcript (kitty/sixel/iTerm2 detected, half-block fallback, alt text when there's no room)
- [ ] feat: providers: ComfyUI, AUTOMATIC1111/Forge, OpenAI images, any image MCP server
- [ ] feat: generated images saved as session assets, with prompts stored for reproducibility
- [ ] feat: optional community Perchance adapter (off by default, ToS-respecting)
- [ ] feat: `sound.play` (Godot first, terminal bell / no-op in TUI)

## M12 — Example scenarios (one per level)
- [x] feat: `00-hello-cave` (one `story.md`)
- [x] feat: `01-lamp-and-key` (docs + `data:` frontmatter, dark rooms, hints, two walkthroughs)
- [x] feat: `02-locked-tower` (script commands, mixins, win flag, two walkthroughs)
- [x] feat: `03-night-heist` (Vex as a specified sub-agent, keyed lore, keypad script, `raise_alarm` narrator tool, hints, walkthroughs)
- [ ] feat: night-heist extras: stealth mechanic, lockpick minigame, images
- [ ] feat: `04-shared-campaign` (`extends` a base world, MCP dice, 2–4 players, round turns)
- [ ] test: replay test for each example with the mock provider

## Later / ideas
- [ ] Import SillyTavern Character Card V2 (PNG/JSON) as agent docs, and lorebooks as keyed docs
- [ ] Scenario import from git URL / zip in the Library
- [ ] Scenario sharing format (zip + manifest + signature)
- [ ] Voice narration via TTS providers
- [ ] Relay/matchmaking service for internet play without port forwarding
- [ ] "Living world" ticks: the main agent advancing NPCs between player inputs
