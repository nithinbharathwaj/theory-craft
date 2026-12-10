-- PoB metadata at the pin (docs/design/crosscheck.md §1): `dump_meta.lua` emits
-- .cache/harness/dump_meta/headline_keys.json, the output keys PoB shows as headline stats in the
-- build sidebar, as typed paths (§3.4) per actor in PoB's display order, each once:
-- {"minion": [...], "player": [...]}. `cargo xtask headline-keys` turns it into
-- meta/headline_keys.toml.

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")

-- The typed paths of a display stat list: `stat`, or `stat` then `childStat` for a stat held in a
-- nested record (MainHand.Accuracy). Separator rows have no stat.
-- Behaviour reference: Modules/BuildDisplayStats.lua displayStats, minionDisplayStats @ 0ed218c5
local function headline_paths(stats)
	local paths, seen = {}, {}
	for _, row in ipairs(stats) do
		if row.stat then
			local path = "/" .. canon.encode_key(row.stat)
			if row.childStat then
				path = path .. "/" .. canon.encode_key(row.childStat)
			end
			if not seen[path] then
				seen[path] = true
				paths[#paths + 1] = path
			end
		end
	end
	return paths
end

local stats = LoadModule("Modules/BuildDisplayStats")
emit.file(".cache/harness/dump_meta/headline_keys.json", canon.encode({
	player = headline_paths(stats.displayStats),
	minion = headline_paths(stats.minionDisplayStats),
}))
emit.finish()
