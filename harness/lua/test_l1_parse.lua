-- Self-test for lib/l1_parse.lua (PLAN M2-03, docs/design/crosscheck.md §8.3, §8.4). Run it with
-- `cargo xtask harness run test_l1_parse`. A failing check prints its name to stderr and the
-- script exits 1. If every check passes, it emits one JSON line as
-- .cache/harness/test_l1_parse/result.json through lib/emit.lua.
--
-- Expected results are written out by hand from the cited PoB functions, not taken from a run.

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local l1_parse = require("lib.l1_parse")
local l1_record = require("lib.l1_record")
local pob_value = require("lib.pob_value")

local format = string.format

local run, failed = 0, 0

local function check(name, ok, detail)
	run = run + 1
	if not ok then
		failed = failed + 1
		io.stderr:write(format("FAIL %s%s\n", name, detail and (": " .. detail) or ""))
	end
end

local function never()
	error("no tie expected")
end

-- best: PoB's scan order -----------------------------------------------------------------------
-- Behaviour reference: Modules/ModParser.lua scan @ 868135ae

local best = l1_parse.best
local value, rest, caps, pattern = best("abc", { c = 1, b = 2 }, false, never)
check("earliest start wins", value == 2 and rest == "ac" and pattern == "b")
value = best("abc", { a = 1, ab = 2 }, false, never)
check("then the latest end", value == 2)
value = best("abc", { ["a."] = 1, ["a%l"] = 2 }, false, never)
check("then the longest pattern", value == 2)
value, rest, caps = best("Deal 10% More Damage", { ["(%d+)%% more"] = 1 }, false, never)
check("captures come from the lowered line, the rest from the original",
	value == 1 and caps[1] == "10" and caps[2] == nil and rest == "Deal  Damage", rest)
check("no match gives nil and the line", select("#", best("abc", { x = 1 }, false, never)) == 2
	and best("abc", { x = 1 }, false, never) == nil
	and select(2, best("abc", { x = 1 }, false, never)) == "abc")
check("a plain scan matches bytes", best("abc", { ["a.c"] = 1 }, true, never) == nil
	and best("xa.c", { ["a.c"] = 1 }, true, never) == 1)

-- A full tie: same start, end and pattern length. Candidates are offered in byte order.
local tie = { ["a%l"] = "lower", ["%ab"] = "alpha" }
local offered
local function pick(i)
	return function(n)
		offered = n
		return i
	end
end
value, rest, _, pattern = best("Abc", tie, false, pick(1))
check("a full tie offers every candidate", offered == 2)
check("choice 1 is the lowest pattern bytes", value == "alpha" and pattern == "%ab" and rest == "c")
value, _, _, pattern = best("Abc", tie, false, pick(2))
check("choice 2 is the next", value == "lower" and pattern == "a%l")

-- each_combination ------------------------------------------------------------------------------

