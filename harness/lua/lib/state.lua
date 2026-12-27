-- State captures of trace v2 (docs/design/notes/0011-trace-v2-state.md §2, §3): the tables a
-- capture point names, encoded as pooled objects with named references.
--
-- API (`require("lib.state")`). harness/lua/test_trace.lua pins it.
--
--   state.KINDS
--     The state kinds a capture point may list besides "output", in encoding order.
--   state.pool() -> pool
--     An object pool for one trace. pool:encode() is the `objects` member of trace.json: each
--     object by id, in id order.
--   state.capture(pool, root, opts) -> members
--     The members of one capture's `state`, as lib.doc fields: { data, refs } of the plain table
--     `root`, with every reference-valued field in `refs` (flattened form, §3.4: typed path to
--     reference) instead of in `data`.
--     opts.name(t) -> string or nil names the tables that are references; opts.kinds is the set of
--     the point's kinds, which filters the fields of each ModDb and ModList layer.
--
-- Encoding (§3 of the note):
--   - A ModDb or ModList (a PoB class object), and a table whose metatable only inherits through a
--     table `__index`, is an object: { class?, data, refs, index? } pooled by content under the
--     first 16 hex digits of the sha256 of its encoding, and referenced as "object:<id>". A
--     layer leaves out PoB's class machinery (Object, _parentInit, the parent class proxies).
--   - When opts.kinds has modDB, a layer's mods are in canonical order
--     (docs/design/crosscheck.md §7.6), the order of canon.sort_mods: a ModList's array part and
--     each name's list in a ModDb's `mods`. The typed paths of references inside a mod follow the
--     sorted indices. A mod canon cannot encode, or a mod list that is not an array, raises
--     "state: <rule> at <typed path>".
--   - A table opts.name names is referenced by that name.
--   - Any other table is inlined. A table with any other metatable, a cycle, a function or a value
--     canon cannot encode raises "state: <rule> at <typed path>".
--
-- Requiring lib.state creates no globals.

local canon = require("lib.canon")
local doc = require("lib.doc")

local sha2 = require("sha2")

local concat, sort = table.concat, table.sort
local format = string.format

local state = {}

state.KINDS = { "modDB", "conditions", "multipliers", "stats", "skill" }

-- The layer field each kind keeps; a ModList keeps its array part (its mods) with modDB.
-- Behaviour reference: Classes/ModStore.lua ModStoreClass:ModStore (lines 65-71),
-- Classes/ModDB.lua ModDBClass:ModDB (lines 25-29), Classes/ModList.lua (lines 24-33) @ 868135ae
local LAYER_FIELDS = { mods = "modDB", conditions = "conditions", multipliers = "multipliers" }
local LAYER_CLASSES = { ModDB = true, ModList = true }

-- Whether the field `k` = `v` of the class object `object` is PoB's class machinery rather than
-- state: its self-reference, its parent-constructor bookkeeping, or a parent class proxy.
-- Behaviour reference: Modules/Common.lua new (lines 203-221) @ 868135ae
local function machinery(object, k, v)
	if k == "Object" or k == "_parentInit" then
		return true
	end
	local mt = type(v) == "table" and getmetatable(v)
	return type(mt) == "table" and rawget(mt, "_object") == object
end

local Pool = {}
Pool.__index = Pool

function state.pool()
	return setmetatable({ objects = {} }, Pool)
end

function Pool:put(json)
	local id = sha2.sha256(json):sub(1, 16)
	local held = self.objects[id]
	if held ~= nil and held ~= json then
		error(format("state: two objects share the id %s", id))
	end
	self.objects[id] = json
	return "object:" .. id
end

