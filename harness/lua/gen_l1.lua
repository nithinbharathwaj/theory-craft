-- L1 parse corpus v0 (PLAN M1-12; docs/design/crosscheck.md §8.3). `gen_l1.lua /in/L4.jsonl`
-- records PoB's parse of every line in its corpus and emits through lib/emit.lua under
-- .cache/harness/gen_l1/:
--   parse.jsonl    one record per distinct line, sorted by id (the sha1 of the line)
--   summary.json   counts by origin, outcome and form, the number of special-pattern lines, and
--                  the ids of `order_dependent` lines and of lines whose ModCache entry differs
--
-- The corpus is
--   - tree: every line PoB's PassiveTreeClass:ProcessStats passes to modLib.parseMod for the
--     nodes of tree 0_5 and their switchable or attribute options, combinations included;
--   - fixture: every non-blank custom-mod line of the active L4 fixtures (staged, one per line).
--
-- A record's `mods` and `extra` are PoB's answer (modLib.parseMod, the ModCache included). Its
-- `special_pattern` and `form` come from a parse of the same line with its cache entry set
-- aside, recorded around PoB's own `parseMod` and `scan`. A line on which that parse differs from
-- PoB's answer (a ModCache entry the parser no longer gives) is listed in summary.json.

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")
local pob_value = require("lib.pob_value")
local sha2 = require("sha2")

local format = string.format
local leaf, object = doc.leaf, doc.object
local plain, sorted_keys = pob_value.plain, pob_value.sorted_keys

local OUT = ".cache/harness/gen_l1/"
-- harness/pob.lock.toml `tree_version`.
local TREE_VERSION = "0_5"
-- Spec: crosscheck.md §8.3. Every origin a record may list, in the order it lists them.
local ORIGINS = { "modcache", "tree", "unique", "itemmod", "gem", "fixture" }

-- The upvalue `name` of `f`: its index and value.
local function upvalue(f, name)
	for i = 1, math.huge do
		local n, v = debug.getupvalue(f, i)
		if n == nil then
			error("gen_l1: no upvalue " .. name)
		elseif n == name then
			return i, v
		end
	end
end

-- Behaviour reference: Modules/ModParser.lua parseMod, scan, the returned cached parser @ 0ed218c5
local parse_line = modLib.parseMod
local cache = modLib.parseModCache
local parse_index, parse_mod = upvalue(parse_line, "parseMod")
local scan_index, scan = upvalue(parse_mod, "scan")
local _, special_list = upvalue(parse_mod, "specialModList")
local _, form_list = upvalue(parse_mod, "formList")
local special_patterns = sorted_keys(special_list)

-- Recording: the outermost parseMod call's scans of specialModList and formList. The parser
-- tries order 1 and then order 2 on a partial parse, so the last outermost call is the answer.
local depth, seen = 0, nil
debug.setupvalue(parse_line, parse_index, function(line, order)
	depth = depth + 1
	if depth == 1 and seen then
		seen.special, seen.form = nil, nil
	end
	local list, extra = parse_mod(line, order)
	depth = depth - 1
	return list, extra
end)
debug.setupvalue(parse_mod, scan_index, function(line, list, plain_find)
	local value, rest, caps = scan(line, list, plain_find)
	if seen and depth == 1 then
		if list == special_list then
			seen.special = { line = line, value = value, rest = rest }
		elseif list == form_list then
			seen.form = value
		end
	end
	return value, rest, caps
end)
-- LuaJIT compiles an upvalue that is never assigned as a constant, so traces recorded during boot
-- would still call the original functions.
jit.flush()

-- The specialModList pattern PoB applied, or nil if parseMod went past specialModList, and
-- whether another pattern ties with it. Only a whole-line match ends the parse there, and scan
-- keeps the earliest, then longest match, then the longest pattern: among whole-line matches the
-- longest wins, and patterns of equal length leave the choice to pairs() order (§8.4).
local function special_pattern(special)
	if not special or special.value == nil or #special.rest > 0 then
		return nil, false
	end
	local lower = special.line:lower()
	local best, found, ties = -1, nil, 0
	for _, pattern in ipairs(special_patterns) do
		local first, last = lower:find(pattern)
		if first == 1 and last == #lower and #pattern >= best then
			if #pattern > best then
				best, found, ties = #pattern, nil, 0
			end
			ties = ties + 1
			if rawequal(special_list[pattern], special.value) then
				found = found or pattern
			end
		end
	end
	return assert(found, "gen_l1: no pattern for " .. special.line), ties > 1
