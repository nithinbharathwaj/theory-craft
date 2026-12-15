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

local function replace()
	case("replace", {
		New("player.base", M("Life", "BASE", 1)),
		New("player.base", M("Life", "BASE", 2, { source = "Tree:2" })),
		{ op = "ReplaceMod", db = "player.base", mod = M("Life", "BASE", 10) },
		Q("player.base", "Tabulate", { "Life" }),
		{ op = "ReplaceMod", db = "player.skill", mod = M("Life", "BASE", 20, { source = "Tree:2" }) },
		Q("player.skill", "Tabulate", { "Life" }),
		{ op = "ReplaceMod", db = "player.skill", mod = M("Life", "BASE", 30, { source = "Tree:3" }) },
		{ op = "ReplaceMod", db = "player.skill", mod = M("Life", "BASE", 40, { flags = 0x1 }) },
		{ op = "ReplaceMod", db = "player.skill", mod = M("Life", "INC", 50) },
		{ op = "ReplaceMod", db = "player.skill", mod = M("Life", "BASE", 60, { source = false }) },
		Q("player.skill", "Tabulate", { "Life" }),
		Sum("player.skill", "BASE", { "Life" }),
	})
	case("replace", {
		New("player.skill", M("Life", "BASE", 1)),
		New("player.skill", M("Mana", "BASE", 2)),
		{ op = "ReplaceMod", db = "player.skill", mod = M("Life", "BASE", 3) },
		{ op = "ReplaceMod", db = "player.skill", mod = M("Life", "BASE", 4) },
		Q("player.skill", "Tabulate", { "Life", "Mana" }),
	})
	case("replace", {
		New("player.base", M("Life", "BASE", 1)),
		New("player.base", M("Life", "BASE", 2)),
		{ op = "ConvertMod", db = "player.base", old_name = "Life", mod = M("Mana", "BASE", 5) },
		Q("player.base", "Tabulate", { "Life", "Mana" }),
		{ op = "ConvertMod", db = "player.base", old_name = "Life", mod = M("Life", "BASE", 6) },
		Q("player.base", "Tabulate", { "Life" }),
		{ op = "ConvertMod", db = "player.base", old_name = "Life", mod = M("Life", "BASE", 7) },
		Q("player.base", "Tabulate", { "Life" }),
		{ op = "ConvertMod", db = "player.base", old_name = "Life", mod = M("Life", "BASE", 8) },
		Q("player.base", "Tabulate", { "Life" }),
	})
	case("replace", {
		New("player.skill", M("Life", "BASE", 1)),
		{ op = "ConvertMod", db = "player.skill", old_name = "Life", mod = M("Life", "BASE", 2) },
		{ op = "ConvertMod", db = "player.skill", old_name = "Life", mod = M("Life", "BASE", 3) },
		{ op = "ConvertMod", db = "player.skill", old_name = "Life", mod = M("Mana", "BASE", 4) },
		{ op = "ConvertMod", db = "player.skill", old_name = "Life", mod = M("Mana", "BASE", 5) },
		Q("player.skill", "Tabulate", { "Life", "Mana" }),
	})
	case("replace", {
		New("player.base", M("Life", "BASE", 1)),
		{ op = "ConvertMod", db = "player.skill", old_name = "Life", mod = M("Mana", "BASE", 2) },
		{ op = "ConvertMod", db = "player.skill", old_name = "Life", mod = M("Mana", "BASE", 3) },
		{ op = "ConvertMod", db = "player.skill", old_name = "Speed", mod = M("Mana", "BASE", 4) },
		Q("player.skill", "Tabulate", { "Life", "Mana" }),
		Q("player.base", "Tabulate", { "Life", "Mana" }),
	})
	local w = standard()
	w.dbs["player.extra"] = { actor = "player", class = "ModDB" }
	case("replace", {
		New("player.extra", M("Life", "BASE", 1)),
		New("player.extra", M("Life", "BASE", 2, { source = "Tree:2" })),
		New("player.base", M("Life", "BASE", 3)),
		{ op = "AddDB", db = "player.base", from = "player.extra" },
		{ op = "ReplaceMod", db = "player.extra", mod = M("Life", "BASE", 10) },
		Q("player.base", "Tabulate", { "Life" }),
		Q("player.extra", "Tabulate", { "Life" }),
		{ op = "AddList", db = "player.skill", mods = { M("Life", "BASE", 4), M("Mana", "BASE", 5) } },
		Q("player.skill", "Tabulate", { "Life", "Mana" }),
	}, w)
end

-- Parent lookup: noMod on the chain, the query context and per-level rounding ---------------------

