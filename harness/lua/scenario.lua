-- Scenario builder (docs/design/crosscheck.md §4): `require("scenario").build(fixture)` turns a
-- decoded fixture-l4.v1 table into PoB's current build, through PoB's own API, after `boot`.
-- Empty lists may arrive as {} (canon decodes {"$t":"empty"} so). Anything PoB does not
-- recognise raises an error; nothing is skipped. Requiring it creates no globals.

local config_options = require("Modules.ConfigOptions")

local format = string.format

local scenario = {}

-- Spec: crosscheck.md §4. The Lua type each kind of config option takes.
local CONFIG_TYPES = {
	check = "boolean",
	count = "number",
	countAllowZero = "number",
	integer = "number",
	float = "number",
	list = "list",
	text = "string",
}

local config_vars = {}
for _, varData in ipairs(config_options) do
	if varData.var and not config_vars[varData.var] then
		config_vars[varData.var] = varData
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

-- Behaviour reference: Classes/PassiveTreeView.lua PassiveTreeViewClass:OnFrame (left click) @ 0ed218c5
local function allocate(nodes)
	local spec = build.spec
	for _, id in ipairs(nodes) do
		local node = spec.nodes[id]
		if not node then
			error(format("unknown tree node %d", id))
		end
		spec:AllocNode(node)
		if not node.alloc then
			error(format("tree node %d cannot be connected", id))
		end
		spec:AddUndoState()
		build.buildFlag = true
	end
end

local function check_config_value(name, value)
	local varData = config_vars[name]
	if not varData then
		error(format("unknown config option %q", name))
	end
	local want = CONFIG_TYPES[varData.type]
	if want == "list" then
		for _, entry in ipairs(varData.list) do
			if entry.val == value then
				return
			end
		end
		error(format("config option %q has no value %q", name, tostring(value)))
	elseif type(value) ~= want then
		error(format("config option %q takes a %s", name, tostring(want)))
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
		check_config_value(name, config.input[name])
		input[name] = config.input[name]
	end
	input.customMods = config.custom_mods
	build.configTab:BuildModList()
	build.buildFlag = true
end

-- Behaviour reference: Classes/ItemsTab.lua ItemsTabClass:CreateDisplayItemFromRaw @ 0ed218c5
local function add_items(items)
	local itemsTab = build.itemsTab
	for i, item in ipairs(items) do
		itemsTab:SetDisplayItem()
		itemsTab:CreateDisplayItemFromRaw(item.raw)
		if not itemsTab.displayItem then
			error(format("item %d has no base PoB knows", i))
		end
		itemsTab:AddDisplayItem()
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
	configure(fixture.config)
	add_items(fixture.items)
	local pasted, main = paste_skills(fixture.skills)
	runCallback("OnFrame")
	check_gems(pasted)
	if main then
		build.mainSocketGroup = index_of(build.skillsTab.socketGroupList, main)
		build.buildFlag = true
		runCallback("OnFrame")
	end
end

return scenario