function Pool:encode()
	local ids = {}
	for id in pairs(self.objects) do
		ids[#ids + 1] = id
	end
	sort(ids)
	local members = {}
	for i, id in ipairs(ids) do
		members[i] = { id, self.objects[id] }
	end
	return doc.object(members)
end

local function path_of(keys)
	local parts = {}
	for i, k in ipairs(keys) do
		local part = canon.encode_key(k)
		if part == nil then
			error(format("state: a key of type %s has no encoding", type(k)))
		end
		parts[i] = part
	end
	return "/" .. concat(parts, "/")
end

local function fail(rule, keys)
	error(format("state: %s at %s", rule, #keys > 0 and path_of(keys) or "/"), 0)
end

-- The class name of a PoB class object, or nil.
local function class_of(t)
	local mt = getmetatable(t)
	return type(mt) == "table" and rawget(mt, "_className") or nil
end

-- The table a metatable inherits from when `__index` is its only field and a table, or nil.
local function inherited(mt)
	local k, v = next(mt)
	if k == "__index" and next(mt, k) == nil and type(v) == "table" then
		return v
	end
end

-- `mods` in canon.sort_mods order, or an error at `keys`, the path to the list.
local function canonical(mods, keys)
	local ok, sorted = pcall(canon.sort_mods, mods)
	if ok then
		return sorted
	end
	for i, mod in ipairs(mods) do
		local encoded, err = pcall(canon.encode, mod)
		if not encoded then
			keys[#keys + 1] = i
			fail("a mod canon cannot encode (" .. tostring(err) .. ")", keys)
		end
	end
	fail("a mod list that is not an array", keys)
end

-- A shallow copy of the layer `t` with its mods in canonical order; `keys` is the path to `t`.
local function canonical_layer(t, class, keys)
	local view, mods = {}, {}
	for k, v in next, t do
		view[k] = v
		if class == "ModList" and type(k) == "number" then
			mods[k] = v
		end
	end
	if class == "ModList" then
		for i, mod in ipairs(canonical(mods, keys)) do
			view[i] = mod
		end
	elseif type(view.mods) == "table" then
		local by_name = {}
		keys[#keys + 1] = "mods"
		for name, list in next, view.mods do
			keys[#keys + 1] = name
			by_name[name] = canonical(list, keys)
			keys[#keys] = nil
		end
		keys[#keys] = nil
		view.mods = by_name
	end
	return view
end

local Encoder = {}
Encoder.__index = Encoder

-- `v` as a plain value for `data`, or nil and the reference that replaces it.
function Encoder:value(v, keys, refs, base)
	local kind = type(v)
	if kind == "function" or kind == "thread" or kind == "userdata" then
		fail("a " .. kind, keys)
	elseif kind ~= "table" or canon.is_fn(v) then
		return v
	end
	local name = self.name(v)
	if name ~= nil then
		return nil, name
	end
	local mt = getmetatable(v)
	if mt ~= nil then
		local class = class_of(v)
		if LAYER_CLASSES[class] or (type(mt) == "table" and inherited(mt)) then
			return nil, self:object(v, keys)
		end
		fail("a table with an unknown metatable" .. (class and " (" .. class .. ")" or ""), keys)
	end
	return self:plain(v, keys, refs, base)
end

-- A copy of the plain table `t` without its reference-valued fields, which go to the nested table
-- `refs` under their keys from `base`.
function Encoder:plain(t, keys, refs, base, keep)
	if self.open[t] then
		fail("a cycle", keys)
	end
	self.open[t] = true
	local copy = {}
	for k, item in next, t do
		if keep == nil or keep(k, item) then
			keys[#keys + 1] = k
			local plain, ref = self:value(item, keys, refs, base)
			if ref ~= nil then
				local at = refs
				for i = base + 1, #keys - 1 do
					at[keys[i]] = at[keys[i]] or {}
					at = at[keys[i]]
				end
				at[k] = ref
			else
				copy[k] = plain
			end
			keys[#keys] = nil
		end
	end
	self.open[t] = nil
	return copy
end

-- The references in flattened form (§3.4), or the empty marker.
local function refs_json(refs)
	return next(refs) == nil and '{"$t":"empty"}' or canon.encode_flat(refs)
end

-- `{ data, refs }` of `t`, with `keep(k)` choosing its fields when given.
function Encoder:members(t, keys, keep)
	local refs = {}
	local data = self:plain(t, keys, refs, #keys, keep)
	local ok, encoded = pcall(canon.encode, data)
	if not ok then
		fail("a value canon cannot encode (" .. tostring(encoded) .. ")", keys)
	end
	return { { "data", encoded }, { "refs", refs_json(refs) } }
end

-- The reference of the table `t`: its name, or the object it pools as. A plain table is pooled
-- as { data, refs }.
function Encoder:reference(t, keys)
	local name = self.name(t)
	if name ~= nil then
		return name
	elseif getmetatable(t) == nil then
		return self.pool:put(doc.object(self:members(t, keys)))
	end
	local _, ref = self:value(t, keys)
	return ref
end

-- Pools `t`, a layer or an inheriting table, and returns its reference.
function Encoder:object(t, keys)
	local done = self.done[t]
	if done ~= nil then
		return done
	elseif self.open[t] then
		fail("a cycle", keys)
	end
	local class = class_of(t)
	local members
	if LAYER_CLASSES[class] then
		local kinds = self.kinds
		local view = t
		if kinds.modDB then
			view = canonical_layer(t, class, keys)
			self.open[t] = true
		end
		members = self:members(view, keys, function(k, v)
			if machinery(t, k, v) then
				return false
			end
			local kind = type(k) == "number" and class == "ModList" and "modDB" or LAYER_FIELDS[k]
			return kind == nil or kinds[kind]
		end)
		self.open[t] = nil
		table.insert(members, 1, { "class", doc.leaf(class) })
	else
		members = self:members(t, keys)
		self.open[t] = true
		members[#members + 1] = { "index", doc.leaf(self:reference(inherited(getmetatable(t)), keys)) }
		self.open[t] = nil
	end
	local ref = self.pool:put(doc.object(members))
	self.done[t] = ref
	return ref
end

function state.capture(pool, root, opts)
	local encoder = setmetatable({
		pool = pool, name = opts.name, kinds = opts.kinds, open = {}, done = {},
	}, Encoder)
	return encoder:members(root, {})
end

return state
