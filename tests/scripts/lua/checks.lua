-- What a script in Lua does on DuffOS, and whether it comes out as it should. Run by the scenario a9-lua. Lua's
-- own tests look at the language itself; this is about what surrounds a script: files, folders, the clock, numbers
-- as texts, the Command Prompt and its variables.

local right, wrong = 0, 0

local function is(what, found, wanted)
  if found == wanted then
    right = right + 1
  else
    wrong = wrong + 1
    print(string.format("NOT AS IT SHOULD BE: %s is %q, not %q", what, tostring(found), tostring(wanted)))
  end
end

-- Its arguments.
is("the script", arg[0], "checks.lua")
is("the arguments", table.concat({ ... }, "|"), "one|two words")

-- A module beside it.
local counts = require("words").count("The cat and the other cat")
is("a word", counts.the, 2)
is("another word", counts.cat, 2)
local found, why = pcall(require, "nothing.here")
is("a module that is not there", found, false)
is("where it was looked for", select(2, why:gsub("no file '/Apps/Lua/", "")), 4)
is("where else", select(2, why:gsub("no file '%./nothing/here", "")), 2)

-- Numbers as texts, in both directions.
is("a number", string.format("%.3f|%e|%g|%a", 3.14159, 12345.678, 1e300, 0.5), "3.142|1.234568e+04|1e+300|0x1p-1")
is("a sum", 0.1 + 0.2 == 0.3, false)
is("the shortest", tostring(0.1), "0.1")
is("what it is", tostring(1e15) .. " " .. tostring(2 ^ 53) .. " " .. 7 // 2 .. " " .. 7 / 2, "1e+15 9.007199254741e+15 3 3.5")
is("a text", tonumber("0x1.8p1") + tonumber("  1e-3  "), 3.001)
is("the largest", math.maxinteger + 1 == math.mininteger, true)
is("a root", string.format("%.14g", math.sqrt(2) * math.sin(1) ^ 2 + math.log(10, 2)), "4.3232951261657")

-- Files.
local name = os.tmpname()
is("its folder", name:match("^/tmp/") ~= nil, true)
local file = assert(io.open(name, "w"))
is("writing", file:write("first\n", 2, " ", 2.5, "\nlast"), file)
is("a place", file:seek("cur"), 16)
file:close()
local lines = {}
for line in io.lines(name) do
  lines[#lines + 1] = line
end
is("the lines", table.concat(lines, "|"), "first|2 2.5|last")
file = assert(io.open(name, "r+b"))
is("a line and two numbers", string.format("%s %d %.1f", file:read("L", "n", "n")), "first\n 2 2.5")
is("the end", file:seek("end"), 16)
file:write("!")
file:seek("set", 6)
is("the rest", file:read("a"), "2 2.5\nlast!")
is("nothing more", file:read("l"), nil)
file:close()
is("a closed file", pcall(file.read, file), false)
is("another name", os.rename(name, name .. ".old"), true)
is("the old name", select(2, io.open(name)), name .. ": No such file or directory")
is("removing it", os.remove(name .. ".old"), true)
is("removing it again", select(3, os.remove(name .. ".old")), 2)

-- A larger one: 20,000 lines.
name = os.tmpname()
file = assert(io.open(name, "w"))
for number = 1, 20000 do
  file:write(number, "\t", number * 0.25, "\n")
end
file:close()
local sum = 0
for number, quarter in io.lines(name, "n", "n") do
  sum = sum + quarter * 4 - number
end
is("a sum over a file", sum, 0.0)
os.remove(name)

-- The date and the time.
is("a date", os.date("!%Y-%m-%d %H:%M:%S %A", 1e9 // 1 | 0), "2001-09-09 01:46:40 Sunday")
local now = os.time()
is("this year", os.date("*t", now).year >= 2026, true)
is("a day later", os.time({ year = 2024, month = 2, day = 30, hour = 12 }) - os.time({ year = 2024, month = 3, day = 1, hour = 12 }), 0)
is("a time that passes", os.clock() >= 0 and os.difftime(now + 5, now), 5.0)

-- The Command Prompt does something for it.
is("there is one", os.execute(), true)
is("a command", table.concat({ select(2, os.execute("true")) }, " "), "exit 0")
is("one that fails", table.concat({ tostring(os.execute("exit 7")), select(2, os.execute("exit 7")) }, " "), "nil exit 7")
name = os.tmpname()
os.execute("echo said at the prompt > " .. name)
is("what it writes", io.open(name):read("a"), "said at the prompt\n")
os.remove(name)
is("a variable that nobody has", os.getenv("NOBODY_HAS_THIS"), nil)
-- Commands that run beside it: it reads what one of them writes, and writes what the other one reads.
local command = io.popen("echo said beside it; exit 3")
is("popen", command:read("a"), "said beside it\n")
is("the end of that", table.concat({ tostring(command:close()), select(2, io.popen("exit 3"):close()) }, " "), "nil exit 3")
name = os.tmpname()
command = io.popen("sort > " .. name, "w")
command:write("Eve\nAnna\n")
is("written to it", table.concat({ select(2, command:close()) }, " "), "exit 0")
is("what it made of that", io.open(name):read("a"), "Anna\nEve\n")
os.remove(name)

-- Much memory that comes and goes.
local all = {}
for number = 1, 200000 do
  all[number % 1000 + 1] = { number, tostring(number), { number } }
end
is("a table", all[1][2], "200000")
collectgarbage()
is("memory", collectgarbage("count") < 2000, true)

-- Four hundred thousand small things that nobody has any more, twenty thousand longer texts in no order, and then more than there is.
all = {}
for number = 1, 400000 do
  all[number] = { number }
end
for number = 1, 20000 do
  all[number] = string.rep("text", 300 + number % 200)
end
for number = 1, 20000 do
  local other = math.random(number)
  all[number], all[other] = all[other], all[number]
end
for number = 1, #all do
  all[number] = false
end
all = nil
collectgarbage()
is("too much", select(2, pcall(string.rep, "x", 1 << 30)), "not enough memory")
is("much", #string.rep("x", 8000000), 8000000)

-- As deep as it goes, and no deeper.
local function deep(n) return n == 0 and 0 or 1 + deep(n - 1) end
is("deep", deep(150000), 150000)
local function endless() return 1 + endless() end
is("without an end", select(2, pcall(endless)):match("stack overflow"), "stack overflow")

print(string.format("%d are right, %d are wrong", right, wrong))
os.exit(wrong == 0)
