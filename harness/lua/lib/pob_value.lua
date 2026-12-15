-- PoB values made encodable by lib.canon: `require("lib.pob_value")`. Used by dump_data.lua and
-- the L1/L2 generators. Requiring it creates no globals.

local canon = require("lib.canon")

local pob_value = {}

-- Keys of `t` in a fixed order: numbers ascending, then strings by their bytes.
function pob_value.sorted_keys(t)
	local keys = {}
	for k in next, t do
		keys[#keys + 1] = k
	end
	table.sort(keys, function(a, b)
		if type(a) ~= type(b) then
			return type(a) == "number"
		end
		return a < b
	end)
	return keys
end

-- Spec: crosscheck.md §3.1. "<file relative to PoB src/>:<linedefined>".
function pob_value.fn_site(f)
	local info = debug.getinfo(f, "S")
	local file = info.source:gsub("^@", ""):gsub("^/pob/src/", ""):gsub("^%./", "")
	assert(info.what == "Lua" and not file:find("^/"), "pob_value: function outside PoB src/: " .. file)
	return file .. ":" .. info.linedefined
end

-- A copy of `v` with no metatables, each function replaced by a canon.fn marker keyed by
-- `key` and its path. A table reached twice is copied twice; a cycle is an error.
function pob_value.plain(v, key, open)
	local kind = type(v)
	if kind == "function" then
		return canon.fn(pob_value.fn_site(v), key)
	elseif kind ~= "table" then
		return v
	end
	open = open or {}
	assert(not open[v], "pob_value: cycle at " .. key)
	open[v] = true
	local copy = {}
	for k, child in next, v do
		copy[k] = pob_value.plain(child, key .. "/" .. tostring(k), open)
	end
	open[v] = nil
	return copy
end

return pob_value
