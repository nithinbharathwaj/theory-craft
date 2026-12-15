-- L0 ModDB corpus (PLAN M1-06; docs/design/crosscheck.md §8.2). Builds seeded random cases and the
-- targeted fixtures of lib/l0_targeted.lua, replays each against PoB's ModDB and ModList, and
-- emits through lib/emit.lua under .cache/harness/gen_l0/:
--   moddb-NNNN.jsonl          generated records, ids moddb#NNNNNN, at most PER_FILE per file
--   moddb-uNNNN.jsonl         generated records without tags, ids moddb#UNNNNNN
--   moddb-sNNNN.jsonl         generated records whose tags are drawn from every kind EvalMod
--                             handles, with skill cfgs, items and monster tags, ids moddb#SNNNNNN
--   moddb_targeted.jsonl      targeted records, ids moddbt#<group>-NNN
--   L0-M1.toml                the slice of every M1 record id (§6) outside moddb-s
--   L0-M1-untagged.toml       the slice of every record outside moddb-s whose mods have no tags
--   summary.json              counts by subset, op, query and tag kind, cross-actor tags that pass,
--                             and the file sizes
-- Each line is one canonical record (§3), sorted by id. Run it with `cargo xtask harness run
-- gen_l0`. A generated case on which PoB hits its known source crash is drawn again from the next
-- seed (§8.2); any other error fails the run.

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local gen = require("lib.l0_gen")
local l0 = require("lib.l0_moddb")
local targeted = require("lib.l0_targeted")

local format = string.format

local OUT = ".cache/harness/gen_l0/"
local CASES = 3000
local UNTAGGED = 1000
local SKILL = 1000
local PER_FILE = 1000
local MAX_ATTEMPTS = 50
-- At most this share of generated cases may be drawn again.
local MAX_REDRAWN = 0.02
-- Every (tag kind, actor field, link) the generator draws must pass at least this often.
local MIN_PASSING = 30
local ACTOR_FIELDS = {
	ActorCondition = { "actor" }, Multiplier = { "actor", "limitActor" },
	MultiplierThreshold = { "actor", "thresholdActor" }, PerStat = { "actor" }, PercentStat = { "actor" },
}
local ACTOR_KINDS = { "ActorCondition", "Multiplier", "MultiplierThreshold", "PercentStat", "PerStat" }
local LINKS = { "enemy", "minion", "parent", "partyMembers", "player" }

local summary = {
	subset = { M1 = 0, M2 = 0 }, ops = {}, queries = {}, tags = {}, files = {}, redrawn = 0,
	cross_actor = {},
}

local function count(t, key)
	t[key] = (t[key] or 0) + 1
end

local function mods_of(op)
	return op.mods or { op.mod }
end

local function tally(record)
	count(summary.subset, record.subset)
	for _, op in ipairs(record.ops) do
		count(summary.ops, op.op)
		if op.op == "query" then
			count(summary.queries, op.fn)
		end
		for _, m in ipairs(mods_of(op)) do
			for _, t in ipairs(m) do
				count(summary.tags, t.type)
				if t.globalLimit then
					count(summary.tags, "globalLimit")
				end
			end
		end
	end
end

-- Observed passing: each stored mod's cross-actor tags, alone on a probe mod, evaluated in the
-- mod's DB after the last op. A tag passes when EvalMod returns a value.
local function observe(record, world)
	for _, op in ipairs(record.ops) do
		local db = op.op ~= "query" and op.db and world.dbs[op.db]
		for _, m in ipairs(db and mods_of(op) or {}) do
			for _, t in ipairs(m) do
				for _, field in ipairs(ACTOR_FIELDS[t.type] or {}) do
					if t[field] then
						local key = format("%s.%s=%s", t.type, field, t[field])
						local row = summary.cross_actor[key] or { seen = 0, passing = 0 }
						summary.cross_actor[key] = row
						local probe = { name = "Probe", type = "BASE", value = 1, flags = 0, keywordFlags = 0, l0.clone(t) }
						row.seen = row.seen + 1
						if db:EvalMod(probe, nil) ~= nil then
							row.passing = row.passing + 1
						end
					end
				end
			end
		end
	end
end

local function untagged(record)
	for _, op in ipairs(record.ops) do
		for _, m in ipairs(mods_of(op)) do
			if m[1] or (type(m.value) == "table" and type(m.value.mod) == "table" and m.value.mod[1]) then
				return false
			end
		end
	end
	return true
end

-- Generated records `prefix`000001.. from seeds `base` + i, each drawn again from a later seed
-- only on the known source crash.
local function generate(count_, prefix, base, no_tags, m2)
	local records = {}
	for i = 1, count_ do
		local record, world
		for attempt = 0, MAX_ATTEMPTS - 1 do
			local case = gen.case(base + i + attempt * 1000003, no_tags, m2)
			case.id = format("moddb#%s%06d", prefix, i)
			local err
			record, err = l0.run(case)
			if record then
				world = err
				break
			end
			if not l0.redrawable(err, case) then
				error(format("gen_l0: %s failed: %s", case.id, err))
			end
			summary.redrawn = summary.redrawn + 1
			io.stderr:write(format("gen_l0: %s redrawn: %s\n", case.id, err))
		end
		records[i] = assert(record, "gen_l0: no valid case after " .. MAX_ATTEMPTS .. " seeds")
		tally(record)
		observe(record, world)
	end
	return records
end

