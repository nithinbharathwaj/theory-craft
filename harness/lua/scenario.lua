-- Scenario builder (docs/design/crosscheck.md §4): `require("scenario").build(fixture)` turns a
-- decoded fixture-l4.v1 table into PoB's current build, through PoB's own API, after `boot`.
-- Empty lists may arrive as {} (canon decodes {"$t":"empty"} so). Anything PoB does not
-- recognise raises an error; nothing is skipped. Requiring it creates no globals.

local config_options = require("Modules.ConfigOptions")

local format = string.format

local scenario = {}

-- Spec: crosscheck.md §4. The values each kind of config option takes, as its PoB control's
-- input filter allows them.
-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:ConfigTab (EditControl filters) @ 0ed218c5
local function is_integer(value)
	return value == math.floor(value)
end
local CONFIG_TYPES = {
	check = { lua = "boolean", what = "a boolean" },
	count = { lua = "number", what = "a non-negative integer", ok = function(v) return v >= 0 and is_integer(v) end },
	countAllowZero = { lua = "number", what = "an integer", ok = is_integer },
	integer = { lua = "number", what = "an integer", ok = is_integer },
	float = { lua = "number", what = "a non-negative number", ok = function(v) return v >= 0 end },
	list = { list = true },
	text = { lua = "string", what = "a string" },
}

-- A var that PoB defines more than once maps to false: one input would drive two options.
local config_vars = {}
for _, varData in ipairs(config_options) do
	if varData.var then
		config_vars[varData.var] = config_vars[varData.var] == nil and varData or false
	end
end

-- Behaviour reference: Modules/Build.lua buildMode:Init (classDrop, ascendDrop) @ 0ed218c5
local function select_class(class, ascendancy)
	local spec = build.spec
	local classId = spec.tree.classNameMap[class]
	if not classId then
		error(format("unknown class %q", class))
	end
	spec:SelectClass(classId)
	if ascendancy ~= "" then
		local entry = spec.tree.ascendNameMap[ascendancy]
		if not entry or entry.classId ~= classId then
			error(format("%s has no ascendancy %q", class, ascendancy))
		end
		spec:SelectAscendClass(entry.ascendClassId)
	end
	spec:AddUndoState()
	build.buildFlag = true
end

-- Behaviour reference: Modules/Build.lua buildMode:Init (characterLevel) @ 0ed218c5
local function set_level(level)
	build.controls.characterLevel:SetText(level, true)
end