local function parent()
	local w = standard()
	w.dbs["player.skill2"] = { actor = "player", class = "ModDB", parent = "player.skill" }
	case("parent", {
		Cond("player.base", "FullLife", true),
		Q("player.skill2", "GetCondition", { "FullLife" }),
		Q("player.skill2", "GetCondition", { "FullLife" }, { noMod = true }),
		New("player.base", M("Condition:Shocked", "FLAG", true)),
		Q("player.skill2", "GetCondition", { "Shocked" }),
		Q("player.skill2", "GetCondition", { "Shocked" }, { noMod = true }),
		Cond("player.skill", "Shocked", false),
		Q("player.skill", "GetCondition", { "Shocked" }),
		Mult("player.base", "Power", 2),
		Mult("player.skill", "Power", 3),
		New("player.base", M("Multiplier:Power", "BASE", 4)),
		New("player.skill2", M("Multiplier:Power", "BASE", 5)),
		Q("player.skill2", "GetMultiplier", { "Power" }),
		Q("player.skill2", "GetMultiplier", { "Power" }, { noMod = true }),
		Q("player.skill", "GetMultiplier", { "Power" }),
	}, w)
	case("parent", {
		New("player.base", M("Damage", "INC", 10, {}, Tag("Condition", { var = "Frenzy" }))),
		Cond("player.skill", "Frenzy", true),
		Sum("player.base", "INC", { "Damage" }),
		Sum("player.skill", "INC", { "Damage" }),
		New("player.base", M("Damage", "BASE", 2, {}, Tag("Multiplier", { var = "Power" }))),
		Mult("player.skill", "Power", 3),
		Sum("player.skill", "BASE", { "Damage" }),
		Sum("player.base", "BASE", { "Damage" }),
	})
	case("parent", {
		New("player.base", M("Damage", "MORE", 10)),
		New("player.base", M("Damage", "MORE", 10)),
		New("player.skill", M("Damage", "MORE", 10)),
		Q("player.skill", "More", { "Damage" }),
		New("player.skill", M("Speed", "MORE", 5)),
		New("player.base", M("Speed", "MORE", 5)),
		Q("player.skill", "More", { "Damage", "Speed" }),
		Q("player.skill", "More", { "Speed", "Damage" }),
		New("player.skill", M("ReservationMultiplier", "MORE", -33)),
		New("player.skill", M("ReservationMultiplier", "MORE", -33)),
		Q("player.skill", "More", { "ReservationMultiplier" }),
		Q("player.skill", "More", { "Damage", "ReservationMultiplier" }),
		Q("player.skill", "More", { "ReservationMultiplier", "Damage" }),
	}, w)
end

-- Limits, div, base, invert and thresholds ---------------------------------------------------------

