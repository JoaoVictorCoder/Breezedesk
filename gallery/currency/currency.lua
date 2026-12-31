-- Builds the web addresses for the currencies chosen, and the rows to show.

local ROWS = 5 -- rows drawn in currency.toml

local function list(name)
  local out = {}
  for item in tostring(breezedesk.get(name) or ""):gmatch("[%w%-]+") do out[#out + 1] = item end
  return out
end

local function day(ago)
  return os.date("!%Y-%m-%d", os.time() - ago * 86400)
end

-- Used in the addresses. Rates are published on working days only, so a few
-- days back are needed to know the change since the previous one.
function since() return day(12) end

function symbols()
  local out, seen = {}, { USD = true } -- everything is priced from USD
  local all = list("currencies")
  all[#all + 1] = tostring(breezedesk.get("currency"))
  for _, c in ipairs(all) do
    c = c:upper()
    if not seen[c] then
      seen[c] = true
      out[#out + 1] = c
    end
  end
  return #out > 0 and table.concat(out, ",") or "EUR"
end

function coin_ids() return table.concat(list("coins"), ","):lower() end

-- 1234567.8 -> "1 234 568", 5.6718 -> "5.6718"
local function format(n)
  if n < 10 then return string.format("%.4f", n) end
  if n < 1000 then return string.format("%.2f", n) end
  local s = string.format("%.0f", n):reverse():gsub("(%d%d%d)", "%1 "):reverse()
  return (s:gsub("^ ", ""))
end

local function row(name, price, change)
  return {
    name = name,
    price = price and format(price) or "-",
    change = change and string.format("%+.2f%%", change) or "",
    up = (change or 0) >= 0 and 1 or 0,
  }
end

-- Price of 1 `code` in `into` on a date, or nil.
local function rate(date, code, into)
  local function usd(c) return c == "USD" and 1 or tonumber(breezedesk.get("fx.rates." .. date .. "." .. c)) end
  local a, b = usd(code), usd(into)
  return a and b and b / a
end

function update()
  local into = tostring(breezedesk.get("currency")):upper()
  local dates = {} -- the two latest with rates, newest first
  for ago = 0, 14 do
    if #dates < 2 and breezedesk.eval("is_null(get('fx.rates." .. day(ago) .. "'))") == 0 then dates[#dates + 1] = day(ago) end
  end
  local rows = {}
  if dates[1] then
    for _, code in ipairs(list("currencies")) do
      code = code:upper()
      local now, before = rate(dates[1], code, into), dates[2] and rate(dates[2], code, into)
      rows[#rows + 1] = row(code, now, now and before and (now / before - 1) * 100)
    end
  end
  if dates[1] or breezedesk.eval("web_ready('crypto')") == 1 then
    for _, id in ipairs(list("coins")) do
      local path = "crypto." .. id:lower() .. "." .. into:lower()
      rows[#rows + 1] = row(id:sub(1, 1):upper() .. id:sub(2), tonumber(breezedesk.get(path)), tonumber(breezedesk.get(path .. "_24h_change")))
    end
  end
  for i = #rows, ROWS + 1, -1 do rows[i] = nil end
  return { rows = rows }
end
