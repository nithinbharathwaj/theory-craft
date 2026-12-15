-- Random source, vocabulary and tag generators of the seeded L0 ModDB cases (PLAN M1-06;
-- docs/design/crosscheck.md §8.2), for lib/l0_gen.lua. Pure Lua over the `bit` library: no PoB, no
-- globals, no clock and no math.random.
--
-- API (`require("lib.l0_tags")`):
--   tags.prng(seed) -> g
--     A random stream: g.int(n) in 1..n, g.chance(percent), g.pick(list), g.weighted({{w, v}}).
--   tags.tag(g, case, rank, numeric, scalar) -> tag
--     One tag: an M1 kind, or with `case.m2` any kind EvalMod handles, sometimes with a
--     globalLimit. A var-reading tag reads only vars ranked below `rank`; `numeric` allows the
--     kinds that scale a value, `scalar` (a number value) those that do arithmetic on the value
--     itself and global limits. When the tag reads another actor, state that lets it pass may be
--     queued on `case.pending` (§8.2).
--   tags.resolve(case, from, link) -> actor name | nil
--     The actor `link` names from actor `from`, by PoB's getActor rule.
--   tags.actor(g, case), tags.number(g), tags.flags(g, bits, max)
--     A link name, an input number (adversarial values included) and a sum of distinct bits.
--   tags.NAMES, VARS, RANK, STATS, SOURCES, CFG_SOURCES, MOD_FLAGS, KEYWORD_FLAGS, MATCH_ALL
--     The vocabulary; with SKILL_NAMES, SKILL_IDS, SKILL_TYPES, SLOTS, GEM_TAGS, BASE_FLAGS,
--     MONSTER_TAGS, RARITIES, SEARCHES and COLOURS that of the M2 kinds. SKILL_NAMES is a default
--     that gen_l0.lua replaces with gem names from PoB's data.
--   tags.cased(g, text) -> text
--     `text` as written, in lower case or in upper case.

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

-- The M2 kinds (PLAN M2-06) ------------------------------------------------------------------------

local SKILL_NAMES = { "Fireball", "Spark", "Raise Zombie", "Unknown Skill" }
local SKILL_IDS = { "Fireball", "SparkPlayer", "IceNovaPlayer" }
local SKILL_TYPES = { 1, 2, 3, 4, 5, 6 }
local SLOTS = { "Weapon 1", "Weapon 2", "Ring 1", "Ring 2", "Body Armour", "Helmet" }
local GEM_TAGS = { "fire", "cold", "lightning", "spell", "attack", "area", "support", "grants_active_skill", "vaal", "trap", "mine" }
local BASE_FLAGS = { "spell", "attack", "projectile", "area", "duration" }
local MONSTER_TAGS = { "Undead", "Beast", "Construct", "Demon" }
local RARITIES = { "NORMAL", "MAGIC", "RARE", "UNIQUE" }
local SEARCHES = { "life", "fire resistance", "explicit life", "spirit" }
local COLOURS = { "R", "G", "B", "W" }
-- Keywords SocketedIn reads through calcLib.gemIsType: its special words, gem tags and names.
-- Behaviour reference: Modules/CalcTools.lua calcLib.gemIsType @ 868135ae
local KEYWORDS = {
	"all", "corrupted", "elemental", "aoe", "trap or mine", "active skill", "grants_active_skill", "skill",
	"non-vaal", "fire", "spell", "fireball", "spark",
}

local function cased(g, text)
	return g.pick({ text, text, text:lower(), text:upper() })
end

-- `one` or a list of 2 under `list`, each drawn by `draw`.
local function one_or_list(g, tag, one, list, draw)
	if g.chance(75) then
		tag[one] = draw()
	else
		tag[list] = { draw(), draw() }
	end
end

function TAGS.SkillType(g, tag)
	if g.chance(90) then
		one_or_list(g, tag, "skillType", "skillTypeList", function() return g.pick(SKILL_TYPES) end)
	end
	tag.neg = g.chance(20) or nil
end

