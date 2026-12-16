-- Places and the ways between them: /look, /exits, /go and /travel.
-- This file belongs to the scenario: change it, or delete it, and the game follows.

tc.command {
  name = "look", aliases = { "l" },
  help = "Describe where you are.",
  run = function(ctx)
    return ctx.describe()
  end,
}

tc.command {
  name = "exits", aliases = { "ways" },
  help = "Say which ways lead out of here.",
  run = function(ctx)
    return ctx.ways() or "There is no way out that you can see."
  end,
}

tc.command {
  name = "go", aliases = { "walk" }, syntax = "go <where>",
  help = "Move: a direction (north, or just /n) or a place you can see from here.",
  takes = "exit",
  shortcuts = {
    n = "north", s = "south", e = "east", w = "west",
    ne = "northeast", nw = "northwest", se = "southeast", sw = "southwest",
    u = "up", d = "down",
    north = "north", south = "south", east = "east", west = "west",
    northeast = "northeast", northwest = "northwest",
    southeast = "southeast", southwest = "southwest",
    up = "up", down = "down", ["in"] = "in", out = "out",
  },
  run = function(ctx, args)
    local exit, why = ctx.find_exit(args)
    if not exit then return why end
    ctx.move_player(exit.to)
    return ctx.describe()
  end,
}

-- Walks one /go at a time, so whatever guards a way guards it here too.
tc.command {
  name = "travel", syntax = "travel <place>",
  help = "Walk a known route to a place you have visited.",
  takes = "place",
  run = function(ctx, args)
    if args == "" then
      return ctx.fail("Travel where? You can go to places you have visited.")
    end
    local route, why = ctx.find_route(args)
    if not route then return why end
    local walked, view, refused = {}, nil, nil
    for _, exit in ipairs(route) do
      local ok, reply = ctx.run("go " .. exit.name)
      if not ok then
        refused = reply
        break
      end
      walked[#walked + 1] = exit.way
      view = reply
    end
    if #walked == 0 then return ctx.fail(refused) end
    local last = table.remove(walked)
    local path = #walked == 0 and last or table.concat(walked, ", ") .. ", then " .. last
    local text = "You go " .. path .. ".\n\n" .. view
    return refused and text .. "\n\n" .. refused or text
  end,
}

tc.panel {
  title = "Location", order = -2,
  lines = function(ctx)
    local here = ctx.location()
    if not here then return end
    local lines = { ctx.name(here) }
    for _, exit in ipairs(ctx.exits()) do
      local name = exit.name:gsub("[_-]", " ")
      lines[#lines + 1] = exit.compass and exit.place and name .. ": " .. exit.place or name
    end
    return lines
  end,
}
