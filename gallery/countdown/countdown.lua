-- Turns the date typed into days, hours, minutes and seconds left.

-- "2027-12-31" or "2027-12-31 18:00" as a time; nil if it is not a date.
local function parse(text)
  local y, mo, d, rest = text:match("^%s*(%d%d%d%d)%-(%d%d?)%-(%d%d?)(.-)%s*$")
  if not y then return nil end
  local h, mi = 0, 0
  if rest ~= "" then
    h, mi = rest:match("^[ T]+(%d%d?):(%d%d)$")
    if not h then return nil end
  end
  local t = os.time({ year = tonumber(y), month = tonumber(mo), day = tonumber(d), hour = tonumber(h), min = tonumber(mi), sec = 0 })
  -- os.time accepts February 31 (as March 3): refuse it.
  if not t or os.date("*t", t).day ~= tonumber(d) or os.date("*t", t).month ~= tonumber(mo) then return nil end
  return t
end

function update()
  local text = tostring(breezedesk.get("date") or "")
  local target
  if text:match("^%s*$") then
    target = os.time({ year = os.date("*t").year + 1, month = 1, day = 1, hour = 0 })
  else
    target = parse(text)
  end
  if not target then return { valid = 0, days = 0, past = 0, rest = "" } end
  local left = target - os.time()
  local past = left < 0
  left = math.abs(left)
  return {
    valid = 1,
    past = past and 1 or 0,
    days = math.floor(left / 86400),
    rest = string.format("%02dh %02dm %02ds", math.floor(left / 3600) % 24, math.floor(left / 60) % 60, left % 60),
  }
end
