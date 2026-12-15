-- Seeded random L0 ModDB cases (PLAN M1-06; docs/design/crosscheck.md §8.2) for gen_l0.lua.
-- Pure Lua: no PoB, no globals, no clock and no math.random.
--
-- API (`require("lib.l0_gen")`):
--   gen.case(seed, untagged, m2) -> case
--     A case {seed, actors, dbs, ops} without id or results. The same seed gives the same case on
--     every platform and run. Worlds follow PoB's actor wiring with links dropped or redirected;
--     ops mix mutations with queries, which mostly target a mod already added and visible. When a
--     tag reads another actor, the case often sets that var or stat on the actor's modDB first, so
--     cross-actor tags pass as well as fail. With `untagged`, no mod has a tag. With `m2`, tags
--     are drawn from every kind EvalMod handles (PLAN M2-06), actors hold items and monster tags,
--     and cfgs name a skill, its gem, slot and socket; the other modes draw exactly as before.

local tags = require("lib.l0_tags")

local prng, tag, resolve = tags.prng, tags.tag, tags.resolve
local actor, number, flags = tags.actor, tags.number, tags.flags
local NAMES, VARS, RANK, STATS = tags.NAMES, tags.VARS, tags.RANK, tags.STATS
local SOURCES, CFG_SOURCES, MOD_FLAGS = tags.SOURCES, tags.CFG_SOURCES, tags.MOD_FLAGS
local KEYWORD_FLAGS, MATCH_ALL = tags.KEYWORD_FLAGS, tags.MATCH_ALL
local SKILL_IDS, SKILL_TYPES, SLOTS = tags.SKILL_IDS, tags.SKILL_TYPES, tags.SLOTS
local GEM_TAGS, BASE_FLAGS, MONSTER_TAGS = tags.GEM_TAGS, tags.BASE_FLAGS, tags.MONSTER_TAGS
local RARITIES, SEARCHES, COLOURS, cased = tags.RARITIES, tags.SEARCHES, tags.COLOURS, tags.cased

local gen = {}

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
	for i = 1, case.untagged and 0 or g.weighted({ { 55, 0 }, { 30, 1 }, { 12, 2 }, { 3, 3 } }) do
		m[i] = tag(g, case, rank, numeric, type(m.value) == "number")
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

