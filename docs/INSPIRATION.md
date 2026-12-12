# What similar games do well, and what Talecraft takes from them

Talecraft is not a clone of any of these. This document lists the **ideas** that
players already love in related games and tools, and where each one lands in
Talecraft's spec. When adding a feature, check here first: someone has probably already
solved it well.

## Claude Code (agentic coding tools)

| It does well | Talecraft adopts | Spec |
|---|---|---|
| **One agent with a tool loop**: call the model, run tools, feed back results, repeat until done | The main agent's turn loop, step by step | §10.2 |
| **Subagents** defined as markdown files with frontmatter (`name`, `description`, `tools`), used when their description matches | `kind: agent` docs with the same fields; run only when specified | §10.4–10.5 |
| **Permissions** per tool and mode | Tool allowlists per mode and agent | §13, §17 |
| Shows its **tool use** as compact lines | `⚙ inventory.add lamp` lines (`/tools on`) | §10.2 |
| A transparent context you can inspect | `/context` with per-layer token counts | §14 |

## Classic parser interactive fiction (Zork, Infocom, Inform 7 games)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| A terse, forgiving parser: `x` for examine, `n/s/e/w`, `g` for again, `take all`, pronouns (`it`, `them`), `oops` to fix a typo | The same verbs and shortcuts as `/` commands (`/x`, `/n`, `/g`, `/take all`) | §8.1 |
| Disambiguation ("Which key do you mean, the brass key or the iron key?") instead of guessing | The parser asks, and the answer is a single word | §8.1 |
| `undo` is always available | Undo, plus a full branch tree | §9 |
| Atmosphere from a few precise words | Style docs plus a "brevity" setting per scenario | §5.4 |
| Score and a sense of progress | Optional `score` and `achievements` mechanics | §6.2 |
| Invisiclues: progressive hint booklets that spoil only as much as you ask | Tiered `kind: hints` docs and `/hint` | §11.3 |
| Feelies: maps and letters packed in the box | `kind: handout` docs and assets in the player Journal | §5.1 |
| `test me` scripts that replay a walkthrough | `*.walk` walkthrough tests in the scenario folder | §5.5 |
| Transcripts you can save and share | `/transcript` exports Markdown or HTML | §9 |
| Screen-reader friendly by nature (the IF community cares about this) | A linear accessibility mode in the TUI, accessible labels in Godot | UI.md §8 |

## AI story games (AI Dungeon, NovelAI, KoboldAI / KoboldCpp)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| **Input modes**: *Do*, *Say*, *Story* (write narration yourself) | No mode switching: plain text is say or do, decided by context. Prefixes for the rest: `/` command, `@` direct the AI, `?` ask, `~` narrate | §8 |
| **Retry / Continue / Erase / Edit** on any AI output | `/retry`, `/continue`, `/undo`, `/edit` | §9 |
| **World info / lorebook / story cards**: entries injected only when their keywords appear | `load: keys` docs with `keys: [...]` | §5.1, §14 |
| **Memory** (always-on facts) and **Author's note** (a short steer near the end of the prompt) | The `memory` layer and the `steer` layer, which players can edit in play (`/steer`) | §9, §14 |
| **Context viewer** with token counts | `/context` with per-layer token counts | §14 |
| Branching history (undo/redo tree) | Story branches you can browse and switch | §9 |
| Scenario prompts like "Enter your character's name" | `kind: character_template` docs drive character creation | §5.1 |
| Local-first (KoboldCpp) | Local providers are first-class | §15 |

What they do poorly, and Talecraft fixes: the model forgets inventory and invents rules.
That's why game state is engine-owned (§2).

## AI chat front-ends (SillyTavern)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| **Swipes**: generate alternative replies and pick one | `/alt` (`Alt+←`/`Alt+→`) | §9 |
| **Group chats** with several characters, each with its own card | Multiple agents with `kind: agent` docs | §10 |
| **Character cards** (PNG with embedded JSON, a widely shared format) | Import Character Card V2 as agent docs (later) | TODO |
| Extensions ecosystem | Scripts, mixins and MCP | §6, §16 |
| Visible token and cost usage | Status bar token/cost meter | UI.md §5 |

## AI game masters and narrative platforms (Hidden Door, Friends & Fables, AI Roguelite)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| The AI stays **on canon** for an authored world | Docs as canon, plus a `canon` ledger that records improvised facts so they stay true | §11.2 |
| Story structure without rails: the AI knows where the plot could go | `kind: beats` docs the director steers toward | §11.1 |
| **Real character sheets, dice and stats** for groups | `stats`, `dice`, `party` mechanics, character creation | §6.2, §12 |
| AI-generated items and enemies that still obey game rules | `allow_improvise` world tools, validated by mechanics and mixins | §13 |
| Play with friends | Host/join, shared or private views | §12 |
| Content settings | A rating per scenario plus player content preferences | §11.4 |

## RPGs with visible checks (Disco Elysium, Baldur's Gate 3)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| Showing the **odds** before you try, then the roll and modifiers | `checks = "visible"`: the choice shows the chance; the roll animates in Godot and prints in the TUI | §11.5 |
| Retryable vs one-shot checks | `retry = true/false` per check | §11.5 |
| Skills as **inner voices** that comment on scenes | Possible as small agents (`kind: agent`, `speaks: aside`) | §10 |

## Choice-based IF (inkle's *80 Days* and *Sorcery!*, Twine)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| Choices woven into the prose, clean and readable | `choice.offer` renders as inline numbered choices; typing is always still allowed | §8 |
| Low-barrier authoring (Twine) | Level 0 is one markdown file | §7 |

## Tabletop RPGs and virtual tabletops (Roll20, Foundry VTT, tabletop culture)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| **Session zero**, **Lines & Veils**, the **X-card** | Content preferences in the lobby; `/x` rewinds or skips the last beat for everyone, anonymously | §11.4 |
| Handouts, GM-only notes, whispers | Handouts, `audience` on docs, whispers | §5.1, §12 |
| A shared dice log | Checks print to the shared log (shared view) or the roller's own log (private view) | §12.3 |
| Per-player permissions | Roles | §12.1 |

## MUDs and MUD clients (Mudlet and others)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| An **automapper** built as you explore | The map panel draws itself from the `rooms` mechanic | UI.md §5 |
| Triggers, aliases and Lua scripting | Scripts, mixins, `tc.on` hooks, user aliases | §6 |
| Many players in one world | Multiplayer sessions | §12 |

## Party games (Jackbox)

| They do well | Talecraft adopts | Spec |
|---|---|---|
| Joining with a short **room code**, no accounts | Join codes like `K7-QX` | §12.4 |
| A lobby with a clear "everyone's in, start" moment | Lobby with ready checks | UI.md §4.5 |
