-- L1 synthetic corpus (PLAN M2-04; docs/design/crosscheck.md §8.3, §8.4).
-- `gen_l1_synth.lua` emits through lib/emit.lua under .cache/harness/gen_l1_synth/:
--   synthetic.jsonl  one record per line, sorted by id
--   summary.json     the lines per case; the pool lines traced and those PoB's parser raised on;
--                    per pattern-scanned table, the equal-length overlaps found (lib/l1_synth.lua)
--                    and the patterns too complex to search; the lines left out for too many tie
--                    combinations; and the ids of `order_dependent` lines and of lines that
--                    changed a parser table
--
-- The pool comes from PoB's own tables: each pattern of a pattern-scanned table made into a string
-- it matches, twice, and each equal-length overlap with every digit 1 to 9, placed where that
-- table's scan sees it; each plain key of the name and flag tables in a few line shapes; and the
-- ModCache keys whose sha1 starts with 0, with a noise word after and before. ModCache keys are
-- left out of the pool, and the corpus is asserted disjoint from them. Every pool line is traced
-- once (lib/l1_parse.lua) and given its cases (lib/l1_synth.lua); lines go to the rarest case
-- first, at most CAP per case, in byte order. A record is lib/l1_record.lua's with origin
-- "synthetic", its `case` and the `candidates` of its case scan. The run fails unless every
-- `tie_full` line is `order_dependent` and an unpatched ModParser gives every untied record the
-- same answer.

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")
local l1_parse = require("lib.l1_parse")
local l1_record = require("lib.l1_record")
local l1_synth = require("lib.l1_synth")
local pob_value = require("lib.pob_value")
local sha2 = require("sha2")

local format = string.format
local leaf = doc.leaf
local sorted_keys = pob_value.sorted_keys

local OUT = ".cache/harness/gen_l1_synth/"
local CAP = 80
-- Spec: crosscheck.md §8.3. Rarest first.
local CASES = {
	"tie_full", "tie_patlen", "tie_end", "retry_order1", "tie_index", "retry_order2",
	"unmatched_suffix", "no_match", "ambiguous",
}

local parser = l1_parse.new()
local tables = parser.tables

local pool = {}
local function add(line)
	if not parser.modcache[line] then
		pool[line] = true
	end
end

-- Pattern-scanned tables, each with the shapes that put a string where its scan sees it.
-- Behaviour reference: Modules/ModParser.lua parseMod (scan order) @ 868135ae
local SHAPES = {
	specialModList = { "%s" },
	preFlagList = { "%s10%% increased damage" },
	preSkillNameList = { "%s10%% increased damage" },
	formList = { "%s damage", "%s maximum life" },
	modTagList = { "10%% increased damage %s", "10%% increased %s damage" },
	skillNameList = { "10%% increased %s damage", "+1 to %s duration", "%s has 10%% increased area of effect" },
	flagTypes = { "you have %s" },
}
local overlaps = {}
for _, name in ipairs(sorted_keys(SHAPES)) do
	local function place(text)
		for _, shape in ipairs(SHAPES[name]) do
			add(format(shape, text))
		end
	end
	for _, pattern in ipairs(sorted_keys(tables[name])) do
		for _, first in ipairs({ "x2 ", "e7 " }) do
			local text = l1_synth.instance(pattern, first)
			if text then
				place(text)
			end
		end
	end
	local found, unsupported = l1_synth.overlaps(tables[name])
	local tally = { full = 0, patlen = 0, unsupported = unsupported }
	for _, overlap in ipairs(found) do
		tally[overlap.kind] = tally[overlap.kind] + 1
		for digit = 1, 9 do
			place((overlap.text:gsub("%d", digit)))
		end
	end
	overlaps[name] = tally
end
-- Plain tables, by key.
for _, key in ipairs(sorted_keys(tables.modNameList)) do
	for _, shape in ipairs({ "10%% increased %s", "10%% reduced %s", "10%% more %s", "10%% less %s", "+10 to %s",
		"+10%% to %s", "+10 to %s with axes", "+10%% to %s with axes", "10%% increased %s with axes" }) do
		add(format(shape, key))
	end
end
for _, key in ipairs(sorted_keys(tables.modFlagList)) do
	add("10% increased damage " .. key)
end
for _, key in ipairs(sorted_keys(parser.modcache)) do
	if sha2.sha1(key):sub(1, 1) == "0" then
		add(key .. " qzx")
		add("Qzx " .. key)
	end
end

local summary = {
	cases = {}, traced = 0, raised = 0, overlaps = overlaps, tie_excluded = 0, order_dependent = {},
	mutates_tables = {},
}
local chosen = {}
for _, case in ipairs(CASES) do
	chosen[case] = {}
end
for _, line in ipairs(sorted_keys(pool)) do
	summary.traced = summary.traced + 1
	local trace = parser.trace(line)
	if not trace then
		summary.raised = summary.raised + 1
	else
		local cases = l1_synth.cases(trace, l1_record.encoder(sha2.sha1(line)))
		for _, case in ipairs(CASES) do
			if cases[case] and #chosen[case] < CAP then
				table.insert(chosen[case], { line = line, candidates = cases[case] })
				break
			end
		end
	end
end

local function candidate(c)
	return doc.object({ { "end", leaf(c["end"]) }, { "pattern", leaf(c.pattern) }, { "start", leaf(c.start) } })
end

-- Unpatched PoB: a second ModParser with an empty cache, so PoB's own scan parses every line.
-- Behaviour reference: Modules/ModTools.lua (modLib.parseMod) @ 868135ae
local unpatched = LoadModule("Modules/ModParser")
local mismatches = {}
local records, in_corpus = {}, {}
for _, case in ipairs(CASES) do
	summary.cases[case] = 0
	for _, pick in ipairs(chosen[case]) do
		local line = pick.line
		assert(not parser.modcache[line], "gen_l1_synth: a ModCache key in the corpus")
		local r = l1_record.build(parser, line, { "synthetic" }, {
			{ "candidates", doc.array(pick.candidates, candidate) }, { "case", leaf(case) },
		})
		if not r then
			summary.tie_excluded = summary.tie_excluded + 1
		else
			assert(case ~= "tie_full" or r.probe.tied, "gen_l1_synth: a tie_full line is not order dependent")
			if r.probe.tied then
				table.insert(summary.order_dependent, r.id)
			elseif r.answer(unpatched(line)) ~= r.own then
				mismatches[#mismatches + 1] = line
			end
			summary.cases[case] = summary.cases[case] + 1
			records[#records + 1] = { id = r.id, text = r.text }
			in_corpus[line] = true
		end
	end
end
for _, line in ipairs(mismatches) do
	io.stderr:write(format("gen_l1_synth: unpatched PoB answers differently on %q\n", line))
end
assert(#mismatches == 0, format("gen_l1_synth: unpatched PoB differs on %d lines", #mismatches))
table.sort(records, function(a, b)
	return a.id < b.id
end)
local lines = {}
for i, r in ipairs(records) do
	assert(i == 1 or r.id ~= records[i - 1].id, "gen_l1_synth: sha1 collision")
	lines[i] = r.text
end
for line in next, parser.mutated do
	if in_corpus[line] then
		table.insert(summary.mutates_tables, sha2.sha1(line))
	end
end
table.sort(summary.order_dependent)
table.sort(summary.mutates_tables)
summary.records = #records
emit.file(OUT .. "synthetic.jsonl", table.concat(lines))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_l1_synth: %d lines from a pool of %d (%d raised); %s\n", #records, summary.traced,
	summary.raised, canon.encode(summary.cases)))
