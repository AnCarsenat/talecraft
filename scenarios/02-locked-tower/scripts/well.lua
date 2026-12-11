-- Pulling up the bucket gives the player the key, once.
local tc = require("talecraft")

tc.command {
  name = "pull",
  syntax = "pull <thing>",
  help = "Pull something, like a rope.",
  run = function(ctx, args)
    if ctx.location() ~= "well" then
      return ctx.fail("There's nothing to pull here.")
    end
    if args ~= "rope" and args ~= "the rope" then
      return ctx.fail("Pull what? The rope, perhaps.")
    end
    if ctx.get("/world/flags/bucket_up") then
      return "The bucket is already up, and empty."
    end
    ctx.set("/world/flags/bucket_up", true)
    local inventory = ctx.get("/players/" .. ctx.player .. "/inventory")
    table.insert(inventory, "iron_key")
    ctx.set("/players/" .. ctx.player .. "/inventory", inventory)
    return "The winch groans. The bucket comes up with an iron key in it. You take it."
  end,
}
