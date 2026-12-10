-- Seeded random L0 ModDB cases (PLAN M1-06; docs/design/crosscheck.md §8.2) for gen_l0.lua.
-- Pure Lua over the `bit` library: no PoB, no globals, no clock and no math.random.
--
-- API (`require("lib.l0_gen")`):
--   gen.case(seed) -> case
--     A case {seed, actors, dbs, ops} without id or results. The same seed gives the same case on
--     every platform and run. Worlds follow PoB's actor wiring with links dropped or redirected;
--     ops mix mutations with queries, which mostly target a mod already added and visible.

local bit = require("bit")

local gen = {}

-- Random source ----------------------------------------------------------------------------------

-- xorshift32 over the `bit` library, so the stream is the same on every platform and run.
local function prng(seed)
	local s = bit.bxor(bit.tobit(seed), 0x2545f491)
	local function step()
		s = bit.bxor(s, bit.lshift(s, 13))
		s = bit.bxor(s, bit.rshift(s, 17))
		s = bit.bxor(s, bit.lshift(s, 5))
	end
	for _ = 1, 8 do
		step()
	end
	local g = {}
	function g.int(n)
		step()
		return s % 4294967296 % n + 1
	end
	function g.chance(percent)
		return g.int(100) <= percent
	end
	function g.pick(list)
		return list[g.int(#list)]
	end
	-- `choices` is {{weight, value}, ...}.
	function g.weighted(choices)
		local total = 0
		for _, c in ipairs(choices) do
			total = total + c[1]
		end
		local roll = g.int(total)
		for _, c in ipairs(choices) do
			roll = roll - c[1]
			if roll <= 0 then
				return c[2]
			end
		end
	end
	return g
end

-- Vocabulary -------------------------------------------------------------------------------------

-- CritChance and LifeRegen have a BASE precision and ReservationMultiplier a MORE precision,
-- which ScaleAddMod and More read.
-- Behaviour reference: Modules/Data.lua data.highPrecisionMods @ 0ed218c5
local NAMES = { "Damage", "Life", "Speed", "FireResist", "CritChance", "LifeRegen", "ReservationMultiplier" }
-- Condition and multiplier names, in rank order. A mod named Condition:<v> or Multiplier:<v> only
-- has tags that read lower-ranked vars, so tag evaluation cannot recurse forever.
local VARS = { "FullLife", "Shocked", "Frenzy", "Power", "Rage" }
local RANK = {}
for i, v in ipairs(VARS) do
	RANK[v] = i
end
local STATS = { "Life", "Mana", "Str", "Dex", "Armour" }
local SOURCES = { "Tree:1", "Tree:2", "Item:1:Ring", "Skill:Fireball", "Base" }
local CFG_SOURCES = { "Tree", "Item", "Skill", "Tree:1", "Base" }
local MOD_FLAGS = { 0x1, 0x2, 0x4, 0x100, 0x200, 0x400, 0x10000, 0x100000000 }
local KEYWORD_FLAGS = { 0x10, 0x20, 0x40, 0x8000, 0x10000, 0x20000 }
local MATCH_ALL = 0x40000000
local LINKS = { { 40, "enemy" }, { 20, "parent" }, { 20, "player" }, { 15, "minion" }, { 5, "partyMembers" } }
local ADVERSARIAL = { 1e16, -1e16, 1, 0.1, 0.2, 0.3, 2 ^ 53, -(2 ^ 53), 1e-300, 4.9e-324, -0.0, 1 / 3, 2 / 3 }

local function number(g)
	return g.weighted({
		{ 30, function() return g.int(41) - 11 end },
		{ 25, function() return g.int(200) end },
		{ 15, function() return (g.int(401) - 101) / 10 end },
		{ 10, function() return (g.int(1001) - 1) / 100 end },
		{ 5, function() return g.int(16) / 4 end },
		{ 15, function() return g.pick(ADVERSARIAL) end },
	})()
end

-- The sum of 0 to `max` distinct entries of `bits`.
local function flags(g, bits, max)
	local picked, total = {}, 0
	for _ = 1, g.int(max + 1) - 1 do
		local b = g.pick(bits)
		if not picked[b] then
			picked[b] = true
			total = total + b
		end
	end
	return total
end

-- Tags -------------------------------------------------------------------------------------------

-- Vars below `rank`, or nil when there are none.
local function var_pool(rank)
	local n = math.min(rank - 1, #VARS)
	return n > 0 and n or nil
end

local function vars(g, tag, rank)
	local n = var_pool(rank)
	if g.chance(80) or n == 1 then
		tag.var = VARS[g.int(n)]
	else
		local a = g.int(n)
		local b = (a % n) + 1
		tag.varList = { VARS[a], VARS[b] }
	end
end

local function stats(g, tag)
	if g.chance(80) then
		tag.stat = g.pick(STATS)
	else
		tag.statList = { g.pick(STATS), g.pick(STATS) }
	end
end

-- A limit or limitVar, with an optional total mode; PerStat and PercentStat never take
-- limitNegTotal.
-- Spec: notes/0001-domain-model-and-modsource.md §2
local function limit(g, tag, rank, neg_total)
	if var_pool(rank) and g.chance(30) then
		tag.limitVar = VARS[g.int(var_pool(rank))]
	else
		tag.limit = g.pick({ 0, 1, 2, 3, 5, 10, 25, 100, -5 })
	end
	local mode = g.int(100)
	if mode <= 25 then
		tag.limitTotal = true
	elseif neg_total and mode <= 40 then
		tag.limitNegTotal = true
	end
end

local function actor(g)
	return g.weighted(LINKS)
end

local TAGS = {}

function TAGS.Condition(g, tag, rank)
	vars(g, tag, rank)
	tag.neg = g.chance(20) or nil
end

function TAGS.ActorCondition(g, tag, rank)
	if not var_pool(rank) or g.chance(15) then
		tag.actor = actor(g)
		return
	end
	tag.actor = g.chance(85) and actor(g) or nil
	vars(g, tag, rank)
	tag.neg = g.chance(15) or nil
end

function TAGS.Multiplier(g, tag, rank)
	vars(g, tag, rank)
	tag.actor = g.chance(30) and actor(g) or nil
	tag.limitActor = g.chance(8) and actor(g) or nil
	tag.div = g.chance(20) and g.pick({ 2, 3, 4, 5, 0.5, 10 }) or nil
	tag.divVar = g.chance(8) and VARS[g.int(var_pool(rank))] or nil
	if g.chance(25) then
		limit(g, tag, rank, true)
	end
	tag.invert = g.chance(8) or nil
	tag.base = g.chance(12) and number(g) or nil
end

function TAGS.MultiplierThreshold(g, tag, rank)
	vars(g, tag, rank)
	tag.actor = g.chance(25) and actor(g) or nil
	tag.thresholdActor = g.chance(10) and actor(g) or nil
	if g.chance(30) then
		tag.thresholdVar = VARS[g.int(var_pool(rank))]
	else
		tag.threshold = g.pick({ 0, 1, 2, 3, 5, 10 })
	end
	local mode = g.int(100)
	tag.upper = mode <= 25 or nil
	tag.equals = (mode > 25 and mode <= 40) or nil
end

function TAGS.PerStat(g, tag, rank)
	stats(g, tag)
	tag.actor = g.chance(30) and actor(g) or nil
	tag.div = g.chance(50) and g.pick({ 1, 2, 5, 10, 100, 0.5 }) or nil
	tag.divVar = var_pool(rank) and g.chance(8) and VARS[g.int(var_pool(rank))] or nil
	if g.chance(20) then
		limit(g, tag, rank, false)
	end
	tag.base = g.chance(10) and number(g) or nil
end

function TAGS.PercentStat(g, tag, rank)
	stats(g, tag)
	tag.actor = g.chance(25) and actor(g) or nil
	if var_pool(rank) and g.chance(25) then
		tag.percentVar = VARS[g.int(var_pool(rank))]
	else
		tag.percent = g.pick({ 10, 25, 33, 50, 100, 150 })
	end
	tag.floor = g.chance(30) or nil
	if g.chance(15) then
		limit(g, tag, rank, false)
	end
	tag.base = g.chance(10) and number(g) or nil
end

function TAGS.StatThreshold(g, tag, rank)
	stats(g, tag)
	if g.chance(30) then
		tag.thresholdStat = g.pick(STATS)
	else
		tag.threshold = g.pick({ 0, 10, 50, 100, 500 })
	end
	if g.chance(15) then
		if var_pool(rank) and g.chance(30) then
			tag.thresholdPercentVar = VARS[g.int(var_pool(rank))]
		else
			tag.thresholdPercent = g.pick({ 50, 100, 150 })
		end
	end
	tag.upper = g.chance(30) or nil
end

-- Kinds that read a var; with no var below the rank only the others are drawn.
local NEEDS_VAR = { Condition = true, Multiplier = true, MultiplierThreshold = true }
local NUMERIC_TAGS = {
	{ 20, "Condition" }, { 15, "ActorCondition" }, { 25, "Multiplier" }, { 10, "MultiplierThreshold" },
	{ 12, "PerStat" }, { 8, "PercentStat" }, { 10, "StatThreshold" },
}
-- Kinds that never do arithmetic on the value, for FLAG, string and boolean values.
local FILTER_TAGS = { { 20, "Condition" }, { 15, "ActorCondition" }, { 10, "MultiplierThreshold" }, { 10, "StatThreshold" } }

local function tag(g, rank, numeric)
	local kind
	repeat
		kind = g.weighted(numeric and NUMERIC_TAGS or FILTER_TAGS)
	until not (NEEDS_VAR[kind] and not var_pool(rank))
	local t = { type = kind }
	TAGS[kind](g, t, rank)
	t.unscalable = g.chance(3) or nil
	return t
end

-- Mods -------------------------------------------------------------------------------------------

local function mod_name(g, case)
	return g.weighted({
		{ 70, function() return g.pick(case.names) end },
		{ 15, function() return "Condition:" .. g.pick(VARS) end },
		{ 15, function() return "Multiplier:" .. g.pick(VARS) end },
	})()
end

local function mod_type(g, name)
	if name:find("^Condition:") then
		return g.chance(85) and "FLAG" or "BASE"
	elseif name:find("^Multiplier:") then
		return g.chance(80) and "BASE" or "OVERRIDE"
	end
	return g.weighted({ { 25, "BASE" }, { 25, "INC" }, { 20, "MORE" }, { 8, "FLAG" }, { 8, "OVERRIDE" }, { 7, "LIST" }, { 7, "MAX" } })
end

local function plain_mod(g, case)
	local m = { name = g.pick(case.names), type = g.pick({ "BASE", "INC" }), value = number(g), flags = 0 }
	m.keywordFlags, m.source = 0, g.pick(SOURCES)
	return m
end

local function mod_value(g, case, mtype)
	if mtype == "FLAG" then
		return g.chance(90)
	elseif mtype == "LIST" then
		return g.weighted({
			{ 30, function() return number(g) end },
			{ 30, function() return { key = "k" .. g.int(3), value = number(g) } end },
			{ 20, function() return { mod = plain_mod(g, case) } end },
			{ 20, function() return "item" .. g.int(3) end },
		})()
	end
	return number(g)
end

-- A mod with up to three tags. `fixed` sets fields instead of drawing them.
local function new_mod(g, case, fixed)
	fixed = fixed or {}
	local name = fixed.name or mod_name(g, case)
	local mtype = fixed.type or mod_type(g, name)
	local m = {
		name = name,
		type = mtype,
		value = mod_value(g, case, mtype),
		flags = fixed.flags or (g.chance(75) and 0 or flags(g, MOD_FLAGS, 2)),
		keywordFlags = fixed.keywordFlags or (g.chance(80) and 0 or flags(g, KEYWORD_FLAGS, 2) + (g.chance(25) and MATCH_ALL or 0)),
	}
	if fixed.source ~= nil then
		m.source = fixed.source or nil
	elseif g.chance(95) then
		m.source = g.pick(SOURCES)
	end
	local rank = RANK[name:match("^Condition:(.*)") or name:match("^Multiplier:(.*)") or ""] or math.huge
	local numeric = type(m.value) == "number" or type(m.value) == "table"
	for i = 1, g.weighted({ { 55, 0 }, { 30, 1 }, { 12, 2 }, { 3, 3 } }) do
		m[i] = tag(g, rank, numeric)
	end
	return m
end

-- A mod that shares type, flags, keywordFlags and source with `prior` (by default a random earlier
-- mod), and its name unless `name` is given, so ReplaceMod and ConvertMod can find it.
local function matching_mod(g, case, name, prior)
	prior = prior or (#case.added > 0 and g.chance(75) and g.pick(case.added).mod)
	if not prior then
		return new_mod(g, case, { name = name })
	end
	return new_mod(g, case, {
		name = name or prior.name, type = prior.type, flags = prior.flags,
		keywordFlags = prior.keywordFlags, source = prior.source or false,
	})
end

-- Worlds -----------------------------------------------------------------------------------------

local function link(g, actors, from, name, to, percent)
	if actors[from] and actors[to] and g.chance(percent) then
		actors[from].links = actors[from].links or {}
		actors[from].links[name] = to
	end
end

-- Actors with PoB's usual links, some dropped, and sometimes one redirected (aliasing).
-- Behaviour reference: Modules/CalcSetup.lua initEnv @ 0ed218c5
-- Behaviour reference: Modules/CalcActiveSkill.lua buildActiveSkillModList @ 0ed218c5
local function world(g, case)
	local actors = { player = {} }
	actors.enemy = g.chance(90) and {} or nil
	actors.minion1 = g.chance(55) and {} or nil
	actors.minion2 = actors.minion1 and g.chance(25) and {} or nil
	local names = {}
	for _, a in ipairs({ "player", "enemy", "minion1", "minion2" }) do
		if actors[a] then
			names[#names + 1] = a
		end
	end
	link(g, actors, "player", "enemy", "enemy", 85)
	link(g, actors, "player", "player", "player", 60)
	link(g, actors, "player", "minion", "minion1", 50)
	link(g, actors, "enemy", "enemy", "player", 85)
	link(g, actors, "enemy", "player", "player", 80)
	for _, m in ipairs({ "minion1", "minion2" }) do
		link(g, actors, m, "parent", "player", 90)
		link(g, actors, m, "enemy", "enemy", 75)
	end
	if g.chance(15) then
		link(g, actors, g.pick(names), actor(g), g.pick(names), 100)
	end
	local dbs = {}
	for _, a in ipairs(names) do
		dbs[a .. ".base"] = { actor = a, class = "ModDB" }
		actors[a].modDB = a .. ".base"
	end
	local parent = "player.base"
	for depth = 1, g.weighted({ { 25, 0 }, { 45, 1 }, { 30, 2 } }) do
		local id = depth == 1 and "player.skill" or "player.skill" .. depth
		dbs[id] = { actor = "player", class = g.chance(70) and "ModList" or "ModDB", parent = parent }
		parent = id
	end
	if actors.minion1 and g.chance(30) then
		dbs["minion1.skill"] = { actor = "minion1", class = "ModList", parent = "minion1.base" }
	end
	if g.chance(15) then
		dbs["player.extra"] = { actor = "player", class = "ModDB" }
	end
	case.actors, case.dbs, case.actor_names = actors, dbs, names
	case.db_ids = {}
	for id in pairs(dbs) do
		case.db_ids[#case.db_ids + 1] = id
	end
	table.sort(case.db_ids)
end

-- The links of `db`'s actor that a query may route through (§8.2, the getActor rule).
local function lookups(case, db)
	local actors = case.actors
	local a = actors[case.dbs[db].actor]
	local links = a.links or {}
	local out = {}
	for _, l in ipairs({ "enemy", "minion", "parent", "partyMembers" }) do
		if links[l] then
			out[#out + 1] = l
		end
	end
	local function player_of(name)
		return name and (actors[name].links or {}).player
	end
	if links.player or player_of(links.parent) or player_of(links.enemy) then
		out[#out + 1] = "player"
	end
	return out
end

-- Ops --------------------------------------------------------------------------------------------

local function has_bit(x, b)
	return math.floor(x / b) % 2 == 1
end

-- `base` plus up to `max` more distinct entries of `bits`.
local function more_flags(g, base, bits, max)
	for _ = 1, g.int(max + 1) - 1 do
		local b = g.pick(bits)
		if not has_bit(base, b) then
			base = base + b
		end
	end
	return base
end

-- A query cfg, or nil. With an anchor mod it usually lets that mod match: its flags and keyword
-- flags (MatchAll stripped) plus extra bits, and its source category or full source.
local function cfg(g, anchor)
	if g.chance(30) then
		return nil
	end
	local m = anchor and g.chance(80) and anchor.mod
	local mod_flags = m and m.flags or 0
	local keywords = m and m.keywordFlags or 0
	if has_bit(keywords, MATCH_ALL) then
		keywords = keywords - MATCH_ALL
	end
	local c = { flags = more_flags(g, mod_flags, MOD_FLAGS, g.chance(50) and 0 or 2) }
	if keywords ~= 0 or g.chance(50) then
		c.keywordFlags = more_flags(g, keywords, KEYWORD_FLAGS, g.chance(50) and 0 or 2)
	end
	if g.chance(12) then
		c.source = m and m.source and g.chance(70) and (g.chance(50) and m.source or m.source:match("[^:]+")) or g.pick(CFG_SOURCES)
	end
	c.actor = g.chance(10) and actor(g) or nil
	c.skillCond = g.chance(10) and { [g.pick(VARS)] = true } or nil
	c.overrideCond = g.chance(8) and { [g.pick(VARS)] = g.chance(50) } or nil
	c.skillStats = g.chance(10) and { [g.pick(STATS)] = g.int(300) } or nil
	c.ignoreSourceInCheckConditions = g.chance(5) or nil
	c.skillName = g.chance(10) and "Fireball" or nil
	c.slotName = g.chance(5) and "Weapon 1" or nil
	c.skillTypes = g.chance(5) and { [g.int(20)] = true } or nil
	c.skillPart = g.chance(5) and g.int(3) or nil
	return c
end

-- The dbs whose parent chain includes `db`, so a query there sees its mods.
local function visible(case, db)
	local out = {}
	for _, id in ipairs(case.db_ids) do
		local at = id
		while at and at ~= db do
			at = case.dbs[at].parent
		end
		if at then
			out[#out + 1] = id
		end
	end
	return out
end

local QUERY_FNS = {
	{ 25, "Sum" }, { 10, "More" }, { 7, "Flag" }, { 6, "Override" }, { 5, "List" }, { 8, "Tabulate" },
	{ 4, "Max" }, { 5, "HasMod" }, { 7, "GetCondition" }, { 7, "GetMultiplier" }, { 3, "GetStat" },
	{ 5, "EvalMod" }, { 4, "CalcVal" }, { 4, "CalcMod" },
}
local SUM_TYPES = { BASE = true, INC = true, MORE = true, MAX = true, OVERRIDE = true }
local ALL_TYPES = { "BASE", "INC", "MORE", "FLAG", "OVERRIDE", "LIST", "MAX" }
-- The mod type each query reads, to pick an anchor that it can find.
local FN_TYPE = { More = "MORE", Flag = "FLAG", Override = "OVERRIDE", List = "LIST", Max = "MAX", CalcVal = "BASE" }
local FN_PREFIX = { GetCondition = "^Condition:(.*)", GetMultiplier = "^Multiplier:(.*)" }

-- An added mod the query `fn` can read, or any added mod, or nil.
local function anchor_for(g, case, fn)
	if #case.added == 0 or g.chance(20) then
		return nil
	end
	local fits = {}
	for _, a in ipairs(case.added) do
		local m = a.mod
		if (FN_TYPE[fn] and m.type == FN_TYPE[fn]) or (fn == "Sum" and SUM_TYPES[m.type])
			or (FN_PREFIX[fn] and m.name:match(FN_PREFIX[fn])) then
			fits[#fits + 1] = a
		end
	end
	return g.pick(#fits > 0 and fits or case.added)
end

local function other_name(g, case)
	return #case.added > 0 and g.chance(70) and g.pick(case.added).mod.name or mod_name(g, case)
end

local function query(g, case)
	local fn = g.weighted(QUERY_FNS)
	local anchor = anchor_for(g, case, fn)
	local op = { op = "query", fn = fn, cfg = cfg(g, anchor) }
	op.db = g.pick(anchor and visible(case, anchor.db) or case.db_ids)
	local routes = lookups(case, op.db)
	if #routes > 0 and g.chance(12) then
		op.actor_lookup = g.pick(routes)
	end
	local first = anchor and anchor.mod.name or mod_name(g, case)
	if FN_PREFIX[fn] then
		op.names = { first:match(FN_PREFIX[fn]) or g.pick(VARS) }
		op.noMod = g.chance(25) or nil
	elseif fn == "GetStat" then
		op.names = { g.pick(STATS) }
	elseif fn == "EvalMod" then
		op.mod = new_mod(g, case)
	else
		op.names = { first }
		local extra = g.weighted({ { 70, 0 }, { 25, g.int(2) }, { 5, 7 } })
		for i = 2, math.min(1 + extra, fn == "CalcMod" and 3 or 8) do
			op.names[i] = other_name(g, case)
		end
		if fn == "CalcVal" then
			op.names = { first }
		end
	end
	if fn == "Sum" then
		op.type = anchor and SUM_TYPES[anchor.mod.type] and g.chance(85) and anchor.mod.type or g.pick({ "BASE", "INC", "MORE" })
	elseif fn == "HasMod" or (fn == "Tabulate" and g.chance(80)) then
		op.type = anchor and g.chance(80) and anchor.mod.type or g.pick(ALL_TYPES)
	end
	return op
end

local function add(case, db, m)
	case.added[#case.added + 1] = { db = db, mod = m }
	return m
end

local function scale_mod(g, case)
	local m = new_mod(g, case, g.chance(30) and { name = g.pick({ "CritChance", "LifeRegen" }), type = "BASE" } or nil)
	if m.type == "LIST" and g.chance(50) then
		m.value = { key = g.pick({ "level", "quality" }), value = number(g), keyOfScaledMod = "value" }
	end
	return m
end

local MUTATIONS = {
	NewMod = function(g, case, db)
		return { op = "NewMod", db = db, mod = add(case, db, new_mod(g, case)) }
	end,
	AddList = function(g, case, db)
		local mods = {}
		for i = 1, g.int(3) do
			mods[i] = add(case, db, new_mod(g, case))
		end
		return { op = "AddList", db = db, mods = mods }
	end,
	AddDB = function(g, case, db)
		if not case.dbs["player.extra"] or case.dbs[db].class ~= "ModDB" or db == "player.extra" then
			return nil
		end
		return { op = "AddDB", db = db, from = "player.extra" }
	end,
	ReplaceMod = function(g, case, db)
		return { op = "ReplaceMod", db = db, mod = add(case, db, matching_mod(g, case)) }
	end,
	ConvertMod = function(g, case, db)
		local prior = #case.added > 0 and g.chance(80) and g.pick(case.added).mod
		local old = prior and prior.name or mod_name(g, case)
		local mod = matching_mod(g, case, g.chance(15) and old or g.pick(case.names), prior)
		return { op = "ConvertMod", db = db, old_name = old, mod = add(case, db, mod) }
	end,
	ScaleAddMod = function(g, case, db)
		local mod = add(case, db, scale_mod(g, case))
		local scale = g.pick({ 0.5, 1, 1.5, 2, 0.25, 1 / 3, 0.1, 3 })
		return { op = "ScaleAddMod", db = db, mod = mod, scale = scale, roundToNearest = g.chance(20) or nil }
	end,
	SetCondition = function(g, case, db)
		return { op = "SetCondition", db = db, var = g.pick(VARS), value = g.chance(85) }
	end,
	SetMultiplier = function(g, case, db)
		return { op = "SetMultiplier", db = db, var = g.pick(VARS), value = g.pick({ 0, 1, 2, 3, 5, 10, 2.5, -1 }) }
	end,
}

local OP_KINDS = {
	{ 40, "NewMod" }, { 5, "AddList" }, { 3, "AddDB" }, { 7, "ReplaceMod" }, { 5, "ConvertMod" },
	{ 6, "ScaleAddMod" }, { 3, "SetCondition" }, { 3, "SetMultiplier" }, { 3, "SetStat" }, { 25, "query" },
}

local function set_stat(g, case)
	local value = g.weighted({ { 80, g.int(501) - 1 }, { 20, number(g) } })
	return { op = "SetStat", actor = g.pick(case.actor_names), stat = g.pick(STATS), value = value }
end

function gen.case(seed)
	local g = prng(seed)
	local case = { added = {}, names = {} }
	local pool = { unpack(NAMES) }
	for i = 1, 3 do
		case.names[i] = table.remove(pool, g.int(#pool))
	end
	world(g, case)
	local ops = {}
	for _, a in ipairs(case.actor_names) do
		for _ = 1, g.int(4) - 1 do
			local op = set_stat(g, case)
			op.actor = a
			ops[#ops + 1] = op
		end
	end
	for _, id in ipairs(case.db_ids) do
		for _ = 1, g.weighted({ { 40, 0 }, { 40, 1 }, { 20, 2 } }) do
			ops[#ops + 1] = MUTATIONS.SetCondition(g, case, id)
		end
		for _ = 1, g.weighted({ { 40, 0 }, { 40, 1 }, { 20, 2 } }) do
			ops[#ops + 1] = MUTATIONS.SetMultiplier(g, case, id)
		end
	end
	for _ = 1, 5 + g.int(25) do
		local kind = g.weighted(OP_KINDS)
		local op
		if kind == "query" then
			op = query(g, case)
		elseif kind == "SetStat" then
			op = set_stat(g, case)
		else
			op = MUTATIONS[kind](g, case, g.pick(case.db_ids))
		end
		ops[#ops + 1] = op
	end
	for _ = 1, 2 + g.int(6) do
		ops[#ops + 1] = query(g, case)
	end
	return { seed = seed, actors = case.actors, dbs = case.dbs, ops = ops }
end

return gen
