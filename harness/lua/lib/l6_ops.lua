-- L6 ops (docs/design/crosscheck.md §12.1): `require("lib.l6_ops").build(xml, ops)` loads build
-- XML, applies an l6-ops.v1 list through PoB's own API, after `boot`, and returns the build
-- saved as XML. An op PoB would carry out in more than one step raises an error, as tc_build::ops
-- refuses it: `alloc` takes only a node next to the allocated tree, `dealloc` only a node no
-- other allocated node depends on, `set_variant` only a choice that deallocates nothing,
-- `set_ascendancy` only a change that deallocates nothing but the old ascendancy's start.
-- Requiring it creates no globals.

local scenario = require("scenario")

local format = string.format

local l6_ops = {}

local function integer(value, what)
	if type(value) ~= "number" or value ~= math.floor(value) then
		error(format("%s must be an integer", what), 0)
	end
	return value
end

local function text(value, what)
	if type(value) ~= "string" then
		error(format("%s must be a string", what), 0)
	end
	return value
end

-- The allocated node ids, each with its alloc mode (0 outside weapon sets).
local function allocation()
	local modes = {}
	for id, node in pairs(build.spec.allocNodes) do
		modes[id] = node.allocMode or 0
	end
	return modes
end

-- Raises unless `after` is `before` with exactly the node `id` changed: added in mode 0 when
-- `added`, else removed. PoB is the judge of what an op did, so an op that also allocated a
-- path, moved a branch out of a weapon set or pruned a dependent is refused.
local function check_only(before, after, id, added)
	if added then
		if before[id] ~= nil or after[id] ~= 0 then
			error(format("tree node %d was not allocated outside weapon sets", id), 0)
		end
	elseif before[id] == nil or after[id] ~= nil then
		error(format("tree node %d was not deallocated", id), 0)
	end
	for other, mode in pairs(before) do
		if other ~= id and after[other] ~= mode then
			error(format("tree node %d changed with tree node %d", other, id), 0)
		end
	end
	for other in pairs(after) do
		if other ~= id and before[other] == nil then
			error(format("tree node %d was allocated with tree node %d", other, id), 0)
		end
	end
end

-- Raises unless `after` is `before`.
local function check_same(before, after, id)
	for other, mode in pairs(before) do
		if after[other] ~= mode then
			error(format("tree node %d changed with the variant of tree node %d", other, id), 0)
		end
	end
	for other in pairs(after) do
		if before[other] == nil then
			error(format("tree node %d was allocated with the variant of tree node %d", other, id), 0)
		end
	end
end

-- The index of the current class's ascendancy with internal id `id` (`nil`: none, index 0).
local function ascend_class_id(id)
	if id == nil then
		return 0
	end
	local found = build.spec.tree.internalAscendNameMap[text(id, "ascendancy")]
	if not found or found.classId ~= build.spec.curClassId then
		error(format("the class has no ascendancy %q", id), 0)
	end
	return found.ascendClassId
end

-- The current ascendancy's start node id, or nil.
local function ascendancy_start()
	local spec = build.spec
	local class = spec.curClass.classes[spec.curAscendClassId or 0] or spec.curClass.classes[0]
	return class.startNodeId
end

local function changed()
	build.spec:AddUndoState()
	build.buildFlag = true
end

-- Behaviour reference: Classes/PassiveTreeView.lua PassiveTreeViewClass:OnFrame (left click) and
-- Classes/PassiveSpec.lua PassiveSpecClass:AllocNode @ 868135ae
local function alloc(op)
	local id = integer(op.node_id, "node_id")
	local node = build.spec.nodes[id]
	if not node then
		error(format("unknown tree node %d", id), 0)
	elseif node.alloc then
		error(format("tree node %d is already allocated", id), 0)
	elseif not node.path or #node.path ~= 1 then
		error(format("tree node %d is not next to the allocated tree", id), 0)
	end
	local before = allocation()
	build.spec:AllocNode(node)
	check_only(before, allocation(), id, true)
	changed()
end

