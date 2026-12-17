A mechanic is one Lua 5.4 script. `tc` is global. No files, no os, no require.

```lua
-- Health: a sword fight can hurt, time heals, and the narrator knows.
local function hp(ctx) return ctx.get("/players/" .. ctx.player .. "/hp") or 10 end
local function set_hp(ctx, n) ctx.set("/players/" .. ctx.player .. "/hp", math.max(0, math.min(10, n))) end

tc.panel { title = "Health", lines = function(ctx) return { hp(ctx) .. "/10" } end }

tc.context(function(ctx)
  if hp(ctx) <= 3 then return "The player is badly wounded." end
end)

tc.on("turn", function(ctx)            -- a turn ended: time passed
  if hp(ctx) > 0 and hp(ctx) < 10 and ctx.location() == "camp" then
    set_hp(ctx, hp(ctx) + 1)
    return "You feel a little better." -- shown to the player; return nothing to stay silent
  end
end)

tc.tool {                              -- you can call this during the story
  name = "hurt_player", description = "Wound the player when a fight or fall goes badly.",
  params = { amount = "integer" },     -- string, number, integer or boolean
  run = function(ctx, p) set_hp(ctx, hp(ctx) - p.amount); return "Health is now " .. hp(ctx) .. "/10." end,
}

tc.command {                           -- the player types /bandage
  name = "bandage", aliases = { "heal" }, syntax = "bandage", help = "Bandage your wounds.",
  run = function(ctx, args)            -- args: the text after the command
    if not ctx.has("cloth") then return ctx.fail("You have nothing to bandage them with.") end
    ctx.move_item("cloth")             -- used up
    set_hp(ctx, hp(ctx) + 4)
    return "You wrap the wound."
  end,
}

tc.mixin("command:go", {               -- change a command: guards, locks, costs
  before = function(ctx, args)         -- args is the exit's name in full, e.g. "east" or "bridge"
    if ctx.location() == "gate" and args == "east" and not ctx.get("/world/flags/gate_open") then
      return false, "The guard lowers his spear."   -- refuses the command
    end
  end,
  -- after = function(ctx, args, text) return text .. " more" end   rewrites the reply
})
```

For anything better seen and pressed than told (a board, a fight, a map, an arcade game, a menu),
draw a screen. It stays above the text; keys are buttons on a phone.

```lua
tc.screen {
  draw = function(ctx)                 -- text or a list of lines; nothing hides the screen
    local x = ctx.get("/world/flags/x") or 3
    return { string.rep(" ", x) .. "{cyan}@{/}", "{dim}----------{/}" }
  end,                                 -- colours: red green yellow blue magenta cyan white dim
  keys = { { "left", "Back" }, { "right", "On" } },  -- a-z 0-9 left right up down space enter
  key = function(ctx, key)             -- return text only for what the story should say
    ctx.set("/world/flags/x", math.max(0, math.min(9, (ctx.get("/world/flags/x") or 3) + (key == "left" and -1 or 1))))
  end,
  -- every = 0.3, tick = function(ctx) end    time runs by itself; leave out for turns
}
```

At most 40 wide for phones, 120x40 at all. You don't see the screen: use `tc.context` to know how it
stands.

- `ctx.get(path)`, `ctx.set(path, value)` (nil removes): JSON Pointers. `/world/rooms/<id>`
  (name, desc, exits, ways, items, dark), `/world/items/<id>` (name, desc, aliases, portable,
  light, lit), `/world/flags/<name>` (anything), `/players/<id>` (location, inventory, and
  whatever the mechanic needs). Missing values are nil: give defaults with `or`.
- `ctx.player`, `ctx.location()` (room id), `ctx.has(item_id)`, `ctx.move_item(item_id, where)`
  (`"player"`, a room id, or nothing: gone), `ctx.roll("2d6+1")`, `ctx.fail(message)` (refuses,
  and undoes what the function changed), and `local ok = ctx.check("Skill", 65)` (percent).
- Guard a way on `command:go` only: `/travel` walks known routes one `go` at a time.
- The game has no commands of its own: each one is defined by a script, `go` and `take` too.
  `mechanic` lists them: to change how `/take` works, read that script and write it again, or mix
  into `command:take`. A mixin needs its command to exist.
- `tc.command` also has `takes` (what goes after it, for completion: "exit", "place", "here",
  "carried", "item", or a function returning a list of names) and `takes_time = true` (like `/wait`).
- `local id, why = ctx.find_item(args, "here")` ("here", "carried", or nothing for both) finds the
  item a player means; `if not id then return why end`. Likewise `ctx.find_exit(args)` (a table:
  name, to, place). Also `ctx.items(where)`, `ctx.name(id)`, `ctx.move_player(room_id)`,
  `ctx.describe()`, and `local ok, reply = ctx.run("go north")`. Panels and context can't change
  anything.
- Make rooms, items and flags the mechanic needs with edit_state.
