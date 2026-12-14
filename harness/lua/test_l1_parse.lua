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

-- Summary ---------------------------------------------------------------------------------------

io.stderr:write(format("test_l1_parse: %d checks, %d failed\n", run, failed))
if failed > 0 then
	os.exit(1)
end
emit.file(".cache/harness/test_l1_parse/result.json",
	format('{"script":"test_l1_parse","ok":true,"checks":%d}\n', run))
emit.finish()