local function limits()
	local function mult(fields)
		fields.var = fields.var or "Power"
		return Tag("Multiplier", fields)
	end
	case("limit", {
		Mult("player.base", "Power", 5),
		New("player.base", M("Damage", "INC", 10, { source = "Tree:1" }, mult({ limit = 3 }))),
		New("player.base", M("Damage", "INC", 10, { source = "Tree:2" }, mult({ limit = 30, limitTotal = true }))),
		New("player.base", M("Damage", "INC", -10, { source = "Tree:3" }, mult({ limit = -20, limitNegTotal = true }))),
		New("player.base", M("Damage", "INC", 1, { source = "Tree:4" }, mult({ limitVar = "Rage" }))),
		Q("player.base", "Tabulate", { "Damage" }),
		Mult("player.base", "Rage", 2),
		Sum("player.base", "INC", { "Damage" }),
		Q("player.base", "Tabulate", { "Damage" }),
	})
	case("limit", {
		Mult("player.base", "Power", 5),
		Mult("enemy.base", "Rage", 1),
		New("player.base", M("Damage", "INC", 10, { source = "Tree:1" }, mult({ limitVar = "Rage", limitActor = "enemy" }))),
		New("player.base", M("Damage", "INC", 10, { source = "Tree:2" }, mult({ limitVar = "Rage", limitActor = "parent" }))),
		New("player.base", M("Damage", "INC", 1, { source = "Tree:3" }, mult({ var = "Rage", actor = "enemy" }))),
		Q("player.base", "Tabulate", { "Damage" }),
		Sum("player.base", "INC", { "Damage" }),
	})
	case("limit", {
		Mult("player.base", "Power", 10),
		Mult("player.base", "Rage", 4),
		New("player.base", M("Damage", "INC", 1, { source = "Tree:1" }, mult({ div = 3 }))),
		New("player.base", M("Damage", "INC", 1, { source = "Tree:2" }, mult({ divVar = "Rage" }))),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:3" }, mult({ invert = true }))),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:4" }, mult({ base = 7 }))),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:5" }, mult({ var = "Frenzy", invert = true }))),
		New("player.base", M("Damage", "INC", 1, { source = "Tree:6" }, mult({ div = 7, divVar = "Rage" }))),
		Q("player.base", "Tabulate", { "Damage" }),
		Mult("player.base", "Rage", 3),
		Q("player.base", "Tabulate", { "Damage" }),
		Mult("player.base", "Power", 2.9999),
		Q("player.base", "Tabulate", { "Damage" }),
		Mult("player.base", "Power", 0.29999),
		Sum("player.base", "INC", { "Damage" }),
	})
	case("limit", {
		Stat("player", "Str", 250),
		Stat("player", "Dex", 99),
		New("player.base", M("Life", "BASE", 1, { source = "Tree:1" }, Tag("PerStat", { stat = "Str", div = 10 }))),
		New("player.base", M("Life", "BASE", 1, { source = "Tree:2" }, Tag("PerStat", { stat = "Str", div = 10, limit = 5 }))),
		New("player.base", M("Life", "BASE", 2, { source = "Tree:3" }, Tag("PerStat", { statList = { "Str", "Dex" }, div = 50, limit = 9, limitTotal = true }))),
		New("player.base", M("Life", "BASE", 1, { source = "Tree:4" }, Tag("PerStat", { stat = "Dex", div = 0.5, base = 3 }))),
		New("player.base", M("Life", "BASE", 1, { source = "Tree:5" }, Tag("PercentStat", { stat = "Dex", percent = 33 }))),
		New("player.base", M("Life", "BASE", 1, { source = "Tree:6" }, Tag("PercentStat", { stat = "Dex", percent = 33, floor = true }))),
		New("player.base", M("Life", "BASE", 3, { source = "Tree:7" }, Tag("PercentStat", { stat = "Str", percent = 10, limit = 20, limitTotal = true }))),
		New("player.base", M("Life", "BASE", 1, { source = "Tree:8" }, Tag("PerStat", { stat = "Int" }))),
		Q("player.base", "Tabulate", { "Life" }),
		Sum("player.base", "BASE", { "Life" }, { cfg = { skillStats = { Int = 40 } } }),
	})
	case("limit", {
		Mult("player.base", "Power", 3),
		Mult("player.base", "Rage", 3),
		Stat("player", "Life", 100),
		Stat("player", "Mana", 60),
		New("player.base", M("Damage", "BASE", 1, { source = "Tree:1" }, Tag("MultiplierThreshold", { var = "Power", threshold = 3 }))),
		New("player.base", M("Damage", "BASE", 2, { source = "Tree:2" }, Tag("MultiplierThreshold", { var = "Power", threshold = 3, upper = true }))),
		New("player.base", M("Damage", "BASE", 4, { source = "Tree:3" }, Tag("MultiplierThreshold", { var = "Power", threshold = 2, equals = true }))),
		New("player.base", M("Damage", "BASE", 8, { source = "Tree:4" }, Tag("MultiplierThreshold", { varList = { "Power", "Rage" }, thresholdVar = "Rage" }))),
		New("player.base", M("Damage", "BASE", 16, { source = "Tree:5" }, Tag("StatThreshold", { stat = "Mana", thresholdStat = "Life", thresholdPercent = 50 }))),
		New("player.base", M("Damage", "BASE", 32, { source = "Tree:6" }, Tag("StatThreshold", { stat = "Mana", threshold = 60, upper = true }))),
		New("player.base", M("Damage", "BASE", 64, { source = "Tree:7" }, Tag("StatThreshold", { statList = { "Life", "Mana" }, threshold = 161 }))),
		Sum("player.base", "BASE", { "Damage" }),
		Mult("player.base", "Power", 4),
		Sum("player.base", "BASE", { "Damage" }),
	})
end

-- Cross-actor routing: enemy and parent, missing links and aliased links ---------------------------

