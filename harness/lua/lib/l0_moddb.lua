-- Replays one L0 ModDB case against PoB's ModDB and ModList classes and returns the finished
-- record (docs/design/crosscheck.md §8.2): the case with a typed `result` on every op that returns
-- one. Needs PoB booted (`require("boot")`). No globals, no clock and no randomness.
--
-- API (`require("lib.l0_moddb")`):
--   l0.run(case) -> record, world | nil, err
--     `case` is a plain table {id, actors, dbs, ops} in the §8.2 shape without results. The case is
--     never handed to PoB: every mod and cfg is copied first, so the record keeps the inputs as
--     written. `world` is {actors, dbs}: PoB's actor tables and stores after the last op. A Lua
--     error in any op returns nil and the message.
--   l0.redrawable(err, case) -> boolean
--     True only for PoB's known crash on a source-less mod under a cfg.source filter: one of its two
--     messages matches, `case` adds a mod without a source and queries with cfg.source. It is the one error
--     a generator may answer by drawing the case again.
--   l0.subset(case) -> "M1" | "M2"
--     "M2" when any mod, nested mods included, has a tag outside the M1 kinds or a globalLimit.
--   l0.clone(v) -> copy
--     A deep copy whose 1..n part is built by a table constructor, as PoB's own lists are, so
--     `pairs` walks it in index order. Other keys are copied in sorted order.
--   l0.f64(x) -> typed
--     {t = "f64", v = <16 lowercase hex digits of the bits>, class = finite|zero|inf|nan}.
--
-- An actor's `items` become its `itemList` and its `monsterTags` its `minionData.monsterTags`. An
-- item, and a cfg's `item`, answers `FindModifierSubstring(text, slot)` true exactly when its
-- `search` list holds "<text>@<slot>": the Item class's own search is tc-item's to match, not the
-- ModDB's. The record's `gems` holds the game id `calcLib.getGameIdFromGemName(name, true)` gives
-- for each skill name of its cfgs and transfigured SkillName tags, by lower-case name, where there
-- is one; only a case with such a tag has it.

local ffi = require("ffi")

local format, sort, unpack = string.format, table.sort, unpack

local l0 = {}

local bits = ffi.new("union { double d; uint32_t w[2]; }")

-- Spec: crosscheck.md §8.1. An f64 is its bit pattern, so -0 and NaN survive.
function l0.f64(x)
	bits.d = x
	local class = (x ~= x and "nan") or ((x == math.huge or x == -math.huge) and "inf") or (x == 0 and "zero") or "finite"
	return { t = "f64", v = format("%08x%08x", bits.w[1], bits.w[0]), class = class }
end

local function key_less(a, b)
	local ta, tb = type(a), type(b)
	if ta ~= tb then
		return ta == "number"
	end
	return a < b
end

