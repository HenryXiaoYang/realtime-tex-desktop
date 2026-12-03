-- make4ht run so that it starts only the programs a conversion needs, on files of its own names:
-- what it runs, and the files it works on, are named in files the document has a say in.
-- `texlua word.lua STEM.tex STAGE [SANDBOX]`, in the folder of the document (a copy). What comes
-- after LaTeX runs in STAGE, a folder made then, which has only what is put there: LaTeX may have
-- written anything into the document's. SANDBOX is what those commands are run by, where the
-- system has one.
local tex, stage, sandbox = arg[1], arg[2], arg[3] and arg[3] .. " " or ""
local home = lfs.currentdir()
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
local open, chdir = io.open, lfs.chdir
local staged = false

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

-- the folders of path `name` made in the stage
local function make_folders(name)
  for at in name:gmatch("()/") do lfs.mkdir(stage .. "/" .. name:sub(1, at - 1)) end
end

-- what a \special says to tex4ht: no files but the document's own, no programs
local function check_special(text)
  local op, rest = text:match("^t4ht%*?([<>!])(.*)$")
  if not op then return end
  if op == "!" and text:match("^t4ht%*") then refuse("a program") end
  local fine = rest == "" or own(rest) or (rest:match("%.4og$") and picture(rest))
  if op ~= "!" and not (fine and #rest <= 200) then refuse("a file") end
  make_folders(rest)
end

-- whether `tfm` is a font's measures: its parts are as long as it says, and each character's
-- measures are in them
local function is_tfm(tfm)
  local function half(i)
    local a, b = tfm:byte(2 * i + 1, 2 * i + 2)
    return a * 256 + b
  end
  if #tfm < 24 then return false end
  local lh, bc, ec, nw, nh, nd, ni = half(1), half(2), half(3), half(4), half(5), half(6), half(7)
  if bc > ec + 1 or ec > 255 or lh < 2 or nw == 0 or nh == 0 or nd == 0 or ni == 0 then return false end
  local all = 6 + lh + ec - bc + 1
  for i = 4, 11 do all = all + half(i) end
  if all ~= half(0) or #tfm ~= 4 * all then return false end
  for c = 0, ec - bc do
    local width, high, italic = tfm:byte(24 + 4 * (lh + c) + 1, 24 + 4 * (lh + c) + 3)
    if width >= nw or high // 16 >= nh or high % 16 >= nd or italic // 4 >= ni then return false end
  end
  return true
end

-- before tex4ht reads the document's `dvi`: each of its specials. The fonts it names.
local function check_dvi(dvi)
  local at, fonts = 1, {}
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
      local area, len = number(1), number(1)
      fonts[dvi:sub(at + area, at + area + len - 1)] = true
      at = at + area + len
    elseif op == 247 then
      at = at + 13
      at = at + number(1)
    elseif op == 248 then
      return fonts
    else
      at = at + (operands[op] or refuse("its .dvi"))
    end
  end
end

-- the stage made: the .dvi, and the log its options are read from
local function set_stage()
  -- (two deep: a picture's `../../a.png` is written in it all the same)
  local first = stage:match("^(.*)/[^/]*/[^/]*$")
  for _, folder in ipairs { first, first .. "/a", stage } do
    if not lfs.mkdir(folder) then refuse("a folder") end
  end
  local dvi = contents(stem .. ".dvi") or refuse("no .dvi")
  -- (its fonts' measures, where the document has them)
  for font in pairs(check_dvi(dvi)) do
    local all = font:match("^%w[%w_-]*$") and contents(font .. ".tfm")
    if all and is_tfm(all) then write(stage .. "/" .. font .. ".tfm", all) end
  end
  write(stage .. "/" .. stem .. ".dvi", dvi)
  write(stage .. "/" .. stem .. ".log", contents(stem .. ".log") or "")
  chdir(stage)
  staged = true
end

-- make4ht goes back to the folder it started in: the stage, from here on
function lfs.chdir(folder)
  return chdir(staged and folder == home and stage or folder)
end

-- a picture of the document's put into the stage, and the name it has there: pictures of two
-- folders may have one name
local taken, names = {}, {}
local function take_picture(name)
  if taken[name] then return taken[name] end
  local base = name:match("[^/]*$")
  local kind = base:lower():match("%.(%w+)$")
  local kinds = { png = 1, jpg = 1, jpeg = 1, gif = 1, svg = 1, pdf = 1, eps = 1, emf = 1, wmf = 1 }
  if not kinds[kind] or not picture(name) then return nil end
  local all, own_name, n = contents(home .. "/" .. name), base, 1
  while names[own_name:lower()] do
    n = n + 1
    own_name = base:gsub("%.(%w+)$", "-" .. n .. ".%1")
  end
  names[own_name:lower()], taken[name] = true, own_name
  if all then write(own_name, all) end
  return own_name
end

-- tex4ht's list of what it made and what is to be done: the files and drawings of the document
local function check_lg()
  local out, shown, texts = {}, {}, {}
  for line in (contents(stem .. ".lg") or ""):gmatch("[^\r\n]+") do
    local file = line:match("^File: (.*)$")
    local og = file and file:match("^(.*)%.4og$")
    local source, to = line:match("^%-%-%- needs %-%-%- (.-)%[%d+%] ==> (.*) %-%-%-$")
    local fine
    local base = og and take_picture(og)
    if base then
      line, fine = "File: " .. base .. ".4og", true
      local as = og:match("[^/]*$")
      shown[as] = shown[as] or {}
      table.insert(shown[as], base)
    elseif file then
      fine = own(file) and not og
      if fine and (file:match("%.4oo$") or file:match("%.4of$")) then texts[file] = true end
    elseif line:find("needs", 1, true) then
      fine = source == stem .. ".idv" and own(to)
    else
      fine = not line:find("File:", 1, true)
    end
    if fine then out[#out + 1] = line end
  end
  write(stem .. ".lg", table.concat(out, "\n") .. "\n")
  -- the pictures that have another name here, named so where they are shown, in their order
  for file in pairs(texts) do
    local text = contents(file)
    if text then
      local uses, at = {}, {}
      for as in text:gmatch('"Pictures/([^"]*)"') do uses[as] = (uses[as] or 0) + 1 end
      text = text:gsub('"Pictures/([^"]*)"', function(as)
        local bases = shown[as]
        if not bases or uses[as] ~= #bases then return nil end
        at[as] = (at[as] or 0) + 1
        return '"Pictures/' .. bases[at[as]] .. '"'
      end)
      write(file, text)
    end
  end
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

-- what is wrong with the XML for xtpipes, if anything: it is UTF-8, says so first, and has no
-- instruction and no declaration but those TeX4ht writes for a document of this name, exactly
local function xml_fault(xml, name)
  local first = {
    "<?xml version='1.0' encoding='UTF-8' ?>",
    '<?xml version="1.0" encoding="UTF-8" ?>',
    '<?xml version="1.0" encoding="UTF-8"?>',
  }
  local allowed = {
    "<?xtpipes  file='oo-text.4xt'?>",
    '<?xtpipes file="oo-text.4xt" ?>',
    '<?xtpipes file="oo-math.4xt" ?>',
    "<?tex4ht-lg  file='" .. name .. ".lg'?>",
    '<?tex4ht-lg file="' .. name .. '.lg" ?>',
    '<!DOCTYPE math PUBLIC "-//W3C//DTD MathML 2.0//EN" "http://www.w3.org/Math/DTD/mathml2/mathml2.dtd">',
    "<!--",
  }
  local function at(position, list)
    for _, text in ipairs(list) do
      if xml:sub(position, position + #text - 1) == text then return text end
    end
  end
  if not utf8.len(xml) or xml:find("\0", 1, true) then return "an encoding" end
  local start = at(1, first)
  if not start then return "an encoding" end
  local from = #start + 1
  while true do
    local position = xml:find("<[?!]", from)
    if not position then return nil end
    local text = at(position, allowed)
    if not text then return xml:sub(position, position + 1) == "<?" and "an instruction" or "a declaration" end
    from = position + #text
  end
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

-- xtpipes run on `from` for `to`, in a folder with nothing else in it but the list it reads
local pipes = 0
local function run_pipes(command, from, to, execute)
  if not (own(to) and own(from)) then refuse("a file") end
  local xml, list = contents(from) or refuse("no text"), contents(stem .. ".lg") or ""
  local fault = xml_fault(xml, stem)
  if fault then refuse(fault) end
  pipes = pipes + 1
  local folder = stage .. "/../pipes" .. pipes
  if not lfs.mkdir(folder) then refuse("a folder") end
  write(folder .. "/document.tmp", xml)
  write(folder .. "/" .. stem .. ".lg", list)
  chdir(folder)
  local result = execute(sandbox .. command:gsub('" %-o "[^"]*" "[^"]*"$', '" -o "document.xml" "document.tmp"'))
  chdir(stage)
  if io.type(result) == "file" then
    local said = result:read("*a")
    result = ended(said, result:close())
  end
  local made = contents(folder .. "/document.xml")
  if made then write(to, made) end
  return result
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
  if command:match("^dvilualatex ") and not staged then
    return execute(command)
  end
  if command:match("^tex4ht [%w%s/!.-]*\"" .. stem:gsub("%-", "%%-") .. "%.dvi\"$") and not staged then
    set_stage()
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
    if not to then refuse("a file") end
    return run_pipes(command, xml, to, execute)
  end
  if command:match("^zip %-q0X \"[%w_-]+%.odt\" mimetype$") or command == "zip -v" then
    return execute(sandbox .. command)
  end
  if command:match("^zip %-r \"[%w_-]+%.odt\" %*$") then
    return execute(sandbox .. command:gsub("%*$", "."))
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
