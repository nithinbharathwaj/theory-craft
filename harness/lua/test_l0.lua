-- Self-test for the L0 ModDB runner and generator (lib/l0_moddb.lua, lib/l0_gen.lua; PLAN M1-06,
-- docs/design/crosscheck.md §8.2). Run it with `cargo xtask harness run test_l0`. A failing check
-- prints its name to stderr and the script exits 1. If every check passes, it emits one JSON line
-- as .cache/harness/test_l0/result.json through lib/emit.lua.
--
-- Expected results are written out by hand from the cited PoB functions, not taken from a run.

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local gen = require("lib.l0_gen")
local l0 = require("lib.l0_moddb")

local format = string.format

local run, failed = 0, 0

local function check(name, ok, detail)
	run = run + 1
	if not ok then
		failed = failed + 1
		io.stderr:write(format("FAIL %s%s\n", name, detail and (": " .. detail) or ""))
	end
end

local function f64(x)
	return l0.f64(x)
end
local function bool(v)
	return { t = "bool", v = v }
end
local NIL = { t = "nil" }

local function mod(name, mtype, value, source, fields)
	local m = { name = name, type = mtype, value = value, flags = 0, keywordFlags = 0, source = source }
	for k, v in pairs(fields or {}) do
		m[k] = v
	end
	return m
end

-- One player actor with a root ModDB `db` and a ModList `list` (no parent).
local function world(ops)
	return {
		id = "moddbt#test-001",
		actors = { player = { modDB = "db" } },
		dbs = { db = { actor = "player", class = "ModDB" }, list = { actor = "player", class = "ModList" } },
		ops = ops,
	}
end

local function New(db, m)
	return { op = "NewMod", db = db, mod = m }
end
local function Q(db, fn, names, x)
	local op = { op = "query", db = db, fn = fn, names = names }
	for k, v in pairs(x or {}) do
		op[k] = v
	end
	return op
end

-- Runs `case` and compares the result of each op with `expected[i]` (nil: no result).
local function expect(name, case, expected)
	local record, err = l0.run(case)
	if not record then
		check(name, false, err)
		return
	end
	for i, op in ipairs(record.ops) do
		local want = expected[i] and canon.encode(expected[i]) or "none"
		local got = op.result and canon.encode(op.result) or "none"
		check(format("%s op %d", name, i), got == want, format("got %s, want %s", got, want))
	end
end

-- Hand-written cases ----------------------------------------------------------------------------

-- Behaviour reference: Classes/ModDB.lua OverrideInternal @ 0ed218c5
expect("override: the first match wins", world({
	New("db", mod("Life", "OVERRIDE", 10, "Tree:1")),
	New("db", mod("Life", "OVERRIDE", 30, "Tree:2")),
	New("db", mod("Life", "OVERRIDE", 10, "Tree:3")),
	Q("db", "Override", { "Life" }),
}), { nil, nil, nil, f64(10) })

-- Behaviour reference: Classes/ModStore.lua GetCondition @ 0ed218c5
expect("GetCondition: nil, false, true", world({
	Q("db", "GetCondition", { "Shocked" }),
	Q("db", "GetCondition", { "Shocked" }, { noMod = true }),
	{ op = "SetCondition", db = "db", var = "Shocked", value = true },
	Q("db", "GetCondition", { "Shocked" }),
}), { NIL, bool(false), nil, bool(true) })

-- Behaviour reference: Classes/ModDB.lua SumInternal @ 0ed218c5
-- Behaviour reference: Classes/ModList.lua SumInternal @ 0ed218c5
expect("Sum: a full source matches in a ModDB only", world({
	New("db", mod("Life", "BASE", 5, "Tree:1")),
	New("list", mod("Life", "BASE", 5, "Tree:1")),
	Q("db", "Sum", { "Life" }, { type = "BASE", cfg = { source = "Tree:1" } }),
	Q("list", "Sum", { "Life" }, { type = "BASE", cfg = { source = "Tree:1" } }),
	Q("list", "Sum", { "Life" }, { type = "BASE", cfg = { source = "Tree" } }),
}), { nil, nil, f64(5), f64(0), f64(5) })

-- 1.15 * 1.15 * 1.15 = 1.520875, multiplied in bucket order and rounded to two places.
-- Behaviour reference: Classes/ModDB.lua MoreInternal @ 0ed218c5
expect("More: the product rounded to two places", world({
	New("db", mod("Damage", "MORE", 15, "Tree:1")),
	New("db", mod("Damage", "MORE", 15, "Tree:2")),
	New("db", mod("Damage", "MORE", 15, "Tree:3")),
	Q("db", "More", { "Damage" }),
}), { nil, nil, nil, f64(1.52) })

-- Behaviour reference: Data/Global.lua MatchKeywordFlags @ 0ed218c5
expect("MatchAll: every keyword bit is needed", world({
	New("db", mod("Damage", "INC", 1, "Tree:1", { keywordFlags = 0x40000000 + 0x20 + 0x40 })),
	New("db", mod("Damage", "INC", 2, "Tree:2", { keywordFlags = 0x20 + 0x40 })),
	Q("db", "Sum", { "Damage" }, { type = "INC", cfg = { keywordFlags = 0x20 } }),
	Q("db", "Sum", { "Damage" }, { type = "INC", cfg = { keywordFlags = 0x20 + 0x40 } }),
}), { nil, nil, f64(2), f64(3) })

