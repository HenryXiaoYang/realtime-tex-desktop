-- Included verbatim in luacode*. Run on the actual ShipoutBox, before rtex
-- captures it. Coordinates (including all the calculations below) are sp.
-- No PDF transforms: preview, selection and PDF must see the same nodes.
local H, V, G = node.id('hlist'), node.id('vlist'), node.id('glue')
local K, R, M = node.id('kern'), node.id('rule'), node.id('math')
local glyph, disc, penalty = node.id('glyph'), node.id('disc'), node.id('penalty')
local boxes = node.subtypes('hlist')
local line = 1
local leftskip, rightskip, space, xspace, parfill = 8, 9, 13, 14, 15
local pt, inch = 65536, 4736286
local min, max = math.min, math.max
local function round(x) return math.floor(x + 0.5) end

-- Intersect each padded obstacle with the *whole* ink band, not just its
-- baseline. Cut the union out of the row, keeping even short second slots.
local function slots(objects, left, right, top, bottom)
  local cuts = {}
  for _, o in ipairs(objects) do
    local a, b, c, d, image = o[1], o[2], o[3], o[4], o[5]
    local pad = (image and 5 or 4) * pt + (o[6] or 0)
    if top - pad < max(b,d) and bottom + pad > min(b,d)
        and left - pad < max(a,c) and right + pad > min(a,c) then
      if not image and b ~= d then
        local function x(y) return a + (c-a) * max(0, min(1, (y-b)/(d-b))) end
        a, c = x(top-pad), x(bottom+pad)
      end
      local l, r = math.floor(min(a,c)-pad), math.ceil(max(a,c)+pad)
      if l < right and r > left then cuts[#cuts+1] = {l, r} end
    end
  end
  if #cuts == 0 then return nil end
  table.sort(cuts, function(a,b) return a[1] < b[1] end)
  local free = {}
  for _, cut in ipairs(cuts) do
    if left < cut[1] then free[#free+1] = {left, cut[1]} end
    left = max(left, cut[2])
  end
  if left < right then free[#free+1] = {left, right} end
  return free
end

-- As in rtex-dl-walk, a box's shift is across the direction of its parent.
-- Measure paragraph material at natural glue widths, other boxes as packed.
local function size(n, parent)
  local id = n.id
  if id == H or id == V then return n.width, n.height-n.shift, n.depth+n.shift end
  if id == glyph then
    local w = n.width
    return w + round(w * n.expansion_factor / 1000000), n.height+n.yoffset, n.depth-n.yoffset
  end
  if id == K then return n.kern + n.expansion_factor, 0, 0 end
  if id == disc and n.replace then return node.dimensions(n.replace) end
  if id == R then return max(0,n.width), n.height, n.depth end
  if id == M and n.width == 0 then return n.surround, 0, 0 end
  if id == G or id == M then return parent and round(node.effective_glue(n,parent)) or n.width, 0, 0 end
  return n.width or 0, 0, 0
end

-- A word owns its original nodes, including attributes, discretionary
-- replacements, whatsits, and all material between math-on and math-off.
-- At shipout TeX has already discarded spaces at old line breaks. Restore
-- those from the text font, never between two halves of a broken word.
local function words(group)
  local result, reset, rejoin = {}, {}, {}
  local gap, normal, math_on, word = 0, 3*pt, false, nil
  local last_font, hyphen
  for j, box in ipairs(group.lines) do
    for n in node.traverse(box.list) do
      local id, sub = n.id, n.subtype
      local skip = id == G and (sub == leftskip or sub == rightskip or sub == parfill)
      local breakable = id == G and (sub == space or sub == xspace) and not math_on
        and not (n.prev and n.prev.id == penalty and n.prev.penalty >= 10000)
      if breakable and word and word.w > 0 then
        gap, word = n.width, nil
      end
      if not word then
        word = {gap=gap, w=0, h=0, d=0}
        result[#result+1] = word
      end
      word[#word+1] = n
      if skip or breakable then
        reset[#reset+1] = n
      else
        if id == M then math_on = sub == 0 end
        if id == glyph and not math_on then
          if last_font ~= n.font then
            last_font = n.font
            normal = font.getfont(last_font).parameters.space or normal
          end
          hyphen = false
        elseif id == disc then
          local prev = n.prev
          hyphen = prev and prev.id == glyph and (prev.char == 45 or prev.char == 0x2010)
          -- A taken automatic discretionary has its hyphen before the now
          -- empty disc. Put it back in pre only if both halves are here.
          if hyphen and sub == 3 and not n.pre and not n.replace and not n.post
              and j < #group.lines and n.next and n.next.id == G and n.next.subtype == rightskip then
            rejoin[#rejoin+1] = {n, prev}
            table.remove(word,#word-1)
            word.w = word.w-size(prev)
          end
        elseif id == M or id == H or id == V then hyphen = false end
        local w, h, d = size(n)
        word.w, word.h, word.d = word.w+w, max(word.h,h), max(word.d,d)
      end
    end
    if not math_on and not hyphen then gap, word = normal, nil end
  end
  return result, reset, rejoin
end

-- Greedy in reading order: finish a slot before jumping to the next one.
-- A wide first word can skip a slot or several entire rows. Never split it.
local function fill(items, first, free)
  local row = {h=0, d=0, first=first, x={}}
  local i = first
  for _, span in ipairs(free) do
    local x = span[1]
    local start = i
    while items[i] do
      local word = items[i]
      if i > start then x = x + word.gap end
      if x + word.w > span[2] then break end
      row.x[i] = x
      row.h, row.d = max(row.h,word.h), max(row.d,word.d)
      x, i = x+word.w, i+1
    end
  end
  row.last = i-1
  return row
end

local function flow(group, objects, top, limit, tighten)
  if not group.words then group.words, group.reset, group.rejoin = words(group) end
  local items, rows, i = group.words, {}, 1
  local left, right = group.x + group.indent, group.x + group.box.width - group.margin
  local step = max(4*pt, group.step-tighten)
  local base, bottom = top + group.box.height, top
  while i <= #items do
    local h, d, row = items[i].h, items[i].d
    -- A superscript or a fraction later in the row can change *both* the
    -- baseline and the exclusion. Only grow the test band, so this converges.
    repeat
      base = max(base, bottom + h + (#rows > 0 and pt or 0))
      if base + d > limit then return end
      local free = slots(objects, left, right, base-h, base+d) or {{left,right}}
      row = fill(items, i, free)
      if row.h <= h and row.d <= d then break end
      h, d = max(h,row.h), max(d,row.d)
    until false
    if row.last >= i then
      row.base = base
      rows[#rows+1] = row
      bottom, i = base + row.d, row.last+1
    end
    base = base+step
  end
  return rows, bottom
end

local function kern(w)
  local k = node.new(K)
  k.kern = w
  return k
end

-- Only relink after a complete layout fits. Detach all the old line lists
-- first; no node may be owned by two lists or freed with its former box.
local function replace(parent, group, rows, top)
  local lines = group.lines
  for _, box in ipairs(lines) do box.list = nil end
  for _, glue in ipairs(group.reset) do glue.width = 0 end
  for _, pair in ipairs(group.rejoin) do
    local d, hyphen = pair[1], pair[2]
    hyphen.prev, hyphen.next = nil, nil
    d.pre = hyphen
  end
  local attr = luatexbase and luatexbase.attributes.rtex_line
  local first = attr and node.has_attribute(group.box, attr)
  local function insert(n) parent.list = node.insert_before(parent.list, group.box, n) end
  for j, row in ipairs(rows) do
    local x, head, tail = group.x
    local function append(n)
      if tail then tail.next = n else head = n end
      n.prev, tail = tail, n
    end
    for i=row.first,row.last do
      local word = group.words[i]
      if row.x[i] ~= x then append(kern(row.x[i]-x)) end
      for _, n in ipairs(word) do append(n) end
      x = row.x[i]+word.w
    end
    tail.next = nil
    local box = node.new(H, line)
    box.attr, box.dir = lines[min(j,#lines)].attr, group.box.dir
    if first then node.set_attribute(box, attr, first+j-1) end
    box.width, box.shift = group.box.width, group.box.shift
    box.list, box.height, box.depth = head, row.h, row.d
    local gap = row.base-row.h-top
    if gap ~= 0 then insert(kern(gap)) end
    insert(box)
    top = row.base+row.d
  end
  local stop, n = lines[#lines].next, group.box
  while n ~= stop do
    local old = n
    parent.list, n = node.remove(parent.list, n)
    node.free(old)
  end
end

-- A paragraph is one run of like-shaped line boxes separated only by
-- interline glue and penalties. Do not absorb parskip, displays, inserts,
-- writes, forced breaks, or the next paragraph into the run.
local function paragraph(groups, n, x, y, previous)
  local group = previous
  if not group or group.x ~= x or group.box.width ~= n.width then
    group = {box=n, lines={}, x=x, y=y, indent=0, margin=0, step=tex.baselineskip.width}
    groups[#groups+1] = group
  elseif #group.lines == 1 then
    group.step = y+n.height - group.y-group.box.height
  end
  group.lines[#group.lines+1] = n
  group.bottom = y+n.height+n.depth
  local more = true
  for g in node.traverse_id(G, n.list) do
    if g.subtype == leftskip then group.indent = g.width
    elseif g.subtype == rightskip then group.margin = g.width
    elseif g.subtype == parfill or (g.subtype == 0 and g.stretch_order > 0) then more = false end
  end
  return more and group or nil
end

-- A numbered equation can be a column-wide box with a much smaller
-- equation and a separate tag. Likewise amsmath aligns cells with tabskip.
-- Move the formula cells together, keeping the number against the margin.
local function equation(box, left, y, bottom)
  local g = {box=box, x=left, y=y, bottom=bottom, width=box.width}
  local x = left
  for n in node.traverse(box.list) do
    local w = size(n,box)
    local kind = n.id == H and boxes[n.subtype]
    if kind == 'equation' or (kind == 'cell' and w > 0) then
      if not g.first then g.first, g.x = n, x end
      g.last, g.width = n, x+w-g.x
    elseif kind == 'equationnumber' then
      g.tag, g.tagwidth = x, w
    elseif kind == 'cell' and w == 0 then
      -- A right-aligned number in a zero-width final alignment cell.
      for child in node.traverse_id(H,n.list) do
        local width = node.dimensions(child.list)
        if width > 0 then g.tag, g.tagwidth = x-width, width end
      end
    end
    x = x+w
  end
  return g
end

-- Choose the nearest translation into a free span of the column; if it
-- won't fit on either side, clear the obstruction and move following text.
local function display(g, objects, left, right, top, limit)
  local y, height = top, g.bottom-g.y
  if g.tag then
    if g.tag < g.x then left = g.tag+g.tagwidth+4*pt else right = g.tag-4*pt end
  end
  while y + height <= limit do
    if not g.tag or not slots(objects,g.tag,g.tag+g.tagwidth,y,y+height) then
      local free = slots(objects, left, right, y, y+height)
      if not free then return 0, y-top end
      local best
      for _, span in ipairs(free) do
        if span[2]-span[1] >= g.width then
          local dx = max(span[1], min(g.x,span[2]-g.width))-g.x
          if not best or math.abs(dx) < math.abs(best) then best = dx end
        end
      end
      if best then return best, y-top end
    end
    y = y+4*pt
  end
end

-- Plan the entire vertical list before touching it. The surrounding TeX
-- vbox (column, text area, etc.) retains its dimensions and position, so
-- headers, footers and sibling columns stay put. A crowded page can spend
-- some of its leading rather than run off the paper or through a footer.
local function plan(groups, objects, left, right, end_y, limit, tighten)
  local dy = 0
  for _, g in ipairs(groups) do
    local top = g.y+dy
    g.top, g.rows, g.dx, g.down, g.compact = top, nil, nil, nil, nil
    if g.lines then
      if slots(objects, g.x, g.x+g.box.width, top, g.bottom+dy) then
        local rows, bottom = flow(g, objects, top, limit, tighten)
        if not rows then return false end
        g.rows, dy = rows, bottom-g.bottom
      elseif tighten > 0 then
        g.compact = {}
        for j=2,#g.lines do
          local box = g.lines[j]
          local glue = box.prev
          if glue.id == G and glue.subtype == 2 and glue.shrink == 0 then
            local amount = min(tighten, glue.width-pt)
            if amount > 0 then g.compact[glue], dy = amount, dy-amount end
          end
        end
      end
    else
      g.dx, g.down = display(g, objects, left, right, top, limit)
      if not g.dx then return false end
      dy = dy + g.down
    end
  end
  return end_y+dy <= limit
end

local function apply(parent, groups, objects, left, end_y, limit)
  if #groups == 0 then return end
  local hit = false
  for _, g in ipairs(groups) do
    if slots(objects,g.x,g.x+(g.width or g.box.width),g.y,g.bottom)
        or (g.tag and slots(objects,g.tag,g.tag+g.tagwidth,g.y,g.bottom)) then hit = true; break end
  end
  if not hit then return end
  for tighten=0,2*pt,pt do
    if plan(groups, objects, left, left+parent.width, end_y, limit, tighten) then
      for _, g in ipairs(groups) do
        if g.rows then replace(parent,g,g.rows,g.top)
        elseif g.compact then
          for glue, amount in pairs(g.compact) do glue.width = glue.width-amount end
        elseif g.dx then
          if g.first and g.dx ~= 0 then
            g.box.list = node.insert_before(g.box.list,g.first,kern(g.dx))
            g.box.list = node.insert_after(g.box.list,g.last,kern(-g.dx))
          elseif not g.first and g.box.shift then g.box.shift = g.box.shift+g.dx end
          if g.down > 0 then parent.list = node.insert_before(parent.list,g.box,kern(g.down)) end
        end
      end
      return
    end
  end
  texio.write_nl('term and log', 'RTD wrap: no room in this column; keeping original layout')
end

-- Follow the same box origins as rtex-dl-walk. Descend through page and
-- column wrappers, *not* through a paragraph into its math or graphics.
local function walk(box, objects, left, top)
  if not box.list or box.dir ~= 'TLT' then return end
  if box.id == H then
    local x = left
    for n in node.traverse(box.list) do
      if n.id == V or n.id == H then walk(n,objects,x,top+box.height+n.shift-n.height) end
      x = x + size(n,box)
    end
    return
  end
  local y, end_y = top, top
  local groups, previous, in_display = {}, nil, false
  for n in node.traverse(box.list) do
    local id, sub = n.id, n.subtype
    if id == G then
      y = y+round(node.effective_glue(n,box))
      if sub ~= 1 and sub ~= 2 then previous = nil end
      if sub == 4 or sub == 6 then in_display = true end
      if sub == 5 or sub == 7 then in_display = false end
    elseif id == K then y, previous = y+n.kern, nil
    elseif id == H or id == V or id == R then
      local x = left+(n.shift or 0)
      -- Only the running dimension of a rule is zero. Negative box
      -- dimensions otherwise affect the origins of everything below it.
      local h, d = n.height, n.depth
      if id == R then
        if h == -1073741824 then h = 0 end
        if d == -1073741824 then d = 0 end
      end
      local bottom = y+h+d
      if id == H and sub == line and n.list and n.dir == 'TLT' then
        previous = paragraph(groups,n,x,y,previous)
      else
        previous = nil
        if id == H and (boxes[sub] == 'equation' or (in_display and boxes[sub] == 'alignment')) then
          groups[#groups+1] = equation(n,x,y,bottom)
        elseif id ~= R then walk(n,objects,x,y) end
      end
      if bottom > y then end_y = max(end_y,bottom) end
      y = bottom
    elseif id ~= penalty then previous = nil end
  end
  apply(box,groups,objects,left,end_y,min(tex.pageheight,top+box.height+box.depth))
end

-- This is deliberately a page-local operation: TeX has already broken the
-- pages. It cannot undo prior hyphenation, repaginate, or infer transformed
-- ink from arbitrary PDF literals. Unsupported directions are left alone.
function rtd_wrap(box, obstacles)
  if not box or not obstacles or #obstacles == 0 then return end
  walk(box, obstacles, inch+tex.hoffset, inch+tex.voffset)
end
