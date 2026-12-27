-- Support compatibility oracle (tc-wasm `supportsFor`). Records which support gems PoB's gem
-- selector offers for an active skill beside linked supports, and emits through lib/emit.lua
-- under .cache/harness/gen_supports/:
--   compat.jsonl   one record per case, ascending by id
--   summary.json   counts of records, skills alone, linked cases, type-adding supports and families
--
-- A record is {"id","skill","linked","added","removed"}: `skill` is the active skill's id,
-- `linked` the skill ids of the supports linked to it, in group order, and `id` is
-- "<skill>|<linked joined by +>". The support gems PoB offers are listed by gem id, ascending, as
-- the gems the skill alone is offered plus `added` minus `removed`; for a record with no linked
-- supports, `added` is the whole list and `removed` empty.
--
-- Each case runs PoB's own functions in the order a calculation runs them: addBestSupport over
-- the linked supports' effects, all at level 1 and quality 0, then calcs.createActiveSkill for the
-- skill's effect, then GemSelectControl's canSupport test,
-- calcLib.canGrantedEffectSupportActiveSkill with each support gem's granted effect.
--
-- Cases: alone, the four base skills, every active skill with minion types, cannotBeSupported,
-- fromItem or fromTree, and every eighth other active skill by id. Linked, on each base skill:
-- each type-adding support, each type-adding support followed by the next one, and every ordered
-- pair of members of a gem family that has a type-adding member.

-- Behaviour reference: Modules/CalcSetup.lua addBestSupport, Modules/CalcActiveSkill.lua
-- calcs.createActiveSkill, Modules/CalcTools.lua calcLib.canGrantedEffectSupportActiveSkill,
-- Classes/GemSelectControl.lua UpdateSortCache canSupport @ 868135ae

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")

local format = string.format
local leaf, object, array = doc.leaf, doc.object, doc.array

local OUT = ".cache/harness/gen_supports/"
local BASE = { "FireballPlayer", "IceStrikePlayer", "RaiseZombiePlayer", "SparkPlayer" }
local EVERY = 8

local data = build.data
local calcs = build.calcsTab.calcs

-- The function upvalue `name` of `fn`, or of a function among its upvalues.
local function upvalue(fn, name, depth)
	for i = 1, math.huge do
		local key, value = debug.getupvalue(fn, i)
		if not key then
			return nil
		end
		if key == name then
			return value
		end
		if depth > 1 and type(value) == "function" then
			local found = upvalue(value, name, depth - 1)
			if found then
				return found
			end
		end
	end
end
local addBestSupport = assert(upvalue(calcs.initEnv, "addBestSupport", 2),
	"gen_supports: addBestSupport not found")

local function sorted_keys(set)
	local keys = {}
	for key in pairs(set) do
		keys[#keys + 1] = key
	end
	table.sort(keys)
	return keys
end

-- Every support gem, ascending by id; every active effect a gem grants, by id.
local supportGems, actives = {}, {}
for _, id in ipairs(sorted_keys(data.gems)) do
	local gem = data.gems[id]
	if gem.grantedEffect.support then
		supportGems[#supportGems + 1] = gem
	end
	for _, effect in ipairs(gem.grantedEffectList) do
		if not effect.support then
			actives[effect.id] = effect
		end
	end
end

-- The ids of the support gems PoB offers `skill` beside the supports `linked`, as a set.
local function offered(skill, linked)
	local applied = {}
	for _, id in ipairs(linked) do
		local support = assert(data.skills[id], "gen_supports: no skill " .. id)
		addBestSupport({ grantedEffect = support, level = 1, quality = 0 }, applied, "MAIN")
	end
	local activeEffect = { grantedEffect = assert(data.skills[skill]), level = 1, quality = 0,
		statSet = { index = 1 } }
	local actor = {}
	actor.enemy = { player = actor }
	local activeSkill = calcs.createActiveSkill(activeEffect, applied, { mode = "MAIN" }, actor)
	local ids = {}
	for _, gem in ipairs(supportGems) do
		if calcLib.canGrantedEffectSupportActiveSkill(gem.grantedEffect, activeSkill) then
			ids[gem.id] = true
		end
	end
	return ids
end

local function minus(a, b)
	local out = {}
	for key in pairs(a) do
		if not b[key] then
			out[key] = true
		end
	end
	return sorted_keys(out)
end

local records, alone = {}, {}
local summary = { records = 0, alone = 0, linked = 0, adders = 0, families = 0 }

local function add(skill, linked)
	local id = skill .. "|" .. table.concat(linked, "+")
	if records[id] then
		return
	end
	local ids = offered(skill, linked)
	local base = alone[skill] or {}
	if #linked == 0 then
		alone[skill] = ids
		summary.alone = summary.alone + 1
	else
		assert(alone[skill], "gen_supports: " .. skill .. " has no record alone")
		summary.linked = summary.linked + 1
	end
	records[id] = object({
		{ "id", leaf(id) },
		{ "skill", leaf(skill) },
		{ "linked", array(linked, leaf) },
		{ "added", array(minus(ids, base), leaf) },
		{ "removed", array(minus(base, ids), leaf) },
	}) .. "\n"
end

for _, skill in ipairs(BASE) do
	add(skill, {})
end
for i, skill in ipairs(sorted_keys(actives)) do
	local effect = actives[skill]
	if effect.minionSkillTypes or effect.cannotBeSupported or effect.fromItem or effect.fromTree
		or i % EVERY == 0 then
		add(skill, {})
	end
end

-- Type-adding supports, ascending by skill id; gem families with one, by name.
local adders, families = {}, {}
for _, gem in ipairs(supportGems) do
	local effect = gem.grantedEffect
	if effect.addSkillTypes[1] then
		adders[#adders + 1] = effect.id
	end
	for _, family in ipairs(effect.gemFamily or {}) do
		families[family] = families[family] or { members = {}, adds = false }
		local entry = families[family]
		entry.members[#entry.members + 1] = effect.id
		entry.adds = entry.adds or effect.addSkillTypes[1] ~= nil
	end
end
table.sort(adders)
summary.adders = #adders

local pairs_linked = {}
for i, id in ipairs(adders) do
	pairs_linked[#pairs_linked + 1] = { id }
	pairs_linked[#pairs_linked + 1] = { id, adders[i % #adders + 1] }
end
for _, name in ipairs(sorted_keys(families)) do
	local entry = families[name]
	if entry.adds and #entry.members > 1 then
		summary.families = summary.families + 1
		for _, a in ipairs(entry.members) do
			for _, b in ipairs(entry.members) do
				if a ~= b then
					pairs_linked[#pairs_linked + 1] = { a, b }
				end
			end
		end
	end
end
for _, skill in ipairs(BASE) do
	for _, linked in ipairs(pairs_linked) do
		add(skill, linked)
	end
end

local lines = {}
for i, id in ipairs(sorted_keys(records)) do
	lines[i] = records[id]
end
summary.records = #lines
emit.file(OUT .. "compat.jsonl", table.concat(lines))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_supports: %d records: %d alone, %d linked\n", summary.records,
	summary.alone, summary.linked))