-- Behaviour reference: Classes/PassiveTreeView.lua PassiveTreeViewClass:OnFrame (left click) and
-- Classes/PassiveSpec.lua PassiveSpecClass:DeallocNode @ 868135ae
local function dealloc(op)
	local id = integer(op.node_id, "node_id")
	local node = build.spec.nodes[id]
	if not node or not node.alloc then
		error(format("tree node %d is not allocated", id), 0)
	elseif node.type == "ClassStart" or node.type == "AscendClassStart" then
		error(format("tree node %d is a start node", id), 0)
	end
	for _, depends in ipairs(node.depends) do
		if depends ~= node and depends.alloc then
			error(format("allocated tree node %d depends on tree node %d", depends.id, id), 0)
		end
	end
	local before = allocation()
	build.spec:DeallocNode(node)
	check_only(before, allocation(), id, false)
	changed()
end

-- Behaviour reference: Classes/TreeTab.lua TreeTabClass:ModifyVariantPopup and
-- Classes/PassiveSpec.lua PassiveSpecClass:SwitchVariantNode @ 868135ae
local function set_variant(op)
	local id = integer(op.node_id, "node_id")
	local effect = integer(op.effect_id, "effect_id")
	local before = allocation()
	if not build.spec:SwitchVariantNode(id, effect) then
		error(format("tree node %d has no variant %d", id, effect), 0)
	end
	build.spec:BuildAllDependsAndPaths()
	check_same(before, allocation(), id)
	changed()
end

-- Behaviour reference: Modules/Build.lua buildMode:Init (ascendDrop) and
-- Classes/PassiveSpec.lua PassiveSpecClass:SelectAscendClass @ 868135ae
local function set_ascendancy(op)
	local index = ascend_class_id(op.ascendancy)
	local before = allocation()
	local old = ascendancy_start()
	build.spec:SelectAscendClass(index)
	local new = ascendancy_start()
	if old ~= nil then
		before[old] = nil
	end
	if new ~= nil then
		before[new] = 0
	end
	local after = allocation()
	for id, mode in pairs(before) do
		if after[id] ~= mode then
			error(format("tree node %d changed with the ascendancy", id), 0)
		end
	end
	for id in pairs(after) do
		if before[id] == nil then
			error(format("tree node %d was allocated with the ascendancy", id), 0)
		end
	end
	changed()
end

