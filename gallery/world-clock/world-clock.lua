-- Time in other cities. Lua has no time zone data, so this has its own table:
-- hours from UTC, and the daylight saving rule where there is one.

local zones = {
  -- Americas
  { -3, nil, "sao paulo,rio de janeiro,brasilia,salvador,recife,fortaleza,belo horizonte,curitiba,porto alegre,buenos aires,montevideo" },
  { -4, nil, "manaus,cuiaba,caracas,la paz" },
  { -5, nil, "bogota,lima,quito,panama,rio branco" },
  { -6, nil, "mexico city,guatemala,san jose" },
  { -4, "us", "halifax" },
  { -5, "us", "new york,washington,miami,boston,atlanta,toronto,montreal" },
  { -6, "us", "chicago,houston,dallas" },
  { -7, "us", "denver" },
  { -7, nil, "phoenix" },
  { -8, "us", "los angeles,san francisco,seattle,las vegas" },
  { -10, nil, "honolulu" },
  -- Europe
  { 0, "eu", "london,lisbon,dublin" },
  { 0, nil, "utc,reykjavik,accra,dakar" },
  { 1, "eu", "paris,madrid,barcelona,berlin,rome,milan,amsterdam,brussels,vienna,zurich,geneva,stockholm,oslo,copenhagen,prague,warsaw,budapest" },
  { 2, "eu", "athens,helsinki,kyiv,bucharest" },
  { 3, nil, "moscow,istanbul" },
  -- Africa and Asia
  { 1, nil, "lagos,luanda" },
  { 2, nil, "johannesburg,cape town,maputo" },
  { 3, nil, "nairobi,riyadh,doha,baghdad" },
  { 4, nil, "dubai,abu dhabi" },
  { 5, nil, "karachi" },
  { 5.5, nil, "mumbai,new delhi,delhi,bangalore" },
  { 6, nil, "dhaka" },
  { 7, nil, "bangkok,jakarta,hanoi" },
  { 8, nil, "beijing,shanghai,hong kong,singapore,taipei,manila,kuala lumpur,perth" },
  { 9, nil, "tokyo,osaka,seoul" },
  -- Oceania
  { 10, nil, "brisbane" },
  { 10, "au", "sydney,melbourne,canberra" },
  { 12, "nz", "auckland,wellington" },
}

local known = {}
for _, z in ipairs(zones) do
  for city in z[3]:gmatch("[^,]+") do known[city] = z end
end

local accents = { ["á"] = "a", ["â"] = "a", ["ã"] = "a", ["é"] = "e", ["ê"] = "e", ["í"] = "i", ["ó"] = "o", ["ô"] = "o", ["õ"] = "o", ["ú"] = "u", ["ü"] = "u", ["ç"] = "c", ["Á"] = "a", ["É"] = "e", ["Í"] = "i", ["Ó"] = "o", ["Ú"] = "u" }

local function key(city)
  for from, to in pairs(accents) do city = city:gsub(from, to) end
  return city:lower()
end

-- Days from 1970-01-01 to a date.
local function days(y, m, d)
  if m <= 2 then y, m = y - 1, m + 12 end
  return 365 * y + math.floor(y / 4) - math.floor(y / 100) + math.floor(y / 400) + math.floor((153 * (m - 3) + 2) / 5) + d - 719469
end

-- The n-th Sunday of a month (n = 0: the last one of the month before), in seconds.
local function sunday(y, m, n)
  local first = days(y, m, 1)
  return (first + (3 - first) % 7 + (n - 1) * 7) * 86400
end

-- Is it daylight saving time at `t`, `std` hours from UTC in winter?
local function saving(rule, std, t)
  local y = tonumber(os.date("!%Y", t))
  if rule == "eu" then
    return t >= sunday(y, 4, 0) + 3600 and t < sunday(y, 11, 0) + 3600
  end
  local here = t + std * 3600 -- winter time there
  if rule == "us" then
    return here >= sunday(y, 3, 2) + 2 * 3600 and here < sunday(y, 11, 1) + 3600
  end
  -- South of the equator it goes over the new year, and ends in April.
  y = tonumber(os.date("!%Y", here))
  local starts = rule == "au" and sunday(y, 10, 1) or sunday(y, 10, 0)
  return here < sunday(y, 4, 1) + 2 * 3600 or here >= starts + 2 * 3600
end

-- Hours from UTC in a city at a time (now by default), or nil if unknown.
function offset(city, t)
  local z = known[key(tostring(city))]
  if not z then return nil end
  return z[1] + (z[2] and saving(z[2], z[1], t or os.time()) and 1 or 0)
end

-- "Kathmandu=+5:45" -> "Kathmandu", 5.75
local function custom(item)
  local city, sign, h, m = item:match("^(.-)%s*=%s*([+-]?)(%d+):?(%d*)$")
  if not city then return nil end
  local n = tonumber(h) + (tonumber(m) or 0) / 60
  return city, sign == "-" and -n or n
end

local function difference(h)
  if h == 0 then return "+0h" end
  local a = math.abs(h)
  local m = math.floor(a % 1 * 60 + 0.5)
  return (h > 0 and "+" or "-") .. math.floor(a) .. "h" .. (m > 0 and string.format("%02d", m) or "")
end

function update()
  local now = os.time()
  local t = os.date("*t", now)
  local today = days(t.year, t.month, t.day)
  local here = (today * 86400 + t.hour * 3600 + t.min * 60 + t.sec - now) / 3600
  local twelve = tonumber(breezedesk.get("hours")) == 12
  local rows = {}
  for item in tostring(breezedesk.get("cities") or ""):gmatch("[^,]+") do
    item = item:match("^%s*(.-)%s*$")
    if item ~= "" and #rows < 5 then
      local city, off = custom(item)
      if not city then city, off = item, offset(item, now) end
      if off then
        local there = now + off * 3600
        local hour = tonumber(os.date("!%H", there))
        rows[#rows + 1] = {
          city = city,
          time = os.date(twelve and "!%I:%M %p" or "!%H:%M", there):gsub("^0(%d:%d%d .)", "%1"),
          diff = difference(off - here),
          day = math.floor(there / 86400) - today,
          light = hour >= 6 and hour < 18 and 1 or 0,
        }
      else
        rows[#rows + 1] = { city = city .. "?", time = "--:--", diff = "", day = 0, light = 0 }
      end
    end
  end
  return { rows = rows }
end
