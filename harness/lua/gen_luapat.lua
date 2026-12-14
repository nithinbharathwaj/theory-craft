-- L0 luapat corpus (PLAN M2-02; docs/design/crosscheck.md §8.3). Records PoB's own
-- string.find on three kinds of cases and emits through lib/emit.lua under
-- .cache/harness/gen_luapat/:
--   luapat.jsonl   one record per case, sorted by id
--   summary.json   counts of records, matches, misses and errors by source and error
--
-- Sources:
--   - <list>#NNNNNN: every key of each pattern list parseMod searches, read from its upvalues,
--     with the `plain` argument parseMod passes for that list, against lowercased ModCache lines
--     (scan lowercases the line). Walking the sorted lines from an offset hashed from the
--     pattern, it records the first MATCHES lines it finds or errors on and the first line it
--     misses.
--   - targeted#NNNNNN: hand-picked cases for every pattern item, the init rules and each error,
--     including the depth limit and errors the matcher never reaches.
--   - random#NNNNNN: seeded random patterns and subjects over a small alphabet of pattern items.
--
-- A record is {"id","init","pattern","plain","result","subject"}. `result` is null when nothing
-- matches, {"caps":[…],"end":e,"start":s} on a match (a position capture is a number) or
-- {"error":"<message>"} with LuaJIT's message, its location prefix removed.

require("boot")
local bit = require("bit")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")
local pob_value = require("lib.pob_value")

local bxor, lshift, rshift, tobit = bit.bxor, bit.lshift, bit.rshift, bit.tobit
local byte, find, format, rep = string.byte, string.find, string.format, string.rep
local leaf, object = doc.leaf, doc.object
local sorted_keys = pob_value.sorted_keys

local OUT = ".cache/harness/gen_luapat/"
local MATCHES = 3
local RANDOM = 4000

-- The upvalue `name` of `f`.
local function upvalue(f, name)
	for i = 1, math.huge do
		local n, v = debug.getupvalue(f, i)
		if n == nil then
			error("gen_luapat: no upvalue " .. name)
		elseif n == name then
			return v
		end
	end
end

-- Behaviour reference: Modules/ModParser.lua parseMod, scan @ 868135ae
-- The pattern lists parseMod searches, with the `plain` argument of its scan or find calls.
local LISTS = {
	{ "jewelFuncList", false }, { "specialModList", false }, { "preFlagList", false },
	{ "preSkillNameList", false }, { "formList", false }, { "modTagList", false },
	{ "skillNameList", false }, { "flagTypes", false }, { "penTypes", true }, { "modNameList", true },
	{ "baseCostTypes", true }, { "costTypes", true }, { "modFlagList", true }, { "suffixTypes", true },
}
local parse_mod = upvalue(modLib.parseMod, "parseMod")

local summary = { sources = {}, errors = {} }
local records = {}

local function count(t, key)
	t[key] = (t[key] or 0) + 1
end

local function pack(...)
	return { n = select("#", ...), ... }
end