-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:BuildModList (custom modifier groups)
-- @ 868135ae
local function add_mod(op)
	local line = text(op.line, "line")
	if line:find("[\r\n]") or not line:find("%S") then
		error("line must be one non-blank line", 0)
	end
	local configTab = build.configTab
	local blocks = configTab.configSets[configTab.activeConfigSetId].customModsList
	local block = blocks[#blocks]
	local current = block.text or ""
	if current ~= "" and current:sub(-1) ~= "\n" then
		current = current .. "\n"
	end
	block.text = current .. line
	configTab:BuildModList()
	build.buildFlag = true
end

-- Behaviour reference: Classes/ConfigTab.lua ConfigTabClass:ConfigTab (input controls) @ 868135ae
local function set_config(op)
	local key = text(op.key, "key")
	scenario.check_config_value(key, op.value)
	local configTab = build.configTab
	configTab.input[key] = op.value
	configTab:UpdateControls()
	configTab:BuildModList()
	build.buildFlag = true
end

-- Behaviour reference: Modules/Build.lua buildMode:Init (characterLevel) @ 868135ae
local function set_level(op)
	local level = integer(op.level, "level")
	if level < 1 or level > 100 then
		error("level must be from 1 to 100", 0)
	end
	build.controls.characterLevel:SetText(level, true)
end

-- Behaviour reference: Classes/ItemSlotControl.lua ItemSlotClass:ItemSlot (item dropdown) @ 868135ae
local function remove_item(op)
	local name = text(op.slot, "slot")
	local itemsTab = build.itemsTab
	local slot = itemsTab.slots[name]
	if not slot or slot.nodeId then
		error(format("unknown item slot %q", name), 0)
	elseif slot.selItemId == 0 then
		error(format("item slot %q is empty", name), 0)
	end
	slot:SetSelItemId(0)
	itemsTab:PopulateSlots()
	itemsTab:AddUndoState()
	build.buildFlag = true
end

local APPLY = {
	alloc = alloc,
	dealloc = dealloc,
	add_mod = add_mod,
	set_config = set_config,
	set_level = set_level,
	remove_item = remove_item,
	set_variant = set_variant,
	set_ascendancy = set_ascendancy,
}

local function tree_node(edit, allocated)
	local id = integer(edit.node_id, "node_id")
	local node = build.spec.nodes[id]
	if not node then
		error(format("unknown tree node %d", id), 0)
	elseif allocated and not node.alloc then
		error(format("tree node %d is not allocated", id), 0)
	elseif not allocated and node.alloc then
		error(format("tree node %d is already allocated", id), 0)
	end
	return node
end

-- PoB's own edits of the tree, which tc_build::pathing turns into ops.
-- Behaviour reference: Classes/PassiveTreeView.lua PassiveTreeViewClass:OnFrame (left click),
-- Classes/TreeTab.lua TreeTabClass:ModifyVariantPopup, Modules/Build.lua buildMode:Init
-- (ascendDrop) and Classes/PassiveSpec.lua PassiveSpecClass:AllocNode, DeallocNode,
-- SwitchVariantNode, SelectAscendClass @ 868135ae
local EDITS = {
	alloc = function(edit)
		local node = tree_node(edit, false)
		build.spec:AllocNode(node)
		if not node.alloc then
			error(format("tree node %d cannot be connected", node.id), 0)
		end
	end,
	dealloc = function(edit)
		local node = tree_node(edit, true)
		if node.type == "ClassStart" or node.type == "AscendClassStart" then
			error(format("tree node %d is a start node", node.id), 0)
		end
		build.spec:DeallocNode(node)
	end,
	set_variant = function(edit)
		local node = tree_node(edit, true)
		local effect = integer(edit.effect_id, "effect_id")
		if not build.spec:SwitchVariantNode(node.id, effect) then
			error(format("tree node %d has no variant %d", node.id, effect), 0)
		end
		build.spec:BuildAllDependsAndPaths()
	end,
	set_ascendancy = function(edit)
		build.spec:SelectAscendClass(ascend_class_id(edit.ascendancy))
	end,
}

local function load_with(xml, ops)
	wipeGlobalCache()
	loadBuildFromXML(xml, "l6")
	for i, op in ipairs(ops) do
		local apply = type(op) == "table" and APPLY[op.op]
		if not apply then
			error(format("op %d: unknown op", i), 0)
		end
		local ok, err = pcall(apply, op)
		if not ok then
			error(format("op %d (%s): %s", i, op.op, tostring(err)), 0)
		end
		runCallback("OnFrame")
	end
end

local function saved()
	return build:SaveDB("l6") or error("PoB could not write the build XML", 0)
end

-- Loads `xml` as the current build, applies each op of `ops` in order, recalculates, and returns
-- the build saved as XML. An error names the op it failed at, from 1.
-- Behaviour reference: HeadlessWrapper.lua loadBuildFromXML and Modules/Build.lua buildMode:SaveDB
-- @ 868135ae
function l6_ops.build(xml, ops)
	load_with(xml, ops)
	return saved()
end

-- As `build`, then makes the tree edit `edit` ({op = "alloc" | "dealloc" | "set_variant",
-- node_id, effect_id} or {op = "set_ascendancy", ascendancy}) as PoB's tree view, variant popup
-- and ascendancy drop-down make it, and returns the build saved.
function l6_ops.edit(xml, ops, edit)
	load_with(xml, ops)
	local make = type(edit) == "table" and EDITS[edit.op]
	if not make then
		error("unknown edit", 0)
	end
	local ok, err = pcall(make, edit)
	if not ok then
		error(format("edit (%s): %s", edit.op, tostring(err)), 0)
	end
	changed()
	runCallback("OnFrame")
	return saved()
end

return l6_ops
