-- L1 parse corpus v1 (PLAN M1-12, M2-03; docs/design/crosscheck.md §8.3, §8.4).
-- `gen_l1.lua /in/L4.jsonl` records PoB's parse of every line in its corpus and emits through
-- lib/emit.lua under .cache/harness/gen_l1/:
--   parse.jsonl    one record per distinct line, sorted by id (the sha1 of the line)
--   summary.json   counts by origin, outcome and form, the number of special-pattern lines, the
--                  number of lines left out for too many tie combinations, and the ids of
--                  `order_dependent` lines, of lines whose ModCache entry differs and of lines
--                  that changed a parser table; `raised` counts the `forms` lines PoB raises on
--
-- The corpus is
--   - modcache: every key of Data/ModCache.lua;
--   - tree: every line PoB's PassiveTreeClass:ProcessStats passes to modLib.parseMod for the
--     nodes of PoB's latest tree and their switchable, attribute or multiple-choice variant
--     options, combinations included;
--   - unique, rare: every line the Item class passes to modLib.parseMod while Main loads the
--     uniques and rares DBs, combinations included;
--   - itemmod: every `tradeHashes` line of every mod of data.itemMods with its ranges at 0.5, as
--     Main parses them to rebuild the ModCache;
--   - gem: "Grants Skill: Level 20 <name>" for every gem, by the name the parser looks it up by;
--   - fixture: every non-blank custom-mod line of the active L4 fixtures (staged, one per line),
--     every line the Item class passes to modLib.parseMod while it builds each fixture item
--     from the text a saved build holds, and the inner line of each such line a radius jewel's
--     `… also grant <line>` function parses at calc time;
--   - forms: the hand-picked lines of lib/l1_forms.lua, each checked to reach its group's form or
--     wrapper; the lines of its `raises` group are checked to raise and left out;
--   - bindings: the lines of lib/l1_bindings.lua, each checked to call its group's function (a
--     specialModList, modTagList, preFlagList or jewelFuncList one) with an untied answer its
--     ModCache entry, if any, agrees with; a preFlagList or modTagList function's line must
--     answer with mods, so the function's result is in them.
--
-- The parser is lib/l1_parse.lua's: a fresh ModParser with its ModCache, pure tables, and full
-- ties broken by the lowest pattern bytes. A record's `mods` and `extra` are its answer, the
-- ModCache included. `special_pattern` and `form` come from a parse with the line's cache entry
-- set aside. A line whose parse ties gets `order_dependent` and every answer of its tie
-- combinations as `tie_results`; one with more than 64 combinations is left out. Otherwise a
-- line whose uncached answer differs from its answer gets it as `uncached` (lib/l1_record.lua).
-- A line answered with one `JewelFunc` mod also gets `jewel`: the `jewelFuncList` entry parseMod
-- took and, when it called the entry's function, the captures it passed (crosscheck.md §9.3).
-- The run fails unless a second, unpatched ModParser gives every untied line the same answer,
-- and unless each inner line's function, run on a node it applies to, adds exactly the mods of
-- the inner line's record: parseMod(line) with no order, as the function calls it, must agree
-- with modLib.parseMod (note 0035 §2).

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local l1_bindings = require("lib.l1_bindings")
local l1_forms = require("lib.l1_forms")
local l1_parse = require("lib.l1_parse")
local l1_record = require("lib.l1_record")
local latest = require("lib.latest_tree")
local pob_value = require("lib.pob_value")
local sha2 = require("sha2")

local format = string.format
local sorted_keys = pob_value.sorted_keys

local OUT = ".cache/harness/gen_l1/"
-- Spec: crosscheck.md §8.3. Every origin a record may list, in the order it lists them.
local ORIGINS = { "modcache", "tree", "unique", "rare", "itemmod", "gem", "fixture", "forms", "bindings" }

local parser = l1_parse.new()
local parse_line = parser.parse_line
modLib.parseMod = parse_line

local corpus = {}
local function add(line, origin)
	corpus[line] = corpus[line] or {}
	corpus[line][origin] = true
end

-- Runs `f`, adding every line it hands modLib.parseMod to the corpus under `origin`.
local function collect(origin, f)
	modLib.parseMod = function(line, ...)
		add(line, origin)
		return parse_line(line, ...)
	end
	f()
	modLib.parseMod = parse_line
end

for line in next, parser.modcache do
	add(line, "modcache")
end

