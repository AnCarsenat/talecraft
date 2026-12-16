-- Lamps, torches and candles: /light and /extinguish. An item with `light: true` can
-- shine, and a lit one shows what is in a dark room.
-- This file belongs to the scenario: change it, or delete it, and the game follows.

local function field(ctx, id, name)
  return ctx.get("/world/items/" .. id .. "/" .. name)
end

-- The lights around you that are lit, or those that aren't.
local function lights(lit)
  return function(ctx)
    local list = {}
    for _, id in ipairs(ctx.items()) do
      if field(ctx, id, "light") and (field(ctx, id, "lit") or false) == lit then
        list[#list + 1] = ctx.name(id)
      end
    end
    return list
  end
end

local function set_lit(ctx, args, verb, lit)
  if args == "" then return ctx.fail(verb:gsub("^%l", string.upper) .. " what?") end
  local id, why = ctx.find_item(args)
  if not id then return why end
  local name = ctx.name(id)
  if not field(ctx, id, "light") then
    return ctx.fail("You can't " .. verb .. " the " .. name .. ".")
  end
  if (field(ctx, id, "lit") or false) == lit then
    return ctx.fail("The " .. name .. " is " .. (lit and "already" or "not") .. " lit.")
  end
  ctx.set("/world/items/" .. id .. "/lit", lit)
  return "The " .. name .. " is now " .. (lit and "lit" or "dark") .. "."
end

tc.command {
  name = "light", syntax = "light <item>",
  help = "Light a lamp, torch or candle.",
  takes = lights(false),
  run = function(ctx, args) return set_lit(ctx, args, "light", true) end,
}

tc.command {
  name = "extinguish", aliases = { "douse" }, syntax = "extinguish <item>",
  help = "Put a light out.",
  takes = lights(true),
  run = function(ctx, args) return set_lit(ctx, args, "extinguish", false) end,
}
