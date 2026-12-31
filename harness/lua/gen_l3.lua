-- L3 item corpus v1 (PLAN M2-27; docs/design/crosscheck.md §8.3).
-- `gen_l3.lua /in/L4.jsonl /in/L3/paste.jsonl` records how PoB parses item text and emits through lib/emit.lua under .cache/harness/gen_l3/:
--   items/NNN.jsonl  one record per item and variant selection, in id order, in parts of at most
--                  32 MiB (PART_BYTES) that stay under the harness's 64 MiB per-file cap
--   summary.json   counts of records by source, of lines by section, of unparsed lines and of
--                  pasted texts without a base
--   parse.jsonl    the oracle parse table of the records: PoB's answer for every line the Item
--                  class handed modLib.parseMod while they were built, {extra, line, mods},
--                  ascending by line, as data/<pin>/oracle/parse holds them
--
-- The items are those of PoB's unique and rare databases, built as Main.lua's loadItemDBs builds
-- them, the items of the active L4 fixtures, and the pasted item texts of the committed paste
-- corpus (the game's copied item text, its advanced form, and PoB's own spec texts). Each unique is recorded once per variant
-- selection: every variant, alternate variant, version, variant group option and base variant,
-- each with the other selections at their defaults; an item with versions and independent
-- variants is recorded once per pair. A selection's text is the item's BuildRaw with that
-- selection, the form a saved build holds; a fixture item's text is its `raw`, and a pasted text is
-- read as the Items tab reads a paste. A pasted text PoB finds no base for is recorded with
-- `parsed` null and no lines.
--
-- A record is {"armourData","id","lines","parsed","raw","weaponData"}: `raw` the text, `parsed`
-- the item fields PoB's ParseRaw read from it, `lines` the mod lines its selections include, in
-- BuildModList's section order, with the mods BuildModList left on each, and
-- `armourData`/`weaponData` what BuildModList computed for slot 1. A line no selection of the
-- record includes appears in the records whose selections do. Ids are "unique:<name>",
-- "rare:<name>", "fixture:<fixture id>#<n>" or "paste:<paste id>", a
-- unique's followed by "#<selection>" (for example "unique:The Anvil#v3").

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path, paste_path = arg[1], arg[2]

require("boot")
local canon = require("lib.canon")
local doc = require("lib.doc")
local emit = require("lib.emit")
local pob_value = require("lib.pob_value")

local format = string.format
local leaf, object = doc.leaf, doc.object
local plain, sorted_keys = pob_value.plain, pob_value.sorted_keys

local OUT = ".cache/harness/gen_l3/"
local PART_BYTES = 32 * 1024 * 1024
-- Behaviour reference: Classes/Item.lua ItemClass:BuildModList, section order @ 868135ae
local SECTIONS = {
	{ "enchant", "enchantModLines" },
	{ "rune", "runeModLines" },
	{ "classRequirement", "classRequirementModLines" },
	{ "implicit", "implicitModLines" },
	{ "explicit", "explicitModLines" },
}
-- The alternate variant slots, by the suffix of their item fields.
local ALT_SLOTS = { "", "2", "3", "4", "5" }

-- The oracle parse table: PoB's answer for every line the Item class hands modLib.parseMod while
-- the records are built, as data/<pin>/oracle/parse holds them (ADR-0002 §5), so `tc-item` can
-- answer its mod lines in oracle mode. Each answer is encoded when first given, before PoB's
-- item code changes the mods.
local answers = {}
local parse_mod = modLib.parseMod
modLib.parseMod = function(line, ...)
	local mods, extra = parse_mod(line, ...)
	if answers[line] == nil then
		answers[line] = canon.encode({ extra = extra, line = line, mods = mods and plain(mods, "parse") })
	end
	return mods, extra
end

local summary = { no_base = 0, records = {}, sections = {}, unparsed = 0 }
local function count(t, key)
	t[key] = (t[key] or 0) + 1
end