-- An item as the M2 worlds hold it (§8.2): a name (sometimes Kalandra's Touch), a type, and the
-- `searchCond` texts and lower-case slots it answers FindModifierSubstring true for.
local function item(g)
	local it = { name = g.chance(10) and "Kalandra's Touch" or g.pick({ "Doom Song", "Stone Ring", "Gloom Bite" }) }
	it.type = g.chance(15) and "Jewel" or g.pick({ "Ring", "Body Armour", "Wand" })
	it.rarity = g.chance(80) and g.pick(RARITIES) or nil
	it.corrupted = g.chance(25) or nil
	local search = {}
	for i = 1, g.int(3) - 1 do
		search[i] = g.pick(SEARCHES):lower() .. "@" .. g.pick(SLOTS):lower()
	end
	it.search = #search > 0 and search or nil
	return it
end

-- Items in random slots, and monster tags, for the actors of an M2 world. Every actor has an
-- item list, as an `allSlots` ItemCondition fails without one.
local function equip(g, actors, names)
	for _, a in ipairs(names) do
		local items = {}
		for _ = 1, g.int(4) do
			items[g.pick(SLOTS)] = item(g)
		end
		actors[a].items = items
		if g.chance(a:find("^minion") and 80 or 20) then
			local monster = {}
			for i = 1, g.int(3) - 1 do
				monster[i] = cased(g, g.pick(MONSTER_TAGS))
			end
			actors[a].monsterTags = monster
		end
	end
end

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
	actors.minion1 = g.chance(70) and {} or nil
	actors.minion2 = actors.minion1 and g.chance(25) and {} or nil
	local names = {}
	for _, a in ipairs({ "player", "enemy", "minion1", "minion2" }) do
		if actors[a] then
			names[#names + 1] = a
		end
	end
	link(g, actors, "player", "enemy", "enemy", 85)
	link(g, actors, "player", "player", "player", 60)
	link(g, actors, "player", "minion", "minion1", 70)
	link(g, actors, "enemy", "enemy", "player", 85)
	link(g, actors, "enemy", "player", "player", 80)
	for _, m in ipairs({ "minion1", "minion2" }) do
		link(g, actors, m, "parent", "player", 90)
		link(g, actors, m, "enemy", "enemy", 75)
	end
	link(g, actors, "player", "partyMembers", g.pick(names), 35)
	link(g, actors, g.pick(names), "partyMembers", "player", 20)
	if g.chance(15) then
		link(g, actors, g.pick(names), actor(g), g.pick(names), 100)
	end
	if case.m2 then
		equip(g, actors, names)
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
-- The skill fields of an M2 cfg (§8.2): the skill, its gem, slot and socket, and an item.
local function skill_cfg(g, c)
	c.skillName = g.chance(50) and cased(g, g.pick(tags.SKILL_NAMES)) or nil
	c.summonSkillName = g.chance(15) and g.pick(tags.SKILL_NAMES) or nil
	if g.chance(40) then
		c.skillTypes = {}
		for _ = 1, g.int(3) do
			c.skillTypes[g.pick(SKILL_TYPES)] = true
		end
	end
	c.skillGrantedEffect = g.chance(30) and { id = g.pick(SKILL_IDS) } or nil
	c.skillPart = g.chance(30) and g.int(3) or nil
	if g.chance(50) then
		local gem = { name = g.pick({ "Fireball", "Spark", "Vaal Fireball" }), tags = {} }
		for _ = 1, g.int(4) - 1 do
			gem.tags[g.pick(GEM_TAGS)] = true
		end
		gem.corrupted = g.chance(20) or nil
		if g.chance(50) then
			gem.grantedEffect = { statSets = { { baseFlags = { [g.pick(BASE_FLAGS)] = true } } } }
		end
		c.skillGem = gem
	end
	c.baseFlags = g.chance(30) and { [g.pick(BASE_FLAGS)] = true } or nil
	c.skillDist = g.chance(35) and g.pick({ 0, 5, 10, 15, 25, 35, 50, 70 }) or nil
	c.slotName = g.chance(40) and g.pick(SLOTS) or nil
	c.socketColor = g.chance(35) and g.pick(COLOURS) or nil
	c.socketNum = g.chance(30) and g.int(4) or nil
	for _, colour in ipairs({ "strengthGems", "dexterityGems", "intelligenceGems" }) do
		c[colour] = g.chance(30) and g.int(4) - 1 or nil
	end
	c.item = g.chance(15) and item(g) or nil
end

local function cfg(g, anchor, case)
	if g.chance(30) then
		return nil
	end
	local m = anchor and g.chance(80) and anchor.mod
	local mod_flags = m and m.flags or 0
	local keywords = m and m.keywordFlags or 0
	if has_bit(keywords, MATCH_ALL) then
		keywords = keywords - MATCH_ALL
	end
	-- Sometimes one of the anchor's bits is missing, so a near miss fails to match.
	if g.chance(30) then
		local set = {}
		for _, b in ipairs(MOD_FLAGS) do
			if has_bit(mod_flags, b) then
				set[#set + 1] = { "flags", b }
			end
		end
		for _, b in ipairs(KEYWORD_FLAGS) do
			if has_bit(keywords, b) then
				set[#set + 1] = { "keywords", b }
			end
		end
		local drop = #set > 0 and g.pick(set)
		if drop and drop[1] == "flags" then
			mod_flags = mod_flags - drop[2]
		elseif drop then
			keywords = keywords - drop[2]
		end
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
	if case.m2 then
		skill_cfg(g, c)
	end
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
	local op = { op = "query", fn = fn, cfg = cfg(g, anchor, case) }
	op.db = g.pick(anchor and visible(case, anchor.db) or case.db_ids)
	case.ctx = case.dbs[op.db].actor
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
		-- Limit and DistanceRamp do arithmetic on the value, which a table value fails.
		local kept = {}
		for i, t in ipairs(m) do
			m[i] = nil
			if t.type ~= "Limit" and t.type ~= "DistanceRamp" then
				kept[#kept + 1] = t
			end
		end
		for i, t in ipairs(kept) do
			m[i] = t
		end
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

-- Appends the state queued while `op` was drawn, then `op` (nil for none).
local function push(ops, case, op)
	for _, pending in ipairs(case.pending) do
		ops[#ops + 1] = pending
	end
	case.pending = {}
	ops[#ops + 1] = op
end

function gen.case(seed, untagged, m2)
	local g = prng(seed)
	local case = { added = {}, names = {}, pending = {}, untagged = untagged, m2 = m2 }
	function case.resolve(from, link)
		return resolve(case, from, link)
	end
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
			local db = g.pick(case.db_ids)
			case.ctx = case.dbs[db].actor
			op = MUTATIONS[kind](g, case, db)
		end
		push(ops, case, op)
	end
	for _ = 1, 2 + g.int(6) do
		push(ops, case, query(g, case))
	end
	return { seed = seed, actors = case.actors, dbs = case.dbs, ops = ops }
end

return gen