-- PoB's string.find on the case, as a record `result`, and its outcome.
local function result(subject, pattern, init, plain)
	local ok, out = pcall(function()
		return pack(find(subject, pattern, init, plain))
	end)
	if not ok then
		local message = tostring(out):gsub("^[^:]*:%d+: ", "")
		count(summary.errors, message)
		return object({ { "error", leaf(message) } }), "error"
	elseif out[1] == nil then
		return "null", "miss"
	end
	local caps = {}
	for i = 3, out.n do
		caps[#caps + 1] = out[i]
	end
	local fields = { { "caps", doc.array(caps, canon.encode) }, { "end", leaf(out[2]) }, { "start", leaf(out[1]) } }
	return object(fields), "match"
end

local function add(source, subject, pattern, init, plain)
	local tally = summary.sources[source] or { records = 0 }
	summary.sources[source] = tally
	tally.records = tally.records + 1
	local id = format("%s#%06d", source, tally.records)
	local text, outcome = result(subject, pattern, init, plain)
	count(tally, outcome)
	records[#records + 1] = {
		id = id,
		text = object({
			{ "id", leaf(id) }, { "init", leaf(init) }, { "pattern", leaf(pattern) },
			{ "plain", leaf(plain) }, { "result", text }, { "subject", leaf(subject) },
		}) .. "\n",
	}
end

-- 32-bit FNV-1a; h * 16777619 is split as h * 2^24 + h * 403 so every product stays exact.
local function fnv1a(s)
	local h = tobit(0x811c9dc5)
	for i = 1, #s do
		h = bxor(h, byte(s, i))
		h = tobit(lshift(h, 24) + h * 403)
	end
	return h
end

-- Pattern lists × ModCache lines --------------------------------------------------------------

local lines, seen = {}, {}
for line in pairs(modLib.parseModCache) do
	local lower = line:lower()
	if not seen[lower] then
		seen[lower] = true
		lines[#lines + 1] = lower
	end
end
table.sort(lines)

local function sample(source, pattern, plain)
	local n, start = #lines, fnv1a(pattern) % #lines
	local picked, missed = 0, nil
	for step = 0, n - 1 do
		local line = lines[(start + step) % n + 1]
		local ok, first = pcall(find, line, pattern, 1, plain)
		if not ok or first then
			picked = picked + 1
			add(source, line, pattern, 1, plain)
		elseif not missed then
			missed = line
		end
		if picked == MATCHES and missed then
			break
		end
	end
	if missed then
		add(source, missed, pattern, 1, plain)
	end
end

for _, list in ipairs(LISTS) do
	local name, plain = list[1], list[2]
	local patterns = upvalue(parse_mod, name)
	for _, pattern in ipairs(sorted_keys(patterns)) do
		sample(name, pattern, plain)
	end
end

-- Targeted cases -------------------------------------------------------------------------------

local A200 = rep("a", 200)
local TARGETED = {
	-- items and classes
	{ "a.c", "xabcx" }, { "%a+", "12ab3" }, { "%A+", "ab12c" }, { "%d+", "x123y" }, { "%D+", "12ab3" },
	{ "%l+", "ABcdE" }, { "%L+", "abCDe" }, { "%u+", "abCDe" }, { "%U+", "ABcdE" }, { "%s+", "a \t\v\f\r\nb" },
	{ "%S+", " ab " }, { "%w+", "!a1_" }, { "%W+", "a!?b" }, { "%x+", "zz0aFgz" }, { "%X+", "0afgz" },
	{ "%p+", "ab!-/:@[`{~c" }, { "%P+", "!!ab!" }, { "%c+", "a\1\31\127b" }, { "%C+", "\1ab\2" },
	{ "%z", "a\0b" }, { "%Z+", "\0ab\0" }, { "[%z]", "a\0" }, { "%g", "xgy" }, { "%G", "xGy" }, { "%.", "a.b" },
	{ "%%", "a%b" }, { "\195\169+", "x\195\169\195\169" }, { "[^%a]+", "ab\195\169c" }, { ".+", "\195\169" },
	-- sets
	{ "[abc]+", "xxbcay" }, { "[^abc]+", "abxyc" }, { "[a-c]+", "dabce" }, { "[%a-]+", "1a-b2" },
	{ "[a-]+", "x-a-" }, { "[-a]+", "x-a-" }, { "[]]", "a]b" }, { "[^]]+", "]ab]" }, { "[a%-z]+", "b-az" },
	{ "[%]]", "a]" }, { "[z-a]", "m" }, { "[%d%s]+", "a1 2b" }, { "[a-%%]", "%" },
	-- repetition
	{ "a*", "baaa" }, { "a*", "aaab" }, { "a+", "baaa" }, { "a-b", "aaab" }, { "a?b", "xab" }, { "a?ab", "ab" },
	{ "(.-)b", "aaabab" }, { "(.*)b", "aaabab" }, { "^(%d+)%%", "15% more" }, { "x*$", "abxx" },
	-- anchors
	{ "^a", "xa" }, { "^x", "xa" }, { "a$", "ab" }, { "b$", "ab" }, { "a$b", "a$b" }, { "a^", "a^" },
	{ "^", "abc" }, { "$", "abc" }, { "^$", "" }, { "^$", "a" }, { "", "" }, { "", "abc" },
	-- captures
	{ "(a)(b)", "xaby" }, { "((a)b)", "ab" }, { "()a()", "xa" }, { "(a*(.)%w(%s*))", "aaab c" },
	{ "(a)%1", "xaa" }, { "(a*)%1", "aaaa" }, { "()a%1", "aa" }, { "(%w+) %1", "go go" },
	{ rep("()", 32), "x" }, { rep("(a)", 32), rep("a", 32) },
	-- %b and %f
	{ "%b()", "x(a(b)c)y" }, { "%b()", "x(a(b c" }, { "%b''", "'a'b'" }, { "%bab", "aabb" },
	{ "%f[%a]%a+", "THE (quick) fox" }, { "%f[%A]", "abc" }, { "%f[%z]", "ab" }, { "%f[a]", "xa" },
	{ "%f[^a]", "aab" },
	-- no special characters: a plain search, whatever the pattern would mean
	{ ")", "a)b" }, { "a)", "a)b" }, { "]", "a]" }, { "a\0b", "xa\0b" }, { "a.\0b", "xa\0b" },
	-- errors, and errors the matcher never reaches
	{ "a%", "a" }, { "a%", "b" }, { "%", "" }, { "[a", "a" }, { "[", "" }, { "[]", "a" }, { "[^]", "a" },
	{ "[%", "a" }, { "[%]", "a" }, { "%f", "a" }, { "%fa", "a" }, { "%b", "a" }, { "%ba", "a" },
	{ "%1", "a" }, { "%0", "a" }, { "(a%1)", "aa" }, { "(a)%2", "aa" }, { "a.)", "abc)" }, { "(a", "a" },
	{ "(a", "b" }, { "(()", "a" }, { rep("()", 33), "x" }, { "x.)", "abc" },
	-- the depth limit: each a? that matches recurses once
	{ rep("a?", 198), A200 }, { rep("a?", 199), A200 }, { rep("a?", 200), A200 }, { rep("a?", 201), A200 },
	{ rep("a?", 300), "b" }, { rep("a?", 300) .. "b", A200 }, { rep("(a)", 32) .. rep("a?", 160), A200 },
	{ rep("a*", 199), A200 }, { rep("a*", 200), A200 }, { rep("a-", 199), A200 }, { rep("a-", 200), A200 },
	{ "(" .. rep("a?", 198) .. ")", A200 }, { "(" .. rep("a?", 199) .. ")", A200 },
}
for _, case in ipairs(TARGETED) do
	add("targeted", case[2], case[1], 1, false)
	add("targeted", case[2], case[1], 1, true)
end
local INITS = { -100, -6, -5, -1, 0, 1, 2, 5, 6, 7, 100 }
for _, case in ipairs({ { "l+", "hello" }, { "", "hello" }, { "^l", "hello" }, { "o$", "hello" }, { "()", "hello" } }) do
	for _, init in ipairs(INITS) do
		add("targeted", case[2], case[1], init, false)
		add("targeted", case[2], case[1], init, true)
	end
end

-- Random cases ---------------------------------------------------------------------------------

-- Marsaglia's xorshift128 on 32-bit words, seeded by the hash of "gen_luapat".
local x, y, z, w = fnv1a("gen_luapat"), tobit(0x6c078965), tobit(0x2545f491), tobit(0x9e3779b9)
local function below(n)
	local t = bxor(x, lshift(x, 11))
	x, y, z = y, z, w
	w = bxor(w, rshift(w, 19), t, rshift(t, 8))
	return math.floor(w % 2 ^ 32 / 2 ^ 32 * n)
end

local ITEMS = {
	"a", "b", "a", "b", " ", "1", ".", "%a", "%d", "%s", "%w", "%", "%%", "(", ")", "()", "[ab]", "[^a]",
	"[a-c]", "[", "]", "*", "+", "-", "?", "^", "$", "%b()", "%f[a]", "%f[%s]", "%1", "%2",
}
local SUBJECT = { "a", "a", "b", "b", " ", "1", "(", ")", "-", "]" }
local function draw(alphabet, max)
	local parts = {}
	for i = 1, below(max + 1) do
		parts[i] = alphabet[below(#alphabet) + 1]
	end
	return table.concat(parts)
end
for _ = 1, RANDOM do
	local pattern, subject = draw(ITEMS, 8), draw(SUBJECT, 12)
	local inits = { 1, 1, 1, 1, 0, -2, 3, #subject + 1 }
	add("random", subject, pattern, inits[below(#inits) + 1], below(10) == 0)
end

-- Output ---------------------------------------------------------------------------------------

table.sort(records, function(a, b)
	return a.id < b.id
end)
local texts = {}
for i, r in ipairs(records) do
	texts[i] = r.text
end
summary.records, summary.lines = #records, #lines
emit.file(OUT .. "luapat.jsonl", table.concat(texts))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_luapat: %d records over %d ModCache lines\n", #records, #lines))
