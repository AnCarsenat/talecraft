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

- `ctx.get(path)`, `ctx.set(path, value)` (nil removes): JSON Pointers. `/world/rooms/<id>`
  (name, desc, exits, ways, items, dark), `/world/items/<id>` (name, desc, aliases, portable,
  light, lit), `/world/flags/<name>` (anything), `/players/<id>` (location, inventory, and
  whatever the mechanic needs). Missing values are nil: give defaults with `or`.
- `ctx.player`, `ctx.location()` (room id), `ctx.has(item_id)`, `ctx.move_item(item_id, where)`
  (`"player"`, a room id, or nothing: gone), `ctx.roll("2d6+1")`, `ctx.fail(message)` (refuses,
  and undoes what the function changed), and `local ok = ctx.check("Skill", 65)` (percent).
- Guard a way on `command:go` only: `/travel` walks known routes one `go` at a time.
- A command named like a built-in one (`take`, `go`...) replaces it in this game; to change one a
  little, mix into it. Built-in commands are there only if the world uses them (no items, no
  `/take`); `/world/commands/<name>` set to false or true decides it. Panels and context can't
  change anything.
- Make rooms, items and flags the mechanic needs with edit_state.