local function actors()
	-- Mirrors the moddb example of docs/design/crosscheck.md §8.2.
	case("actor", {
		Stat("player", "Life", 100),
		Cond("player.base", "FullLife", true),
		Cond("enemy.base", "Shocked", true),
		Mult("player.base", "PowerCharge", 3),
		New("player.base", M("Damage", "INC", 20, {}, Tag("ActorCondition", { actor = "enemy", var = "Shocked" }))),
		{ op = "ReplaceMod", db = "player.base", mod = M("Damage", "INC", 30, {}, Tag("ActorCondition", { actor = "enemy", var = "Shocked" })) },
		Sum("player.skill", "INC", { "Damage" }, { cfg = { flags = 0x4 } }),
		Q("minion1.base", "GetCondition", { "FullLife" }, { actor_lookup = "parent" }),
	})
	case("actor", {
		Cond("player.base", "FullLife", true),
		Cond("enemy.base", "Shocked", true),
		New("minion1.base", M("Damage", "INC", 1, { source = "Tree:1" }, Tag("ActorCondition", { actor = "parent", var = "FullLife" }))),
		New("minion1.base", M("Damage", "INC", 2, { source = "Tree:2" }, Tag("ActorCondition", { actor = "enemy", var = "Shocked" }))),
		New("minion1.base", M("Damage", "INC", 4, { source = "Tree:3" }, Tag("ActorCondition", { actor = "minion", var = "Shocked" }))),
		New("minion1.base", M("Damage", "INC", 8, { source = "Tree:4" }, Tag("ActorCondition", { actor = "minion", var = "Shocked", neg = true }))),
		New("minion1.base", M("Damage", "INC", 16, { source = "Tree:5" }, Tag("ActorCondition", { actor = "player", varList = { "LowLife", "FullLife" } }))),
		New("minion1.base", M("Damage", "INC", 32, { source = "Tree:6" }, Tag("ActorCondition", { actor = "enemy" }))),
		Q("minion1.base", "Tabulate", { "Damage" }),
		Q("minion1.base", "Tabulate", { "Damage" }, { cfg = { actor = "enemy" } }),
		Q("player.base", "EvalMod", nil, { mod = M("Damage", "INC", 64, {}, Tag("ActorCondition", { actor = "player", var = "FullLife" })) }),
		Q("enemy.base", "EvalMod", nil, { mod = M("Damage", "INC", 64, {}, Tag("ActorCondition", { actor = "player", var = "FullLife" })) }),
	})
	-- Aliasing: player's enemy and minion links name the same actor; enemy has no player link, so
	-- "player" resolves through parent.player or not at all.
	local w = standard()
	w.actors.player.links = { enemy = "enemy", minion = "enemy" }
	w.actors.enemy.links = { enemy = "player" }
	w.actors.minion1.links = { parent = "player" }
	case("actor", {
		Cond("enemy.base", "Shocked", true),
		Mult("enemy.base", "Rage", 2),
		Stat("enemy", "Life", 50),
		New("player.base", M("Damage", "INC", 1, { source = "Tree:1" }, Tag("ActorCondition", { actor = "minion", var = "Shocked" }))),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:2" }, Tag("Multiplier", { actor = "minion", var = "Rage" }))),
		New("player.base", M("Damage", "INC", 4, { source = "Tree:3" }, Tag("PerStat", { actor = "minion", stat = "Life", div = 10 }))),
		New("player.base", M("Damage", "INC", 8, { source = "Tree:4" }, Tag("ActorCondition", { actor = "player", var = "Shocked" }))),
		New("player.base", M("Damage", "INC", 16, { source = "Tree:5" }, Tag("ActorCondition", { actor = "player", var = "Shocked", neg = true }))),
		Q("player.base", "Tabulate", { "Damage" }),
		Q("enemy.base", "GetCondition", { "Shocked" }),
		Q("player.base", "GetMultiplier", { "Rage" }, { actor_lookup = "minion" }),
		Q("minion1.base", "EvalMod", nil, { mod = M("Damage", "INC", 1, {}, Tag("ActorCondition", { actor = "player", var = "Shocked", neg = true })) }),
	}, w)
	-- Missing links: a Multiplier or MultiplierThreshold with a missing actor drops the mod, PerStat
	-- and PercentStat fall back to their own actor, and a negated ActorCondition matches.
	case("actor", {
		Mult("player.base", "Power", 2),
		Stat("player", "Str", 40),
		New("enemy.base", M("Damage", "BASE", 1, { source = "Tree:1" }, Tag("Multiplier", { actor = "parent", var = "Power" }))),
		New("enemy.base", M("Damage", "BASE", 2, { source = "Tree:2" }, Tag("MultiplierThreshold", { actor = "minion", var = "Power", threshold = 0 }))),
		New("enemy.base", M("Damage", "BASE", 4, { source = "Tree:3" }, Tag("PerStat", { actor = "parent", stat = "Str", div = 10 }))),
		New("enemy.base", M("Damage", "BASE", 8, { source = "Tree:4" }, Tag("PercentStat", { actor = "minion", stat = "Str", percent = 50 }))),
		New("enemy.base", M("Damage", "BASE", 16, { source = "Tree:5" }, Tag("ActorCondition", { actor = "minion", var = "Shocked", neg = true }))),
		New("enemy.base", M("Damage", "BASE", 32, { source = "Tree:6" }, Tag("Multiplier", { actor = "player", var = "Power" }))),
		Stat("enemy", "Str", 30),
		Q("enemy.base", "Tabulate", { "Damage" }),
		Sum("enemy.base", "BASE", { "Damage" }),
		Q("enemy.base", "List", { "Damage" }),
	})
	-- A minion whose parent link points at the enemy, as for enemy-owned minions.
	w = standard()
	w.actors.minion1.links = { parent = "enemy", enemy = "player" }
	case("actor", {
		Cond("enemy.base", "Shocked", true),
		Cond("player.base", "FullLife", true),
		New("minion1.base", M("Damage", "INC", 1, { source = "Tree:1" }, Tag("ActorCondition", { actor = "parent", var = "Shocked" }))),
		New("minion1.base", M("Damage", "INC", 2, { source = "Tree:2" }, Tag("ActorCondition", { actor = "player", var = "FullLife" }))),
		New("minion1.base", M("Damage", "INC", 4, { source = "Tree:3" }, Tag("ActorCondition", { actor = "enemy", var = "FullLife" }))),
		Sum("minion1.base", "INC", { "Damage" }),
		Q("minion1.base", "GetCondition", { "Shocked" }, { actor_lookup = "parent" }),
		Q("minion1.base", "GetCondition", { "FullLife" }, { actor_lookup = "player" }),
	}, w)
