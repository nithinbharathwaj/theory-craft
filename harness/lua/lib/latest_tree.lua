-- The passive tree the harness reads: PoB's latest tree, the one Main loads at startup and new
-- builds use (PLAN: the latest tree only). `local latest = require("lib.latest_tree")` after
-- `require("boot")` gives `latest.version` (such as "0_5") and `latest.tree` (main.tree[version]).
-- The host checks the version against harness/pob.lock.toml `tree_version` when it reads the data
-- dump, so a pin whose latest tree changes fails there until the lock names it. Requiring it
-- creates no globals.
-- Behaviour reference: GameVersions.lua latestTreeVersion @ 0ed218c5
-- Behaviour reference: Modules/Main.lua main:Init (LoadTree) @ 0ed218c5

local version = assert(latestTreeVersion, "latest_tree: PoB is not booted")

return {
	version = version,
	tree = assert(main.tree[version], "latest_tree: tree " .. version .. " is not loaded"),
}
