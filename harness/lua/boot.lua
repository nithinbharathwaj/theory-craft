-- Boots PoB headless for a harness script: `require("boot")` from /pob/src.
-- stdout is reserved for the script's JSON, so print() goes to stderr. A startup prompt is fatal.

print = function(...)
	local parts = { ... }
	for i = 1, select("#", ...) do
		parts[i] = tostring(parts[i])
	end
	io.stderr:write(table.concat(parts, "\t"), "\n")
end

-- HeadlessWrapper waits on io.read() after a startup prompt; fail instead of reading stdin.
local read = io.read
io.read = function()
	error("PoB startup prompt: " .. tostring(__mainObject__ and __mainObject__.promptMsg))
end
dofile("HeadlessWrapper.lua")
io.read = read

assert(not __mainObject__.promptMsg, "PoB startup prompt: " .. tostring(__mainObject__.promptMsg))
assert(build, "PoB did not reach BUILD mode")