function l0.clone(v)
	if type(v) ~= "table" then
		return v
	end
	local n, items = #v, {}
	for i = 1, n do
		items[i] = l0.clone(v[i])
	end
	local out = { unpack(items, 1, n) }
	local rest = {}
	for k in pairs(v) do
		if not (type(k) == "number" and k >= 1 and k <= n and k == math.floor(k)) then
			rest[#rest + 1] = k
		end
	end
	sort(rest, key_less)
	for _, k in ipairs(rest) do
		out[k] = l0.clone(v[k])
	end
	return out
end

-- Tag kinds that M1 evaluates (PLAN M1-08); every other kind, and any globalLimit, is M2.
local M1_TAGS = {
	Condition = true, ActorCondition = true, Multiplier = true, MultiplierThreshold = true,
	PerStat = true, PercentStat = true, StatThreshold = true,
}

local function mod_is_m2(mod)
	for _, tag in ipairs(mod) do
		if not M1_TAGS[tag.type] or tag.globalLimit ~= nil then
			return true
		end
	end
	return type(mod.value) == "table" and type(mod.value.mod) == "table" and mod_is_m2(mod.value.mod)
end

function l0.subset(case)
	for _, op in ipairs(case.ops) do
		for _, mod in ipairs(op.mods or { op.mod }) do
			if mod_is_m2(mod) then
				return "M2"
			end
		end
	end
	return "M1"
end

-- The two messages of the known source crash: indexing the nil source, and, in Tabulate,
-- getSourceType refusing a mod without one.
-- Behaviour reference: Classes/ModList.lua SumInternal, Classes/ModDB.lua TabulateInternal,
-- Modules/ModTools.lua getSourceType @ 868135ae
local SOURCE_CRASH = { "attempt to index field 'source' %(a nil value%)", "Modifier is missing its source%." }

local function is_source_crash(err)
	if type(err) ~= "string" then
		return false
	end
	for _, pattern in ipairs(SOURCE_CRASH) do
		if err:find(pattern) then
			return true
		end
	end
	return false
end

-- Spec: crosscheck.md §8.2 (errors). Every other error is a bug and must fail the run.
function l0.redrawable(err, case)
	if not is_source_crash(err) then
		return false
	end
	local sourceless, filtered = false, false
	for _, op in ipairs(case.ops) do
		for _, mod in ipairs(op.mods or { op.mod }) do
			sourceless = sourceless or mod.source == nil
		end
		filtered = filtered or (op.cfg ~= nil and op.cfg.source ~= nil)
	end
	return sourceless and filtered
end

-- Results ----------------------------------------------------------------------------------------

-- The input `div` of every tag with a divVar, keyed by the tag table PoB holds. EvalMod overwrites
-- tag.div from divVar before each use, so the written value is never observable in a result, and
-- recorded mods show the input value (§8.2).
-- Behaviour reference: Classes/ModStore.lua EvalMod @ 0ed218c5
local input_div = setmetatable({}, { __mode = "k" })

local function remember_divs(mod)
	for _, tag in ipairs(mod) do
		if type(tag) == "table" and tag.divVar ~= nil then
			input_div[tag] = { div = tag.div }
		end
	end
	return mod
end

-- A copy of an input mod for PoB to own.
local function pob_mod(mod)
	return remember_divs(l0.clone(mod))
end

-- A mod as PoB holds it, minus the `converted` mark that ConvertMod sets on ModDB entries; the
-- mark is returned separately.
-- Behaviour reference: Classes/ModDB.lua ConvertModInternal @ 0ed218c5
local function snapshot_mod(mod)
	local copy = l0.clone(mod)
	for i, tag in ipairs(mod) do
		local input = input_div[tag]
		if input then
			copy[i].div = input.div
		end
	end
	local converted = copy.converted
	copy.converted = nil
	return copy, converted
end

-- Spec: crosscheck.md §8.2. Scalars are typed tuples; a table is its canonical nested form.
local function typed(v)
	local kind = type(v)
	if kind == "number" then
		return l0.f64(v)
	elseif kind == "boolean" then
		return { t = "bool", v = v }
	elseif kind == "nil" then
		return { t = "nil" }
	elseif kind == "string" then
		return { t = "str", v = v }
	elseif kind == "table" then
		return { t = "table", v = l0.clone(v) }
	end
	error("l0_moddb: cannot record a " .. kind .. " result")
end

local function typed_list(list)
	local out = {}
	for i, v in ipairs(list) do
		out[i] = typed(v)
	end
	return { t = "list", v = out }
end

local function typed_tabulate(rows)
	local out = {}
	for i, row in ipairs(rows) do
		local mod, converted = snapshot_mod(row.mod)
		out[i] = { value = typed(row.value), mod = mod, converted = converted }
	end
	return { t = "tabulate", v = out }
end

-- World ------------------------------------------------------------------------------------------

-- Spec: crosscheck.md §8.2 (items). The fake behind Item:FindModifierSubstring.
local Item = {}
Item.__index = Item

function Item:FindModifierSubstring(text, slot)
	for _, key in ipairs(self.search or {}) do
		if key == text .. "@" .. slot then
			return true
		end
	end
	return false
end

local function as_item(spec)
	return spec and setmetatable(spec, Item)
end

local function sorted_keys(t)
	local keys = {}
	for k in pairs(t) do
		keys[#keys + 1] = k
	end
	sort(keys)
	return keys
end

-- Builds the actor tables and their DBs. A root DB gets its actor's table; a child inherits its
-- parent's, as ModStore's constructor does.
local function build_world(case)
	local actors, dbs = {}, {}
	for _, name in ipairs(sorted_keys(case.actors)) do
		local spec = case.actors[name]
		actors[name] = { output = {} }
		if spec.items then
			actors[name].itemList = {}
			for _, slot in ipairs(sorted_keys(spec.items)) do
				actors[name].itemList[slot] = as_item(l0.clone(spec.items[slot]))
			end
		end
		if spec.monsterTags then
			actors[name].minionData = { monsterTags = l0.clone(spec.monsterTags) }
		end
	end
	for _, name in ipairs(sorted_keys(case.actors)) do
		for _, link in ipairs(sorted_keys(case.actors[name].links or {})) do
			actors[name][link] = assert(actors[case.actors[name].links[link]], "unknown linked actor")
		end
	end
	local function make(id)
		if dbs[id] then
			return dbs[id]
		end
		local spec = assert(case.dbs[id], "unknown db " .. id)
		local parent = spec.parent and make(spec.parent)
		local db = new(spec.class)
		db = db[spec.class](db, parent)
		if parent then
			assert(case.dbs[spec.parent].actor == spec.actor, "a child db must share its parent's actor")
		else
			db.actor = actors[spec.actor]
		end
		dbs[id] = db
		return db
	end
	for _, id in ipairs(sorted_keys(case.dbs)) do
		make(id)
	end
	for _, name in ipairs(sorted_keys(case.actors)) do
		actors[name].modDB = assert(dbs[case.actors[name].modDB], "unknown modDB")
	end
	return actors, dbs
end

-- Spec: crosscheck.md §8.2 (actor_lookup). The same rule as the tags' actor lookup.
-- Behaviour reference: Classes/ModStore.lua getActor @ 0ed218c5
local function lookup(db, link)
	local actor = db.actor
	if link == "player" then
		actor = actor.player or (actor.parent and actor.parent.player) or (actor.enemy and actor.enemy.player)
	else
		actor = actor[link]
	end
	return assert(actor and actor.modDB, "actor_lookup through a missing link")
end

local QUERIES = {
	Sum = function(db, op, cfg)
		return typed(db:Sum(op.type, cfg, unpack(op.names)))
	end,
	More = function(db, op, cfg)
		return typed(db:More(cfg, unpack(op.names)))
	end,
	Flag = function(db, op, cfg)
		return typed(db:Flag(cfg, unpack(op.names)))
	end,
	Override = function(db, op, cfg)
		return typed(db:Override(cfg, unpack(op.names)))
	end,
	List = function(db, op, cfg)
		return typed_list(db:List(cfg, unpack(op.names)))
	end,
	Tabulate = function(db, op, cfg)
		return typed_tabulate(db:Tabulate(op.type, cfg, unpack(op.names)))
	end,
	Max = function(db, op, cfg)
		return typed(db:Max(cfg, unpack(op.names)))
	end,
	HasMod = function(db, op, cfg)
		return typed(db:HasMod(op.type, cfg, unpack(op.names)))
	end,
	GetCondition = function(db, op, cfg)
		return typed(db:GetCondition(op.names[1], cfg, op.noMod))
	end,
	GetMultiplier = function(db, op, cfg)
		return typed(db:GetMultiplier(op.names[1], cfg, op.noMod))
	end,
	GetStat = function(db, op, cfg)
		return typed(db:GetStat(op.names[1], cfg))
	end,
	EvalMod = function(db, op, cfg)
		return typed(db:EvalMod(pob_mod(op.mod), cfg))
	end,
	CalcVal = function(db, op, cfg)
		return typed(calcLib.val(db, op.names[1], cfg))
	end,
	CalcMod = function(db, op, cfg)
		return typed(calcLib.mod(db, cfg, unpack(op.names)))
	end,
}

-- Each mutation returns a typed result, or nil for none. ReplaceMod and ConvertMod report whether
-- an existing mod matched; when none did, the mod is added to `db` as PoB's wrappers do.
-- ScaleAddMod returns the mod it stored.
-- Behaviour reference: Classes/ModStore.lua ReplaceMod, ConvertMod @ 0ed218c5
local MUTATIONS = {
	NewMod = function(db, op)
		db:AddMod(pob_mod(op.mod))
	end,
	AddList = function(db, op)
		local mods = {}
		for i, mod in ipairs(op.mods) do
			mods[i] = pob_mod(mod)
		end
		db:AddList(mods)
	end,
	AddDB = function(db, op, dbs)
		db:AddDB(assert(dbs[op.from], "unknown db"))
	end,
	ReplaceMod = function(db, op)
		local mod = pob_mod(op.mod)
		local replaced = db:ReplaceModInternal(mod)
		if not replaced then
			db:AddMod(mod)
		end
		return typed(replaced)
	end,
	ConvertMod = function(db, op)
		local mod = pob_mod(op.mod)
		local converted = db:ConvertModInternal(op.old_name, mod)
		if not converted then
			db:AddMod(mod)
		end
		return typed(converted)
	end,
	ScaleAddMod = function(db, op)
		db:ScaleAddMod(pob_mod(op.mod), op.scale, op.roundToNearest)
		-- A ModDB appends to the name's bucket, a ModList to itself.
		local stored = db.mods and db.mods[op.mod.name] or db
		return { t = "mod", v = (snapshot_mod(remember_divs(stored[#stored]))) }
	end,
	SetCondition = function(db, op)
		db.conditions[op.var] = op.value
	end,
	SetMultiplier = function(db, op)
		db.multipliers[op.var] = op.value
	end,
}

local function apply(op, actors, dbs)
	if op.op == "SetStat" then
		assert(actors[op.actor], "unknown actor").output[op.stat] = op.value
		return nil
	end
	local db = assert(dbs[op.db], "unknown db")
	if op.op == "query" then
		if op.actor_lookup then
			db = lookup(db, op.actor_lookup)
		end
		local cfg = op.cfg and l0.clone(op.cfg)
		if cfg then
			cfg.item = as_item(cfg.item)
		end
		return assert(QUERIES[op.fn], "unknown query")(db, op, cfg)
	end
	return assert(MUTATIONS[op.op], "unknown op")(db, op, dbs)
end

-- Every skill name a cfg or an includeTransfigured SkillName tag of `case` names, nested mods
-- included; nil without such a tag.
local function skill_names(case)
	local names, transfigured = {}, false
	local function from_mod(mod)
		for _, tag in ipairs(mod) do
			if tag.type == "SkillName" and tag.includeTransfigured then
				transfigured = true
				for _, name in ipairs(tag.skillNameList or { tag.skillName }) do
					names[#names + 1] = name
				end
			end
		end
		if type(mod.value) == "table" and type(mod.value.mod) == "table" then
			from_mod(mod.value.mod)
		end
	end
	for _, op in ipairs(case.ops) do
		for _, mod in ipairs(op.mods or { op.mod }) do
			from_mod(mod)
		end
		names[#names + 1] = op.cfg and op.cfg.skillName
		names[#names + 1] = op.cfg and op.cfg.summonSkillName
	end
	return transfigured and names or nil
end

-- Spec: crosscheck.md §8.2 (gems). Nil when no name has a game id.
-- Behaviour reference: Modules/CalcTools.lua calcLib.getGameIdFromGemName @ 868135ae
local function gem_ids(case)
	local ids
	for _, name in pairs(skill_names(case) or {}) do
		local id = calcLib.getGameIdFromGemName(name, true)
		if id then
			ids = ids or {}
			ids[name:lower()] = id
		end
	end
	return ids
end

local function run(case)
	local actors, dbs = build_world(case)
	local record = l0.clone(case)
	record.subset = l0.subset(case)
	record.gems = gem_ids(case)
	for i, op in ipairs(case.ops) do
		local result = apply(op, actors, dbs)
		if result ~= nil then
			record.ops[i].result = result
		end
	end
	return record, { actors = actors, dbs = dbs }
end

function l0.run(case)
	local ok, record, world = pcall(run, case)
	if not ok then
		return nil, tostring(record)
	end
	return record, world
end

return l0
