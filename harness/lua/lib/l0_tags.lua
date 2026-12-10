-- Random source, vocabulary and tag generators of the seeded L0 ModDB cases (PLAN M1-06;
-- docs/design/crosscheck.md §8.2), for lib/l0_gen.lua. Pure Lua over the `bit` library: no PoB, no
-- globals, no clock and no math.random.
--
-- API (`require("lib.l0_tags")`):
--   tags.prng(seed) -> g
--     A random stream: g.int(n) in 1..n, g.chance(percent), g.pick(list), g.weighted({{w, v}}).
--   tags.tag(g, case, rank, numeric) -> tag
--     One M1 tag. A var-reading tag reads only vars ranked below `rank`; `numeric` allows the kinds
--     that scale a value. When the tag reads another actor, state that lets it pass may be queued
--     on `case.pending` (§8.2).
--   tags.resolve(case, from, link) -> actor name | nil
--     The actor `link` names from actor `from`, by PoB's getActor rule.
--   tags.actor(g, case), tags.number(g), tags.flags(g, bits, max)
--     A link name, an input number (adversarial values included) and a sum of distinct bits.
--   tags.NAMES, VARS, RANK, STATS, SOURCES, CFG_SOURCES, MOD_FLAGS, KEYWORD_FLAGS, MATCH_ALL
--     The vocabulary.

local bit = require("bit")

local tags = {}

-- Random source ----------------------------------------------------------------------------------

-- a * b mod 2^32 for 32-bit unsigned a and b, exact in doubles (each partial product < 2^53).
local function mul32(a, b)
	local high = math.floor(a / 65536)
	return ((high * b) % 4294967296 * 65536 + (a % 65536) * b) % 4294967296
end

-- MurmurHash3's fmix32, so adjacent seeds start far apart.
local function mix(x)
	x = x % 4294967296
	x = bit.bxor(x, bit.rshift(x, 16)) % 4294967296
	x = mul32(x, 0x85ebca6b)
	x = bit.bxor(x, bit.rshift(x, 13)) % 4294967296
	x = mul32(x, 0xc2b2ae35)
	return bit.bxor(x, bit.rshift(x, 16))
end

-- xorshift32 over the `bit` library, so the stream is the same on every platform and run.
local function prng(seed)
	local s = mix(seed)
	if s == 0 then
		s = 0x2545f491
	end
	local function step()
		s = bit.bxor(s, bit.lshift(s, 13))
		s = bit.bxor(s, bit.rshift(s, 17))
		s = bit.bxor(s, bit.lshift(s, 5))
	end
	for _ = 1, 16 do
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
local LINKS = { { 35, "enemy" }, { 20, "parent" }, { 20, "player" }, { 15, "minion" }, { 10, "partyMembers" } }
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

-- A link name. With a case, it is usually one that resolves from the evaluating actor, so
-- cross-actor tags find their actor as well as miss it.
local function actor(g, case)
	if case and case.ctx and g.chance(70) then
		local live = {}
		for _, l in ipairs(LINKS) do
			if case.resolve(case.ctx, l[2]) then
				live[#live + 1] = l[2]
			end
		end
		if #live > 0 then
			return g.pick(live)
		end
	end
	return g.weighted(LINKS)
end

local TAGS = {}

function TAGS.Condition(g, tag, rank, case)
	vars(g, tag, rank)
	tag.neg = g.chance(20) or nil
end

function TAGS.ActorCondition(g, tag, rank, case)
	if not var_pool(rank) or g.chance(15) then
		tag.actor = actor(g, case)
		return
	end
	tag.actor = g.chance(85) and actor(g, case) or nil
	vars(g, tag, rank)
	tag.neg = g.chance(15) or nil
end

function TAGS.Multiplier(g, tag, rank, case)
	vars(g, tag, rank)
	tag.actor = g.chance(30) and actor(g, case) or nil
	tag.limitActor = g.chance(15) and actor(g, case) or nil
	tag.div = g.chance(20) and g.pick({ 2, 3, 4, 5, 0.5, 10 }) or nil
	tag.divVar = g.chance(8) and VARS[g.int(var_pool(rank))] or nil
	if g.chance(25) then
		limit(g, tag, rank, true)
	end
	tag.invert = g.chance(8) or nil
	tag.base = g.chance(12) and number(g) or nil
end

function TAGS.MultiplierThreshold(g, tag, rank, case)
	vars(g, tag, rank)
	tag.actor = g.chance(35) and actor(g, case) or nil
	tag.thresholdActor = g.chance(35) and actor(g, case) or nil
	-- thresholdActor is read only through thresholdVar.
	if g.chance(tag.thresholdActor and 75 or 30) then
		tag.thresholdVar = VARS[g.int(var_pool(rank))]
	else
		tag.threshold = g.pick({ 0, 1, 2, 3, 5, 10 })
	end
	local mode = g.int(100)
	tag.upper = mode <= 25 or nil
	tag.equals = (mode > 25 and mode <= 40) or nil
end

function TAGS.PerStat(g, tag, rank, case)
	stats(g, tag)
	tag.actor = g.chance(30) and actor(g, case) or nil
	tag.div = g.chance(50) and g.pick({ 1, 2, 5, 10, 100, 0.5 }) or nil
	tag.divVar = var_pool(rank) and g.chance(8) and VARS[g.int(var_pool(rank))] or nil
	if g.chance(20) then
		limit(g, tag, rank, false)
	end
	tag.base = g.chance(10) and number(g) or nil
end

function TAGS.PercentStat(g, tag, rank, case)
	stats(g, tag)
	tag.actor = g.chance(25) and actor(g, case) or nil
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

function TAGS.StatThreshold(g, tag, rank, case)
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
	{ 20, "Condition" }, { 15, "ActorCondition" }, { 25, "Multiplier" }, { 14, "MultiplierThreshold" },
	{ 12, "PerStat" }, { 8, "PercentStat" }, { 10, "StatThreshold" },
}
-- Kinds that never do arithmetic on the value, for FLAG, string and boolean values.
local FILTER_TAGS = { { 20, "Condition" }, { 15, "ActorCondition" }, { 14, "MultiplierThreshold" }, { 10, "StatThreshold" } }

