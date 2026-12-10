-- Data dump v0 (PLAN M1-01, ADR-0002 §6): PoB's in-memory constants, enums, classes,
-- highPrecisionMods and tree nodes with their PoB-parsed mods, as canon nested JSON
-- (crosscheck.md §3.3) written through lib/emit.lua under .cache/harness/dump_data/.
--
-- Files (each one canon document; a .jsonl file has one per line):
--   constants.json               data.misc and every table of Data/Misc.lua, under its data.* name
--   enums.json                   ModFlag, KeywordFlag, SkillType
--   classes.json                 {"classes": tree.classes} after PoB's processing (by integerId)
--   high_precision_mods.json     data.highPrecisionMods and data.defaultHighPrecision
--   tree.json                    tree-level geometry: constants, groups, bounds, scaleImage, size
--   nodes/part-NNN.jsonl         one node per line, ascending by id, split below PART_BYTES
--   manifest.json                schema, counts, the files in order and the mod paths below
--
-- A node line holds `tree` (the node exactly as TreeData/<ver>/tree.lua gives it) and PoB's
-- computed fields under PoB's names: id, type, x, y, angle, linkedId, sd, mods (one entry per
-- stat line: list, extra, combined), modList, modKey, unknown, extra, keystoneMod, and `options`
-- (the same stat fields for each switchable or attribute option). `modList` is a mod list, so it
-- is sorted by canonical encoding (crosscheck.md §3.5). `linkedId`, `sd`, the per-line `mods` and
-- each parser result keep PoB's order: they are order-significant sequences. `linkedId` comes from
-- `pairs()` over the integer-keyed node table, which LuaJIT at the pin hashes by value, so its order
-- is fixed for a fixed insertion order.
--
-- Spec: crosscheck.md §15 (the normative description of these files).

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")

local OUT = ".cache/harness/dump_data/"
-- Spec: crosscheck.md §2. Half the 64 MiB per-file cap, so a part never nears it.
local PART_BYTES = 32 * 1024 * 1024
-- harness/pob.lock.toml `tree_version`.
local TREE_VERSION = "0_5"

-- Where the mods are in a node line; `*` matches any one key (crosscheck.md §3.2 encoded).
local NODE_MOD_PATHS = {
	"/keystoneMod",
	"/modList/*",
	"/mods/*/list/*",
	"/options/*/modList/*",
	"/options/*/mods/*/list/*",
}

-- Keys of `t` in a fixed order: numbers ascending, then strings by their bytes.
local function sorted_keys(t)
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
local function fn_site(f)
	local info = debug.getinfo(f, "S")
	local file = info.source:gsub("^@", ""):gsub("^/pob/src/", ""):gsub("^%./", "")
	assert(info.what == "Lua" and not file:find("^/"), "dump_data: function outside PoB src/: " .. file)
	return file .. ":" .. info.linedefined
end

-- A copy of `v` with no metatables, each function replaced by a canon.fn marker keyed by
-- `key` and its path. A table reached twice is copied twice; a cycle is an error.
local function plain(v, key, open)
	local kind = type(v)
	if kind == "function" then
		return canon.fn(fn_site(v), key)
	elseif kind ~= "table" then
		return v
	end
	open = open or {}
	assert(not open[v], "dump_data: cycle at " .. key)
	open[v] = true
	local copy = {}
	for k, child in next, v do
		copy[k] = plain(child, key .. "/" .. tostring(k), open)
	end
	open[v] = nil
	return copy
end

-- The fields ProcessStats sets on a node or a switch node, read raw so that a switch node does
-- not inherit its parent's through __index.
-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:ProcessStats @ 0ed218c5
local function stat_fields(node, key)
	local mods = {}
	for i, mod in ipairs(rawget(node, "modList")) do
		mods[i] = plain(mod, key .. "/modList")
	end
	return {
		sd = plain(rawget(node, "sd"), key .. "/sd"),
		mods = plain(rawget(node, "mods"), key .. "/mods"),
		modList = canon.sort_mods(mods),
		modKey = rawget(node, "modKey"),
		unknown = rawget(node, "unknown"),
		extra = rawget(node, "extra"),
	}
end