end

-- globalLimit and the Limit tag (both M2) ----------------------------------------------------------

local function global_limits()
	local function gl(fields)
		fields.var = fields.var or "Power"
		fields.globalLimit = fields.globalLimit or 10
		fields.globalLimitKey = fields.globalLimitKey or "Cap"
		return Tag("Multiplier", fields)
	end
	case("globallimit", {
		Mult("player.base", "Power", 3),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:1" }, gl({}))),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:2" }, gl({}))),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:3" }, gl({ globalLimitKey = "Other" }))),
		Sum("player.base", "INC", { "Damage" }),
		Q("player.base", "Tabulate", { "Damage" }),
		New("player.skill", M("Damage", "INC", 2, { source = "Tree:4" }, gl({}))),
		New("player.skill", M("Damage", "INC", 2, { source = "Tree:5" }, gl({}))),
		Sum("player.skill", "INC", { "Damage" }),
		Q("player.skill", "Tabulate", { "Damage" }),
		New("player.base", M("Speed", "INC", 5, { source = "Tree:6" }, gl({}))),
		Sum("player.base", "INC", { "Damage", "Speed" }),
		Sum("player.base", "INC", { "Speed", "Damage" }),
		Q("player.base", "More", { "Damage" }),
	})
	case("globallimit", {
		Mult("player.base", "Power", 4),
		New("player.base", M("Damage", "INC", 25, { source = "Tree:1" }, Tag("Limit", { limit = 30 }))),
		New("player.base", M("Damage", "INC", -25, { source = "Tree:2" }, Tag("Limit", { limit = 10, neg = true }))),
		New("player.base", M("Damage", "INC", 25, { source = "Tree:3" }, Tag("Limit", { limitVar = "Power" }))),
		Sum("player.base", "INC", { "Damage" }),
		Q("player.base", "Tabulate", { "Damage" }),
	})
end

-- The skill, gear and minion tags (M2) -------------------------------------------------------------

