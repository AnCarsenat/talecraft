-- The iron door: locked until the player unlocks it with the key.
local tc = require("talecraft")

tc.command {
  name = "unlock",
  syntax = "unlock <door>",
  help = "Unlock a door with a key you carry.",
  run = function(ctx, args)
    if ctx.location() ~= "stairs" then
      return ctx.fail("There's nothing to unlock here.")
    end
    if not ctx.has("iron_key") then
      return ctx.fail("You have no key that fits.")
    end
    if ctx.get("/world/flags/door_open") then
      return "It's already unlocked."
    end
    ctx.set("/world/flags/door_open", true)
    return "The iron key turns with a shriek. The door swings open."
  end,
}

tc.mixin("command:go", {
  before = function(ctx, args)
    if ctx.location() == "stairs" and (args == "up" or args == "u") and not ctx.get("/world/flags/door_open") then
      return false, "The iron door is locked."
    end
  end,
})
