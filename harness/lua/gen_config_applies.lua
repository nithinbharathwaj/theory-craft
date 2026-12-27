-- Config option apply oracle (PLAN M5-23). Records the mods PoB's own config option applies add
-- for sample values, and emits through lib/emit.lua under .cache/harness/gen_config_applies/:
--   applies.jsonl   one record per option and value, in PoB's option order, then sample order
--   summary.json    counts of records, options and records adding no mod
--
-- A record is {"id","key","value","player","enemy"}: `key` is the option's function key as
-- dump_data writes it (<var>, or <var>#<n> for its nth repeat), `value` the value passed to its
-- apply, `id` is "<key>|<value as canonical JSON>", and `player` and `enemy` the mods the apply
-- adds to modList and enemyModList, in the order it adds them. presetBossSkills adds its mods in
-- the order of `pairs` over a boss's tables, which differs between runs, so its lists are sorted
-- as canon mod lists are.
--
-- Every option with an apply is sampled except the quest rewards, whose applies parse their stat
-- lines. A check option is applied with true, a list option with each item's value, and a number
-- option with the values its input box accepts and ConfigTab passes on: count 1, 3, 10, 150;
-- countAllowZero and integer -5, 0, 1, 3, 10, 150; float 0, 0.5, 1, 2.5, 150. Each apply gets
-- fresh lists and the build of an empty PoB, which applies may change for the ones after them.

-- Behaviour reference: Modules/ConfigOptions.lua, Classes/ConfigTab.lua
-- ConfigTabClass:BuildModList @ 868135ae

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")

local format = string.format
local leaf, object, array = doc.leaf, doc.object, doc.array

local OUT = ".cache/harness/gen_config_applies/"
local SAMPLES = {
	count = { 1, 3, 10, 150 },
	countAllowZero = { -5, 0, 1, 3, 10, 150 },
	integer = { -5, 0, 1, 3, 10, 150 },
	float = { 0, 0.5, 1, 2.5, 150 },
}
local UNORDERED = { presetBossSkills = true }

-- Whether `apply` is a quest reward's, which captures applyModsFromString.
local function quest(apply)
	for i = 1, math.huge do
		local name = debug.getupvalue(apply, i)
		if not name then
			return false
		end
		if name == "applyModsFromString" then
			return true
		end
	end
end

local function values(entry)
	if entry.type == "check" then
		return { true }
	elseif entry.type == "list" then
		local out = {}
		for i, item in ipairs(entry.list) do
			out[i] = item.val
		end
		return out
	end
	return assert(SAMPLES[entry.type], "gen_config_applies: option type " .. tostring(entry.type))
end

local lines, seen = {}, {}
local summary = { records = 0, options = 0, empty = 0 }
for _, entry in ipairs(require("Modules.ConfigOptions")) do
	if entry.var then
		local n = (seen[entry.var] or 0) + 1
		seen[entry.var] = n
		if entry.apply and not quest(entry.apply) then
			local key = entry.var .. (n > 1 and ("#" .. n) or "")
			summary.options = summary.options + 1
			for _, value in ipairs(values(entry)) do
				local modList, enemyModList = new("ModList"), new("ModList")
				entry.apply(value, modList, enemyModList, build)
				local player, enemy = { unpack(modList) }, { unpack(enemyModList) }
				if UNORDERED[entry.var] then
					player, enemy = canon.sort_mods(player), canon.sort_mods(enemy)
				end
				if #player == 0 and #enemy == 0 then
					summary.empty = summary.empty + 1
				end
				lines[#lines + 1] = object({
					{ "id", leaf(key .. "|" .. canon.encode(value)) },
					{ "key", leaf(key) },
					{ "value", leaf(value) },
					{ "player", array(player, leaf) },
					{ "enemy", array(enemy, leaf) },
				}) .. "\n"
			end
		end
	end
end
summary.records = #lines
emit.file(OUT .. "applies.jsonl", table.concat(lines))
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
emit.finish()
io.stderr:write(format("gen_config_applies: %d records over %d options, %d adding nothing\n",
	summary.records, summary.options, summary.empty))