local function skills()
	local names = require("lib.l0_tags").SKILL_NAMES
	local function life(source, ...)
		return New("player.base", M("Life", "BASE", 1, { source = source }, ...))
	end
	local function tab(cfg)
		return Q("player.base", "Tabulate", { "Life" }, { cfg = cfg })
	end
	-- A nil cfg drops SkillPart and SlotName tags, neg or not; a table without the field may keep them.
	case("skill", {
		life("Tree:1", Tag("SkillPart", { skillPart = 1, neg = true })),
		life("Tree:2", Tag("SlotName", { slotName = "Ring 1", neg = true })),
		life("Tree:3", Tag("SkillType", { skillType = 1, neg = true })),
		life("Tree:4", Tag("SkillId", { skillId = "Fireball" })),
		life("Tree:5", Tag("KeywordFlagAnd", { keywordFlags = 0 })),
		life("Tree:6", Tag("ModFlagOr", { modFlags = 0 })),
		tab(nil),
		tab({ flags = 0 }),
		tab({ keywordFlags = 0, skillPart = 1, slotName = "Ring 1" }),
		tab({ skillGrantedEffect = { id = "Fireball" }, skillTypes = { [1] = true } }),
	})
	-- Transfigured names match by game id: the first two vocabulary names share one.
	case("skill", {
		life("Tree:1", Tag("SkillName", { skillName = names[2], includeTransfigured = true })),
		life("Tree:2", Tag("SkillName", { skillNameList = { "Unknown Skill", names[3] }, includeTransfigured = true })),
		life("Tree:3", Tag("SkillName", { skillName = names[1]:upper(), summonSkill = true, includeTransfigured = true })),
		life("Tree:4", Tag("SkillName", { skillName = names[1]:sub(2, 4), partialMatch = true })),
		life("Tree:5", Tag("SkillName", { skillName = "", partialMatch = true })),
		tab(nil),
		tab({ skillName = names[1] }),
		tab({ skillName = names[3]:upper(), summonSkillName = names[2] }),
		tab({ skillName = "Unknown Skill" }),
	})
	-- Gem tags and base flags: the gem's first stat set before the cfg's flags.
	case("skill", {
		life("Tree:1", Tag("GemTag", { gemTag = "FIRE" })),
		life("Tree:2", Tag("BaseFlag", { baseFlag = "spell" })),
		life("Tree:3", Tag("BaseFlag", { baseFlag = "attack", neg = true })),
		tab({ skillGem = { name = "Fireball", tags = { fire = true } }, baseFlags = { spell = true } }),
		tab({ skillGem = { name = "Fireball", tags = {}, grantedEffect = { statSets = { { baseFlags = { attack = true } } } } }, baseFlags = { spell = true } }),
	})
	-- Distance ramps at, between and past their points, and Limit with a global limit.
	case("skill", {
		Mult("player.base", "Rage", 7),
		life("Tree:1", Tag("DistanceRamp", { ramp = { { 10, 1 }, { 30, 0.5 }, { 20, 2 } } })),
		life("Tree:2", Tag("Limit", { limitVar = "Rage", globalLimit = 5, globalLimitKey = "Cap" })),
		New("player.base", M("Life", "BASE", 9, { source = "Tree:3" }, Tag("Limit", { limit = 4, globalLimit = 5, globalLimitKey = "Cap" }))),
		New("player.base", M("Life", "BASE", -9, { source = "Tree:4" }, Tag("Limit", { limit = 4, neg = true }))),
		tab({ skillDist = 10 }),
		tab({ skillDist = 15 }),
		tab({ skillDist = 25 }),
		Sum("player.base", "BASE", { "Life" }, { cfg = { skillDist = 0 } }),
		Sum("player.skill", "BASE", { "Life" }, { cfg = { skillDist = 0 } }),
	})
end

