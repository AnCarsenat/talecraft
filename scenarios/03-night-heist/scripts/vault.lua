-- The vault keypad, the vault door, and getting away with the crown.
local tc = require("talecraft")

tc.command {
  name = "enter",
  syntax = "enter <code>",
  help = "Type a code on a keypad.",
  run = function(ctx, args)
    if ctx.location() ~= "hall" then
      return ctx.fail("There's no keypad here.")
    end
    local typed = args:gsub("%D", "")
    if typed == "" then
      return ctx.fail("Enter what? The keypad wants digits.")
    end
    if ctx.get("/world/flags/vault_open") then
      return "The vault door already stands open."
    end
    if typed ~= ctx.get("/world/flags/code") then
      return ctx.fail("The keypad blinks red. Wrong code.")
    end
    ctx.set("/world/flags/vault_open", true)
    return "The keypad blinks green. Somewhere deep in the steel, bolts slide back."
  end,
}

local function escaped(ctx, args, text)
  if ctx.location() == "docks" and ctx.has("crown") and not ctx.get("/world/flags/won") then
    ctx.set("/world/flags/won", true)
    return text .. "\n\nVex pushes off without a word. Behind you, the townhouse stays dark.\n*** You got away with the crown ***"
  end
end

tc.mixin("command:go", {
  before = function(ctx, args)
    if ctx.location() == "hall" and (args == "north" or args == "n") and not ctx.get("/world/flags/vault_open") then
      return false, "The vault door doesn't move. The keypad waits for a code."
    end
  end,
  after = escaped,
})

-- /travel moves too: the getaway counts however you reach the docks.
tc.mixin("command:travel", { after = escaped })

tc.tool {
  name = "raise_alarm",
  description = "Raise the alarm in the townhouse when the player is reckless or seen. It doesn't end the game.",
  params = { reason = "string" },
  run = function(ctx, p)
    if ctx.get("/world/flags/alarm") then
      return "The alarm is already ringing."
    end
    ctx.set("/world/flags/alarm", true)
    return "Bells start ringing in the townhouse (" .. p.reason .. ")."
  end,
}
