-- Targeted L0 ModDB cases (docs/design/crosscheck.md §8.2), ids moddbt#<group>-NNN. Each case is
-- written to pin one rule of PoB's ModDB and ModList; gen_l0.lua replays them and records PoB's
-- results. `require("lib.l0_targeted").cases()` returns a new list of cases without results.

local format = string.format

local targeted = {}

local cases, counts = {}, {}

-- A mod as modLib.createMod builds it. `o.source = false` leaves the source out.
local function M(name, mtype, value, o, ...)
	o = o or {}
	local m = { name = name, type = mtype, value = value, flags = o.flags or 0, keywordFlags = o.kw or 0 }
	if o.source ~= false then
		m.source = o.source or "Tree:1"
	end
	for i, tag in ipairs({ ... }) do
		m[i] = tag
	end
	return m
end

-- Actors linked as PoB links player, enemy and minion, each with a root ModDB, and player.skill,
-- a ModList on player.base.
-- Behaviour reference: Modules/CalcSetup.lua initEnv @ 0ed218c5
-- Behaviour reference: Modules/CalcActiveSkill.lua buildActiveSkillModList @ 0ed218c5
local function standard()
	return {
		actors = {
			player = { links = { enemy = "enemy", player = "player", minion = "minion1" }, modDB = "player.base" },
			enemy = { links = { enemy = "player", player = "player" }, modDB = "enemy.base" },
			minion1 = { links = { parent = "player", enemy = "enemy" }, modDB = "minion1.base" },
		},
		dbs = {
			["player.base"] = { actor = "player", class = "ModDB" },
			["player.skill"] = { actor = "player", class = "ModList", parent = "player.base" },
			["enemy.base"] = { actor = "enemy", class = "ModDB" },
			["minion1.base"] = { actor = "minion1", class = "ModDB" },
		},
	}
end

local function case(group, ops, w)
	w = w or standard()
	counts[group] = (counts[group] or 0) + 1
	cases[#cases + 1] = { id = format("moddbt#%s-%03d", group, counts[group]), actors = w.actors, dbs = w.dbs, ops = ops }
end

local function New(db, mod)
	return { op = "NewMod", db = db, mod = mod }
end
local function Cond(db, var, value)
	return { op = "SetCondition", db = db, var = var, value = value }
end
local function Mult(db, var, value)
	return { op = "SetMultiplier", db = db, var = var, value = value }
end
local function Stat(actor, stat, value)
	return { op = "SetStat", actor = actor, stat = stat, value = value }
end
-- A query; `x` adds type, cfg, noMod, actor_lookup or mod.
local function Q(db, fn, names, x)
	local op = { op = "query", db = db, fn = fn, names = names }
	for k, v in pairs(x or {}) do
		op[k] = v
	end
	return op
end
local function Sum(db, mtype, names, x)
	x = x or {}
	x.type = mtype
	return Q(db, "Sum", names, x)
end

local function Tag(kind, fields)
	fields.type = kind
	return fields
end

-- Precedence: the first match wins, a child before its parent -------------------------------------

local function precedence()
	case("precedence", {
		New("player.base", M("Life", "OVERRIDE", 10)),
		New("player.base", M("Life", "OVERRIDE", 20)),
		Q("player.base", "Override", { "Life" }),
		New("player.skill", M("Life", "OVERRIDE", 30)),
		Q("player.skill", "Override", { "Life" }),
		Q("player.base", "Override", { "Life" }),
		Q("player.skill", "Tabulate", { "Life" }, { type = "OVERRIDE" }),
	})
	case("precedence", {
		New("player.base", M("Life", "OVERRIDE", 5, {}, Tag("Condition", { var = "FullLife" }))),
		New("player.base", M("Life", "OVERRIDE", 0)),
		Q("player.base", "Override", { "Life" }),
		Cond("player.base", "FullLife", true),
		Q("player.base", "Override", { "Life" }),
		Q("player.base", "Override", { "Mana", "Life" }),
		Q("player.base", "Tabulate", { "Life" }),
	})
	case("precedence", {
		Mult("player.base", "Power", 2),
		New("player.base", M("Multiplier:Power", "BASE", 3)),
		Q("player.base", "GetMultiplier", { "Power" }),
		New("player.skill", M("Multiplier:Power", "OVERRIDE", 7)),
		Q("player.skill", "GetMultiplier", { "Power" }),
		Q("player.skill", "GetMultiplier", { "Power" }, { noMod = true }),
		Mult("player.skill", "Power", 1),
		Q("player.skill", "GetMultiplier", { "Power" }, { noMod = true }),
	})
	case("precedence", {
		Cond("player.base", "FullLife", true),
		Q("player.skill", "GetCondition", { "FullLife" }),
		Q("player.skill", "GetCondition", { "FullLife" }, { cfg = { overrideCond = { FullLife = false } } }),
		Q("player.skill", "GetCondition", { "LowLife" }, { cfg = { overrideCond = { LowLife = true } } }),
		New("player.base", M("Damage", "INC", 10, {}, Tag("Condition", { var = "Frenzy" }))),
		Sum("player.base", "INC", { "Damage" }),
		Sum("player.base", "INC", { "Damage" }, { cfg = { skillCond = { Frenzy = true } } }),
		Q("player.base", "GetCondition", { "Frenzy" }, { noMod = true }),
		Q("player.base", "GetCondition", { "Frenzy" }),
	})
	case("precedence", {
		New("player.base", M("Onslaught", "FLAG", false)),
		Q("player.base", "Flag", { "Onslaught" }),
		New("player.base", M("Onslaught", "FLAG", true, { flags = 0x1 })),
		Q("player.base", "Flag", { "Onslaught" }),
		Q("player.base", "Flag", { "Onslaught" }, { cfg = { flags = 0x5 } }),
		New("player.base", M("Condition:Frenzy", "FLAG", true, { source = "Item:1:Ring" })),
		Q("player.base", "GetCondition", { "Frenzy" }, { cfg = { source = "Tree" } }),
		Q("player.base", "GetCondition", { "Frenzy" }, { cfg = { source = "Tree", ignoreSourceInCheckConditions = true } }),
	})
	case("precedence", {
		New("player.base", M("Life", "INC", 0)),
		New("player.base", M("Life", "OVERRIDE", 0)),
		New("player.base", M("Life", "BASE", 5)),
		New("player.base", M("Life", "MAX", -3)),
		New("player.base", M("Life", "FLAG", true)),
		New("player.base", M("Life", "LIST", { key = "a", value = 1 })),
		Q("player.skill", "Tabulate", { "Life" }),
		Q("player.skill", "Max", { "Life" }),
		New("player.skill", M("Life", "MAX", 4)),
		New("player.skill", M("Life", "MAX", 9, {}, Tag("Condition", { var = "FullLife" }))),
		Q("player.skill", "Max", { "Life" }),
		Q("player.skill", "List", { "Life" }),
		Q("player.skill", "HasMod", { "Life" }, { type = "MAX" }),
		Q("player.skill", "HasMod", { "Life" }, { type = "DUMMY" }),
	})
end

-- ReplaceMod and ConvertMod: matching, the parent fallback and the converted mark -----------------

function targeted.cases()
	cases, counts = {}, {}
	precedence()
	return cases
end

return targeted
