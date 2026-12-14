-- L1 parse corpus v1 (PLAN M1-12, M2-03; docs/design/crosscheck.md §8.3, §8.4).
-- `gen_l1.lua /in/L4.jsonl` records PoB's parse of every line in its corpus and emits through
-- lib/emit.lua under .cache/harness/gen_l1/:
--   parse.jsonl    one record per distinct line, sorted by id (the sha1 of the line)
--   summary.json   counts by origin, outcome and form, the number of special-pattern lines, the
--                  number of lines left out for too many tie combinations, and the ids of
--                  `order_dependent` lines, of lines whose ModCache entry differs and of lines
--                  that changed a parser table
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
--   - fixture: every non-blank custom-mod line of the active L4 fixtures (staged, one per line).
--
-- The parser is lib/l1_parse.lua's: a fresh ModParser with its ModCache, pure tables, and full
-- ties broken by the lowest pattern bytes. A record's `mods` and `extra` are its answer, the
-- ModCache included. `special_pattern` and `form` come from a parse with the line's cache entry
-- set aside. A line whose parse ties gets `order_dependent` and every answer of its tie
-- combinations as `tie_results`; one with more than 64 combinations is left out. Otherwise a
-- line whose uncached answer differs from its answer gets it as `uncached`.

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")
local l1_parse = require("lib.l1_parse")
local latest = require("lib.latest_tree")
local pob_value = require("lib.pob_value")
local sha2 = require("sha2")

local format = string.format
local leaf, object = doc.leaf, doc.object
local plain, sorted_keys = pob_value.plain, pob_value.sorted_keys

local OUT = ".cache/harness/gen_l1/"
-- Spec: crosscheck.md §8.3. Every origin a record may list, in the order it lists them.
local ORIGINS = { "modcache", "tree", "unique", "rare", "itemmod", "gem", "fixture" }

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
-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:ProcessStats, ProcessNode @ 0ed218c5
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
	mutates_tables = {}, tie_excluded = 0,
}
local function count(t, key)
	t[key] = (t[key] or 0) + 1
end

-- One parse.jsonl line for `line`, or nil when it has too many tie combinations.
local function record(line, origins)
	local id = sha2.sha1(line)
	local key = "l1:" .. id
	local function answer(list, extra)
		return object({ { "extra", leaf(extra) }, { "mods", encode_mods(list, key) } })
	end
	local list, extra = parse_line(line)
	local probe = parser.uncached(line, answer)
	if not probe then
		summary.tie_excluded = summary.tie_excluded + 1
		io.stderr:write(format("gen_l1: too many tie combinations in %q\n", line))
		return nil
	end
	local own = answer(list, extra)
	local fields = {
		{ "extra", leaf(extra) },
		{ "form", leaf(probe.form) },
		{ "id", leaf(id) },
		{ "line", leaf(line) },
		{ "mods", encode_mods(list, key) },
	}
	local results, among = {}, false
	for i, result in ipairs(probe.answers) do
		results[i] = result.key
		among = among or result.key == own
	end
	assert(among or not probe.tied, "gen_l1: the answer of a tied line is none of its tie results")
	if probe.tied then
		table.insert(summary.order_dependent, id)
		fields[#fields + 1] = { "order_dependent", "true" }
	end
	local origin = {}
	for _, name in ipairs(ORIGINS) do
		if origins[name] then
			origin[#origin + 1] = name
			count(summary.origins, name)
		end
	end
	fields[#fields + 1] = { "origin", canon.encode(origin) }
	fields[#fields + 1] = { "special_pattern", leaf(probe.special) }
	if probe.tied then
		fields[#fields + 1] = { "tie_results", "[" .. table.concat(results, ",") .. "]" }
	elseif results[1] ~= own then
		table.insert(summary.cache_differs, id)
		io.stderr:write(format("gen_l1: ModCache differs from the parser on %q\n", line))
		fields[#fields + 1] = { "uncached", results[1] }
	end
	count(summary.outcomes, list == nil and "unmatched" or extra and "partial" or "parsed")
	count(summary.forms, probe.form or "none")
	summary.special = summary.special + (probe.special and 1 or 0)
	return id, object(fields) .. "\n"
end

local records = {}
for _, line in ipairs(sorted_keys(corpus)) do
	local id, text = record(line, corpus[line])
	if id then
		records[#records + 1] = { id = id, text = text }
	end
end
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
io.stderr:write(format("gen_l1: %d lines (%d special, %d tied, %d left out), from %d fixtures and tree %s\n",
	#records, summary.special, #summary.order_dependent, summary.tie_excluded, fixtures, latest.version))
