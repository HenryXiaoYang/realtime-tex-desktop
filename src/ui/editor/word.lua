-- make4ht run so that it starts only the programs a conversion needs, on files of its own names:
-- what it runs, and the files it works on, are named in files the document has a say in.
-- `texlua word.lua STEM.tex [SANDBOX]`, in the folder of the document (a copy); SANDBOX is what
-- the commands after LaTeX are run by, where the system has one.
local tex, sandbox = arg[1], arg[2] and arg[2] .. " " or ""
local stem = tex:match("^([%w_][%w_-]*)%.tex$") or error("not a plain name: " .. tex)
local windows = os.type == "windows"

-- a module is TeX's, never one lying in the folder
package.path, package.cpath = "", ""
kpse.set_program_name("luatex")
local make4ht = kpse.find_file("make4ht", "texmfscripts") or error("make4ht is not there")
local load_module = require
function require(name)
  if not package.loaded[name] then
    local file = kpse.find_file(name, "lua")
    if file and not file:match("^/") and not file:match("^%a:") then error("module " .. name) end
  end
  return load_module(name)
end

local real_execute, real_popen, rename, remove = os.execute, io.popen, os.rename, os.remove
local open = io.open
local drawn = false

local function refuse(what)
  print("[ERROR]   export: the document asks for something an export does not do (" .. what .. ")")
  os.exit(1)
end

local function contents(name)
  local f = open(name, "rb")
  if not f then return nil end
  local all = f:read("*a")
  f:close()
  return all
end

local function write(name, text)
  local f = open(name, "wb") or refuse("a file")
  f:write(text)
  f:close()
end

