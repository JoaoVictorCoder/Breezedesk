-- Pomodoro timer. The end of the running period is saved as a time, so the
-- timer keeps counting if Breezedesk or the computer restarts.

local s = breezedesk.load("timer", { mode = "focus", done = 0 })
-- s.mode: focus | short | long     s.done: focus periods finished in this round
-- s.ends: when it ends (running)   s.left: seconds left (paused)
local alert -- when the last period ended (flashes until clicked, 30 s at most)

local function setting(name, default)
  return math.max(1, tonumber(breezedesk.get(name)) or default)
end

local function length()
  if s.mode == "focus" then return setting("focus_min", 25) * 60 end
  if s.mode == "short" then return setting("break_min", 5) * 60 end
  return setting("long_break_min", 15) * 60
end

local function keep()
  breezedesk.save("timer", s)
end

-- Moves on to the next period, which waits for a click.
local function next_period(finished)
  if s.mode == "focus" then
    if finished then s.done = s.done + 1 end
    s.mode = s.done >= setting("rounds", 4) and "long" or "short"
  else
    if s.mode == "long" then s.done = 0 end
    s.mode = "focus"
  end
  s.ends, s.left = nil, nil
end

function start_pause()
  if s.ends then
    s.left, s.ends = math.max(1, s.ends - os.time()), nil
  else
    s.ends, s.left = os.time() + (s.left or length()), nil
  end
  alert = nil
  keep()
end

function skip()
  next_period(false)
  alert = nil
  keep()
end

function reset()
  s = { mode = "focus", done = 0 }
  alert = nil
  keep()
end

function update()
  local now = os.time()
  if s.ends and now >= s.ends then
    next_period(true)
    alert = now
    keep()
  end
  local total = length()
  local left = s.ends and s.ends - now or s.left or total
  local flash = alert and now - alert < 30
  return {
    mode = s.mode,
    accent = breezedesk.get(s.mode == "focus" and "focus_color" or "break_color"),
    running = s.ends and 1 or 0,
    paused = s.left and 1 or 0,
    done = s.done,
    alert = alert and 1 or 0,
    flash = flash and now % 2 == 0 and 1 or 0,
    clock = string.format("%02d:%02d", math.floor(left / 60), left % 60),
    percent = math.min(100, left / total * 100),
  }
end
