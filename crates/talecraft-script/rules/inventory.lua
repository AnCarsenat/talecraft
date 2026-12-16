-- Things and carrying them: /inventory, /take, /drop and /examine.
-- This file belongs to the scenario: change it, or delete it, and the game follows.

-- The names of some items, in order.
local function names(ctx, ids)
  local list = {}
  for _, id in ipairs(ids) do list[#list + 1] = ctx.name(id) end
  table.sort(list)
  return list
end

-- Does `act` to each item. After "all", it says how each one went.
local function each(ctx, ids, all, act)
  local lines = {}
  for _, id in ipairs(ids) do
    local ok, text = act(ctx, id)
    if all then
      lines[#lines + 1] = ctx.name(id) .. ": " .. text
    elseif ok then
      return text:gsub("%.$", ": " .. ctx.name(id) .. ".")
    else
      return ctx.fail(text)
    end
  end
  return table.concat(lines, "\n")
end

local function fixed(ctx, id)
  return ctx.get("/world/items/" .. id .. "/portable") == false
end

local function take(ctx, id)
  if fixed(ctx, id) then return false, "The " .. ctx.name(id) .. " won't budge." end
  ctx.move_item(id, "player")
  return true, "Taken."
end

local function drop(ctx, id)
  ctx.move_item(id, ctx.location())
  return true, "Dropped."
end

tc.command {
  name = "inventory", aliases = { "i", "inv" },
  help = "List what you carry.",
  run = function(ctx)
    local carried = names(ctx, ctx.items("carried"))
    if #carried == 0 then return "You are empty-handed." end
    return "You are carrying: " .. table.concat(carried, ", ") .. "."
  end,
}

tc.command {
  name = "take", aliases = { "get", "pick" }, syntax = "take <item>",
  help = "Pick something up.",
  takes = function(ctx)
    local loose = {}
    for _, id in ipairs(ctx.items("here")) do
      if not fixed(ctx, id) then loose[#loose + 1] = id end
    end
    return names(ctx, loose)
  end,
  run = function(ctx, args)
    if args == "" then return ctx.fail("Take what?") end
    local ids, why, all = ctx.find_items(args, "here")
    if not ids then
      local held = ctx.can_see() and not why.choices and ctx.find_item(args, "carried")
      if held then return ctx.fail("You already have the " .. ctx.name(held) .. ".") end
      return why
    end
    if #ids == 0 then return ctx.fail("There is nothing here to take.") end
    return each(ctx, ids, all, take)
  end,
}

tc.command {
  name = "drop", syntax = "drop <item>",
  help = "Put something down.",
  takes = "carried",
  run = function(ctx, args)
    if args == "" then return ctx.fail("Drop what?") end
    if not ctx.location() then return ctx.fail("There is nowhere to put it down.") end
    local ids, why, all = ctx.find_items(args, "carried")
    if not ids then return why end
    if #ids == 0 then return ctx.fail("You aren't carrying anything.") end
    return each(ctx, ids, all, drop)
  end,
}

tc.command {
  name = "examine", aliases = { "x" }, syntax = "examine <item>",
  help = "Look closely at something.",
  takes = "item",
  run = function(ctx, args)
    if args == "" then return ctx.fail("Examine what?") end
    local id, why = ctx.find_item(args)
    if not id then return why end
    return ctx.get("/world/items/" .. id .. "/desc")
      or "You see nothing special about the " .. ctx.name(id) .. "."
  end,
}

tc.panel {
  title = "Inventory", order = -1,
  lines = function(ctx)
    local carried = names(ctx, ctx.items("carried"))
    return #carried > 0 and carried or "(empty-handed)"
  end,
}
