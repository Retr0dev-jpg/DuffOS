-- A module for checks.lua, which finds it with `require` in the folder it is started in.
local words = {}

-- How often each word is in a text.
function words.count(text)
  local counts = {}
  for word in text:lower():gmatch("%a+") do
    counts[word] = (counts[word] or 0) + 1
  end
  return counts
end

return words