-- The line flags ParseRaw reads from `{flag}` tags and ` (flag)` suffixes, plus `bonded`, which
-- UpdateRunes sets: ParseRaw's upvalue `lineFlags`.
local line_flags = (function()
	local parse_raw = new("Item").ParseRaw
	for i = 1, math.huge do
		local name, value = debug.getupvalue(parse_raw, i)
		if name == nil then
			error("gen_l3: ParseRaw has no upvalue lineFlags")
		elseif name == "lineFlags" then
			local flags = sorted_keys(value)
			table.insert(flags, "bonded")
			table.sort(flags)
			return flags
		end
	end
end)()

-- The sorted ids of an id set such as a mod line's variantList, or null.
local function id_list(set)
	return set and doc.array(sorted_keys(set), leaf) or "null"
end

-- A canonical encoding of a PoB value, or null.
local function value(v, key)
	if v == nil then
		return "null"
	end
	return canon.encode(plain(v, key))
end

local function array(list, encode)
	return list and doc.array(list, encode) or "null"
end

local function sorted_object(fields)
	table.sort(fields, function(a, b)
		return a[1] < b[1]
	end)
	return object(fields)
end

local function affix(a)
	return object({
		{ "fractured", leaf(a.fractured == true) },
		{ "modId", leaf(a.modId) },
		{ "range", value(a.range, "affix") },
	})
end

