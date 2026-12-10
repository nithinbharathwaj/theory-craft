-- Compact JSON documents whose members keep a fixed order, such as golden.json (§5.1) and
-- trace.json (§7.2) of docs/design/crosscheck.md: `require("lib.doc")`. Values are canon leaves
-- or canon encodings (§3). Requiring lib.doc creates no globals.

local canon = require("lib.canon")

local concat = table.concat

local doc = {}

-- A canon value, or null for nil.
function doc.leaf(value)
	if value == nil then
		return "null"
	end
	return canon.encode(value)
end

-- A JSON object with its members in the given order; each field is { name, encoded value }.
function doc.object(fields)
	local members = {}
	for i, field in ipairs(fields) do
		members[i] = canon.encode(field[1]) .. ":" .. field[2]
	end
	return "{" .. concat(members, ",") .. "}"
end

-- A JSON array of `encode(item)` for each item of the sequence `list`.
function doc.array(list, encode)
	local items = {}
	for i, item in ipairs(list) do
		items[i] = encode(item)
	end
	return "[" .. concat(items, ",") .. "]"
end

return doc
