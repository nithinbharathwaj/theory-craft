-- Self-test for lib/l1_parse.lua, lib/l1_record.lua and lib/l1_synth.lua (PLAN M2-03, M2-04,
-- docs/design/crosscheck.md §8.3, §8.4). Run it with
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
local l1_synth = require("lib.l1_synth")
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
local value, rest, caps, pattern, found = best("abc", { c = 1, b = 2 }, false, never)
check("earliest start wins", value == 2 and rest == "ac" and pattern == "b")
value = best("abc", { a = 1, ab = 2 }, false, never)
check("then the latest end", value == 2)
value = best("abc", { ["a."] = 1, ["a%l"] = 2 }, false, never)
check("then the longest pattern", value == 2)
value, rest, caps = best("Deal 10% More Damage", { ["(%d+)%% more"] = 1 }, false, never)
check("captures come from the lowered line, the rest from the original",
	value == 1 and caps[1] == "10" and caps[2] == nil and rest == "Deal  Damage", rest)
value, rest, caps, pattern, found = best("abc", { x = 1 }, false, never)
check("no match gives nil, the line and no candidates", value == nil and rest == "abc" and caps == nil
	and pattern == nil and #found == 0)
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
found = select(5, best("Abcd", { ["a%l"] = 1, ["%ab"] = 2, d = 3, ab = 4, ["abc"] = 5 }, false, pick(1)))
local order = {}
for i, c in ipairs(found) do
	order[i] = format("%s@%d-%d", c.pattern, c.start, c["end"])
end
check("the candidates come in PoB's order of preference",
	table.concat(order, " ") == "abc@1-3 %ab@1-2 a%l@1-2 ab@1-2 d@4-4", table.concat(order, " "))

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

-- lib/l1_synth.lua ------------------------------------------------------------------------------

local instance = l1_synth.instance
check("an instance fills each required item with the first byte it matches",
	instance("^(%d+)%% increased (%a+) damage$", "x2 ") == "2% increased x damage",
	instance("^(%d+)%% increased (%a+) damage$", "x2 "))
check("optional items are left out and `first` is preferred",
	instance("^gains? ([%d%.]+) [^,]-rage", "e7 ") == "gain 7 rage", instance("^gains? ([%d%.]+) [^,]-rage", "e7 "))
check("a balance, frontier or back reference has no instance", instance("%b()", "x") == nil
	and instance("%f[%a]x", "x") == nil and instance("(a)%1", "x") == nil)

local overlaps, unsupported = l1_synth.overlaps({
	["^(%d+) x"] = 1, ["^(%w+) x"] = 2, ["^a%d+ b"] = 3, ["^a(%d+)"] = 4, ["^ab"] = 5, ["^abc"] = 6, ["%b()"] = 7,
})
local kinds = {}
for i, o in ipairs(overlaps) do
	kinds[i] = format("%s %q %s|%s", o.kind, o.text, o.patterns[1], o.patterns[2])
end
check("equal-length patterns that end together are a full overlap, others a patlen one",
	table.concat(kinds, "; ") == 'patlen "a2 b" ^a%d+ b|^a(%d+); full "2 x" ^(%d+) x|^(%w+) x',
	table.concat(kinds, "; "))
check("a pattern the search cannot read is counted", unsupported == 1)
kinds = {}
for i, o in ipairs(l1_synth.overlaps({ ["x.-x"] = 1, ["x%ax"] = 2 })) do
	kinds[i] = format("%s %q", o.kind, o.text)
end
check("a string both match wholly is a full overlap even where find ends them apart",
	kinds[1] == 'full "xxx"' and ("xxx"):find("x.-x") == 1 and select(2, ("xxx"):find("x.-x")) == 2,
	table.concat(kinds, "; "))
check("a table without overlaps has none", #l1_synth.overlaps({ ["^ab"] = 1, ["^cd"] = 2 }) == 0)

-- A trace of one order, its scans given by candidate lists, answering `list` and `extra`.
local function c(pattern, start, stop)
	return { pattern = pattern, start = start, ["end"] = stop }
end
local function scans(...)
	local out = {}
	for i, candidates in ipairs({ ... }) do
		out[i] = { list = "modTagList", candidates = candidates }
	end
	return out
end
local LIST = { { name = "Life" } }
local function cases_of(one, two, retried)
	local trace = { retried = retried or false, orders = { one, two or { scans = {}, list = one.list, extra = one.extra } } }
	local names = {}
	for case in next, l1_synth.cases(trace, function(list, extra)
		return tostring(list and list[1] and list[1].name) .. "|" .. tostring(extra)
	end) do
		names[#names + 1] = case
	end
	table.sort(names)
	return table.concat(names, " ")
end
check("a unique earliest start is ambiguous", cases_of({ list = LIST,
	scans = scans({ c("a", 1, 2), c("b", 3, 9) }) }) == "ambiguous")
check("a shared start with one latest end is tie_index", cases_of({ list = LIST,
	scans = scans({ c("abc", 1, 9), c("a", 1, 2) }) }) == "tie_index")
check("an equal-length candidate ending earlier is tie_patlen", cases_of({ list = LIST,
	scans = scans({ c("abc", 1, 9), c("xyz", 1, 2) }) }) == "tie_index tie_patlen")
check("a shared start and end with one longest pattern is tie_end", cases_of({ list = LIST,
	scans = scans({ c("abcd", 1, 9), c("abc", 1, 9) }) }) == "tie_end")
check("a shared start, end and pattern length is tie_full", cases_of({ list = LIST,
	scans = scans({ c("abc", 1, 9), c("xyz", 1, 9) }) }) == "tie_full")
local cut = { list = LIST, extra = "rest ", scans = scans({ c("a", 2, 4) }) }
check("an answer with mods and extra is unmatched_suffix and retries",
	cases_of(cut, { list = LIST, extra = "r ", scans = {} }, true) == "retry_order2 unmatched_suffix",
	cases_of(cut, { list = LIST, extra = "r ", scans = {} }, true))
check("order 1 answering otherwise than order 2 is retry_order1",
	cases_of({ list = LIST, scans = {} }, { list = { { name = "Mana" } }, scans = {} }) == "retry_order1")
check("no mod list is no_match", cases_of({ scans = scans({}) }) == "no_match")
check("an order PoB does not run shows no case", cases_of({ list = LIST, scans = {} },
	{ list = LIST, scans = scans({ c("a", 1, 2), c("b", 3, 9) }) }) == "")

-- Traces and synthetic records ------------------------------------------------------------------

local trace = assert(p.trace("10% increased Fire Damage"))
local lists = {}
for i, scan in ipairs(trace.orders[1].scans) do
	lists[i] = scan.list
end
check("a trace records every outermost scan by table", lists[1] == "specialModList" and lists[3] == "preSkillNameList"
	and lists[4] == "formList", table.concat(lists, " "))
check("a line without extra is not retried, and order 2 is probed",
	trace.retried == false and #trace.orders == 2 and names(trace.orders[1]) == "FireDamage:INC"
	and names(trace.orders[2]) == "FireDamage:INC", names(trace.orders[1]))
local before = encode(p.parse_line(rounded))
check("a trace sets the cache entry aside and restores it",
	p.trace(rounded) ~= nil and encode(p.parse_line(rounded)) == before)
local tied_trace = assert(tied.trace(tie_line))
local tie_cases = l1_synth.cases(tied_trace, encode)
check("a full tie in a scan is tie_full with its candidates", tie_cases.tie_full ~= nil
	and tie_cases.tie_full[1].pattern == TIE_D and tie_cases.tie_full[2].pattern == TIE_W)
local boom = l1_parse.new(function(tables)
	tables.specialModList["^zzq boom$"] = function()
		error("boom")
	end
end)
check("a line PoB raises on has no trace, and the next line is traced",
	boom.trace("Zzq Boom") == nil and boom.trace("10% increased Fire Damage").orders[1].list ~= nil)
r = assert(l1_record.build(tied, tie_line, { "synthetic" }, { { "case", '"tie_full"' }, { "candidates", "[]" } }))
check("further fields are placed in key order",
	r.text:find('^{"candidates":%[%],"case":"tie_full","extra":null,"form":') ~= nil, r.text)

-- Summary ---------------------------------------------------------------------------------------

io.stderr:write(format("test_l1_parse: %d checks, %d failed\n", run, failed))
if failed > 0 then
	os.exit(1)
end
emit.file(".cache/harness/test_l1_parse/result.json",
	format('{"script":"test_l1_parse","ok":true,"checks":%d}\n', run))
emit.finish()