-- The selected variant of each variant group, as an object keyed by group id.
local function group_selections(item)
	local fields = {}
	for _, group in ipairs(sorted_keys(item.variantGroupSelections)) do
		fields[#fields + 1] = { tostring(group), leaf(item.variantGroupSelections[group]) }
	end
	return sorted_object(fields)
end

-- The item fields ParseRaw reads from the text, before any mod parsing.
local function parsed(item)
	local fields = {
		{ "base", leaf(item.base and item.base.id) },
		{ "baseList", array(item.baseList, leaf) },
		{ "baseName", leaf(item.baseName) },
		{ "classRestriction", leaf(item.classRestriction) },
		{ "crafted", leaf(item.crafted == true) },
		{ "itemLevel", leaf(item.itemLevel) },
		{ "itemSocketCount", leaf(item.itemSocketCount) },
		{ "jewelRadiusLabel", leaf(item.jewelRadiusLabel) },
		{ "jewelSocketCount", leaf(item.jewelSocketCount) },
		{ "league", leaf(item.league) },
		{ "limit", leaf(item.limit) },
		{ "name", leaf(item.name) },
		{ "namePrefix", leaf(item.namePrefix) },
		{ "nameSuffix", leaf(item.nameSuffix) },
		{ "prefixes", doc.array(item.prefixes, affix) },
		{ "quality", leaf(item.quality) },
		{ "rarity", leaf(item.rarity) },
		{ "runes", doc.array(item.runes, leaf) },
		{ "selectedBase", leaf(item.baseList and item.selectedBase) },
		{ "selectedVersion", leaf(item.selectedVersion) },
		{ "suffixes", doc.array(item.suffixes, affix) },
		{ "title", leaf(item.title) },
		{ "variant", leaf(item.variantList and item.variant) },
		{ "variantGroupSelections", item:HasVariantGroups() and group_selections(item) or "null" },
		{ "variantList", array(item.variantList, leaf) },
		{ "versionList", array(item.versionList, leaf) },
	}
	for _, flag in ipairs({ "corrupted", "doubleCorrupted", "desecrated", "fractured", "mirrored", "mutated", "sanctified" }) do
		fields[#fields + 1] = { flag, leaf(item[flag] == true) }
	end
	for _, slot in ipairs(ALT_SLOTS) do
		local selected = item["hasAltVariant" .. slot] and item["variantAlt" .. slot]
		fields[#fields + 1] = { "variantAlt" .. slot, leaf(selected or nil) }
	end
	return sorted_object(fields)
end

-- A mod as its line's parse gave it, without the source BuildModList set, which names the item.
local function unsourced(mod, key)
	local copy = plain(mod, key)
	copy.source = nil
	return copy
end

local function mod_line(section, line, key)
	local flags = {}
	for _, flag in ipairs(line_flags) do
		if line[flag] then
			flags[#flags + 1] = flag
		end
	end
	count(summary.sections, section)
	if line.modList == nil or line.extra then
		summary.unparsed = summary.unparsed + 1
	end
	return object({
		{ "bases", id_list(line.baseVariantList) },
		{ "extra", leaf(line.extra) },
		{ "flags", doc.array(flags, leaf) },
		{ "groups", id_list(line.variantGroupList) },
		{ "line", leaf(line.line) },
		{ "mods", array(line.modList, function(mod)
			return canon.encode(unsourced(mod, key))
		end) },
		{ "range", leaf(line.range) },
		{ "section", leaf(section) },
		{ "tags", doc.array(line.modTags or {}, leaf) },
		{ "variants", id_list(line.variantList) },
		{ "versions", id_list(line.versionList) },
	})
end

-- The record of `raw`, parsed as a saved build's item is parsed.
-- Behaviour reference: Classes/Item.lua ItemClass:ParseRaw, BuildModList @ 868135ae
local function record(id, raw)
	local item = new("Item"):Item(raw)
	if not item.base then
		assert(id:match("^paste:"), "gen_l3: PoB found no base for " .. id)
		summary.no_base = summary.no_base + 1
		return object({
			{ "armourData", "null" },
			{ "id", leaf(id) },
			{ "lines", "[]" },
			{ "parsed", "null" },
			{ "raw", leaf(raw) },
			{ "weaponData", "null" },
		}) .. "\n"
	end
	local lines = {}
	for _, section in ipairs(SECTIONS) do
		for _, line in ipairs(item[section[2]]) do
			if item:CheckModLineVariant(line) then
				lines[#lines + 1] = mod_line(section[1], line, id)
			end
		end
	end
	return object({
		{ "armourData", value(item.armourData, id .. "/armourData") },
		{ "id", leaf(id) },
		{ "lines", "[" .. table.concat(lines, ",") .. "]" },
		{ "parsed", parsed(item) },
		{ "raw", leaf(raw) },
		{ "weaponData", value(item.weaponData and item.weaponData[1], id .. "/weaponData") },
	}) .. "\n"
end

-- A unique or rare as Main.lua's loadItemDBs builds it, or nil when PoB knows no base for it.
-- Behaviour reference: Modules/Main.lua main:Init loadItemDBs @ 868135ae
local function db_item(raw, rarity)
	local item = new("Item"):Item(raw, rarity, true)
	if not item.base then
		return nil
	end
	if rarity == "UNIQUE" then
		itemLib.addRuneforgingBaseVariants(item)
	elseif item.crafted then
		if item.base.implicit and #item.implicitModLines == 0 then
			local index = 1
			for line in item.base.implicit:gmatch("[^\n]+") do
				table.insert(item.implicitModLines, {
					line = line,
					modTags = item.base.implicitModTypes and item.base.implicitModTypes[index] or {},
				})
				index = index + 1
			end
		end
		item:Craft()
	end
	return item
end

-- The variant selections of `item`: { suffix, apply } pairs, `apply` setting the selection on a
-- fresh copy. Selection fields as ItemsTab's variant controls set them.
-- Behaviour reference: Classes/ItemsTab.lua ItemsTabClass:SelectDisplayItemVariant @ 868135ae
local function selections(item)
	local out = {}
	local function add(suffix, apply)
		out[#out + 1] = { suffix = suffix, apply = apply }
	end
	for b = 1, #(item.baseList or {}) do
		add(format("base%d", b), function(copy)
			copy.selectedBase = b
		end)
	end
	if item:UsesVersionedOrGroupedVariants() then
		for s = 1, #(item.versionList or {}) do
			if item:HasIndependentVariants() then
				for v = 1, #item.variantList do
					add(format("ver%d.v%d", s, v), function(copy)
						copy.selectedVersion, copy.variant = s, v
					end)
				end
			else
				add(format("ver%d", s), function(copy)
					copy.selectedVersion = s
					copy:NormaliseVariantSelections()
				end)
			end
		end
		for _, group in ipairs(sorted_keys(item.variantGroups)) do
			for _, v in ipairs(item:GetVariantGroupOptions(group, false)) do
				add(format("g%d.v%d", group, v), function(copy)
					copy.variantGroupSelections[group] = v
					copy:NormaliseVariantSelections()
				end)
			end
		end
	elseif item.variantList then
		for v = 1, #item.variantList do
			add(format("v%d", v), function(copy)
				copy.variant = v
			end)
		end
		for k, slot in ipairs(ALT_SLOTS) do
			if item["hasAltVariant" .. slot] then
				for v = 1, #item.variantList do
					add(format("alt%d.v%d", k, v), function(copy)
						copy["variantAlt" .. slot] = v
					end)
				end
			end
		end
	end
	return out
end

local records = {}
local function add_record(id, raw, source)
	assert(not records[id], "gen_l3: duplicate id " .. id)
	records[id] = record(id, raw)
	count(summary.records, source)
end

-- The item's text as BuildRaw writes it, with its base lines in name order: BuildRaw writes them
-- in `pairs` order over base names, which LuaJIT's seeded string hashing varies between runs.
local function build_raw(item)
	local names = sorted_keys(item.baseLines or {})
	local ordered = {}
	for i, name in ipairs(names) do
		ordered[i] = item.baseLines[name]
	end
	item.baseLines = ordered
	return item:BuildRaw()
end

-- Every selection of a database item, each selection's text recorded once.
local function add_db_item(prefix, raw, rarity, source)
	local item = db_item(raw, rarity)
	if not item then
		return
	end
	local id = prefix .. item.name
	local choices = selections(item)
	if #choices == 0 then
		add_record(id, build_raw(item), source)
		return
	end
	local seen = {}
	for _, choice in ipairs(choices) do
		local copy = db_item(raw, rarity)
		choice.apply(copy)
		local text = build_raw(copy)
		if not seen[text] then
			seen[text] = true
			add_record(id .. "#" .. choice.suffix, text, source)
		end
	end
end

for _, kind in ipairs(sorted_keys(data.uniques)) do
	local list = data.uniques[kind]
	for _, i in ipairs(sorted_keys(list)) do
		add_db_item("unique:", list[i], "UNIQUE", "unique")
	end
end
for _, i in ipairs(sorted_keys(data.rares)) do
	add_db_item("rare:", data.rares[i], "RARE", "rare")
end

-- Fixtures: each item's raw text as the fixture gives it.
local staged = assert(io.open(assert(staged_path, "usage: gen_l3.lua /in/L4.jsonl"), "rb"))
for text in staged:lines() do
	local fixture = canon.decode(text).fixture
	for i, item in ipairs(fixture.items or {}) do
		add_record(format("fixture:%s#%d", fixture.id, i), item.raw, "fixture")
	end
end
staged:close()

-- Pasted texts: each read as ItemsTab's CreateDisplayItemFromRaw reads a paste.
-- Behaviour reference: Classes/ItemsTab.lua ItemsTabClass:CreateDisplayItemFromRaw @ 868135ae
local usage = "usage: gen_l3.lua /in/L4.jsonl /in/L3/paste.jsonl"
local pastes = assert(io.open(assert(paste_path, usage), "rb"))
for text in pastes:lines() do
	local paste = canon.decode(text)
	add_record("paste:" .. paste.id, paste.text, "paste")
end
pastes:close()

local ids = sorted_keys(records)
local parts, part, part_bytes = {}, {}, 0
for _, id in ipairs(ids) do
	local line = records[id]
	if #part > 0 and part_bytes + #line > PART_BYTES then
		parts[#parts + 1], part, part_bytes = part, {}, 0
	end
	part[#part + 1] = line
	part_bytes = part_bytes + #line
end
parts[#parts + 1] = part
summary.total = #ids
for n, lines in ipairs(parts) do
	emit.file(format("%sitems/%03d.jsonl", OUT, n), table.concat(lines))
end
emit.file(OUT .. "summary.json", canon.encode(summary) .. "\n")
local parsed_lines = {}
for i, line in ipairs(sorted_keys(answers)) do
	parsed_lines[i] = answers[line] .. "\n"
end
emit.file(OUT .. "parse.jsonl", table.concat(parsed_lines))
emit.finish()
io.stderr:write(format("gen_l3: %d records, %d unparsed lines\n", #ids, summary.unparsed))