-- the name of a file the conversion makes: in the folder, and the document's own
local function own(name)
  return name:sub(1, #stem) == stem and name:sub(#stem + 1):match("^[%w_-]*%.%w+$") ~= nil
end

-- a picture's name: in the project, no option, and nothing odd in it
local function picture(name)
  local _, ups = name:gsub("%.%./", "")
  return name ~= "" and not name:find('[%c"\\:]') and not name:find("^[/%-]")
    and not name:find("/%-") and ups <= 2
end

-- how many bytes follow each of a .dvi's commands (the ones with text of their own are below)
local operands = { [132] = 8, [137] = 8, [139] = 44 }
for op = 0, 238 do operands[op] = operands[op] or 0 end
for _, first in ipairs { 128, 133, 143, 148, 153, 157, 162, 167, 235 } do
  for i = 0, 3 do operands[first + i] = i + 1 end
end

-- what a \special says to tex4ht: no files but the document's own, no programs
local function check_special(text)
  local op, rest = text:match("^t4ht%*?([<>!])(.*)$")
  if not op then return end
  if op == "!" and text:match("^t4ht%*") then refuse("a program") end
  local fine = rest == "" or own(rest) or (rest:match("%.4og$") and picture(rest))
  if op ~= "!" and not (fine and #rest <= 200) then refuse("a file") end
end

-- before tex4ht reads the document's .dvi: each of its specials
local function check_dvi()
  local dvi = contents(stem .. ".dvi") or refuse("no .dvi")
  local at = 1
  local function number(bytes)
    local n = 0
    for _ = 1, bytes do
      n = n * 256 + (dvi:byte(at) or refuse("its .dvi"))
      at = at + 1
    end
    return n
  end
  while true do
    local op = number(1)
    if op >= 239 and op <= 242 then
      local len = number(op - 238)
      check_special(dvi:sub(at, at + len - 1))
      at = at + len
    elseif op >= 243 and op <= 246 then
      at = at + op - 242 + 12
      local len = number(1)
      at = at + len + number(1)
    elseif op == 247 then
      at = at + 13
      at = at + number(1)
    elseif op == 248 then
      return
    else
      at = at + (operands[op] or refuse("its .dvi"))
    end
  end
end

-- tex4ht's list of what it made and what is to be done: the files and drawings of the document
local function check_lg()
  local out = {}
  for line in (contents(stem .. ".lg") or ""):gmatch("[^\r\n]+") do
    local file = line:match("^File: (.*)$")
    local og = file and file:match("^(.*)%.4og$")
    local source, to = line:match("^%-%-%- needs %-%-%- (.-)%[%d+%] ==> (.*) %-%-%-$")
    local fine
    if file then
      fine = own(file) or (og and picture(og))
    elseif line:find("needs", 1, true) then
      fine = source == stem .. ".idv" and own(to)
    else
      fine = not line:find("File:", 1, true)
    end
    if fine then out[#out + 1] = line end
  end
  write(stem .. ".lg", table.concat(out, "\n") .. "\n")
end

-- the drawings (t4ht's work, which is not run): no PostScript, which is a program
local function draw()
  for line in (contents(stem .. ".lg") or ""):gmatch("[^\n]+") do
    local page, to = line:match("%.idv%[(%d+)%] ==> (.*) %-%-%-$")
    -- (its name goes into a command: the document's own, letters and digits)
    if page and to:match("%.svg$") and own(to) then
      real_execute(sandbox .. string.format(
        'dvisvgm -n -v1 -p %s --exact -c 1.4,1.4 --embed-bitmaps --no-specials=em,html,papersize,pdf,ps,tpic -o "%s" "%s.idv"',
        page, to, stem))
    end
  end
end

-- the XML given to xtpipes: the steps TeX4ht's own files ask for, and no others
local function check_xml(name)
  for _, pattern in ipairs { "4xt", "class", "jar" } do
    for file in lfs.dir(".") do
      if file:match("%." .. pattern .. "$") then remove(file) end
    end
  end
  local xml = contents(name) or refuse("no text")
  -- (read as it is read here: in UTF-8)
  if not xml:match("^<%?xml[^>]* encoding=['\"][Uu][Tt][Ff]%-8['\"][^>]*>") or xml:find("%z") then
    refuse("an encoding")
  end
  xml = xml:gsub("<%?xtpipes(.-)%?>", function(attributes)
    local file = attributes:match("^%s+file%s*=%s*['\"](oo%-%w+%.4xt)['\"]%s*$")
    if file ~= "oo-text.4xt" and file ~= "oo-math.4xt" then return "" end
  end)
  xml = xml:gsub("<!DOCTYPE[^>]*>", function(doctype)
    if not doctype:match("^<!DOCTYPE math PUBLIC \"%-//W3C//DTD MathML [%d.]+//EN\" \"http://www%.w3%.org/Math/DTD/[%w/.]+\">$") then
      return ""
    end
  end)
  if xml:find("<!ENTITY", 1, true) then refuse("an entity") end
  write(name, xml)
end

local function remove_dir(dir)
  for name in lfs.dir(dir) do
    if name ~= "." and name ~= ".." then
      local path = dir .. "/" .. name
      if lfs.symlinkattributes(path, "mode") == "directory" then remove_dir(path) else remove(path) end
    end
  end
  lfs.rmdir(dir)
end

-- what io.popen gives for a command that has ended: what it said, and how it went
local function ended(said, ok, how, status)
  return {
    read = function() return said end,
    lines = function() return said:gmatch("[^\n]+") end,
    close = function() return ok, how, status end,
  }
end

-- one command of make4ht's: done here, run as it is, or refused
local function run(command, execute)
  local verb, from, to = command:match('^(%a+) +"([^"]*)" "([^"]*)"$')
  if verb == "cp" or verb == "copy" or verb == "mv" or verb == "move" then
    if windows then from, to = from:gsub("\\", "/"), to:gsub("\\", "/") end
    if to:match("^/") or to:find("..", 1, true) or to:find(":", 1, true) then refuse("a file") end
    if lfs.attributes(to, "mode") == "directory" then to = to .. "/" .. from:match("[^/]*$") end
    if verb == "mv" or verb == "move" then
      if not own(from) then refuse("a file") end
      rename(from, to)
    else
      local all = contents(from)
      if all then write(to, all) end
    end
    return 0
  end
  local dir = command:match("^rm %-rd (odt%d+)$") or command:match("^rd /s/q (odt%d+)$")
  if dir then
    remove_dir(dir)
    return 0
  end
  if command:match("^dvilualatex ") and not drawn then
    return execute(command)
  end
  if command:match("^tex4ht [%w%s/!.-]*\"" .. stem:gsub("%-", "%%-") .. "%.dvi\"$") and not drawn then
    drawn = true
    check_dvi()
    remove("tex4ht.env")
    remove(".tex4ht")
    local result = execute(sandbox .. command)
    -- io.popen gives it back while tex4ht is still writing: its list is checked once it ends
    if io.type(result) == "file" then
      local said = result:read("*a")
      result = ended(said, result:close())
    end
    check_lg()
    return result
  end
  if command:match("^t4ht ") then
    draw()
    return 0
  end
  if command:match("^java %-classpath ") then
    local to, xml = command:match('" %-o "([^"]*)" "([^"]*)"$')
    if not (to and own(to) and own(xml)) then refuse("a file") end
    check_xml(xml)
    return execute(sandbox .. command)
  end
  if command:match("^zip %-q0X \"[%w_-]+%.odt\" mimetype$") or command == "zip -v" then
    return execute(sandbox .. command)
  end
  if command:match("^zip %-r \"[%w_-]+%.odt\" %*$") then
    return execute(sandbox .. command:gsub("%*$", "."))
  end
  local image = command:match("^ebb %-x %-O (odt%d+/Pictures/[%w_][%w_.-]*)$")
  local head = image and contents(image) or ""
  if head:sub(1, 4) == "\137PNG" or head:sub(1, 3) == "\255\216\255" then
    return execute(sandbox .. command)
  end
  if command:match("^ebb ") or command:match("^tidy ") or command == "miktex-zip -v" then
    return 1
  end
  refuse("a program")
end

function os.execute(command)
  if not command then return true end
  return run(command, real_execute)
end

function io.popen(command, mode)
  local result = run(command, function(c) return real_popen(c, mode) end)
  -- (a number: a command that was not run, or done here)
  return type(result) == "number" and ended("", result == 0, "exit", result) or result
end

os.spawn, os.exec = nil, nil
local n = 0
function os.tmpname()
  n = n + 1
  return "odt" .. n
end

-- only TeX's own settings, not one found beside the document
arg = { [0] = make4ht, "-l", "-f", "odt", tex }
logging = require "make4ht-logging"
local config = require "make4ht-config"
config.find_config = function() end
config.find_xdg_config = function() end
dofile(make4ht)
