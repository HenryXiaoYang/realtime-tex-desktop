
-- Reserve the union of the picture bands before TeX chooses its page break.
-- The caption is already in the measured box. Do not shorten a column for
-- pictures in the margin, or count the same vertical space twice.
function rtd_room(objects, left, top, width, height)
  local bands = {}
  for _, o in ipairs(objects) do
    if o[5] and o[1] < left+width and o[3] > left then
      local a, b = max(top,o[2]-5*pt), min(top+height,o[4]+5*pt)
      if a < b then bands[#bands+1] = {a,b} end
    end
  end
  table.sort(bands, function(a,b) return a[1] < b[1] end)
  local used, bottom = 0, top
  for _, band in ipairs(bands) do
    if band[2] > bottom then
      used = used + band[2] - max(bottom,band[1])
      bottom = band[2]
    end
  end
  if used == 0 then return 0 end
  -- Allow for the first baseline below the exclusion. Leave a positive
  -- page goal even for an oversized picture (LaTeX retries empty columns).
  return max(0,min(used+14*pt,height-48*pt))
end

-- A section heading has larger type than the body. Its trailing stretch
-- fills the column but is not part of the title that must fit in one span.
local function heading_width(n, normal)
  local wide, pen, ink = false, 0, 0
  for child in node.traverse(n.list) do
    if child.id == glyph then
      local f = font.getfont(child.font)
      if f and f.size > normal*1.04 then wide = true end
    end
    pen = pen + size(child,n)
    if child.id == glyph or child.id == H or child.id == V then ink = pen end
  end
  if wide and ink > 0 then return ink end
end

-- The column is still packed to the reduced height. Keep its effective glue
-- and move whole floats/tables with the surrounding text, not their contents.
function rtd_column(box, objects, left, top, normal)
  if not box or not box.list then return end
  -- Very narrow strips produce isolated words or strands of list labels.
  local minimum = min(7*normal, box.width/4)
  for _, o in ipairs(objects) do
    if o[5] and o[1] < left+box.width and o[3] > left then
      if o[1]-left < minimum then o[1] = min(o[1],left) end
      if left+box.width-o[3] < minimum then o[3] = max(o[3],left+box.width) end
    end
  end
  local y, end_y, limit = top, top, top+box.height+box.depth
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
      local h, d = n.height, n.depth
      if id == R then h, d = max(0,h), max(0,d) end
      local bottom = y+h+d
      if id == H and sub == line and n.list and n.dir == 'TLT' and h+d < normal*2 then
        local title = heading_width(n, normal)
        if title then
          groups[#groups+1] = {box=n,x=x,y=y,bottom=bottom,width=title}
          previous = nil
        else
          previous = paragraph(groups,n,x,y,previous)
        end
      else
        previous = nil
        if id == H and (boxes[sub] == 'equation' or (in_display and boxes[sub] == 'alignment')) then
          groups[#groups+1] = equation(n,x,y,bottom)
        elseif bottom > y then
          groups[#groups+1] = {box=n, x=x, y=y, bottom=bottom, width=box.width}
        end
      end
      if bottom > y then end_y = max(end_y,bottom) end
      y = bottom
    elseif id ~= penalty then previous = nil end
  end
  apply(box,groups,objects,left,end_y,limit)
end