local function gear()
	local function item(name, extra)
		local it = { name = name, type = "Ring" }
		for k, v in pairs(extra or {}) do
			it[k] = v
		end
		return it
	end
	local w = standard()
	w.actors.player.items = {
		["Body Armour"] = item("Doom Song", { type = "Body Armour", rarity = "RARE", search = { "life@body armour" } }),
		["Ring 1"] = item("Kalandra's Touch", { rarity = "UNIQUE" }),
		["Ring 2"] = item("Stone Ring", { rarity = "MAGIC", corrupted = true, search = { "life@ring 2" } }),
		["Jewel 1"] = item("Gloom Bite", { type = "Jewel", search = { "life@jewel 1" } }),
	}
	w.actors.minion1.monsterTags = { "Undead", "beast" }
	local function cond(source, fields)
		return New("player.base", M("Life", "BASE", 1, { source = source }, Tag("ItemCondition", fields)))
	end
	local tab = function(db, cfg)
		return Q(db, "Tabulate", { "Life" }, { cfg = cfg })
	end
	case("gear", {
		cond("Tree:1", { itemSlot = "body armour", searchCond = "LIFE" }),
		cond("Tree:2", { itemSlot = "  BODY ARMOUR ", rarityCond = "RARE" }),
		cond("Tree:3", { itemSlot = "Ring 1", rarityCond = "MAGIC" }),
		cond("Tree:4", { itemSlot = "ring", bothSlots = true, corruptedCond = true }),
		cond("Tree:5", { itemSlot = "Helmet", rarityCond = "RARE" }),
		cond("Tree:6", { itemSlot = "Helmet", rarityCond = "RARE", neg = true }),
		cond("Tree:7", { itemSlot = "Body Armour", allSlots = true, searchCond = "life", excludeSelf = true }),
		cond("Tree:8", { itemSlot = "Ring 2", allSlots = true, searchCond = "life", neg = true }),
		cond("Tree:9", { itemSlot = "Gloves", searchCond = "life" }),
		tab("player.base", nil),
		tab("player.base", { item = item("Spare", { rarity = "RARE", search = { "life@gloves" } }) }),
		Q("enemy.base", "EvalMod", nil, { mod = M("Life", "BASE", 1, {}, Tag("ItemCondition", { itemSlot = "Helmet", neg = true })) }),
		Q("enemy.base", "EvalMod", nil, { mod = M("Life", "BASE", 1, {}, Tag("ItemCondition", { itemSlot = "Helmet" })) }),
	}, w)
	w = standard()
	w.actors.minion1.monsterTags = { "Undead", "beast" }
	local function socketed(source, fields)
		return New("player.base", M("Life", "BASE", 1, { source = source }, Tag("SocketedIn", fields)))
	end
	local gem = { name = "Vaal Fireball", tags = { fire = true, grants_active_skill = true }, corrupted = true }
	case("gear", {
		socketed("Tree:1", { slotName = "Weapon 1" }),
		socketed("Tree:2", { slotType = "Weapon", neg = true }),
		socketed("Tree:3", { keyword = "fireball" }),
		socketed("Tree:4", { keyword = "elemental", socketColor = "R" }),
		socketed("Tree:5", { socketColor = "R", sockets = "all" }),
		socketed("Tree:6", { socketColor = "G", sockets = { 1, 3 } }),
		socketed("Tree:7", { socketColor = "B", sockets = 2 }),
		socketed("Tree:8", { keyword = "active skill", neg = true }),
		socketed("Tree:9", { sockets = 2 }),
		tab("player.base", nil),
		tab("player.base", { slotName = "Weapon 1", socketColor = "R", skillGem = gem, strengthGems = 2 }),
		tab("player.base", { slotName = "Weapon 2", socketColor = "G", socketNum = 3, dexterityGems = 1, intelligenceGems = 1 }),
		New("minion1.base", M("Life", "BASE", 1, { source = "Tree:1" }, Tag("MonsterTag", { monsterTag = "BEAST" }))),
		New("minion1.base", M("Life", "BASE", 2, { source = "Tree:2" }, Tag("MonsterTag", { monsterTagList = { "Demon" }, neg = true }))),
		tab("minion1.base", nil),
		Q("player.base", "EvalMod", nil, { mod = M("Life", "BASE", 1, {}, Tag("MonsterTag", { monsterTag = "Undead", neg = true })) }),
	}, w)
end

-- Flags: every mod flag bit must be in the cfg; keyword flags need one shared bit, or all of the
-- mod's bits with MatchAll ----------------------------------------------------------------------

local function flags()
	local ALL, FIRE, COLD = 0x40000000, 0x20, 0x40
	case("flags", {
		New("player.base", M("Damage", "INC", 1, { source = "Tree:1", kw = ALL + FIRE + COLD })),
		New("player.base", M("Damage", "INC", 2, { source = "Tree:2", kw = FIRE + COLD })),
		New("player.base", M("Damage", "INC", 4, { source = "Tree:3", flags = 0x1 + 0x4 })),
		New("player.base", M("Damage", "INC", 8, { source = "Tree:4", flags = 0x100000000 })),
		New("player.base", M("Damage", "INC", 16, { source = "Tree:5", flags = 0x100000000 + 0x1 })),
		Sum("player.base", "INC", { "Damage" }, { cfg = { keywordFlags = FIRE } }),
		Sum("player.base", "INC", { "Damage" }, { cfg = { keywordFlags = FIRE + COLD } }),
		Sum("player.base", "INC", { "Damage" }, { cfg = { flags = 0x1 } }),
		Sum("player.base", "INC", { "Damage" }, { cfg = { flags = 0x1 + 0x4 } }),
		Sum("player.base", "INC", { "Damage" }, { cfg = { flags = 0x100000000 } }),
		Sum("player.base", "INC", { "Damage" }, { cfg = { flags = 0x100000000 + 0x1 + 0x4, keywordFlags = COLD } }),
		Q("player.base", "Tabulate", { "Damage" }, { cfg = { flags = 0x100000005, keywordFlags = FIRE + COLD } }),
	})
end

-- Floating point: PoB's traversal order is the summation order -------------------------------------

