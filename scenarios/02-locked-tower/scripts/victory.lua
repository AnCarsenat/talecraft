-- Reaching the lamp room wins the game.
local tc = require("talecraft")

tc.mixin("command:go", {
  after = function(ctx, args, text)
    if ctx.location() == "top" and not ctx.get("/world/flags/won") then
      ctx.set("/world/flags/won", true)
      return text .. "\n\nYou light the great lamp. Far out at sea, a ship turns for home.\n*** You have won ***"
    end
  end,
})
