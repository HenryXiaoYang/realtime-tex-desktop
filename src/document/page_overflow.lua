
-- Only a single-column output box can return material to the page builder.
-- A shipout wrapper (including a two-column page) is already immutable here.
local column, current = rtd_column, nil
function rtd_column(box, ...)
  current = box
  column(box, ...)
  current = nil
end

-- The vertical reservation accounts for the graphic but not the extra gap
-- when a tall indivisible box has to clear it. Keep the longest fitting
-- prefix, handing the original nodes back rather than copying their writes.
local fits = plan
plan = function(groups, objects, left, right, end_y, limit, tighten)
  if fits(groups, objects, left, right, end_y, limit, tighten) then return true end
  if not current or tighten < 2*pt or tex.box['rtd@carry'] then return false end
  -- The prefix is monotone: later boxes cannot make an earlier overflow fit.
  -- Search over references only; never copy or detach nodes during a trial.
  local lo, hi, prefix = 0, #groups, {}
  while hi-lo > 1 do
    local mid = math.floor((hi+lo)/2)
    for i=1,mid do prefix[i] = groups[i] end
    for i=#prefix,mid+1,-1 do prefix[i] = nil end
    if fits(prefix,objects,left,right,groups[mid].bottom,limit,tighten) then
      lo = mid
    else
      hi = mid
    end
  end
  local cut = groups[lo+1].box
  for i=#groups,lo+1,-1 do groups[i] = nil end
  if lo > 0 then fits(groups,objects,left,right,groups[lo].bottom,limit,tighten) end
  -- Keep the heading's penalties, glue and writes with its first line.
  while cut.prev and cut.prev.id ~= H and cut.prev.id ~= V and cut.prev.id ~= R do
    cut = cut.prev
  end
  if cut.prev then cut.prev.next = nil else current.list = nil end
  cut.prev = nil
  tex.box['rtd@carry'] = node.vpack(cut)
  return true
end