local function fp()
	local values = { 1e16, 1, -1e16 }
	for _, order in ipairs({ { 1, 2, 3 }, { 1, 3, 2 }, { 2, 1, 3 }, { 2, 3, 1 }, { 3, 1, 2 }, { 3, 2, 1 } }) do
		local ops = {}
		for i, k in ipairs(order) do
			ops[#ops + 1] = New("player.base", M("Life", "BASE", values[k], { source = "Tree:" .. i }))
		end
		ops[#ops + 1] = Sum("player.base", "BASE", { "Life" })
		ops[#ops + 1] = Q("player.base", "CalcVal", { "Life" })
		case("fp", ops)
	end
	case("fp", {
		New("player.skill", M("Life", "BASE", 1)),
		New("player.skill", M("Life", "BASE", 1e16)),
		New("player.base", M("Life", "BASE", -1e16)),
		New("player.base", M("Mana", "BASE", 1e16)),
		New("player.skill", M("Mana", "BASE", -1e16)),
		Sum("player.skill", "BASE", { "Life" }),
		Sum("player.skill", "BASE", { "Life", "Mana" }),
		Sum("player.skill", "BASE", { "Mana", "Life" }),
		Sum("player.base", "BASE", { "Life", "Mana" }),
	})
	case("fp", {
		New("player.base", M("Damage", "INC", 0.1)),
		New("player.base", M("Damage", "INC", 0.2)),
		New("player.base", M("Damage", "INC", 0.3)),
		New("player.base", M("Speed", "INC", 0.3)),
		New("player.base", M("Speed", "INC", 0.2)),
		New("player.base", M("Speed", "INC", 0.1)),
		Sum("player.base", "INC", { "Damage" }),
		Sum("player.base", "INC", { "Speed" }),
		Q("player.base", "CalcMod", { "Damage" }),
		Q("player.base", "CalcMod", { "Damage", "Speed" }),
		New("player.base", M("Damage", "MORE", 10)),
		New("player.base", M("Damage", "MORE", 10)),
		New("player.base", M("Damage", "MORE", 10)),
		New("player.base", M("Damage", "BASE", 3)),
		Q("player.base", "More", { "Damage" }),
		Q("player.base", "CalcVal", { "Damage" }),
	})
	case("fp", {
		New("player.base", M("Life", "BASE", -0.0)),
		Sum("player.base", "BASE", { "Life" }),
		New("player.base", M("Life", "OVERRIDE", -0.0)),
		Q("player.base", "Override", { "Life" }),
		Q("player.base", "Tabulate", { "Life" }),
		New("player.base", M("Life", "BASE", 2 ^ 53)),
		New("player.base", M("Life", "BASE", 1)),
		New("player.base", M("Life", "BASE", 1)),
		Sum("player.base", "BASE", { "Life" }),
		New("player.base", M("Mana", "BASE", 4.9e-324, {}, Tag("Multiplier", { var = "Power" }))),
		Mult("player.base", "Power", 3),
		Sum("player.base", "BASE", { "Mana" }),
		Q("player.base", "EvalMod", nil, { mod = M("Mana", "BASE", -1.5, {}, Tag("Multiplier", { var = "Power", base = 0.5 })) }),
	})
	-- ScaleAddMod rounding: two decimals then truncation, roundToNearest, high-precision names,
	-- level keys, nested mods and unscalable tags.
	local scales = {
		{ M("Life", "BASE", 3), 0.5 },
		{ M("Life", "BASE", 3), 0.5, true },
		{ M("Life", "BASE", -3), 0.5, true },
		{ M("Life", "BASE", 1.25), 0.5 },
		{ M("CritChance", "BASE", 1.5), 1 / 3 },
		{ M("LifeRegen", "BASE", 7), 0.15 },
		{ M("Life", "BASE", 7), 1 },
		{ M("Life", "BASE", 10, {}, Tag("Condition", { var = "FullLife", unscalable = true })), 0.5 },
		{ M("Life", "LIST", { key = "level", value = 3, keyOfScaledMod = "value" }), 1.5 },
		{ M("Life", "LIST", { key = "quality", value = 3, keyOfScaledMod = "value" }), 1 / 3 },
		{ M("Life", "LIST", { mod = M("Mana", "BASE", 5) }), 1.5 },
	}
	local ops = {}
	for i, s in ipairs(scales) do
		s[1].source = "Tree:" .. i
		ops[#ops + 1] = { op = "ScaleAddMod", db = "player.base", mod = s[1], scale = s[2], roundToNearest = s[3] }
	end
	ops[#ops + 1] = Q("player.base", "Tabulate", { "Life", "CritChance", "LifeRegen" })
	ops[#ops + 1] = { op = "ScaleAddMod", db = "player.skill", mod = M("Mana", "BASE", 5), scale = 0.3 }
	ops[#ops + 1] = Q("player.skill", "Tabulate", { "Mana" })
	case("fp", ops)
end

function targeted.cases()
	cases, counts = {}, {}
	precedence()
	replace()
	parent()
	limits()
	actors()
	global_limits()
	skills()
	gear()
	flags()
	fp()
	return cases
end

return targeted