end

local function encode_mods(list, key)
	if list == nil then
		return "null"
	end
	return doc.array(list, function(mod)
		return canon.encode(plain(mod, key))
	end)
end

local summary = {
	origins = {}, outcomes = {}, forms = {}, special = 0, order_dependent = {}, cache_differs = {},
}
local function count(t, key)
	t[key] = (t[key] or 0) + 1
end

-- One parse.jsonl line for `line`: PoB's answer, and the special pattern and form of a parse
-- with the line's cache entry set aside.
local function record(line, origins)
	local id = sha2.sha1(line)
	local key = "l1:" .. id
	local list, extra = parse_line(line)
	local saved = cache[line]
	cache[line] = nil
	seen = {}
	local again, again_extra = parse_line(line)
	local probe = seen
	seen, cache[line] = nil, saved
	local mods = encode_mods(list, key)
	if mods ~= encode_mods(again, key) or extra ~= again_extra then
		table.insert(summary.cache_differs, id)
		io.stderr:write(format("gen_l1: ModCache differs from the parser on %q\n", line))
	end
	local pattern, tied = special_pattern(probe.special)
	count(summary.outcomes, list == nil and "unmatched" or extra and "partial" or "parsed")
	count(summary.forms, probe.form or "none")
	summary.special = summary.special + (pattern and 1 or 0)
	local origin = {}
	for _, name in ipairs(ORIGINS) do
		if origins[name] then
			origin[#origin + 1] = name
			count(summary.origins, name)
		end
	end
	local fields = {
		{ "extra", leaf(extra) },
		{ "form", leaf(probe.form) },
		{ "id", leaf(id) },
		{ "line", leaf(line) },
		{ "mods", mods },
	}
	if tied then
		table.insert(summary.order_dependent, id)
		fields[#fields + 1] = { "order_dependent", "true" }
	end
	fields[#fields + 1] = { "origin", canon.encode(origin) }
	fields[#fields + 1] = { "special_pattern", leaf(pattern) }
	return id, object(fields) .. "\n"
end

local corpus = {}
local function add(line, origin)
	corpus[line] = corpus[line] or {}
	corpus[line][origin] = true
end

-- Tree: re-run ProcessStats on every node and option, in id and option-key order, recording each
-- line it hands the parser. The results are the ones PoB computed at load.
-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:ProcessStats, ProcessNode @ 0ed218c5
assert(latestTreeVersion == TREE_VERSION, "gen_l1: latest tree is " .. tostring(latestTreeVersion))
local tree = assert(main.tree[TREE_VERSION], "gen_l1: tree " .. TREE_VERSION .. " is not loaded")
modLib.parseMod = function(line, ...)
	add(line, "tree")
	return parse_line(line, ...)
end
for _, id in ipairs(sorted_keys(tree.nodes)) do
	local node = tree.nodes[id]
	tree:ProcessStats(node)
	if node.isSwitchable or node.isAttribute then
		for _, name in ipairs(sorted_keys(node.options)) do
			tree:ProcessStats(node.options[name])
		end
	end
end
modLib.parseMod = parse_line

-- Fixtures: each line as ConfigTab feeds it to the parser, blank lines left out.
-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:BuildModList (custom modifiers) @ 0ed218c5
local staged = assert(io.open(assert(staged_path, "usage: gen_l1.lua /in/L4.jsonl"), "rb"))
local fixtures = 0
for text in staged:lines() do
	local fixture = canon.decode(text).fixture
	fixtures = fixtures + 1
	for line in fixture.config.custom_mods:gmatch("([^\n]*)\n?") do
		local stripped = StripEscapes(line):match("^%s*(.-)%s*$")
		if stripped ~= "" then
			add(stripped, "fixture")
		end
	end
end
staged:close()

local records = {}
for _, line in ipairs(sorted_keys(corpus)) do
	local id, text = record(line, corpus[line])
	records[#records + 1] = { id = id, text = text }
end
table.sort(records, function(a, b)
	return a.id < b.id
end)
local lines = {}
for i, r in ipairs(records) do
	assert(i == 1 or r.id ~= records[i - 1].id, "gen_l1: sha1 collision")
	lines[i] = r.text
end
table.sort(summary.cache_differs)
table.sort(summary.order_dependent)
summary.records, summary.fixtures = #records, fixtures
emit.file(OUT .. "parse.jsonl", table.concat(lines))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_l1: %d lines (%d special), from %d fixtures and tree %s\n", #records,
	summary.special, fixtures, TREE_VERSION))
