-- The passive tree the harness reads: PoB's latest tree, the one Main loads at startup and new
-- builds use (PLAN: the latest tree only). `local latest = require("lib.latest_tree")` after
-- `require("boot")` gives `latest.version` (such as "0_5"), `latest.tree` (main.tree[version]) and
-- `latest.has_options(node)`, true for a node whose `options` PoB processes: a switchable,
-- attribute or multiple-choice variant node.
-- Requiring it fails unless the version is the `tree_version` of harness/pob.lock.toml, which the
-- host stages for every script run in the pin at /in/pob.json (crosscheck.md §2): every script that
-- reads the tree (dump_data, gen_l1, gen_l2) stops there when a pin's latest tree is not the one the
-- lock names. The host also checks the data dump's manifest against the lock when it generates the
-- data (tc-datagen). Requiring it creates no globals.
-- Behaviour reference: GameVersions.lua latestTreeVersion @ 0ed218c5
-- Behaviour reference: Modules/Main.lua main:Init (LoadTree) @ 0ed218c5
-- Behaviour reference: Classes/PassiveTree.lua PassiveTreeClass:ProcessNode (options) @ 868135ae

local canon = require("lib.canon")

local PIN = "/in/pob.json"

local version = assert(latestTreeVersion, "latest_tree: PoB is not booted")

local file = assert(io.open(PIN, "rb"))
local pinned = canon.decode(file:read("*a")).tree_version
file:close()
if version ~= pinned then
	error(string.format("latest_tree: PoB's latest tree is %s, but harness/pob.lock.toml pins %s",
		version, tostring(pinned)), 0)
end

local function has_options(node)
	return node.isSwitchable or node.isAttribute or node.isMultipleChoiceVariant or false
end

return {
	version = version,
	has_options = has_options,
	tree = assert(main.tree[version], "latest_tree: tree " .. version .. " is not loaded"),
}