-- Tree: re-run ProcessStats on every node and option, in id and option-key order.
-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:ProcessStats, ProcessNode @ 868135ae
local tree = latest.tree
collect("tree", function()
	for _, id in ipairs(sorted_keys(tree.nodes)) do
		local node = tree.nodes[id]
		tree:ProcessStats(node)
		if latest.has_options(node) then
			for _, name in ipairs(sorted_keys(node.options)) do
				tree:ProcessStats(node.options[name])
			end
		end
	end
end)

-- Uniques and rares: build every item of the DBs as Main does, in key order.
-- Behaviour reference: Modules/Main.lua main:Init (loadItemDBs) @ 868135ae
collect("unique", function()
	for _, kind in ipairs(sorted_keys(data.uniques)) do
		local list = data.uniques[kind]
		for _, i in ipairs(sorted_keys(list)) do
			local item = new("Item"):Item(list[i], "UNIQUE", true)
			if item.base then
				itemLib.addRuneforgingBaseVariants(item)
			end
		end
	end
end)
collect("rare", function()
	for _, i in ipairs(sorted_keys(data.rares)) do
		local item = new("Item"):Item(data.rares[i], "RARE", true)
		if item.base and item.crafted then
			if item.base.implicit and #item.implicitModLines == 0 then
				local index = 1
				for line in item.base.implicit:gmatch("[^\n]+") do
					local tags = item.base.implicitModTypes and item.base.implicitModTypes[index]
					table.insert(item.implicitModLines, { line = line, modTags = tags or {} })
					index = index + 1
				end
			end
			item:Craft()
		end
	end
end)

-- Item mods: each stat description's lines joined, its ranges at 0.5, as the ModCache rebuild
-- parses them. Mods without `tradeHashes` (runes) have none.
-- Behaviour reference: Modules/Main.lua main:Init (saveNewModCache) @ 868135ae
for _, category in ipairs(sorted_keys(data.itemMods)) do
	local mods = data.itemMods[category]
	for _, name in ipairs(sorted_keys(mods)) do
		local hashes = mods[name].tradeHashes or {}
		for _, hash in ipairs(sorted_keys(hashes)) do
			add(itemLib.applyRange(table.concat(hashes[hash], " "), 0.5), "itemmod")
		end
	end
end

-- Gems: the line that grants each gem's skill, named as the parser's gem lookup names it.
-- Behaviour reference: Modules/ModParser.lua gemIdLookup, "grants skill: level (%d+) (.+)" @ 868135ae
for _, id in ipairs(sorted_keys(data.gems)) do
	local gem = data.gems[id]
	local effect = gem.grantedEffect
	local name = effect.fromItem and effect.baseTypeName or gem.name
	add("Grants Skill: Level 20 " .. name, "gem")
end

-- Fixtures: each line as ConfigTab feeds it to the parser, blank lines left out.
-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:BuildModList (custom modifiers) @ 868135ae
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
	-- Behaviour reference: Classes/ItemsTab.lua ItemsTabClass:Save, Load; Classes/Item.lua
	-- ItemClass:BuildAndParseRaw, BuildModList @ 868135ae
	for _, item in ipairs(fixture.items or {}) do
		local built = new("Item"):Item(item.raw)
		if built.base then
			built:BuildAndParseRaw()
			collect("fixture", function()
				new("Item"):Item(built.raw):BuildModList()
			end)
		end
	end
end
staged:close()

-- Forms: each line with the group whose expectation its record must meet.
local groups, raised = {}, 0
for _, group in ipairs(l1_forms) do
	for _, line in ipairs(group.lines) do
		if group.raises then
			assert(parser.trace(line) == nil, format("gen_l1: PoB's parser does not raise on %q", line))
			raised = raised + 1
		else
			groups[line] = group
			add(line, "forms")
		end
	end
end

-- Whether record `r` meets its forms group's expectation.
local function meets(group, r)
	if group.form then
		return r.probe.form == group.form
	end
	if not r.list or #r.list == 0 then
		return false
	end
	for _, mod in ipairs(r.list) do
		if mod.name ~= group.wrapper then
			return false
		end
	end
	return true
end

-- Bindings: each line with the group of the function it must call.
local bound = {}
for _, group in ipairs(l1_bindings) do
	for _, line in ipairs(group.lines) do
		bound[line] = group
		add(line, "bindings")
	end
end

