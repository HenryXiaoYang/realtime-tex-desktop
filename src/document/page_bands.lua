
-- Included after page_wrap and page_pictures in the same Lua chunk. A band
-- spans the whole column, even when the foreground box itself is narrow.
-- TeX can change line breaks after a drop (or a later edit), so a boundary
-- chosen on the old page can end up inside a paragraph on the next pass.
local side_flow = flow
flow = function(group, objects, top, limit, tighten)
  local rows, bottom = side_flow(group, objects, top, limit, tighten)
  if not rows then return end
  local start = top
  while #rows > 0 do
    local below = start
    for _, o in ipairs(objects) do
      if o[7] and rows[1].base < o[2] and bottom > o[4] then
        below = max(below, o[4]+5*pt)
      end
    end
    if below == start then break end
    -- If an exceptionally long paragraph cannot fit below the band on this
    -- page, keep its non-overlapping rows rather than dropping the column.
    local next_rows, last = side_flow(group, objects, below, limit, tighten)
    if not next_rows then break end
    rows, bottom, start = next_rows, last, below
  end
  return rows, bottom
end
