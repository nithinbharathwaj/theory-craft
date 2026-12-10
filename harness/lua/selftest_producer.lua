-- Synthetic producer for the reproducibility check (PLAN M0-11; docs/design/crosscheck.md §10).
-- `selftest_producer.lua <mode>` emits under .cache/harness/selftest_producer/:
--   stable.json   in both modes: a fixed table's string keys, sorted, so the bytes never change;
--   planted.json  in `planted` mode only: the same keys in pairs() order. LuaJIT seeds its string
--                 hash per process (§15), so the order is fixed within one process but can differ
--                 between two, which `cargo xtask crosscheck repro` must report.
-- It does not boot PoB.

local emit = require("lib.emit")

local OUT = ".cache/harness/selftest_producer/"
local KEYS = 64

local mode = arg[1]
if mode ~= "stable" and mode ~= "planted" then
	io.stderr:write("selftest_producer: mode must be stable or planted\n")
	os.exit(1)
end

local values = {}
for i = 1, KEYS do
	values[string.format("key%02d", i)] = i
end

local function json_keys(keys)
	local quoted = {}
	for i, key in ipairs(keys) do
		quoted[i] = '"' .. key .. '"'
	end
	return '{"keys":[' .. table.concat(quoted, ",") .. "]}\n"
end

local visited = {}
for key in pairs(values) do
	visited[#visited + 1] = key
end
local sorted = {}
for i, key in ipairs(visited) do
	sorted[i] = key
end
table.sort(sorted)

emit.file(OUT .. "stable.json", json_keys(sorted))
if mode == "planted" then
	emit.file(OUT .. "planted.json", json_keys(visited))
end
emit.finish()