-- Spec: crosscheck.md §4. The allocated set must be exactly `listed` plus the start nodes.
local function check_allocated(spec, listed)
	local want = { [spec.curClass.startNodeId] = true }
	if spec.curAscendClass.startNodeId then
		want[spec.curAscendClass.startNodeId] = true
	end
	for _, id in ipairs(listed) do
		want[id] = true
	end
	local extra = {}
	for id in pairs(spec.allocNodes) do
		if not want[id] then
			extra[#extra + 1] = id
		end
		want[id] = nil
	end
	table.sort(extra)
	if #extra > 0 then
		error(format("tree nodes %s were allocated without being listed", table.concat(extra, ", ")))
	end
	if next(want) ~= nil then
		error("a listed tree node is not allocated")
	end
end

-- Spec: crosscheck.md §4. Each node must be next to the allocated tree: PoB breaks path ties by
-- linkedId order, which varies with the per-process string seed.
-- Behaviour reference: Classes/PassiveTreeView.lua PassiveTreeViewClass:OnFrame (left click) @ 0ed218c5
local function allocate(nodes)
	local spec = build.spec
	for _, id in ipairs(nodes) do
		local node = spec.nodes[id]
		if not node then
			error(format("unknown tree node %d", id))
		elseif node.alloc then
			error(format("tree node %d is already allocated", id))
		elseif not node.path then
			error(format("tree node %d cannot be connected", id))
		elseif #node.path ~= 1 then
			error(format("tree node %d is not next to the allocated tree; list connecting nodes explicitly", id))
		end
		spec:AllocNode(node)
		if not node.alloc then
			error(format("tree node %d cannot be connected", id))
		end
		spec:AddUndoState()
		build.buildFlag = true
	end
	check_allocated(spec, nodes)
end

-- Spec: crosscheck.md §4. Each entry gives an allocated variant node another option, as PoB's
-- variant popup does for an allocated node; `AllocNode` gave the node its first option. The
-- allocated set must still be exactly the listed nodes plus the start nodes.
-- Behaviour reference: Classes/TreeTab.lua TreeTabClass:ModifyVariantPopup and
-- Classes/PassiveSpec.lua PassiveSpecClass:SwitchVariantNode @ 868135ae
local function switch_variants(variants, listed)
	local spec = build.spec
	local seen = {}
	for _, entry in ipairs(variants or {}) do
		local node = spec.nodes[entry.node]
		if not node then
			error(format("unknown tree node %d", entry.node))
		elseif seen[entry.node] then
			error(format("tree node %d has more than one variant", entry.node))
		elseif not node.alloc then
			error(format("variant node %d is not allocated", entry.node))
		elseif not spec:SwitchVariantNode(entry.node, entry.effect) then
			error(format("tree node %d has no variant %d", entry.node, entry.effect))
		end
		seen[entry.node] = true
		spec:BuildAllDependsAndPaths()
		spec:AddUndoState()
		build.buildFlag = true
	end
	check_allocated(spec, listed)
end

-- Raises unless `value` is a value the config option `name` takes. Also used by lib/l6_ops.lua.
function scenario.check_config_value(name, value)
	local varData = config_vars[name]
	if varData == nil then
		error(format("unknown config option %q", name))
	elseif not varData then
		error(format("config option %q is defined more than once in PoB", name))
	end
	local want = CONFIG_TYPES[varData.type]
	if not want then
		error(format("config option %q has a type fixtures do not take", name))
	elseif want.list then
		for _, entry in ipairs(varData.list) do
			if entry.val == value then
				return
			end
		end
		error(format("config option %q has no value %q", name, tostring(value)))
	elseif type(value) ~= want.lua or (want.ok and not want.ok(value)) then
		error(format("config option %q takes %s", name, want.what))
	end
end

-- Spec: crosscheck.md §4. Every non-blank line must parse completely, or PoB would drop it.
-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:BuildModList (custom modifiers) @ 0ed218c5
local function check_custom_mods(text)
	for line in text:gmatch("([^\n]*)\n?") do
		local stripped = StripEscapes(line):match("^%s*(.-)%s*$")
		if stripped ~= "" then
			local mods, extra = modLib.parseMod(stripped)
			if not mods or #mods == 0 or extra then
				error(format("custom mod line %q does not parse", stripped))
			end
		end
	end
end

-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:BuildModList @ 0ed218c5
local function configure(config)
	local names = {}
	for name in pairs(config.input) do
		names[#names + 1] = name
	end
	table.sort(names)
	local input = build.configTab.input
	for _, name in ipairs(names) do
		scenario.check_config_value(name, config.input[name])
		input[name] = config.input[name]
	end
	check_custom_mods(config.custom_mods)
	input.customMods = config.custom_mods
	-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:SetActiveConfigSet @ 0ed218c5
	build.configTab:UpdateControls()
	build.configTab:BuildModList()
	build.buildFlag = true
end

-- Spec: crosscheck.md §4. The item mod lines PoB adds to the build; none may be partly parsed.
local MOD_LINES = { "enchantModLines", "runeModLines", "implicitModLines", "explicitModLines" }

local function check_item(i, item)
	if item.type == "Jewel" then
		error(format("item %d is a jewel; fixture-l4.v1 takes no jewels", i))
	end
	for _, field in ipairs(MOD_LINES) do
		for _, modLine in ipairs(item[field]) do
			if modLine.extra then
				error(format("item %d: mod line %q does not parse", i, modLine.line))
			end
		end
	end
end

local function is_equipped(itemsTab, id)
	for _, slot in pairs(itemsTab.slots) do
		if slot.selItemId == id then
			return true
		end
	end
	return false
end

-- Behaviour reference: Classes/ItemsTab.lua ItemsTabClass:CreateDisplayItemFromRaw @ 0ed218c5
local function add_items(items)
	local itemsTab = build.itemsTab
	for i, raw in ipairs(items) do
		itemsTab:SetDisplayItem()
		itemsTab:CreateDisplayItemFromRaw(raw.raw)
		local item = itemsTab.displayItem
		if not item then
			error(format("item %d has no base PoB knows", i))
		end
		check_item(i, item)
		-- Behaviour reference: Classes/ItemsTab.lua ItemsTabClass:AddItem (autoequip) @ 60e8e7c4
		local itemSet = itemsTab.activeItemSet
		local shown = itemSet.weaponSet
		itemSet.weaponSet = raw.weapon_set or shown
		itemsTab:AddDisplayItem()
		itemSet.weaponSet = shown
		if not is_equipped(itemsTab, item.id) then
			error(format("item %d is not equipped in any slot", i))
		end
	end
end

-- Behaviour reference: Classes/SkillsTab.lua SkillsTabClass:PasteSocketGroup @ 0ed218c5
-- Returns the pasted groups and the main one, if any.
local function paste_skills(skills)
	local groups = build.skillsTab.socketGroupList
	local pasted, main = {}, nil
	for i, skill in ipairs(skills) do
		local count = #groups
		build.skillsTab:PasteSocketGroup(skill.paste)
		if #groups ~= count + 1 then
			error(format("skill %d: PoB read no gem from the paste", i))
		end
		pasted[i] = groups[#groups]
		-- Behaviour reference: Classes/SkillsTab.lua SkillsTabClass (includeInFullDPS checkbox) @ 0ed218c5
		if skill.full_dps then
			pasted[i].includeInFullDPS = true
		end
		-- Behaviour reference: Classes/SkillsTab.lua SkillsTabClass (enabled checkbox) and
		-- Modules/Build.lua buildMode:Init (mainSkill dropdown) @ 868135ae
		if skill.enabled == false then
			pasted[i].enabled = false
		end
		if skill.main_active_skill then
			pasted[i].mainActiveSkill = skill.main_active_skill
		end
		if skill.main then
			if main then
				error("more than one skill is main")
			end
			main = pasted[i]
		end
	end
	return pasted, main
end

-- Every gem of the pasted groups must name a gem PoB knows, once PoB has processed them.
local function check_gems(pasted)
	for i, group in ipairs(pasted) do
		for _, gem in ipairs(group.gemList) do
			if not gem.gemData then
				error(format("skill %d: unknown gem %q", i, gem.nameSpec))
			end
		end
	end
end

-- Spec: crosscheck.md §4. `stat_set` picks the stat set of the group's first gem, for the main
-- calculation and the calcs tab alike.
-- Behaviour reference: Modules/Build.lua buildMode:Init (statSet dropdown) and
-- Classes/CalcsTab.lua (statSet dropdown) @ 60e8e7c4b
local function select_stat_sets(skills, pasted)
	for i, skill in ipairs(skills) do
		if skill.stat_set then
			local gem = pasted[i].gemList[1]
			local effect = gem.gemData and gem.gemData.grantedEffect
			if not (effect and effect.statSets[skill.stat_set]) then
				error(format("skill %d: its first gem has no stat set %d", i, skill.stat_set))
			end
			gem.statSet = gem.statSet or {}
			gem.statSet[effect.id] = skill.stat_set
			gem.statSetCalcs = gem.statSetCalcs or {}
			gem.statSetCalcs[effect.id] = skill.stat_set
			build.buildFlag = true
		end
	end
end

local function index_of(list, value)
	for i, entry in ipairs(list) do
		if entry == value then
			return i
		end
	end
	error("the main skill group is no longer in the build")
end

-- Builds `fixture` as a fresh build and calculates it.
function scenario.build(fixture)
	newBuild()
	select_class(fixture.character.class, fixture.character.ascendancy)
	set_level(fixture.character.level)
	allocate(fixture.tree.nodes)
	switch_variants(fixture.tree.variants, fixture.tree.nodes)
	configure(fixture.config)
	add_items(fixture.items)
	local pasted, main = paste_skills(fixture.skills)
	runCallback("OnFrame")
	check_gems(pasted)
	select_stat_sets(fixture.skills, pasted)
	if main then
		build.mainSocketGroup = index_of(build.skillsTab.socketGroupList, main)
		build.buildFlag = true
		runCallback("OnFrame")
	end
end

-- Spec: crosscheck.md §4. `tree.raw` nodes are marked allocated without pathing, with their
-- weapon set, as a hand-edited or imported node list holds them. Only the saved XML has them:
-- the load prunes those that are not connected to a start node.
local function allocate_raw(raw)
	local spec = build.spec
	for _, entry in ipairs(raw or {}) do
		local node = spec.nodes[entry.id]
		if not node then
			error(format("unknown tree node %d", entry.id))
		elseif node.alloc then
			error(format("tree node %d is already allocated", entry.id))
		end
		node.alloc = true
		node.allocMode = entry.weapon_set or 0
		spec.allocNodes[entry.id] = node
	end
end

-- Spec: crosscheck.md §4. `save` sets the saved main socket group and the active item set's
-- weapon set after the build is complete, so only the saved XML holds them: the load clamps
-- the main socket group and takes the weapon set, as for a hand-edited or imported build.
-- Behaviour reference: Modules/Build.lua buildMode:Save, Classes/ItemsTab.lua ItemsTabClass:Save
-- @ 868135ae
local function apply_save(save)
	if not save then
		return
	end
	if save.main_socket_group then
		build.mainSocketGroup = save.main_socket_group
	end
	if save.weapon_set then
		build.itemsTab.activeItemSet.weaponSet = save.weapon_set
	end
end

-- Builds `fixture`, saves it as PoB's build XML, and loads that XML into a fresh build, which
-- becomes the current, calculated build. Returns the XML. The goldens describe the loaded build,
-- because the committed build.xml is the engine's input (crosscheck.md §5.4): what a load drops
-- or changes, and the order a load allocates the tree in, are part of them.
-- Behaviour reference: HeadlessWrapper.lua newBuild, loadBuildFromXML and Modules/Build.lua
-- buildMode:Init (buildXML) @ 0ed218c5
function scenario.build_loaded(fixture)
	scenario.build(fixture)
	allocate_raw(fixture.tree.raw)
	apply_save(fixture.save)
	local xml = build:SaveDB(fixture.id) or error("PoB could not write the build XML")
	wipeGlobalCache()
	loadBuildFromXML(xml, fixture.id)
	return xml
end

return scenario
