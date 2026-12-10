-- Self-test for scenario.lua (docs/design/crosscheck.md §4). Run it with
-- `cargo xtask harness run test_scenario`. A failing case prints its name to stderr and the
-- script exits 1. If every case passes, it emits .cache/harness/test_scenario/result.json.
--
-- Node 38646 (+20 to Armour) is next to the Warrior start, and "Titan" is a Warrior ascendancy,
-- at the pin.

require("boot")
local before = {}
for name in pairs(_G) do
	before[name] = true
end
local scenario = require("scenario")

local run, failed = 0, 0

local function fail(name, why)
	failed = failed + 1
	io.stderr:write("FAIL ", name, ": ", why, "\n")
end

run = run + 1
for name in pairs(_G) do
	if not before[name] then
		fail("requiring scenario creates no globals", "new global " .. tostring(name))
	end
end

-- A level 1 Warrior fixture; `edit` changes it before it is built.
local function fixture(edit)
	local f = {
		character = { class = "Warrior", ascendancy = "", level = 1 },
		tree = { nodes = {} },
		config = { custom_mods = "", input = {} },
		items = {},
		skills = {},
	}
	if edit then
		edit(f)
	end
	return f
end

local function check(name, condition, why)
	if not condition then
		fail(name, why)
	end
end

local function builds(name, f, verify)
	run = run + 1
	local ok, err = pcall(scenario.build, f)
	if not ok then
		return fail(name, "raised " .. tostring(err))
	end
	verify(name)
end

local function rejects(name, f, message)
	run = run + 1
	local ok, err = pcall(scenario.build, f)
	if ok then
		return fail(name, "built without an error")
	end
	if not tostring(err):find(message, 1, true) then
		fail(name, "raised " .. tostring(err) .. ", expected " .. message)
	end
end

builds("every part of a fixture reaches the build", fixture(function(f)
	f.character = { class = "Warrior", ascendancy = "Titan", level = 50 }
	f.tree.nodes = { 38646 }
	f.config = { custom_mods = "+50 to maximum Life\n", input = { enemyIsBoss = "Pinnacle" } }
	f.items = { { raw = "Rarity: NORMAL\nPlated Mace" } }
	f.skills = { { paste = "Fireball 20/0  1" }, { paste = "Spark 20/0  1", main = true } }
end), function(name)
	check(name, build.spec.curClassName == "Warrior", "class " .. tostring(build.spec.curClassName))
	check(name, build.spec.curAscendClassName == "Titan", "ascendancy " .. tostring(build.spec.curAscendClassName))
	check(name, build.characterLevel == 50, "level " .. tostring(build.characterLevel))
	check(name, build.spec.nodes[38646].alloc, "node 38646 is not allocated")
	check(name, build.configTab.input.enemyIsBoss == "Pinnacle", "enemyIsBoss not set")
	check(name, build.configTab.input.customMods == "+50 to maximum Life\n", "custom mods not set")
	check(name, #build.itemsTab.itemOrderList == 1, "item count " .. #build.itemsTab.itemOrderList)
	local group = build.skillsTab.socketGroupList[build.mainSocketGroup]
	check(name, group and group.gemList[1].nameSpec == "Spark", "the main group is not Spark")
	local skill = build.calcsTab.mainEnv.player.mainSkill
	check(name, skill.activeEffect.grantedEffect.name == "Spark", "the main skill is not Spark")
end)

builds("a new build forgets the previous one", fixture(), function(name)
	check(name, build.spec.curAscendClassName == "None", "ascendancy kept")
	check(name, not build.spec.nodes[38646].alloc, "node 38646 kept")
	check(name, #build.itemsTab.itemOrderList == 0, "items kept")
	check(name, #build.skillsTab.socketGroupList == 0, "skills kept")
end)

local rejected = {
	{ "an unknown class", function(f) f.character.class = "Bard" end, 'unknown class "Bard"' },
	{ "an ascendancy of another class", function(f) f.character.ascendancy = "Stormweaver" end, 'Warrior has no ascendancy "Stormweaver"' },
	{ "an unknown node", function(f) f.tree.nodes = { 1 } end, "unknown tree node 1" },
	{ "an unconnectable node", function(f) f.tree.nodes = { 32534 } end, "tree node 32534 cannot be connected" },
	{ "an unknown config option", function(f) f.config.input = { noSuchOption = true } end, 'unknown config option "noSuchOption"' },
	{ "a list value PoB does not offer", function(f) f.config.input = { enemyIsBoss = "Huge" } end, 'config option "enemyIsBoss" has no value "Huge"' },
	{ "a check option that is not a boolean", function(f) f.config.input = { conditionFullLife = "yes" } end, 'config option "conditionFullLife" takes a boolean' },
	{ "a count option that is not a number", function(f) f.config.input = { enemyLevel = "high" } end, 'config option "enemyLevel" takes a number' },
	{ "an item PoB cannot parse", function(f) f.items = { { raw = "Rarity: NORMAL\nNo Such Base" } } end, "item 1 has no base PoB knows" },
	{ "a paste without a gem line", function(f) f.skills = { { paste = "not a gem" } } end, "skill 1: PoB read no gem" },
	{ "an unknown gem", function(f) f.skills = { { paste = "No Such Gem 20/0  1" } } end, 'skill 1: unknown gem "No Such Gem"' },
	{ "two main skills", function(f) f.skills = { { paste = "Spark 20/0  1", main = true }, { paste = "Fireball 20/0  1", main = true } } end, "more than one skill is main" },
}
for _, case in ipairs(rejected) do
	rejects(case[1], fixture(case[2]), case[3])
end

io.stderr:write(string.format("test_scenario: %d cases, %d failed\n", run, failed))
if failed > 0 then
	os.exit(1)
end
local emit = require("lib.emit")
emit.file(
	".cache/harness/test_scenario/result.json",
	string.format('{"script":"test_scenario","ok":true,"cases":%d}\n', run)
)
emit.finish()
