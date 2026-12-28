-- Usage: luajit dumpDisplayStats.lua <PoB src/Modules/BuildDisplayStats.lua>
-- Writes PoB's displayStats rows to stdout as JSON, one row per line, in PoB's order.

colorCodes = setmetatable({}, { __index = function(_, name) return name end })

local rows = dofile(arg[1]).displayStats

local function quote(text)
	return '"' .. text:gsub('[%c"\\]', function(c) return string.format("\\u%04x", c:byte()) end) .. '"'
end

local FIELDS = {
	"stat", "label", "fmt", "pc", "mod", "flag", "lowerIsBetter", "compPercent", "hideStat",
	"overCapStat", "labelStat", "val", "childStat",
}

local out = {}
for _, row in ipairs(rows) do
	local parts = {}
	for _, field in ipairs(FIELDS) do
		local value = row[field]
		if type(value) == "string" then
			parts[#parts + 1] = quote(field) .. ":" .. quote(value)
		elseif type(value) == "boolean" then
			parts[#parts + 1] = quote(field) .. ":" .. tostring(value)
		end
	end
	if row.condFunc ~= nil then parts[#parts + 1] = '"cond":true' end
	if row.warnFunc ~= nil then parts[#parts + 1] = '"warn":true' end
	out[#out + 1] = "{" .. table.concat(parts, ",") .. "}"
end
io.write("[\n", table.concat(out, ",\n"), "\n]\n")
