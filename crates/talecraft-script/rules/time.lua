-- Waiting: /wait. Worth having when something happens as time passes (`tc.on("turn")`).
-- This file belongs to the scenario: change it, or delete it, and the game follows.

tc.command {
  name = "wait", aliases = { "z" },
  help = "Let time pass.",
  takes_time = true,
  run = function() return "Time passes." end,
}