-- Whether PoB's parse of `line`, its cache entry set aside, calls the function of `group` and
-- answers with its result: for `jewelFuncList`, the one pattern of parseMod's first loop that
-- matches with a capture, whose call is the answer; otherwise the best match of one of the
-- group's table scans in the pass that answers, which for `specialModList` must also span the
-- line. Any other table's function only gives a fragment, which reaches the answer when that pass
-- ends with a non-empty mod list: parseMod's early returns give `nil` or `{}`.
-- Behaviour reference: Modules/ModParser.lua parseMod (the jewelFuncList loop, the scans and
-- their function calls) @ 868135ae
local function calls(group, line)
	if group.list == "jewelFuncList" then
		local lower, hit = line:lower(), nil
		for pattern in pairs(parser.tables.jewelFuncList) do
			local _, _, cap1 = lower:find(pattern, 1)
			if cap1 then
				if hit then
					return false
				end
				hit = pattern
			end
		end
		return hit == group.pattern
	end
	local trace = parser.trace(line)
	if not trace then
		return false
	end
	local order = trace.orders[trace.retried and 2 or 1]
	local special = group.list == "specialModList"
	if not special and not (order.list and #order.list > 0) then
		return false
	end
	for _, scan in ipairs(order.scans) do
		local best = scan.candidates[1]
		if scan.list == group.list and best and best.pattern == group.pattern
			and (not special or best.start == 1 and best["end"] == #line) then
			return true
		end
	end
	return false
end

-- The `jewelFuncList` entry parseMod answers `line` with when `list` is one `JewelFunc` mod, as
-- { entry, captures }: the one pattern of its first loop that matches with a capture and the
-- captures it passes, or else the entry keyed by the lowered line, uncalled. Nil for any other
-- answer, a line two capturing patterns match (pairs() order decides) and a position capture.
-- Behaviour reference: Modules/ModParser.lua parseMod (the jewelFuncList loop and lookup,
-- lines 6682-6691) @ 868135ae
local function jewel_identity(line, list)
	if not list or #list ~= 1 or list[1].name ~= "JewelFunc" then
		return nil
	end
	local lower, hit, captures = line:lower(), nil, nil
	for pattern in pairs(parser.tables.jewelFuncList) do
		local found = { lower:find(pattern, 1) }
		if found[3] ~= nil then
			if hit then
				return nil
			end
			hit, captures = pattern, {}
			for i = 3, 7 do
				if found[i] ~= nil and type(found[i]) ~= "string" then
					return nil
				end
				captures[i - 2] = found[i]
			end
		end
	end
	if hit then
		return { entry = hit, captures = captures }
	end
	assert(parser.tables.jewelFuncList[lower], format("gen_l1: %q answers JewelFunc with no entry", line))
	return { entry = lower }
end

-- The inner lines: the line each fixture line answered by the `… also grant <line>` entry
-- passes to parseMod, with the node type the function applies to.
-- Behaviour reference: Modules/ModParser.lua jewelOtherFuncs "^(%w+) Passive Skills in Radius
-- also grant (.*)$" (lines 7212-7228) @ 868135ae
local ALSO_GRANT = "^(%w+) passive skills in radius also grant (.*)$"
local inner = {}
for _, line in ipairs(sorted_keys(corpus)) do
	if corpus[line].fixture then
		local jewel = jewel_identity(line, (parse_line(line)))
		if jewel and jewel.entry == ALSO_GRANT then
			local passive, mod = jewel.captures[1], jewel.captures[2]
			local kind = passive:gsub("^%l", string.upper)
			inner[#inner + 1] = {
				line = line, passive = passive, mod = mod,
				node = kind == "Small" and { type = "Normal" } or { type = kind },
			}
			add(mod, "fixture")
		end
	end
end

local summary = {
	origins = {}, outcomes = {}, forms = {}, special = 0, order_dependent = {}, cache_differs = {},
	mutates_tables = {}, tie_excluded = 0, raised = raised,
}
local function count(t, key)
	t[key] = (t[key] or 0) + 1
end

-- Unpatched PoB: a second ModParser with its own, empty cache, so every line is parsed by PoB's
-- own scan. Every untied record must equal its answer: the recorded one for a line that is not
-- a ModCache key, the uncached one for a key. A line that changed a parser table (a DOUBLED
-- form with a modNameList entry of two names or more) leaves the unpatched parser's tables
-- changed too, so the next line gets a fresh one.
-- Behaviour reference: Modules/ModTools.lua (modLib.parseMod) @ 868135ae
local unpatched = LoadModule("Modules/ModParser")
local mismatches = {}

local records, answered = {}, {}
for _, line in ipairs(sorted_keys(corpus)) do
	local origin = {}
	for _, name in ipairs(ORIGINS) do
		if corpus[line][name] then
			origin[#origin + 1] = name
		end
	end
	local r = l1_record.build(parser, line, origin)
	local jewel = r and jewel_identity(line, r.list)
	if jewel then
		r = l1_record.build(parser, line, origin, { { "jewel", canon.encode(jewel) } })
	end
	if not r then
		assert(not groups[line] and not bound[line], format("gen_l1: %q has too many tie combinations", line))
		summary.tie_excluded = summary.tie_excluded + 1
		io.stderr:write(format("gen_l1: too many tie combinations in %q\n", line))
	else
		local probe = r.probe
		local group = groups[line]
		if group then
			assert(meets(group, r), format("gen_l1: %q misses its forms group %s", line, group.form or group.wrapper))
		end
		local binding = bound[line]
		if binding then
			assert(not probe.tied and r.results[1] == r.own and calls(binding, line),
				format("gen_l1: %q misses its binding %s/%s", line, binding.list, binding.pattern))
		end
		for _, name in ipairs(origin) do
			count(summary.origins, name)
		end
		if probe.tied then
			table.insert(summary.order_dependent, r.id)
		else
			if r.results[1] ~= r.own then
				table.insert(summary.cache_differs, r.id)
				io.stderr:write(format("gen_l1: ModCache differs from the parser on %q\n", line))
			end
			local want = parser.modcache[line] and r.results[1] or r.own
			if r.answer(unpatched(line)) ~= want then
				mismatches[#mismatches + 1] = line
			end
			if parser.mutated[line] then
				unpatched = LoadModule("Modules/ModParser")
			end
		end
		count(summary.outcomes, r.list == nil and "unmatched" or r.extra and "partial" or "parsed")
		count(summary.forms, probe.form or "none")
		summary.special = summary.special + (probe.special and 1 or 0)
		records[#records + 1] = { id = r.id, text = r.text }
		answered[line] = r
	end
end
for _, line in ipairs(mismatches) do
	io.stderr:write(format("gen_l1: unpatched PoB answers differently on %q\n", line))
end
assert(#mismatches == 0, format("gen_l1: unpatched PoB differs on %d lines", #mismatches))
-- Each inner line's function, run on a node it applies to, against its record: the record's
-- mods when it parses fully, else none. The function's source and parsedLine are set aside.
for _, i in ipairs(inner) do
	local r = answered[i.mod]
	assert(r and not r.probe.tied, format("gen_l1: inner line %q of %q has no untied record", i.mod, i.line))
	local out = new("ModList")
	parser.tables.jewelFuncList[ALSO_GRANT].func(i.passive, i.mod)(i.node, out, { modSource = "Tree:0" })
	local got = {}
	for n, mod in ipairs(out) do
		local copy = copyTable(mod)
		copy.parsedLine, copy.source = nil, nil
		if type(copy.value) == "table" and copy.value.mod then
			copy.value.mod.source = nil
		end
		got[n] = copy
	end
	local want = not r.extra and r.list and r.list[1] and r.list or {}
	assert(r.answer(got, nil) == r.answer(want, nil),
		format("gen_l1: %q also grants other mods than modLib.parseMod gives %q", i.line, i.mod))
end
summary.inner_lines = #inner

table.sort(records, function(a, b)
	return a.id < b.id
end)
local lines = {}
for i, r in ipairs(records) do
	assert(i == 1 or r.id ~= records[i - 1].id, "gen_l1: sha1 collision")
	lines[i] = r.text
end
for line in next, parser.mutated do
	table.insert(summary.mutates_tables, sha2.sha1(line))
end
table.sort(summary.cache_differs)
table.sort(summary.order_dependent)
table.sort(summary.mutates_tables)
summary.records, summary.fixtures = #records, fixtures
emit.file(OUT .. "parse.jsonl", table.concat(lines))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_l1: %d lines (%d special, %d tied, %d left out), from %d fixtures and tree %s; "
	.. "unpatched PoB agrees on all %d untied lines\n", #records, summary.special, #summary.order_dependent,
	summary.tie_excluded, fixtures, latest.version, #records - #summary.order_dependent))