-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:PassiveTree @ 0ed218c5
-- (node type, linkedId, ProcessNode x/y/angle, the class-start ConnectedTo mods, keystoneMod).
local function node_record(node, raw)
	local key = "node:" .. node.id
	local rec = stat_fields(node, key)
	rec.tree = plain(raw, key .. "/tree")
	rec.id = node.id
	rec.type = node.type
	rec.x, rec.y, rec.angle = node.x, node.y, node.angle
	rec.linkedId = plain(node.linkedId, key .. "/linkedId")
	rec.keystoneMod = node.keystoneMod and plain(node.keystoneMod, key .. "/keystoneMod")
	if node.isSwitchable or node.isAttribute then
		rec.options = {}
		for _, name in ipairs(sorted_keys(node.options)) do
			rec.options[name] = stat_fields(node.options[name], key .. "/options/" .. tostring(name))
		end
	end
	return rec
end

local files = {}

local function write(name, text, records)
	emit.file(OUT .. name, text)
	files[#files + 1] = { path = name, records = records }
	print(string.format("dump_data: %s (%d bytes, %d records)", name, #text, records))
end

local function write_json(name, value)
	write(name, canon.encode(value) .. "\n", 1)
end

assert(latestTreeVersion == TREE_VERSION, "dump_data: latest tree is " .. tostring(latestTreeVersion))
local tree = main.tree[TREE_VERSION]
assert(tree, "dump_data: tree " .. TREE_VERSION .. " is not loaded")

-- The tree exactly as PoB read it, before PassiveTree added its own fields to the same tables.
-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:PassiveTree @ 0ed218c5 (tree.lua load)
local source = assert(io.open("TreeData/" .. TREE_VERSION .. "/tree.lua", "rb"))
local raw = assert(loadstring(source:read("*a"), "=TreeData/" .. TREE_VERSION .. "/tree.lua"))()
source:close()

-- Behaviour reference: Modules/Data.lua (data.misc, Data/Misc merge) @ 0ed218c5
local constants = { misc = data.misc }
for _, name in ipairs(sorted_keys(LoadModule("Data/Misc"))) do
	constants[name] = data[name]
end
write_json("constants.json", plain(constants, "constants"))

-- Behaviour reference: Data/Global.lua ModFlag, KeywordFlag, SkillType @ 0ed218c5
write_json("enums.json", plain({ ModFlag = ModFlag, KeywordFlag = KeywordFlag, SkillType = SkillType }, "enums"))

-- `class.classes` is the same table as `class.ascendancies`, so it is written once.
local classes = plain(tree.classes, "classes")
for _, class in next, classes do
	class.classes = nil
end
write_json("classes.json", { classes = classes })

-- Behaviour reference: Modules/Data.lua data.highPrecisionMods @ 0ed218c5
write_json("high_precision_mods.json", plain({
	highPrecisionMods = data.highPrecisionMods,
	defaultHighPrecision = data.defaultHighPrecision,
}, "highPrecisionMods"))

write_json("tree.json", plain({
	treeVersion = TREE_VERSION,
	scaleImage = tree.scaleImage,
	size = tree.size,
	min_x = raw.min_x,
	max_x = raw.max_x,
	min_y = raw.min_y,
	max_y = raw.max_y,
	constants = raw.constants,
	groups = raw.groups,
	jewelSlots = raw.jewelSlots,
}, "tree"))

local ids = sorted_keys(tree.nodes)
for _, id in ipairs(ids) do
	assert(type(id) == "number" and raw.nodes[id], "dump_data: node " .. tostring(id) .. " is not in tree.lua")
end
assert(#ids == #sorted_keys(raw.nodes), "dump_data: tree.lua and PoB disagree on the node set")

local part, lines, size, first = 0, {}, 0, 1
local function flush(last)
	if #lines > 0 then
		write(string.format("nodes/part-%03d.jsonl", part), table.concat(lines), last - first + 1)
		part, lines, size, first = part + 1, {}, 0, last + 1
	end
end
for i, id in ipairs(ids) do
	local line = canon.encode(node_record(tree.nodes[id], raw.nodes[id])) .. "\n"
	assert(#line <= PART_BYTES, "dump_data: node " .. id .. " is larger than a part")
	if size + #line > PART_BYTES then
		flush(i - 1)
	end
	lines[#lines + 1] = line
	size = size + #line
end
flush(#ids)

write_json("manifest.json", {
	schema = "dump-data-manifest.v0",
	tree_version = TREE_VERSION,
	counts = { nodes = #ids, classes = #sorted_keys(classes) },
	files = files,
	mod_paths = { nodes = NODE_MOD_PATHS },
})
emit.finish()
