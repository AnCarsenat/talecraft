# Scripting Talecraft in Lua

Scripts give a scenario its own rules: commands, locks, guards, health, shops, spells,
clocks, anything. The game enforces them, so neither the player nor the AI can talk
their way around them.

New here? Read [How it works](HOW-IT-WORKS.md) first. Every example below is played by a
test, so it works as written.

**On this page:** [First script](#your-first-script) · [`tc`](#the-tc-library) ·
[`ctx`](#the-ctx-object) · [The state](#the-state) · [Recipes](#recipes) ·
[Rules and limits](#rules-and-limits) · [Finding mistakes](#finding-mistakes)

## Your first script

1. In your scenario's folder, make `scripts/whistle.lua`:

   ```lua
   tc.command {
     name = "whistle",
     help = "Whistle a tune.",
     run = function(ctx, args)
       return "You whistle. Somewhere, a dog answers."
     end,
   }
   ```

2. Check it: `talecraft check my-scenario`.
3. Play, and type `/whistle`. While playing, `!edit scripts/whistle.lua` opens the file and
   `!reload` brings your changes into the game.

Any `.lua` file in the folder is a script, wherever it is. They load in path order and share
one Lua state.

**Or don't write it yourself:** type `@ add a hunger mechanic` while playing. The narrator
writes the script, the game checks it, and `!keep` saves it into the scenario.

## The `tc` library

`tc` is always there. (`local tc = require("talecraft")` works too; nothing else can be
required.)

### `tc.command { ... }`: a command players type

| Field | | |
|---|---|---|
| `name` | required | What to type, without the `/`. |
| `run(ctx, args)` | required | Runs it. `args` is the text after the command. |
| `syntax` | optional | How to show it, e.g. `"buy <item>"`. Default: the name. |
| `help` | optional | One line for `/help` and `/actions`. |
| `aliases` | optional | Other names: `{ "purchase", "get" }`. |

`run` returns the text to show. To refuse, return `ctx.fail("why not")`: that also undoes what
the function had changed.

The narrator uses your commands too, when the player says in plain words what they do.

**Any name is yours**, also that of a built-in command: a scenario's own `take` replaces the
built-in `/take`. Only the game's own commands are taken: `/undo`, `/save`, `/load`, `/help`,
`/actions` and the like.

### `tc.mixin("command:<name>", { ... })`: change a command

Works on built-in commands and on those of other scripts.

| Field | Runs | Return |
|---|---|---|
| `before(ctx, args)` | before the command | nothing: go on · `false, "why"`: refuse · a text: that is the reply, and the command doesn't run |
| `replace(ctx, args)` | instead of it | the same as `before` |
| `after(ctx, args, text)` | after it happened | a new reply · nothing: keep `text` |

For `go`, `args` is always the exit's name in full: `"east"` for `/go east`, `/go e`, `/e` and
`/go to the bridge` if the bridge lies east. `/travel` walks its route one `go` at a time, so
a guard on `go` holds there too.

### `tc.on("turn", function(ctx) ... end)`: when time passes

Runs each time a turn ends. Return a text to show it to the player, or nothing to stay
silent. What it changes is undone together with its turn.

**What takes a turn:** saying or doing something in plain words, `~` narration, a command
that changed something, and `/wait`. **What doesn't:** looking around, `@` and `?`. What
the narrator does inside one turn counts as that one turn. `"turn"` is the only event so far.

### `tc.panel { title, lines }`: a box beside the story

`lines(ctx)` returns a text or a list of texts. Return nothing to hide the panel.

### `tc.context(function(ctx) ... end)`: tell the narrator

The text it returns is part of what the narrator knows each turn. Without it, the narrator
doesn't know about your rule's numbers: say "The player is badly wounded" here.

Panels and context are asked often and work on a copy of the game: they can't change it.

### `tc.tool { ... }`: something the narrator can do

Players never see tools. The narrator calls them when the story calls for it.

| Field | | |
|---|---|---|
| `name` | required | Lowercase, e.g. `raise_alarm`. |
| `run(ctx, p)` | required | Runs it. `p` holds the parameters: `p.reason`. Returns a text **for the narrator**, or `ctx.fail("why not")`. |
| `description` | optional, but matters | Tells the narrator **when** to use it. |
| `params` | optional | `{ reason = "string", amount = "integer" }`. Types: `string`, `number`, `integer`, `boolean`. All are required. |

Try one yourself with `!raise_alarm smoke`, or `!tool` for the list.

## The `ctx` object

Every function above gets `ctx` first.

| | |
|---|---|
| `ctx.player` | The player's id, e.g. `"player"`. |
| `ctx.location()` | The id of the room they are in. |
| `ctx.has("key")` | Whether they carry the item with this id. |
| `ctx.get(path)` | Reads a value from [the state](#the-state). `nil` if there is none. |
| `ctx.set(path, value)` | Writes one: a text, number, boolean or table. `nil` removes it. |
| `ctx.move_item(id, where)` | Moves an item, wherever it is, to `"player"` or to a room's id. Without `where` it's gone. |
| `ctx.roll("2d6+1")` | Rolls dice and returns the total. |
| `ctx.check("Sneak", 65)` | Rolls a check with a chance from 1 to 99 percent. Returns `success, roll`. |
| `ctx.fail("why not")` | Return this to refuse and undo what the function changed. |

Good to know:
- `ctx.get` gives you a **copy**. Changing a table changes nothing until you `ctx.set` it back.
- Give defaults for what may not be there yet: `local n = ctx.get(path) or 0`.
- Dice use the game's own seed: an undone roll comes out the same again.

## The state

Everything the game knows is one tree. Paths look like folders:

| Path | What it is |
|---|---|
| `/world/rooms/<id>` | `name`, `desc`, `exits`, `ways`, `items`, `dark` |
| `/world/items/<id>` | `name`, `desc`, `aliases`, `portable`, `light`, `lit` |
| `/world/flags/<name>` | Yours: anything you like |
| `/world/commands/<name>` | `false` takes a command away, `true` adds it |
| `/players/<id>` | `location`, `inventory`, and whatever your rules add |

- Keep numbers about the player under the player: `"/players/" .. ctx.player .. "/hp"`. Everything
  else goes under flags.
- Lists count from 0 in a path: `/world/rooms/hall/items/0`.
- `!state` shows the whole tree while playing, `!state /world/flags` a part of it.
- A path that starts elsewhere is refused.
- Rooms and items come from your docs' `data:`, and you can put your own starting values
  there: `data: { flags: { gold: 10 } }`.

## Recipes

Each has the part of the map it needs, the script, and a walkthrough that plays it. (A
walkthrough is a test for your scenario: put it in a `.walk` file and run
`talecraft test my-scenario`.)

### A locked door

```yaml
start: hall
rooms:
  hall: { name: Hall, exits: { cellar: cellar }, items: [key] }
  cellar: { name: Cellar, exits: { hall: hall } }
items:
  key: { name: rusty key }
```

```lua
tc.mixin("command:go", {
  before = function(ctx, args)
    if args == "cellar" and not ctx.get("/world/flags/cellar_open") then
      return false, "The cellar door is locked."
    end
  end,
})

tc.command {
  name = "unlock", syntax = "unlock <door>", help = "Unlock a door.",
  run = function(ctx, args)
    if ctx.location() ~= "hall" then return ctx.fail("There's no lock here.") end
    if not ctx.has("key") then return ctx.fail("You have no key.") end
    ctx.set("/world/flags/cellar_open", true)
    return "The lock gives."
  end,
}
```

```walk
> /go to the cellar
expect output contains "locked"
> /unlock door
expect output contains "no key"
> /take key
> /unlock door
> /go to the cellar
expect room is cellar
```

### A guard you can talk past

Words should open this way, so the narrator gets a tool to open it.

```yaml
start: road
rooms:
  road: { name: Road, exits: { gate: town } }
  town: { name: Town, exits: { gate: road } }
```

```lua
tc.mixin("command:go", {
  before = function(ctx, args)
    if ctx.location() == "road" and args == "gate" and not ctx.get("/world/flags/guard_convinced") then
      return false, "The guard lowers his spear. \"State your business.\""
    end
  end,
})

tc.tool {
  name = "convince_guard",
  description = "Let the player through the gate. Only when they gave the guard a good, honest reason.",
  run = function(ctx)
    ctx.set("/world/flags/guard_convinced", true)
    return "The guard steps aside. The gate is open from now on."
  end,
}

tc.context(function(ctx)
  if not ctx.get("/world/flags/guard_convinced") then
    return "A guard blocks the gate. He is tired and wants a reason, not a bribe."
  end
end)
```

```walk
> /go through the gate
expect output contains "State your business"
> !convince_guard
> /go through the gate
expect room is town
```

### Health and fights

```yaml
start: pit
rooms:
  pit: { name: Pit, items: [cloth] }
items:
  cloth: { name: clean cloth }
```

```lua
local MAX = 10
local function path(ctx) return "/players/" .. ctx.player .. "/hp" end
local function hp(ctx) return ctx.get(path(ctx)) or MAX end
local function change(ctx, by) ctx.set(path(ctx), math.max(0, math.min(MAX, hp(ctx) + by))) end

tc.panel { title = "Health", lines = function(ctx) return hp(ctx) .. "/" .. MAX end }

tc.context(function(ctx)
  if hp(ctx) == 0 then return "The player is dying. Play their last moments." end
  if hp(ctx) <= 3 then return "The player is badly wounded." end
end)

tc.tool {
  name = "hurt_player",
  description = "Wound the player when a fight or a fall goes badly. 1 is a scratch, 5 is grave.",
  params = { amount = "integer" },
  run = function(ctx, p)
    change(ctx, -p.amount)
    return "Their health is now " .. hp(ctx) .. "/" .. MAX .. "."
  end,
}

tc.command {
  name = "bandage", help = "Bandage your wounds.",
  run = function(ctx)
    if hp(ctx) == MAX then return ctx.fail("You're not hurt.") end
    if not ctx.has("cloth") then return ctx.fail("With what?") end
    ctx.move_item("cloth") -- used up
    change(ctx, 4)
    return "You wrap the wound."
  end,
}
```

```walk
> /bandage
expect output contains "not hurt"
> !hurt_player 7
expect state /players/player/hp is 3
> /bandage
expect output contains "With what?"
> /take cloth
> /bandage
expect state /players/player/hp is 7
expect inventory lacks cloth
```

### A shop

```yaml
start: market
rooms:
  market: { name: Market }
items:
  rope: { name: rope, price: 3 }
  sword: { name: sword, price: 20 }
flags: { gold: 10 }
```

Items may have fields of their own, like `price`.

```lua
local STOCK = { "rope", "sword" }
local function gold(ctx) return ctx.get("/world/flags/gold") or 0 end

tc.panel { title = "Purse", lines = function(ctx) return gold(ctx) .. " gold" end }

tc.command {
  name = "buy", syntax = "buy <item>", help = "Buy something. Alone, it lists the prices.",
  run = function(ctx, args)
    if ctx.location() ~= "market" then return ctx.fail("Nobody sells anything here.") end
    local lines = {}
    for _, id in ipairs(STOCK) do
      local item = ctx.get("/world/items/" .. id)
      if args == id or args == item.name then
        if ctx.has(id) then return ctx.fail("You have one already.") end
        if gold(ctx) < item.price then return ctx.fail("You can't afford that.") end
        ctx.set("/world/flags/gold", gold(ctx) - item.price)
        ctx.move_item(id, "player")
        return "You buy the " .. item.name .. "."
      end
      lines[#lines + 1] = item.name .. ": " .. item.price .. " gold"
    end
    return table.concat(lines, "\n")
  end,
}
```

```walk
> /buy
expect output contains "sword: 20 gold"
> /buy sword
expect output contains "afford"
> /buy rope
expect inventory has rope
expect flag gold is 7
```

### Something that happens over time

```yaml
start: ship
rooms:
  ship: { name: Sinking ship, exits: { boat: boat } }
  boat: { name: Lifeboat }
```

```lua
local WARNINGS = { [2] = "Water laps at your ankles.", [4] = "Water up to your waist!" }

tc.on("turn", function(ctx)
  if ctx.location() ~= "ship" then return end
  local water = (ctx.get("/world/flags/water") or 0) + 1
  ctx.set("/world/flags/water", water)
  if water == 5 then
    ctx.set("/world/flags/drowned", true)
    return "*** The ship goes down, and you with it ***"
  end
  return WARNINGS[water]
end)
```

```walk
> /wait
> /look
> /wait
expect output contains "ankles"
expect flag water is 2
> /go to the boat
> /wait
expect flag water is 2
```

### Magic, with a dice roll

```yaml
start: tower
rooms:
  tower: { name: Tower }
```

```lua
local SPELLS = {
  light = { chance = 99, run = function(ctx) ctx.set("/world/flags/glow", true); return "Your hand glows." end },
  storm = { chance = 1, run = function(ctx) return "The sky splits open." end },
}

tc.command {
  name = "cast", syntax = "cast <spell>", help = "Cast a spell: light or storm.",
  run = function(ctx, args)
    local spell = SPELLS[args]
    if not spell then return ctx.fail("You don't know that spell.") end
    local ok, roll = ctx.check("Magic", spell.chance)
    if not ok then return "The words fall flat. (You rolled " .. roll .. ", and needed " .. spell.chance .. " or less.)" end
    return spell.run(ctx)
  end,
}
```

```walk
> /cast fireball
expect output contains "don't know"
> /cast light
```

### Your own `/take`

```yaml
start: shrine
rooms:
  shrine: { name: Shrine, items: [idol] }
items:
  idol: { name: golden idol }
```

To add to a command, mix into it:

```lua
tc.mixin("command:take", {
  after = function(ctx, args, text)
    if ctx.has("idol") and not ctx.get("/world/flags/cursed") then
      ctx.set("/world/flags/cursed", true)
      return text .. " The floor begins to shake."
    end
  end,
})
```

```walk
> /take idol
expect output contains "Taken: golden idol. The floor begins to shake."
expect flag cursed is true
```

To replace it altogether, define a command called `take`. To have none, write
`commands: { take: false }` in the scenario's data.

### Winning

```yaml
start: maze
rooms:
  maze: { name: Maze, exits: { out: meadow } }
  meadow: { name: Meadow }
```

```lua
tc.on("turn", function(ctx)
  if ctx.location() == "meadow" and not ctx.get("/world/flags/won") then
    ctx.set("/world/flags/won", true)
    return "*** You made it out ***"
  end
end)

tc.context(function(ctx)
  if ctx.get("/world/flags/won") then return "The player has won. Bring the story to a warm close." end
end)
```

```walk
> /go out
expect output contains "You made it out"
expect flag won is true
```

## Rules and limits

- **The language** is Lua 5.4 with `table`, `string`, `math` and `utf8`. There is no `io`,
  `os`, `debug`, `load` or `print`, and no way to reach files or the network.
- Scripts may use 32 MiB of memory, and each call about a million instructions.
- **Keep the game's data in the state, not in Lua variables.** Variables survive an undo and
  are lost when a game is loaded; the state does neither.
- `math.random` isn't undone or repeated either: use `ctx.roll` and `ctx.check`.
- Two scripts can't define the same command or tool. Several mixins on one command run in load
  order.

## Finding mistakes

- `talecraft check my-scenario` loads every script and names the file and line of a mistake.
- A script that fails while playing is switched off with a message, what it was doing is
  undone, and the game goes on. `!mechanics` lists scripts and says what broke. Fix it, then
  `!reload`.
- `!state` shows what your script wrote, `!tool` runs its tools, and `!history` lists the
  turns.
- A walkthrough (`tests/*.walk`) keeps it working: `talecraft test my-scenario`.