-- Behaviour reference: Classes/ModDB.lua ConvertModInternal @ 0ed218c5
expect("ConvertMod: a converted mod is not converted again", world({
	New("db", mod("Life", "BASE", 5, "Tree:1")),
	{ op = "ConvertMod", db = "db", old_name = "Life", mod = mod("Mana", "BASE", 5, "Tree:1") },
	{ op = "ConvertMod", db = "db", old_name = "Mana", mod = mod("Speed", "BASE", 5, "Tree:1") },
	Q("db", "Sum", { "Mana" }, { type = "BASE" }),
	Q("db", "Sum", { "Speed" }, { type = "BASE" }),
	Q("db", "Sum", { "Life" }, { type = "BASE" }),
}), { nil, bool(true), bool(false), f64(5), f64(5), f64(0) })

-- Behaviour reference: Classes/ModStore.lua ScaleAddMod @ 0ed218c5
expect("ScaleAddMod: the stored mod is the result", world({
	{ op = "ScaleAddMod", db = "db", mod = mod("Life", "BASE", 7, "Tree:1"), scale = 3 },
}), { { t = "mod", v = mod("Life", "BASE", 21, "Tree:1") } })

-- Generator ---------------------------------------------------------------------------------------

for _, seed in ipairs({ 1, 2, 77, 4096 }) do
	for _, untagged in ipairs({ false, true }) do
		local a, b = canon.encode(gen.case(seed, untagged)), canon.encode(gen.case(seed, untagged))
		check(format("gen.case(%d, %s) is reproducible", seed, tostring(untagged)), a == b)
	end
end
check("adjacent seeds differ", canon.encode(gen.case(1)) ~= canon.encode(gen.case(2)))

-- Subsets -----------------------------------------------------------------------------------------

local function subset(m)
	return l0.subset({ ops = { New("db", m) } })
end
local M1_TAG = { type = "Multiplier", var = "Rage" }
check("subset: an M1 tag", subset(mod("Life", "BASE", 1, "Tree:1", { M1_TAG })) == "M1")
check("subset: an M2 tag", subset(mod("Life", "BASE", 1, "Tree:1", { { type = "SkillName", skillName = "X" } })) == "M2")
check("subset: a nested M2 mod", subset(mod("Life", "LIST", { mod = mod("Life", "BASE", 1, "Tree:1", {
	{ type = "SkillType", skillType = 1 } }) }, "Tree:1")) == "M2")
check("subset: globalLimit", subset(mod("Life", "BASE", 1, "Tree:1", {
	{ type = "Multiplier", var = "Rage", globalLimit = 10, globalLimitKey = "k" } })) == "M2")

-- Errors ------------------------------------------------------------------------------------------

-- The known crash: a source-less mod under a cfg.source filter outside ModDB Sum.
local crash = world({
	New("db", mod("Damage", "MORE", 10, nil)),
	Q("db", "More", { "Damage" }, { cfg = { source = "Tree" } }),
})
local record, err = l0.run(crash)
check("source crash fails", record == nil)
check("source crash is redrawable", l0.redrawable(err, crash), err)

-- Tabulate reports the same crash through modLib.getSourceType, with its own message.
local tabulate_crash = world({
	New("db", mod("Damage", "MORE", 10, nil)),
	Q("db", "Tabulate", { "Damage" }, { type = "MORE", cfg = { source = "Tree" } }),
})
record, err = l0.run(tabulate_crash)
check("tabulate source crash fails", record == nil)
check("tabulate source crash is redrawable", l0.redrawable(err, tabulate_crash), err)

-- An empty source is a source: getSourceType filters it out without an error.
record, err = l0.run(world({
	New("db", mod("Damage", "MORE", 10, "")),
	Q("db", "Tabulate", { "Damage" }, { type = "MORE", cfg = { source = "Tree" } }),
}))
check("tabulate with an empty source runs", record ~= nil, err)

-- Any other error must fail the run, even with the same message, when the case cannot crash so.
local planted = world({ Q("nowhere", "Sum", { "Life" }, { type = "BASE" }) })
record, err = l0.run(planted)
check("planted error fails", record == nil)
check("planted error is not redrawable", not l0.redrawable(err, planted), err)
check("a source message without a source-less mod is not redrawable",
	not l0.redrawable("x: attempt to index field 'source' (a nil value)", planted))
check("a getSourceType message without a source-less mod is not redrawable",
	not l0.redrawable("x: Modifier is missing its source.", planted))

-- Summary ---------------------------------------------------------------------------------------

io.stderr:write(format("test_l0: %d checks, %d failed\n", run, failed))
if failed > 0 then
	os.exit(1)
end
emit.file(".cache/harness/test_l0/result.json", format('{"script":"test_l0","ok":true,"checks":%d}\n', run))
emit.finish()
