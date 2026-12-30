-- To-do list: keeps the tasks and tells the widget which ones to show.
-- breezedesk.save/load remember the list between runs.

local ROWS = 8 -- rows drawn in todo.toml
local tasks = breezedesk.load("tasks", {})
local first = 0 -- tasks scrolled past

local function keep()
  breezedesk.save("tasks", tasks)
end

-- Enter in the text field: !lua:add(task)
function add(text)
  text = tostring(text or ""):match("^%s*(.-)%s*$")
  if text == "" then return end
  tasks[#tasks + 1] = { text = text, done = false }
  first = #tasks -- show the new one (update() keeps this in range)
  breezedesk.set("task", "")
  keep()
end

-- `row` is the row clicked, from 0
function toggle(row)
  local t = tasks[first + row + 1]
  if t then
    t.done = not t.done
    keep()
  end
end

function remove(row)
  if tasks[first + row + 1] then
    table.remove(tasks, first + row + 1)
    keep()
  end
end

function clear_done()
  local open = {}
  for _, t in ipairs(tasks) do
    if not t.done then open[#open + 1] = t end
  end
  tasks = open
  keep()
end

function scroll(by)
  first = first + by
end

function update()
  first = math.max(0, math.min(first, #tasks - ROWS))
  local open, rows = 0, {}
  for i, t in ipairs(tasks) do
    if not t.done then open = open + 1 end
    if i > first and i <= first + ROWS then rows[#rows + 1] = t end
  end
  return { rows = rows, open = open, total = #tasks, first = first, last = first + #rows }
end
