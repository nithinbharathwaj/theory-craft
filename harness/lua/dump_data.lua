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
--   bases.jsonl                  one item base per line (data.itemBases), ascending by id
--   uniques.jsonl                one unique item text per line: {type, text}, by data.uniques list
--                                name, then in PoB's list order
--   rares.jsonl                  one rare template text per line (data.rares), in PoB's order
--   item_mods.jsonl              one item mod per line: {set, id, mod}, by data.itemMods set name,
--                                then id; the Runes set is runes.jsonl
--   runes.jsonl                  one rune or soul core per line: {name, slots}, ascending by name
--   config_defaults.json         the config tab of a new build: its player and enemy mods, enemy
--                                level and placeholders (design note 0003 §5.3)
--   nodes/part-NNN.jsonl         one node per line, ascending by id, split below PART_BYTES
--   manifest.json                schema, counts, the files in order and the mod paths below
--
-- A node line holds `tree` (the node exactly as TreeData/<ver>/tree.lua gives it) and PoB's
-- computed fields under PoB's names: id, type, x, y, angle, linkedId, sd, mods (one entry per
-- stat line: list, extra, combined), modList, modKey, unknown, extra, keystoneMod, and `options`
-- (the same stat fields for each switchable, attribute or multiple-choice variant option).
-- `modList`, `sd`, the per-line `mods` and each parser result keep PoB's order: ModDB sums run in
-- AddMod order, so `modList` is not re-sorted. `linkedId` is a set, sorted ascending: PoB builds it
-- by `pairs()` over the node table, whose order depends on LuaJIT's per-process string hash seed
-- (the "root" key).
--
-- Spec: crosscheck.md §15 (the normative description of these files).

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local latest = require("lib.latest_tree")
local pob_value = require("lib.pob_value")

local plain, sorted_keys = pob_value.plain, pob_value.sorted_keys

local OUT = ".cache/harness/dump_data/"
-- Spec: crosscheck.md §2. Half the 64 MiB per-file cap, so a part never nears it.
local PART_BYTES = 32 * 1024 * 1024
local TREE_VERSION, tree = latest.version, latest.tree

-- Where the mods are in a node line; `*` matches any one key (crosscheck.md §3.2 encoded).
local NODE_MOD_PATHS = {
	"/keystoneMod",
	"/modList/*",
	"/mods/*/list/*",
	"/options/*/modList/*",
	"/options/*/mods/*/list/*",
}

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
		modList = mods,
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
	table.sort(rec.linkedId)
	rec.keystoneMod = node.keystoneMod and plain(node.keystoneMod, key .. "/keystoneMod")
	if latest.has_options(node) then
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

-- Writes `records` as the one-per-line file `name`.
local function write_lines(name, records)
	local lines = {}
	for i, record in ipairs(records) do
		lines[i] = canon.encode(record) .. "\n"
	end
	local text = table.concat(lines)
	assert(#text <= PART_BYTES, "dump_data: " .. name .. " is larger than a part")
	write(name, text, #records)
end

-- The items of the sequence `list`, which must be exactly 1..n.
local function sequence(list, what)
	assert(#list == #sorted_keys(list), "dump_data: " .. what .. " is not a sequence")
	return list
end

-- The item data PoB holds once Modules/Data.lua has loaded, before any build reads it.
-- Behaviour reference: Modules/Data.lua (item bases, rare templates, uniques, item mods) @ 868135ae
local counts = { nodes = #ids, classes = #sorted_keys(classes) }

local bases = {}
for _, id in ipairs(sorted_keys(data.itemBases)) do
	bases[#bases + 1] = plain(data.itemBases[id], "base:" .. id)
end
counts.bases = #bases
write_lines("bases.jsonl", bases)

local uniques = {}
for _, list in ipairs(sorted_keys(data.uniques)) do
	for _, text in ipairs(sequence(data.uniques[list], "data.uniques." .. list)) do
		assert(type(text) == "string", "dump_data: a unique of " .. list .. " is not text")
		uniques[#uniques + 1] = { type = list, text = text }
	end
end
counts.uniques = #uniques
write_lines("uniques.jsonl", uniques)

local rares = {}
for i, text in ipairs(sequence(data.rares, "data.rares")) do
	assert(type(text) == "string", "dump_data: rare template " .. i .. " is not text")
	rares[i] = { text = text }
end
counts.rares = #rares
write_lines("rares.jsonl", rares)

local RUNES = "Runes"
local item_mods = {}
for _, set in ipairs(sorted_keys(data.itemMods)) do
	if set ~= RUNES then
		for _, id in ipairs(sorted_keys(data.itemMods[set])) do
			local mod = plain(data.itemMods[set][id], "itemMod:" .. set .. "/" .. id)
			item_mods[#item_mods + 1] = { set = set, id = id, mod = mod }
		end
	end
end
counts.item_mods = #item_mods
write_lines("item_mods.jsonl", item_mods)

local runes = {}
for _, name in ipairs(sorted_keys(data.itemMods[RUNES])) do
	runes[#runes + 1] = { name = name, slots = plain(data.itemMods[RUNES][name], "rune:" .. name) }
end
counts.runes = #runes
write_lines("runes.jsonl", runes)

-- The config tab of a new build, which every M1 build keeps: BuildModList's player and enemy
-- lists in insertion order, the enemy level it sets, and the inputs (the options' default
-- states, which a saved build omits) and placeholders of the active set.
-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:BuildModList and UpdateLevel,
-- Modules/CalcSetup.lua calcs.initEnv (enemyLevel, configTab.modList) @ 0ed218c5
-- It runs after the nodes are written, since it starts a build. Its mods are at
-- tc_data::CONFIG_DEFAULTS_MOD_PATHS; the manifest's mod_paths name only the node files.
local function config_defaults()
	newBuild()
	local config = build.configTab
	config:BuildModList()
	local set = config.configSets[config.activeConfigSetId]
	local function mods(list, key)
		local out = {}
		for i, mod in ipairs(list) do
			out[i] = plain(mod, key .. "/" .. i)
		end
		return out
	end
	return {
		enemyLevel = config.enemyLevel,
		player = mods(config.modList, "config/player"),
		enemy = mods(config.enemyModList, "config/enemy"),
		inputs = plain(set.input, "config/inputs"),
		placeholders = plain(set.placeholder, "config/placeholders"),
	}
end
write_json("config_defaults.json", config_defaults())

write_json("manifest.json", {
	schema = "dump-data-manifest.v0",
	tree_version = TREE_VERSION,
	counts = counts,
	files = files,
	mod_paths = { nodes = NODE_MOD_PATHS },
})
emit.finish()