local function write(name, records)
	local lines = {}
	for i, r in ipairs(records) do
		lines[i] = canon.encode(r) .. "\n"
	end
	local bytes = table.concat(lines)
	summary.files[name] = #bytes
	emit.file(OUT .. name, bytes)
end

local function write_chunks(stem, records)
	for first = 1, #records, PER_FILE do
		local last = math.min(first + PER_FILE - 1, #records)
		write(format("%s%04d.jsonl", stem, (first - 1) / PER_FILE + 1), { unpack(records, first, last) })
	end
end

-- A slice of the ids of `lists` that `keep` accepts, ten per line (§6); it is generated, never
-- edited.
local function write_slice(name, lists, keep)
	local ids = {}
	for _, list in ipairs(lists) do
		for _, r in ipairs(list) do
			if keep(r) then
				ids[#ids + 1] = r.id
			end
		end
	end
	table.sort(ids)
	local out = { format([[
# Generated by harness/lua/gen_l0.lua (PLAN M1-06). Do not edit by hand.
schema = "slice.v1"
name = "%s"
mode = ["oracle"]
level = "L0"
records = [
]], name) }
	for first = 1, #ids, 10 do
		local row = {}
		for i = first, math.min(first + 9, #ids) do
			row[#row + 1] = format('"%s",', ids[i])
		end
		out[#out + 1] = "  " .. table.concat(row, " ") .. "\n"
	end
	out[#out + 1] = "]\n"
	emit.file(OUT .. name .. ".toml", table.concat(out))
	return #ids
end

-- Skill names for SkillName tags and cfgs: of each of the first two game ids that several gem
-- names share, two of those names, so a transfigured match can pass between different names; one
-- name of another gem; and a name no gem has. Data.lua fills data.gemForBaseName in `pairs`
-- order, so a name that gems of different game ids (or a Vaal gem) claim, or whose id is not its
-- gem's, is left out: its id could differ between runs.
-- Behaviour reference: Modules/Data.lua setupGem, Modules/CalcTools.lua
-- calcLib.getGameIdFromGemName @ 868135ae
local function skill_names()
	local owners = {}
	for _, gem in pairs(data.gems) do
		local support = gem.grantedEffect.support and gem.grantedEffectId ~= "SupportBarrage"
		if not gem.uniqueTriggered then
			for _, name in ipairs({ gem.name .. (support and " Support" or ""), gem.baseTypeName }) do
				local owner = owners[name:lower()] or {}
				owner[gem.vaalGem and "" or gem.gameId] = true
				owners[name:lower()] = owner
			end
		end
	end
	local by_id, ids = {}, {}
	for name, owner in pairs(owners) do
		local id = next(owner)
		if next(owner, id) == nil and id ~= "" and calcLib.getGameIdFromGemName(name, true) == id then
			if not by_id[id] then
				by_id[id] = {}
				ids[#ids + 1] = id
			end
			table.insert(by_id[id], name)
		end
	end
	table.sort(ids)
	local names, shared, single = {}, 0, nil
	for _, id in ipairs(ids) do
		local group = by_id[id]
		table.sort(group)
		if #group >= 2 and shared < 2 then
			shared = shared + 1
			names[#names + 1] = group[1]
			names[#names + 1] = group[2]
		end
		single = single or (#group == 1 and group[1])
	end
	names[#names + 1] = single
	names[#names + 1] = "Unknown Skill"
	return names
end
require("lib.l0_tags").SKILL_NAMES = skill_names()

local generated = generate(CASES, "", 0, false)
local plain = generate(UNTAGGED, "U", 5000000, true)
local skill = generate(SKILL, "S", 9000000, false, true)
assert(summary.redrawn <= MAX_REDRAWN * (CASES + UNTAGGED + SKILL), "gen_l0: too many cases redrawn")

local targeted_records = {}
for i, case in ipairs(targeted.cases()) do
	local record, err = l0.run(case)
	targeted_records[i] = record or error(format("gen_l0: targeted case %s failed: %s", case.id, err))
	tally(record)
end
table.sort(targeted_records, function(a, b)
	return a.id < b.id
end)

local short = {}
for _, kind in ipairs(ACTOR_KINDS) do
	for _, field in ipairs(ACTOR_FIELDS[kind]) do
		for _, link in ipairs(LINKS) do
			local key = format("%s.%s=%s", kind, field, link)
			local row = summary.cross_actor[key] or { seen = 0, passing = 0 }
			io.stderr:write(format("gen_l0: %-40s %5d seen %5d passing\n", key, row.seen, row.passing))
			if row.passing < MIN_PASSING then
				short[#short + 1] = key
			end
		end
	end
end
assert(#short == 0, "gen_l0: cross-actor tags passing fewer than " .. MIN_PASSING .. " times: " .. table.concat(short, ", "))

write_chunks("moddb-", generated)
write_chunks("moddb-u", plain)
write_chunks("moddb-s", skill)
write("moddb_targeted.jsonl", targeted_records)
local lists = { generated, plain, targeted_records }
summary.slices = {
	["L0-M1"] = write_slice("L0-M1", lists, function(r)
		return r.subset == "M1"
	end),
	["L0-M1-untagged"] = write_slice("L0-M1-untagged", lists, untagged),
}
summary.cases = { generated = CASES, untagged = UNTAGGED, skill = SKILL, targeted = #targeted_records }
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_l0: %d generated, %d untagged, %d skill, %d targeted, %d M1, %d M2, %d redrawn\n",
	CASES, UNTAGGED, SKILL, #targeted_records, summary.subset.M1, summary.subset.M2, summary.redrawn))