function TAGS.SkillName(g, tag)
	local partial = g.chance(25)
	one_or_list(g, tag, "skillName", "skillNameList", function()
		local name = cased(g, tags.SKILL_NAMES[g.int(#tags.SKILL_NAMES)])
		return partial and g.chance(60) and name:sub(1 + g.int(3), -1 - g.int(3)) or name
	end)
	if partial then
		tag.partialMatch = true
	elseif g.chance(30) then
		tag.includeTransfigured = true
	end
	tag.summonSkill = g.chance(15) or nil
	tag.neg = g.chance(15) or nil
end

function TAGS.SkillId(g, tag)
	tag.skillId = g.chance(90) and g.pick(SKILL_IDS) or nil
end

local function any_of(kind, one, list, vocabulary)
	TAGS[kind] = function(g, tag)
		one_or_list(g, tag, one, list, function() return vocabulary(g) end)
		tag.neg = g.chance(20) or nil
	end
end
any_of("SkillPart", "skillPart", "skillPartList", function(g) return g.int(3) end)
any_of("SlotName", "slotName", "slotNameList", function(g) return g.pick(SLOTS) end)
any_of("GemTag", "gemTag", "gemTagList", function(g) return cased(g, g.pick(GEM_TAGS)) end)
any_of("MonsterTag", "monsterTag", "monsterTagList", function(g) return cased(g, g.pick(MONSTER_TAGS)) end)

function TAGS.BaseFlag(g, tag)
	tag.baseFlag = g.pick(BASE_FLAGS)
	tag.neg = g.chance(20) or nil
end

function TAGS.ModFlagOr(g, tag)
	tag.modFlags = flags(g, MOD_FLAGS, 2)
end

-- Bit 31 only on the tag: a cfg with it fails closed in every query (MatchKeywordFlags).
function TAGS.KeywordFlagAnd(g, tag)
	tag.keywordFlags = flags(g, KEYWORD_FLAGS, 2) + (g.chance(5) and 0x80000000 or 0)
end

function TAGS.Limit(g, tag, rank)
	if var_pool(rank) and g.chance(30) then
		tag.limitVar = VARS[g.int(var_pool(rank))]
	else
		tag.limit = g.pick({ 0, 1, 2, 5, 10, 25, -5 })
	end
	tag.neg = g.chance(30) or nil
end

-- 1 to 4 points in any order, so a ramp need not rise.
function TAGS.DistanceRamp(g, tag)
	tag.ramp = {}
	for i = 1, g.int(4) do
		tag.ramp[i] = { g.pick({ 0, 10, 20, 30, 40, 60 }), g.pick({ 0, 0.5, 1, 1.5, 2 }) }
	end
end

function TAGS.SocketedIn(g, tag)
	tag.slotName = g.chance(40) and g.pick(SLOTS) or nil
	tag.slotType = g.chance(10) and "Weapon" or nil
	tag.keyword = g.chance(35) and g.pick(KEYWORDS) or nil
	tag.socketColor = g.chance(40) and g.pick(COLOURS) or nil
	if g.chance(40) then
		tag.sockets = g.weighted({
			{ 1, function() return "all" end },
			{ 1, function() return { g.int(4), g.int(4) } end },
			{ 1, function() return g.int(4) end },
		})()
	end
	tag.neg = g.chance(20) or nil
end

function TAGS.ItemCondition(g, tag)
	local slot = g.pick(SLOTS)
	tag.itemSlot = g.weighted({
		{ 60, slot }, { 15, slot:lower() }, { 10, "  " .. slot:upper() .. " " }, { 15, (slot:gsub(" %d$", "")) },
	})
	local slots = g.int(10)
	tag.bothSlots = slots <= 2 or nil
	tag.allSlots = slots == 3 or nil
	if g.chance(50) then
		tag.searchCond = cased(g, g.pick(SEARCHES))
		tag.excludeSelf = g.chance(25) or nil
	end
	tag.rarityCond = g.chance(30) and g.pick(RARITIES) or nil
	tag.corruptedCond = g.chance(20) or nil
	tag.neg = g.chance(20) or nil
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

-- The M2 kinds that only keep or drop the mod, and those that do arithmetic on its value.
local M2_FILTER_TAGS = {
	{ 6, "SkillType" }, { 6, "SkillName" }, { 3, "SkillId" }, { 4, "SkillPart" }, { 4, "SlotName" },
	{ 4, "GemTag" }, { 4, "MonsterTag" }, { 4, "BaseFlag" }, { 3, "ModFlagOr" }, { 3, "KeywordFlagAnd" },
	{ 6, "SocketedIn" }, { 6, "ItemCondition" },
}
local M2_SCALAR_TAGS = { { 6, "Limit" }, { 5, "DistanceRamp" } }

-- `base` followed by `more`.
local function joined(base, more)
	local out = { unpack(base) }
	for _, choice in ipairs(more) do
		out[#out + 1] = choice
	end
	return out
end
local M2_TAGS = {
	filter = joined(FILTER_TAGS, M2_FILTER_TAGS),
	numeric = joined(NUMERIC_TAGS, M2_FILTER_TAGS),
	scalar = joined(joined(NUMERIC_TAGS, M2_FILTER_TAGS), M2_SCALAR_TAGS),
}

local function choices(case, numeric, scalar)
	if not case.m2 then
		return numeric and NUMERIC_TAGS or FILTER_TAGS
	end
	return M2_TAGS[(scalar and "scalar") or (numeric and "numeric") or "filter"]
end

local function tag(g, case, rank, numeric, scalar)
	local kind
	repeat
		kind = g.weighted(choices(case, numeric, scalar))
	until not (NEEDS_VAR[kind] and not var_pool(rank))
	local t = { type = kind }
	TAGS[kind](g, t, rank, case)
	t.unscalable = g.chance(3) or nil
	-- A global limit adds the value to its total, so only a number value may carry one.
	if case.m2 and scalar and g.chance(15) then
		t.globalLimit = g.pick({ 5, 10, 20, 50 })
		t.globalLimitKey = g.pick({ "A", "B" })
	end
	bias(g, case, t)
	return t
end

tags.prng, tags.tag, tags.resolve = prng, tag, resolve
tags.actor, tags.number, tags.flags = actor, number, flags
tags.NAMES, tags.VARS, tags.RANK, tags.STATS = NAMES, VARS, RANK, STATS
tags.SOURCES, tags.CFG_SOURCES, tags.MOD_FLAGS = SOURCES, CFG_SOURCES, MOD_FLAGS
tags.KEYWORD_FLAGS, tags.MATCH_ALL = KEYWORD_FLAGS, MATCH_ALL
tags.SKILL_NAMES, tags.SKILL_IDS, tags.SKILL_TYPES, tags.SLOTS = SKILL_NAMES, SKILL_IDS, SKILL_TYPES, SLOTS
tags.GEM_TAGS, tags.BASE_FLAGS, tags.MONSTER_TAGS = GEM_TAGS, BASE_FLAGS, MONSTER_TAGS
tags.RARITIES, tags.SEARCHES, tags.COLOURS, tags.cased = RARITIES, SEARCHES, COLOURS, cased

return tags
