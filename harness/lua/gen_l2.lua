-- L2 node corpus v0 (PLAN M1-12; docs/design/crosscheck.md §8.3). Records, for every node of tree
-- 0_5 and every option of a switchable or attribute node, PoB's stat lines and the mods PoB
-- combined from them at load, and emits through lib/emit.lua under .cache/harness/gen_l2/:
--   nodes.jsonl    one record per node or option, sorted by id
--   summary.json   counts of records, of records with unparsed lines and of mods
--
-- A record is {"id","stats","mods","unparsed"}: `id` is "node:<id>", or "node:<id>/<option key>"
-- for an option; `stats` the stat lines after PoB split them at newlines; `mods` the node's
-- modList in PoB's AddMod order; `unparsed` the stat lines PoB left out of it because their
-- parse, after any combination with the following lines, matched nothing or left a remainder.

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")
local pob_value = require("lib.pob_value")

local format = string.format
local leaf, object = doc.leaf, doc.object
local plain, sorted_keys = pob_value.plain, pob_value.sorted_keys

local OUT = ".cache/harness/gen_l2/"
-- harness/pob.lock.toml `tree_version`.
local TREE_VERSION = "0_5"

local summary = { records = 0, options = 0, with_unparsed = 0, mods = 0 }

-- The record of `node`, a tree node or an option, whose fields ProcessStats set raw.
-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:ProcessStats, ProcessNode @ 0ed218c5
local function record(id, node)
	local stats, unparsed = node.sd or {}, {}
	local entries = rawget(node, "mods")
	for i, line in ipairs(stats) do
		local entry = assert(entries[i], "gen_l2: no parse entry for a stat line of " .. id)
		if not entry.list or entry.extra then
			unparsed[#unparsed + 1] = line
		end
	end
	local mods = rawget(node, "modList")
	summary.records = summary.records + 1
	summary.mods = summary.mods + #mods
	summary.with_unparsed = summary.with_unparsed + (#unparsed > 0 and 1 or 0)
	return object({
		{ "id", leaf(id) },
		{ "mods", doc.array(mods, function(mod)
			return canon.encode(plain(mod, id))
		end) },
		{ "stats", doc.array(stats, leaf) },
		{ "unparsed", doc.array(unparsed, leaf) },
	}) .. "\n"
end

assert(latestTreeVersion == TREE_VERSION, "gen_l2: latest tree is " .. tostring(latestTreeVersion))
local tree = assert(main.tree[TREE_VERSION], "gen_l2: tree " .. TREE_VERSION .. " is not loaded")

local records = {}
for _, id in ipairs(sorted_keys(tree.nodes)) do
	local node = tree.nodes[id]
	local key = "node:" .. id
	records[#records + 1] = { id = key, text = record(key, node) }
	if node.isSwitchable or node.isAttribute then
		for _, name in ipairs(sorted_keys(node.options)) do
			local option = key .. "/" .. tostring(name)
			records[#records + 1] = { id = option, text = record(option, node.options[name]) }
			summary.options = summary.options + 1
		end
	end
end
table.sort(records, function(a, b)
	return a.id < b.id
end)
local lines = {}
for i, r in ipairs(records) do
	lines[i] = r.text
end
emit.file(OUT .. "nodes.jsonl", table.concat(lines))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_l2: %d records (%d options), %d with unparsed lines, %d mods\n",
	summary.records, summary.options, summary.with_unparsed, summary.mods))