-- The second tie happens only when the first takes its second candidate.
local seen = {}
local function dependent(choose)
	local a = choose(2)
	seen[#seen + 1] = a == 2 and format("2,%d", choose(3)) or tostring(a)
end
local runs = l1_parse.each_combination(dependent, 64)
check("every combination runs once", runs == 4 and table.concat(seen, " ") == "1 2,1 2,2 2,3",
	table.concat(seen, " "))
seen = {}
check("more combinations than the limit give nil", l1_parse.each_combination(dependent, 3) == nil)
check("the limit itself is allowed", l1_parse.each_combination(dependent, 4) == 4)
check("no tie is one run", l1_parse.each_combination(function() end, 64) == 1)

-- The parser at the pin ------------------------------------------------------------------------

local p = l1_parse.new()
local function names(answer)
	local list = {}
	for i, mod in ipairs(answer.list or {}) do
		list[i] = mod.name .. ":" .. mod.type
	end
	return table.concat(list, " ")
end
local function encode(list, extra)
	return canon.encode(pob_value.plain({ list = list, extra = extra }, "test"))
end
local function only(line)
	local probe = assert(p.uncached(line, encode))
	return probe, probe.answers[1]
end

-- Behaviour reference: Modules/ModParser.lua parseMod (DOUBLED) @ 868135ae
-- DOUBLED writes a second name into the `modNameList` entry { "DeflectionRating" } it matched.
local doubled = "Deflection Rating is doubled"
local probe, answer = only(doubled)
check("a DOUBLED line parses", names(answer) == "DeflectionRating:MORE Multiplier:DeflectionRatingDoubled:OVERRIDE"
	and probe.form == "DOUBLED" and not probe.tied, names(answer))
check("a line that changes a table is listed", p.mutated[doubled] == true)
probe, answer = only("10% increased Deflection Rating")
check("later lines see the tables unchanged", names(answer) == "DeflectionRating:INC", names(answer))
check("only the changing line is listed", next(p.mutated, doubled) == nil and next(p.mutated) == doubled)

probe = only("Gain 2 Rage on Melee Axe Hit")
check("a whole-line special match names its pattern",
	probe.special == "^gain %d+ rage on ([%D]+)$" and probe.form == nil, tostring(probe.special))

local rounded = "5% of Physical Damage from Hits taken as Damage of a Random Element"
check("ModCache keys are loaded", p.modcache[rounded] == true)
local cached = encode(p.parse_line(rounded))
probe, answer = only(rounded)
check("the cached answer is ModCache's, the uncached one the parser's",
	#probe.answers == 1 and answer.key ~= cached, cached)
check("setting the cache entry aside restores it", encode(p.parse_line(rounded)) == cached)

-- A full tie end to end: two whole-line specials of the same length, added before the snapshot.
local TIE_D, TIE_W = "^zzq tie (%d)$", "^zzq tie (%w)$"
local tied = l1_parse.new(function(tables)
	tables.specialModList[TIE_D] = { modLib.createMod("Life", "BASE", 1) }
	tables.specialModList[TIE_W] = { modLib.createMod("Mana", "BASE", 1) }
end)
local tie_line = "Zzq Tie 7"
probe = assert(tied.uncached(tie_line, encode))
check("a tied line is tied", probe.tied == true)
check("a tied line has both answers in key order", #probe.answers == 2
	and probe.answers[1].key < probe.answers[2].key
	and probe.answers[1].list[1].name ~= probe.answers[2].list[1].name)
check("the first combination names the lowest pattern", probe.special == TIE_D, tostring(probe.special))
check("a tied line changes no table", next(tied.mutated) == nil)
check("the parser answers choice 1", tied.parse_line(tie_line)[1].name == "Life")
local r = assert(l1_record.build(tied, tie_line, { "fixture" }))
local life, mana = r.answer({ modLib.createMod("Life", "BASE", 1) }), r.answer({ modLib.createMod("Mana", "BASE", 1) })
check("a tied record is order dependent with both tie results",
	r.text:find('"order_dependent":true,', 1, true) ~= nil
	and r.text:find('"tie_results":[' .. life .. "," .. mana .. "]", 1, true) ~= nil
	and r.text:find('"uncached"', 1, true) == nil, r.text)
check("a tied record's answer is choice 1", r.own == life)
r = assert(l1_record.build(tied, rounded, { "modcache" }))
check("an untied record carries no tie results and its uncached answer",
	r.text:find('"order_dependent"', 1, true) == nil and r.text:find('"tie_results"', 1, true) == nil
	and r.text:find('"uncached":' .. r.results[1] .. "}", 1, true) ~= nil, r.text)

-- Summary ---------------------------------------------------------------------------------------

io.stderr:write(format("test_l1_parse: %d checks, %d failed\n", run, failed))
if failed > 0 then
	os.exit(1)
end
emit.file(".cache/harness/test_l1_parse/result.json",
	format('{"script":"test_l1_parse","ok":true,"checks":%d}\n', run))
emit.finish()
