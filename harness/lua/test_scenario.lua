-- Self-test for scenario.lua (docs/design/crosscheck.md §4). Run it with
-- `cargo xtask harness run test_scenario`. A failing case prints its name to stderr and the
-- script exits 1. If every case passes, it emits .cache/harness/test_scenario/result.json.
--
-- At the pin: node 38646 (+20 to Armour) is next to the Warrior start 47175 and node 1913 is next
-- to 38646 only; "Titan" is a Warrior ascendancy whose start 32534 is next to 29323 (Armour),
-- which is next to 24807 (Stone Skin). conditionEnemyExitedPresenceRecently is defined twice in
-- PoB's config options. The Deadeye variant node 42416 is next to 61461, which is next to the
-- Deadeye start; its options are 59542 (Far Shot, the first) and 41875 (Point Blank). The Master
-- at Arms variant node 635 is next to 42459, which is next to its start; 635's first option is
-- 19007, and 52449, next to 635, requires 635 with 19007.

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

-- Whether `modList` holds a mod named `name` of type `type` with `value` from `source`.
local function has_mod(modList, name, type, value, source)
	for _, mod in ipairs(modList) do
		if mod.name == name and mod.type == type and mod.value == value and mod.source == source then
			return true
		end
	end
	return false
end

-- The ids of the allocated tree nodes, ascending.
local function allocated()
	local ids = {}
	for id in pairs(build.spec.allocNodes) do
		ids[#ids + 1] = id
	end
	table.sort(ids)
	return table.concat(ids, ",")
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
	check(name, has_mod(build.configTab.modList, "Life", "BASE", 50, "Custom"), "no custom Life BASE 50")
	check(name, allocated() == "32534,38646,47175", "allocated " .. allocated())
	check(name, #build.itemsTab.itemOrderList == 1, "item count " .. #build.itemsTab.itemOrderList)
	local group = build.skillsTab.socketGroupList[build.mainSocketGroup]
	check(name, group and group.gemList[1].nameSpec == "Spark", "the main group is not Spark")
	local skill = build.calcsTab.mainEnv.player.mainSkill
	check(name, skill.activeEffect.grantedEffect.name == "Spark", "the main skill is not Spark")
end)

local function enemy_mod_count(boss)
	scenario.build(fixture(function(f)
		f.config.input = { enemyIsBoss = boss }
	end))
	return #build.configTab.enemyModList
end
run = run + 1
local ok, plain, pinnacle = pcall(function()
	return enemy_mod_count("None"), enemy_mod_count("Pinnacle")
end)
check("enemyIsBoss reaches the enemy's mods", ok and plain ~= pinnacle, "enemy mods " .. tostring(plain) .. " and " .. tostring(pinnacle))

-- Regression test for configure()'s UpdateControls call: each kind of config control shows the
-- fixture's value, not the value it held before, so the controls and the input never disagree.
builds("config controls show the fixture's values", fixture(function(f)
	f.config.input = { resistancePenalty = 0, enemyLevel = 70, conditionFullLife = true }
end), function(name)
	local controls = build.configTab.varControls
	local penalty = controls.resistancePenalty:GetSelValueByKey("val")
	check(name, penalty == 0, "resistancePenalty shows " .. tostring(penalty))
	check(name, controls.enemyLevel.buf == "70", "enemyLevel shows " .. tostring(controls.enemyLevel.buf))
	check(name, controls.conditionFullLife.state == true, "conditionFullLife is not checked")
end)

builds("config controls start at their defaults in a new build", fixture(), function(name)
	local controls = build.configTab.varControls
	local penalty = controls.resistancePenalty:GetSelValueByKey("val")
	check(name, penalty == -60, "resistancePenalty shows " .. tostring(penalty))
	check(name, controls.enemyLevel.buf == "", "enemyLevel shows " .. tostring(controls.enemyLevel.buf))
	check(name, not controls.conditionFullLife.state, "conditionFullLife is checked")
end)

-- The names of the Full DPS entries, in PoB's order.
local function skill_dps_names()
	local names = {}
	for i, entry in ipairs(build.calcsTab.mainOutput.SkillDPS or {}) do
		names[i] = entry.name
	end
	return table.concat(names, ",")
end

builds("full_dps puts exactly the flagged groups in Full DPS", fixture(function(f)
	f.character.class = "Sorceress"
	f.skills = { { paste = "Spark 20/0  1", main = true, full_dps = true }, { paste = "Fireball 20/0  1" } }
end), function(name)
	local groups = build.skillsTab.socketGroupList
	check(name, groups[1].includeInFullDPS == true, "Spark is not in Full DPS")
	check(name, groups[2].includeInFullDPS == nil, "Fireball's flag is " .. tostring(groups[2].includeInFullDPS))
	check(name, skill_dps_names() == "Spark", "SkillDPS holds " .. skill_dps_names())
end)

builds("an ascendancy fixture allocates exactly its listed nodes", fixture(function(f)
	f.character.ascendancy = "Titan"
	f.tree.nodes = { 29323, 24807, 38646 }
end), function(name)
	check(name, allocated() == "24807,29323,32534,38646,47175", "allocated " .. allocated())
end)

builds("a new build forgets the previous one", fixture(), function(name)
	check(name, build.spec.curAscendClassName == "None", "ascendancy kept")
	check(name, allocated() == "47175", "allocated " .. allocated())
	check(name, not build.spec.nodes[38646].alloc, "node 38646 kept")
	check(name, #build.itemsTab.itemOrderList == 0, "items kept")
	check(name, #build.skillsTab.socketGroupList == 0, "skills kept")
end)

run = run + 1
local loaded, xml = pcall(scenario.build_loaded, fixture(function(f)
	f.id = "raw"
	f.tree = { nodes = {}, raw = { { id = 38646, weapon_set = 1 }, { id = 1913 } } }
end))
check("raw tree nodes reach the saved XML and the load prunes the unconnected", loaded
	and tostring(xml):find("38646", 1, true) and tostring(xml):find("1913", 1, true)
	and allocated() == "38646,47175" and build.spec.nodes[38646].allocMode == 1,
	loaded and ("allocated " .. allocated()) or ("raised " .. tostring(xml)))

run = run + 1
local set_up, setup_xml = pcall(scenario.build_loaded, fixture(function(f)
	f.id = "group-fields"
	f.character.class = "Sorceress"
	f.skills = {
		{ paste = "Ancestral Cry 1/0  1", main_active_skill = 2 },
		{ paste = "Fireball 1/0  1", enabled = false, main = true },
	}
	f.save = { main_socket_group = 9, weapon_set = 2 }
end))
local saved_groups = set_up and build.skillsTab.socketGroupList or {}
local group_fields = "group fields reach the build and save fields only the saved XML"
check(group_fields, set_up, "raised " .. tostring(setup_xml))
check(group_fields, saved_groups[1] and saved_groups[1].mainActiveSkill == 2,
	"Ancestral Cry's mainActiveSkill is " .. tostring(saved_groups[1] and saved_groups[1].mainActiveSkill))
check(group_fields, saved_groups[2] and saved_groups[2].enabled == false, "Fireball is enabled")
check(group_fields, tostring(setup_xml):find('mainSocketGroup="9"', 1, true), "the XML lacks mainSocketGroup 9")
check(group_fields, tostring(setup_xml):find('weaponSet="2"', 1, true), "the XML lacks weaponSet 2")
check(group_fields, set_up and build.itemsTab.activeItemSet.weaponSet == 2,
	"the loaded weapon set is " .. tostring(set_up and build.itemsTab.activeItemSet.weaponSet))
check(group_fields, build.mainSocketGroup == 2, "the loaded main group is " .. tostring(build.mainSocketGroup))

run = run + 1
local swapped, swap_xml = pcall(scenario.build_loaded, fixture(function(f)
	f.id = "weapon-set"
	f.items = {
		{ raw = "Rarity: NORMAL\nWooden Club" },
		{ raw = "Rarity: NORMAL\nDull Hatchet", weapon_set = 2 },
	}
	f.save = { weapon_set = 2 }
end))
local function slot_base(name)
	local item = swapped and build.itemsTab.items[build.itemsTab.slots[name].selItemId]
	return item and item.baseName
end
check("an item's weapon set picks the slots it is equipped in", swapped
	and slot_base("Weapon 1") == "Wooden Club" and slot_base("Weapon 1 Swap") == "Dull Hatchet"
	and build.itemsTab.activeItemSet.weaponSet == 2,
	swapped and ("Weapon 1 holds " .. tostring(slot_base("Weapon 1")) .. ", Weapon 1 Swap holds "
		.. tostring(slot_base("Weapon 1 Swap"))) or ("raised " .. tostring(swap_xml)))
local stat_set_built, stat_set_xml = pcall(scenario.build_loaded, fixture(function(f)
	f.id = "stat-set"
	f.items = { { raw = "Rarity: NORMAL\nFelled Greatclub" } }
	f.skills = { { paste = "Earthquake 1/0  1", main = true, stat_set = 2 } }
end))
local quake = stat_set_built and build.skillsTab.socketGroupList[1].gemList[1]
check("a stat set reaches the saved XML and the loaded gem's main and calcs stat sets",
	quake and tostring(stat_set_xml):find('<StatSetIndex grantedEffect="EarthquakePlayer" index="2"/>', 1, true)
	and tostring(stat_set_xml):find('<StatSetCalcsIndex grantedEffect="EarthquakePlayer" index="2"/>', 1, true)
	and quake.statSet.EarthquakePlayer == 2 and quake.statSetCalcs.EarthquakePlayer == 2,
	stat_set_built and "the loaded gem keeps no stat set 2" or ("raised " .. tostring(stat_set_xml)))

-- A Ranger Deadeye with 42416 switched to Point Blank.
local function deadeye(f)
	f.character = { class = "Ranger", ascendancy = "Deadeye", level = 50 }
	f.tree.nodes = { 61461, 42416 }
end

run = run + 1
local switched, saved = pcall(scenario.build_loaded, fixture(function(f)
	deadeye(f)
	f.id = "variant"
	f.tree.variants = { { node = 42416, effect = 41875 } }
end))
local point_blank = switched and build.spec.nodes[42416]
check("a variant reaches the saved XML and the loaded node takes its option", point_blank
	and tostring(saved):find('<VariantOverride [^>]*nodeId="42416"') and tostring(saved):find('<VariantOverride [^>]*effectId="41875"')
	and point_blank.alloc and build.spec.hashOverrides[42416].variantEffectId == 41875
	and tostring(point_blank.sd[1]):find("20% more Hit damage", 1, true),
	switched and ("node 42416 has " .. tostring(point_blank.sd[1])) or ("raised " .. tostring(saved)))

local rejected = {
	{ "an unknown class", function(f) f.character.class = "Bard" end, 'unknown class "Bard"' },
	{ "an ascendancy of another class", function(f) f.character.ascendancy = "Stormweaver" end, 'Warrior has no ascendancy "Stormweaver"' },
	{ "an unknown node", function(f) f.tree.nodes = { 1 } end, "unknown tree node 1" },
	{ "an unconnectable node", function(f) f.tree.nodes = { 32534 } end, "tree node 32534 cannot be connected" },
	{ "a node not next to the tree", function(f) f.tree.nodes = { 1913 } end, "tree node 1913 is not next to the allocated tree; list connecting nodes explicitly" },
	{ "a start node", function(f) f.tree.nodes = { 47175 } end, "tree node 47175 is already allocated" },
	{ "an unknown config option", function(f) f.config.input = { noSuchOption = true } end, 'unknown config option "noSuchOption"' },
	{ "a list value PoB does not offer", function(f) f.config.input = { enemyIsBoss = "Huge" } end, 'config option "enemyIsBoss" has no value "Huge"' },
	{ "a check option that is not a boolean", function(f) f.config.input = { conditionFullLife = "yes" } end, 'config option "conditionFullLife" takes a boolean' },
	{ "a count option that is not a number", function(f) f.config.input = { enemyLevel = "high" } end, 'config option "enemyLevel" takes a non-negative integer' },
	{ "a negative count", function(f) f.config.input = { enemyLevel = -1 } end, 'config option "enemyLevel" takes a non-negative integer' },
	{ "a fractional count", function(f) f.config.input = { enemyLevel = 1.5 } end, 'config option "enemyLevel" takes a non-negative integer' },
	{ "an option PoB defines twice", function(f) f.config.input = { conditionEnemyExitedPresenceRecently = true } end, 'config option "conditionEnemyExitedPresenceRecently" is defined more than once in PoB' },
	{ "a custom mod line PoB cannot parse", function(f) f.config.custom_mods = "+50 to maximum Life\nfrobnicate everything\n" end, 'custom mod line "frobnicate everything" does not parse' },
	{ "an item PoB cannot parse", function(f) f.items = { { raw = "Rarity: NORMAL\nNo Such Base" } } end, "item 1 has no base PoB knows" },
	{ "an item mod line PoB cannot parse", function(f) f.items = { { raw = "Rarity: MAGIC\nRusted Greathelm\nfrobnicate everything" } } end, 'item 1: mod line "frobnicate everything" does not parse' },
	{ "an item with no free slot", function(f) f.items = { { raw = "Rarity: NORMAL\nRusted Greathelm" }, { raw = "Rarity: NORMAL\nRusted Greathelm" } } end, "item 2 is not equipped in any slot" },
	{ "a jewel", function(f) f.items = { { raw = "Rarity: NORMAL\nRuby" } } end, "item 1 is a jewel; fixture-l4.v1 takes no jewels" },
	{ "a paste without a gem line", function(f) f.skills = { { paste = "not a gem" } } end, "skill 1: PoB read no gem" },
	{ "an unknown gem", function(f) f.skills = { { paste = "No Such Gem 20/0  1" } } end, 'skill 1: unknown gem "No Such Gem"' },
	{ "a variant of a node that has none", function(f) f.tree = { nodes = { 38646 }, variants = { { node = 38646, effect = 41875 } } } end, "tree node 38646 has no variant 41875" },
	{ "a variant effect the node does not have", function(f) deadeye(f) f.tree.variants = { { node = 42416, effect = 1 } } end, "tree node 42416 has no variant 1" },
	{ "a variant of an unallocated node", function(f) f.tree.variants = { { node = 42416, effect = 41875 } } end, "variant node 42416 is not allocated" },
	{ "two variants of one node", function(f) deadeye(f) f.tree.variants = { { node = 42416, effect = 41875 }, { node = 42416, effect = 59542 } } end, "tree node 42416 has more than one variant" },
	{ "a variant that hides a listed node", function(f)
		f.character = { class = "Duelist", ascendancy = "Master at Arms", level = 50 }
		f.tree = { nodes = { 42459, 635, 52449 }, variants = { { node = 635, effect = 20051 } } }
	end, "a listed tree node is not allocated" },
	{ "a stat set the first gem lacks", function(f) f.skills = { { paste = "Earthquake 1/0  1", stat_set = 3 } } end, "skill 1: its first gem has no stat set 3" },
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