-- The actor that `link` names from actor `from`, by the getActor rule (§8.2), or nil.
local function resolve(case, from, link)
	local links = case.actors[from].links or {}
	if link ~= "player" then
		return links[link]
	end
	local function player_of(name)
		return name and (case.actors[name].links or {}).player
	end
	return links.player or player_of(links.parent) or player_of(links.enemy)
end

local function first_var(t)
	return t.var or (t.varList and t.varList[1])
end

-- The ops that make the read of `field` on tag `t` pass on the linked actor: `value` sets the
-- state there, and `opposite` the contrary state on the evaluating actor.
local function set_state(case, ops, kind, actor, name, value)
	local db = case.actors[actor].modDB
	if kind == "stat" then
		ops[#ops + 1] = { op = "SetStat", actor = actor, stat = name, value = value }
	elseif kind == "condition" then
		ops[#ops + 1] = { op = "SetCondition", db = db, var = name, value = value }
	else
		ops[#ops + 1] = { op = "SetMultiplier", db = db, var = name, value = value }
	end
end

-- What each actor field of a tag reads: a state kind, the name, and a passing and a failing value.
local function reads(g, t, field)
	local kind = t.type
	if field == "limitActor" then
		return t.limitVar and "multiplier", t.limitVar, g.int(5), 0
	elseif field == "thresholdActor" then
		return t.thresholdVar and "multiplier", t.thresholdVar, 0, 100
	elseif kind == "ActorCondition" then
		return first_var(t) and "condition", first_var(t), not t.neg, t.neg or false
	elseif kind == "Multiplier" then
		return "multiplier", first_var(t), g.int(5), 0
	elseif kind == "MultiplierThreshold" then
		local need = (t.threshold or 0) + ((t.upper or t.equals) and 0 or g.int(3) - 1)
		return "multiplier", first_var(t), need, need - 1
	end
	return "stat", t.stat or t.statList[1], g.int(300), 0
end

-- Spec: crosscheck.md §8.2 (actors and links). Queues state for half of the cross-actor reads.
local function bias(g, case, t)
	for _, field in ipairs({ "actor", "limitActor", "thresholdActor" }) do
		local target = t[field] and case.ctx and g.chance(50) and resolve(case, case.ctx, t[field])
		local kind, name, value, opposite
		if target then
			kind, name, value, opposite = reads(g, t, field)
		end
		if kind and name then
			set_state(case, case.pending, kind, target, name, value)
			if g.chance(30) then
				set_state(case, case.pending, kind, case.ctx, name, opposite)
			end
		end
	end
end

local function tag(g, case, rank, numeric)
	local kind
	repeat
		kind = g.weighted(numeric and NUMERIC_TAGS or FILTER_TAGS)
	until not (NEEDS_VAR[kind] and not var_pool(rank))
	local t = { type = kind }
	TAGS[kind](g, t, rank, case)
	t.unscalable = g.chance(3) or nil
	bias(g, case, t)
	return t
end

tags.prng, tags.tag, tags.resolve = prng, tag, resolve
tags.actor, tags.number, tags.flags = actor, number, flags
tags.NAMES, tags.VARS, tags.RANK, tags.STATS = NAMES, VARS, RANK, STATS
tags.SOURCES, tags.CFG_SOURCES, tags.MOD_FLAGS = SOURCES, CFG_SOURCES, MOD_FLAGS
tags.KEYWORD_FLAGS, tags.MATCH_ALL = KEYWORD_FLAGS, MATCH_ALL

return tags
