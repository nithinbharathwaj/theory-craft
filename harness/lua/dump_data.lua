-- Data dump v0 (PLAN M1-01, ADR-0002 §6): PoB's in-memory constants, enums, classes,
-- highPrecisionMods and tree nodes with their PoB-parsed mods, as canon nested JSON
-- (crosscheck.md §3.3) written through lib/emit.lua under .cache/harness/dump_data/.
--
-- Files (each one canon document; a .jsonl file has one per line):
--   constants.json               data.misc, every table of Data/Misc.lua, data.weaponTypeInfo,
--                                data.unarmedWeaponData, data.costs, the ailment tables of
--                                Modules/Data.lua, data.characterMeleeSkills (each gem by id,
--                                or false), data.characterSkillDisplayMods (each gem by id,
--                                or false) and data.charmEmpowerments (from 0.28.1), each under
--                                its data.* name
--   enums.json                   ModFlag, KeywordFlag, SkillType
--   classes.json                 {"classes": tree.classes} after PoB's processing (by integerId)
--   high_precision_mods.json     data.highPrecisionMods, data.defaultHighPrecision and
--                                data.modScalability: the value rules of item mod lines
--   tree.json                    tree-level geometry: constants, groups, bounds, scaleImage, size
--   bases.jsonl                  one item base per line (data.itemBases), ascending by id, with
--                                renamedFrom: the old names data.renamedBases gives its name
--   uniques.jsonl                one unique item text per line: {type, text}, by data.uniques list
--                                name, then in PoB's list order
--   rares.jsonl                  one rare template text per line (data.rares), in PoB's order
--   item_mods.jsonl              one item mod per line: {set, id, mod}, by data.itemMods set name,
--                                then id; the Runes set is runes.jsonl
--   runes.jsonl                  one rune or soul core per line: {name, slots}, ascending by name
--   skills.jsonl                 one skill per line (data.skills), ascending by id, each statMap
--                                without its _grantedEffect back-reference
--   gems.jsonl                   one gem per line (data.gems), ascending by id, its skills named by
--                                id in grantedEffectIds instead of PoB's skill tables
--   skill_stat_map.jsonl         one stat per line: {stat, map} (data.skillStatMap), ascending
--   minions.jsonl                one minion per line (data.minions, the spectres included), ascending
--                                by id, with its key as id
--   config_defaults.json         the config tab of a new build: its player and enemy mods, enemy
--                                level and placeholders (design note 0003 §5.3)
--   config_options.jsonl         one entry of the config tab's option list per line
--                                (Modules/ConfigOptions.lua), in PoB's order: a section header or
--                                a label or an option, its functions keyed
--                                configOption:<var>/<path> (<var>#<n> for its nth repeat)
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
-- Every function marker the dump writes, which datagen lists in the functions file.
local functions = 0

-- How many function markers `value` holds, at any depth.
local function functions_in(value)
	if canon.is_fn(value) then
		return 1
	elseif type(value) ~= "table" then
		return 0
	end
	local n = 0
	for _, child in next, value do
		n = n + functions_in(child)
	end
	return n
end


local function write(name, text, records)
	emit.file(OUT .. name, text)
	files[#files + 1] = { path = name, records = records }
	print(string.format("dump_data: %s (%d bytes, %d records)", name, #text, records))
end

local function write_json(name, value)
	functions = functions + functions_in(value)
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
-- Behaviour reference: Modules/Data.lua (data.weaponTypeInfo, data.unarmedWeaponData) @ 868135ae
constants.weaponTypeInfo = data.weaponTypeInfo
constants.unarmedWeaponData = data.unarmedWeaponData
-- Behaviour reference: Modules/Data.lua (ailment tables, data.costs) @ 868135ae
for _, name in ipairs({
	"ailmentTypeList",
	"elementalAilmentTypeList",
	"nonElementalAilmentTypeList",
	"nonDamagingAilment",
	"buildupTypes",
	"defaultAilmentDamageTypes",
	"costs",
}) do
	constants[name] = data[name]
end
-- Each charm base or unique charm name, lower-cased, with its Wildwood empowerment lines; absent
-- before 0.28.1.
-- Behaviour reference: Modules/Data.lua (data.charmEmpowerments, line 750) @ 60e8e7c4
constants.charmEmpowerments = data.charmEmpowerments
-- Each default attack names its resolved gem by id, or is false where Data.lua found none.
-- Behaviour reference: Modules/Data.lua (data.characterMeleeSkills, lines 1130-1140) @ 868135ae
local melee = {}
for main, off_hands in pairs(data.characterMeleeSkills) do
	melee[main] = {}
	for off, gems in pairs(off_hands) do
		local ids = {}
		for index, gem in ipairs(gems) do
			ids[index] = gem and assert(gem.id, "dump_data: a default attack gem has no id")
		end
		melee[main][off] = ids
	end
end
constants.characterMeleeSkills = melee
-- Each display mod names its resolved gem by id, or false, and whether a weapon pair grants it.
-- Behaviour reference: Modules/Data.lua (data.characterSkillDisplayMods, lines 1147-1171) @ 60e8e7c4
if data.characterSkillDisplayMods then
	local displays = {}
	for item_type, lines in pairs(data.characterSkillDisplayMods) do
		displays[item_type] = {}
		for line, display in pairs(lines) do
			displays[item_type][line] = {
				gem = display.gem and assert(display.gem.id, "dump_data: a display mod gem has no id"),
				offHandOnly = display.offHandOnly == true,
				fromWeaponPair = display.fromWeaponPair == true,
			}
		end
	end
	constants.characterSkillDisplayMods = displays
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

-- Behaviour reference: Modules/Data.lua data.highPrecisionMods, data.modScalability @ 868135ae
write_json("high_precision_mods.json", plain({
	highPrecisionMods = data.highPrecisionMods,
	defaultHighPrecision = data.defaultHighPrecision,
	modScalability = data.modScalability,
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
	local record = node_record(tree.nodes[id], raw.nodes[id])
	functions = functions + functions_in(record)
	local line = canon.encode(record) .. "\n"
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
		functions = functions + functions_in(record)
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

-- data.renamedBases maps a pre-1.0 base name to the name it took; PoB's itemBasesByName resolves
-- the old name to the bases of the new one. Each base lists the old names of its own name.
local renamed_from = {}
for _, old in ipairs(sorted_keys(data.renamedBases)) do
	local new = data.renamedBases[old]
	renamed_from[new] = renamed_from[new] or {}
	table.insert(renamed_from[new], old)
end

local bases = {}
for _, id in ipairs(sorted_keys(data.itemBases)) do
	local base = plain(data.itemBases[id], "base:" .. id)
	base.renamedFrom = renamed_from[data.itemBases[id].name]
	bases[#bases + 1] = base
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

-- The table `t` without the key `skip`.
local function without(t, skip)
	local copy = {}
	for k, v in next, t do
		if k ~= skip then
			copy[k] = v
		end
	end
	return copy
end

-- A skill and each of its stat sets, with each statMap less the `_grantedEffect` back-reference
-- that Data.lua installs on it.
-- Behaviour reference: Modules/Data.lua (skills: statMap metatable and _grantedEffect) @ 868135ae
local function skill_record(id, skill)
	local copy = without(skill, "statSets")
	copy.statMap = skill.statMap and without(skill.statMap, "_grantedEffect")
	copy.statSets = {}
	for i, set in next, skill.statSets do
		local set_copy = without(set, "statMap")
		set_copy.statMap = set.statMap and without(set.statMap, "_grantedEffect")
		copy.statSets[i] = set_copy
	end
	return plain(copy, "skill:" .. id)
end

-- A gem with its skills named by id: PoB's grantedEffect, grantedEffectList and
-- additionalGrantedEffects hold the skill tables themselves.
-- Behaviour reference: Modules/Data.lua setupGem @ 868135ae
local function gem_record(id, gem)
	local copy = without(gem, "grantedEffect")
	copy.additionalGrantedEffects = nil
	copy.grantedEffectList = nil
	copy.grantedEffectIds = {}
	for i, skill in ipairs(sequence(gem.grantedEffectList, "gem " .. id .. " grantedEffectList")) do
		copy.grantedEffectIds[i] = skill.id
	end
	return plain(copy, "gem:" .. id)
end

-- The skill data PoB holds once Modules/Data.lua has loaded, before any build reads it: the
-- statMaps hold only their own stats, not the ones the metatable copies in from data.skillStatMap.
-- Behaviour reference: Modules/Data.lua (skills, gems, skillStatMap) @ 868135ae
local skills = {}
for _, id in ipairs(sorted_keys(data.skills)) do
	skills[#skills + 1] = skill_record(id, data.skills[id])
end
counts.skills = #skills
write_lines("skills.jsonl", skills)

local gems = {}
for _, id in ipairs(sorted_keys(data.gems)) do
	gems[#gems + 1] = gem_record(id, data.gems[id])
end
counts.gems = #gems
write_lines("gems.jsonl", gems)

local stat_map = {}
for _, stat in ipairs(sorted_keys(data.skillStatMap)) do
	stat_map[#stat_map + 1] = { stat = stat, map = plain(data.skillStatMap[stat], "statMap:" .. stat) }
end
counts.skill_stat_map = #stat_map
write_lines("skill_stat_map.jsonl", stat_map)

-- Each minion with its key as id; its mods carry the source Data.lua gives them.
-- Behaviour reference: Modules/Data.lua (data.minions, data.spectres) @ 868135ae
local minions = {}
for _, id in ipairs(sorted_keys(data.minions)) do
	local minion = plain(data.minions[id], "minion:" .. id)
	minion.id = id
	minions[#minions + 1] = minion
end
counts.minions = #minions
write_lines("minions.jsonl", minions)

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

-- The config tab's option list, as ConfigTab reads it: each entry a section header
-- ({section, col}), a label, or an option. An option's functions are keyed by its var, so that a
-- pin bump that moves options keeps their keys; a var's second and later options add #<n>. A
-- section or label holds no function.
-- Behaviour reference: Modules/ConfigOptions.lua, Classes/ConfigTab.lua ConfigTabClass:ConfigTab
-- (varList) @ 868135ae
local config_options = {}
local seen_vars = {}
for i, entry in ipairs(sequence(require("Modules.ConfigOptions"), "ConfigOptions")) do
	local key
	if entry.var then
		local n = (seen_vars[entry.var] or 0) + 1
		seen_vars[entry.var] = n
		key = "configOption:" .. entry.var .. (n > 1 and ("#" .. n) or "")
	else
		key = "configOption:#entry" .. i
	end
	local record = plain(entry, key)
	assert(entry.var or functions_in(record) == 0, "dump_data: config entry " .. i .. " without a var holds a function")
	config_options[i] = record
end
counts.config_options = #config_options
write_lines("config_options.jsonl", config_options)
counts.functions = functions

write_json("manifest.json", {
	schema = "dump-data-manifest.v0",
	tree_version = TREE_VERSION,
	counts = counts,
	files = files,
	mod_paths = { nodes = NODE_MOD_PATHS },
})
emit.finish()
