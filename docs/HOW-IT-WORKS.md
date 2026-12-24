# How Talecraft works

Talecraft plays games made of words. It has two halves:

- **The game** knows the facts: where you are, who likes you, how many points you have. It
  follows rules, the same way every time.
- **The narrator** is an AI. It tells the story, plays every character, and decides what your
  words mean.

The narrator can't change a fact by saying so. It has to ask the game, with the same commands
you can type. If the game says the door is locked, the story says so too. You, as the
**director**, can overrule both.

**On this page:** [Starting](#starting) · [What you type](#what-you-type) · [What happens in a turn](#what-happens-in-a-turn) ·
[Commands](#commands) · [Being the director](#being-the-director) · [Undo and saves](#undo-and-saves) ·
[The narrator](#the-narrator) · [Scenarios](#scenarios) · [Testing a scenario](#testing-a-scenario) ·
[Where things are](#where-things-are) · [What leaves your computer](#what-leaves-your-computer)

Other guides: [Scripting in Lua](SCRIPTING.md), for rules of your own. The full design, also
of what isn't built yet, is in the [spec](SPEC.md).

## Starting

**New game** lists the scenarios you have. The first entry is **+ New scenario**: it opens an empty
game, and you say what it should be. *"A dating sim where everyone is a lighthouse."* *"Chess, but
rude."* One word or a whole design. The narrator makes it and you play it in the same place. What
you type can be a move, or change the game itself ("harder", "show it as a table"). There is no set
kind of game. What counts, like points or turns, becomes a real rule that the narrator can't talk
its way around.

The narrator saves it as a scenario once it stands, with its world, rules and notes. `!keep` does
that too, at any time: new games of it begin the way it is then.

## What you type

Everything goes through one line. Its first character says what it is:

| You type | It is | Takes time |
|---|---|---|
| `I duck behind the crates` | What you say or do. The narrator tells which from the scene. | yes |
| `~ The storm gets worse.` | Narration of your own. | yes |
| `/take lamp` | A **command** to the game. Exact, and no AI involved. | if it changes something |
| `@ make it start raining` | The **director** speaking: it happens. | no |
| `? who was Marla again` | A question to the narrator. Changes nothing. | no |
| `!usage` | Tools for you and for scenario authors. `!help` lists them. | no |

`Shift+Enter` starts a new line, `Tab` completes, `↑` brings back earlier lines, and `F1` is
help. Pasted text stays together until you press `Enter`.

## What happens in a turn

You type *"I take the lamp and go north"*:

1. The narrator gets your line, together with the **situation** as the game sees it: the room,
   its ways out, what you carry, and whatever the scenario's rules add ("The player is badly
   wounded").
2. It asks the game to do things: `/take lamp`, then `/go north`. Each is checked by the rules.
   A guard may refuse.
3. It may use other tools: roll a visible skill check, read the scenario's notes, offer you
   choices, draw a picture, or run something of the scenario's own, like `raise_alarm`.
   (`--show-tools` shows all this as it happens.)
4. It tells you what happened, based on what the game answered.
5. **Time passes:** the scenario's clocks run. Hunger grows, water rises, wounds heal.
6. The whole turn is saved as one step, which `/undo` takes back.

The story appears while it is being written. `Esc` stops it: then the turn never happened.

Without a narrator, everything with a `/` still works.

## Commands

**Every command in the story comes from the scenario.** Its folder holds scripts, and each
script defines commands. The game has none of its own, and never adds one because a world
happens to have a lamp in it. `/actions` shows what the scenario has, and what you can do
where you are.

Most scenarios have copies of these **standard rules**:

| Script | Commands |
|---|---|
| `scripts/rooms.lua` | `/look`, `/exits`, `/go`, `/travel` |
| `scripts/inventory.lua` | `/inventory`, `/take`, `/drop`, `/examine` |
| `scripts/light.lua` | `/light`, `/extinguish` |
| `scripts/time.lua` | `/wait` |

Open one, and you see exactly how `/take` works there. Change it, and it works differently.
Delete it, and it's gone. Others are unique to a scenario: `/unlock`, `/cast`, `/buy`...

A scenario without scripts is a pure story: you just say what you do.

`/go` takes a direction or a place: `/go north`, `/go to the bridge`, `/n`. `/travel` walks back
to a place you know, step by step, so a guard on the way still stops you.

Commands of the game itself are always there:

| | |
|---|---|
| `/undo`, `/rewind 3`, `/again` | Take back the last turn, the last three, or repeat the last command. |
| `/retry`, `/retry darker, and shorter` | Have the last turn told again. The world goes back first. |
| `/alt` | Switch between the versions of that turn. |
| `/save before-the-hall`, `/load` | Save and load. |
| `/choices on` | The narrator ends each turn with numbered choices. |
| `/model` | Switch to another AI model; the story goes on. |
| `/continue`, `/continue until morning` | The story goes on without you doing anything. `Ctrl+Enter` on an empty line does it too. |
| `/steer slower, more weather` | The narrator keeps it in mind from now on. `/steer off` ends it. |
| `/recap` | What happened so far, in short. |
| `/transcript`, `/transcript html` | Write the story into a file to read or share, as text or a web page. |
| `/illustrate`, `/illustrate last 12`, `/illustrate scene`, `/illustrate a red door` | Draw what just happened, the last 12 messages, where you are, or what you say. |
| `/illustrate style`, `/illustrate style ink and watercolour` | How this game's pictures look; change it. |
| `/roll 2d6`, `/hint`, `/help` | Dice, hints, every command. |

## Being the director

`@` is you, outside the story. **Your word is final**, also over the scenario's own rules:

- `@ give me a lantern`: it's in your hands, for real.
- `@ it's winter from now on`: rooms change.
- `@ the guard wants a bribe`, `@ add hunger`, `@ let me cast spells`: the narrator writes a
  **mechanic**, a new rule that the game enforces from then on. A mechanic can add commands,
  boxes beside the story, and things that happen over time. It's checked before it counts.

All of it can be undone and is saved with your game. `!mechanics` lists the mechanics, and
`!keep` puts them into the scenario, so that new games have them too.

## Undo and saves

Every turn is logged with exactly what it changed. So `/undo` is precise, goes back as far as you
like, and the narrator forgets what you take back.

- The game saves itself after every turn and every undo. **Continue** in the menu, or
  `talecraft continue`, goes on where you left off, with the whole story on screen.
- `/save name` keeps a moment, and `/load name` returns to it.
- Starting over, or going on from an older save, keeps your last game as `previous`, and the ones
  before it as `previous-2`, `previous-3` and so on.

## The narrator

Any of these can narrate. `talecraft setup` helps you choose, and `/model` switches while playing.

| | |
|---|---|
| **Claude Code** | Uses your Claude plan; no API key. One session runs for the whole game, so the narrator remembers all of it and answers faster. |
| **A model on your computer** | Ollama, LM Studio, llama.cpp, KoboldCpp. Free and private. |
| **An online service** | Anthropic, OpenAI, OpenRouter (some models are free), Gemini, Groq. Needs a key, which is kept in your system's keyring. |

The narrator remembers the last 12 to 24 turns word for word, notes it keeps of what came before,
and everything the game knows. The notes are saved with the game, so a long story goes on where it
was, also with another narrator. Every 12 turns or so, the narrator takes a moment longer to write
them. `/context` shows them and all else it is sent, and `/recap` tells you what happened so far.

Characters are played by the narrator, unless the scenario gives one a mind of their own (an
*agent*, below).

## Scenarios

A scenario is a folder. One text file is enough:

```markdown
# Hello, cave

You wake on cold stone at the mouth of a cave.

**Tone:** quiet and eerie. Short paragraphs.
```

Add what you need:

| File | What it gives |
|---|---|
| `*.md` | What the narrator knows: story, places, people, tone. |
| the part between `---` lines, under `data:` | The world's facts: rooms, items, flags. |
| `scripts/*.lua` | Every rule and command. See [Scripting](SCRIPTING.md). |
| `hints.md` | Hints for `/hint`, gentle first. |
| `scenario.toml` | Title, summary and tags for the library. |
| `tests/*.walk` | Walkthroughs that prove it can be played. |

### The world

```markdown
---
data:
  start: gate
  rooms:
    gate:
      name: The old gate
      desc: Ivy holds it together.
      exits: { garden: garden, road: road }
      ways:
        garden: through the gate, into the garden
        road: back to the road
      items: [lantern]
    garden:
      name: The garden
      desc: Something moves between the hedges.
      exits: { gate: gate }
      dark: true
    road: { name: The road, exits: { gate: gate } }
  items:
    lantern: { name: iron lantern, aliases: [lamp], desc: Half full., light: true, lit: false }
  flags: { gardener_awake: false }
---
# The old gate

The gardener sleeps in the shed. He knows where the key is, but he is proud: he has to be
asked nicely.
```

- **Exits** are named after where they lead (`garden`), or after directions (`north`) where finding
  the way is part of the game. `ways` says how each looks: "You can go through the gate, into
  the garden; or back to the road."
- A **dark** room shows nothing without a light that is lit.
- `portable: false` is for things that can't be carried.
- **Flags** are facts of your own, for scripts.
- The text below is for the narrator only. Put secrets there.
- Several files can each add to the world: they are merged.

### The rules

A world is only facts. What players can do with it is up to the scenario's scripts. Start with
the standard ones:

```sh
talecraft rules                                  # what there is
talecraft rules add my-scenario rooms inventory  # copies them into scripts/
```

They are yours from then on. `talecraft check` says when your world has something, like items,
that no script has commands for.

### When the narrator reads a file

Short files are always in its mind. With many, or long ones, say when at the top of the file:

| | |
|---|---|
| `keys: [gardener, shed]` | Only when one of these words came up in the story. |
| `load: on_demand` | The narrator sees the title, and reads the file when it matters. |
| `kind: notes` | Never: these are for you. |
| `audience: players` | Never: not for the narrator. |

(`when`, `for` and `priority` are accepted but have no effect yet.)

### A character with a mind of their own

```markdown
---
kind: agent
name: vex
description: Plays Vex, the smuggler. Use it for every line Vex says.
speaks: direct
sees: [characters/vex.md]
---
You are Vex, a smuggler. Short, dry sentences. You don't know the vault code.
```

The narrator hands Vex's part to a second AI that only knows what is in `sees`. So Vex can't
give away what Vex doesn't know.

### Changing a scenario while you play

You always play your own copy. `!edit story.md` opens a file, `!reload` brings the changes into
the running game, and `!open scenario` shows the folder.

Don't want to write one? [Say what it should be](#starting). Or open it in Claude Code with `!claude`
(`!claude add a dragon`): when you come back, its changes are in your game, and the game
tells you what they are.

## Testing a scenario

- `talecraft check my-scenario` finds mistakes: exits to nowhere, items nobody described, typos,
  broken scripts.
- A **walkthrough** plays it and checks what happens, without any AI:

  ```
  # tests/solution.walk
  > /take lantern
  > /light lantern
  > /go to the garden
  expect room is garden
  expect inventory has lantern
  expect output contains "hedges"
  ```

  `talecraft test my-scenario` runs them. You can also check `expect inventory lacks <item>`,
  `expect flag <name> is <value>` and `expect state <path> is <value>`, and run a tool of the
  narrator's: `> !raise_alarm smoke`.

## Where things are

| | Linux |
|---|---|
| Scenarios | `~/.local/share/talecraft/scenarios/` |
| Saves | `~/.local/share/talecraft/saves/` |
| Pictures | `~/.local/share/talecraft/images/` |
| Settings | `~/.config/talecraft/config.toml` |
| Keys | your system's keyring, never a file |

`!paths` shows them while playing, and `!open saves` opens one.

## What leaves your computer

- **The story and the scenario's notes** go to whoever runs your narrator. With a model on your
  own computer, nothing leaves it.
- **Descriptions of pictures** go to pollinations.ai if you turn on `/images pollinations`. They are
  written from your story.
- Nothing else: there is no account and no tracking.
