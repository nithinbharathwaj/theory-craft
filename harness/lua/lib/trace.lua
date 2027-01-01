-- Runtime trace of PoB's calculation (docs/design/crosscheck.md §7.1, §7.2):
-- `require("lib.trace")`, after `boot`. It records every write to the actors' output tables, the
-- calls PoB makes through the `calcs` table, and capture instances at call entry and exit.
--
-- API:
--   trace.new(calcs, points) -> session
--     `calcs` is PoB's calcs table (build.calcsTab.calcs). `points` lists the capture points as
--     meta/capture_points.toml (schema capture-points.v1) gives them: `call` points
--     { id = "defence.exit", kind = "call", fn = "calcs.defence", when = "entry" | "exit",
--     state = { "output" } }, and `line` points { id, kind = "line",
--     file = "Modules/CalcOffence.lua", line = 2847, fingerprint = <sha256>, when = "entry",
--     locals = { "pass" }, hand = "pass", state = { "output" } }. `state` lists "output" first,
--     then any of lib.state's KINDS once each; a point with more than output is an injection
--     point, whose captures carry `state`. Anything else is an error. A line point whose
--     fingerprint (trace.fingerprint) does not match the source is disabled and listed in
--     session.disabled.
--   session:install()    wraps the entry points of trace.ENTRY_POINTS in `calcs`, and sets the
--                        line hook when a line point is enabled.
--   session:uninstall()  restores `calcs`, the line hook, the actor tables and their output
--                        fields, checks that no write bypassed a proxy, and stops recording.
--   trace.fingerprint(path, line) -> string or nil
--     The sha256 of lines line-2..line+2 of the file at `path`, each with its line feed; nil if
--     the file cannot be read or has fewer lines.
--   session:check_complete()
--     Raises an error unless replaying the recorded writes rebuilds every traced output exactly,
--     or if an enabled line point's file never ran a function, or a function holding its line
--     returned from a later line without the hook taking the line.
--   trace.statement_problem(text, line) -> string or nil
--     Why a line point at `line` of the source `text` would not be taken once per pass: a loop
--     header, a function defined on the line, or a statement spanning lines. trace.new refuses
--     such points.
--   trace.check_valid(traced, untraced)
--     Raises an error unless the two encodings of a run's outputs are equal byte for byte.
--   session:encode(input, points_sha256) -> string
--     trace.json for `input` = { id, level, sha256 }: schema trace.v1, or trace.v2 with the
--     injection points' `state` and the `objects` pool when any point captures state.
--     `points_sha256`, when given, is the sha256 of the capture points the session ran with, as
--     staged JSON.
--
-- How it works:
--   - An actor's `output` field becomes virtual: env.player and env.enemy get a metatable when
--     calcs.initEnv returns, so `actor.output = {}` in calcs.perform stores a proxy instead. A
--     proxy is an empty table whose metatable reads from and writes to the real table, its
--     shadow, and records each write with its writer and the writing function's definition site
--     (debug.getinfo, both fixed positions in PoB's source). Every alias of the output
--     (`local output = actor.output`, `pass.output`, `cfg.skillStats`) is the proxy itself.
--   - Nested record tables (RECORDS: MainHand, OffHand, Minion) are proxied when read; any other
--     table value is a value, recorded whole when it is written.
--   - A proxy is invisible to indexing and assignment only. LuaJIT at the pin has no __pairs or
--     __len, so `pairs`, `next`, `#`, `ipairs`, `rawget`, `rawset` and `table.*` see an empty
--     table. PoB never applies them to a proxied table (§7.1); the validity and completeness
--     checks below catch it if it ever does.
--   - The shadows never hold a proxy, so after uninstall the outputs are PoB's plain tables. A
--     proxy that PoB stored elsewhere (cfg.skillStats) keeps passing reads and writes through.
--   - With a line point, install turns the JIT off and flushes the compiled code until uninstall:
--     compiled code does not call the hook.
--   - A line point is a debug.sethook line hook, taken before its line runs, inside the innermost
--     traced call, whose actor, skill and pass it takes. Its listed locals are read with
--     debug.getlocal, and a missing one fails the trace. `hand` names the local holding the
--     offence pass, whose label gives the hand: "Main Hand" is MainHand, "Off Hand" OffHand, and
--     "Skill" (a pass of no weapon) none. A line capture ends the segment, as a call does.
--     LuaJIT reports a line again after a Lua call or metamethod on it returns mid-line; the hook
--     takes a line once until its function moves to another line.
--   - An injection point's capture also encodes, with lib.state (note 0011 §2, §3), per kind: the
--     env actors' ModDb layers (modDB, conditions, multipliers), the other actors' flattened
--     outputs (stats), the call's skill (skill: flags, cfg, data, ModList and per hand its weapon
--     data and cfg) and a line point's listed locals. The env, its actors, the outputs and the
--     game data's skills and gems are references by name.
--
-- Requiring lib.trace creates no globals.

local canon = require("lib.canon")
local doc = require("lib.doc")
local output_identity = require("lib.output_identity")
local state_lib = require("lib.state")

local sha2 = require("sha2")

local format = string.format
local concat = table.concat
local getinfo = debug.getinfo
local getlocal = debug.getlocal

local trace = {}

-- The `calcs` functions that are wrapped. `pass` marks a driver: the calls it makes, directly or
-- not, belong to that pass. `env`, `mode`, `actor` and `skill` name the argument holding each
-- (`mode` falls back to env.mode); `returns_env` means the first result is the env. `makes_env`:
-- the returned env's actors are instrumented. `needs_env`: the env must come from `makes_env`.
-- `owns_outputs`: the outputs created during the call belong to it, and no other call of that kind
-- may write them while it runs.
-- Behaviour reference: Modules/Calcs.lua calcs.buildOutput, calcs.calcFullDPS,
-- calcs.buildActiveSkill; Modules/CalcPerform.lua calcs.perform @ 0ed218c5
trace.ENTRY_POINTS = {
	{ fn = "buildOutput", pass = "main", mode = 2, returns_env = true },
	{ fn = "calcFullDPS", pass = "fulldps", mode = 2 },
	{ fn = "buildActiveSkill", pass = "skill", env = 1, mode = 2, skill = 3 },
	{ fn = "initEnv", mode = 2, returns_env = true, makes_env = true },
	{ fn = "perform", env = 1, needs_env = true, owns_outputs = true },
	{ fn = "defence", env = 1, actor = 2 },
	{ fn = "buildDefenceEstimations", env = 1, actor = 2 },
	{ fn = "triggers", env = 1, actor = 2 },
	{ fn = "offence", env = 1, actor = 2, skill = 3 },
}

-- Output keys whose table values are nested output records, and so are proxied too.
-- Behaviour reference: Modules/CalcOffence.lua calcs.offence (output.MainHand, output.OffHand);
-- Modules/CalcPerform.lua calcs.perform (output.Minion) @ 0ed218c5
local RECORDS = { MainHand = true, OffHand = true, Minion = true }

-- A record under the player's output that is another actor's output (golden.json §5.1).
local ACTOR_RECORDS = { Minion = "minion" }

-- The env actors in capture order.
local ACTORS = { "player", "enemy", "minion" }

local Session = {}
Session.__index = Session

-- Proxies ----------------------------------------------------------------------------------------

-- Per proxy: shadow, root, keys (the raw keys from the root) and actor.
local proxies = setmetatable({}, { __mode = "k" })

local function is_proxy(v)
	return proxies[v] ~= nil
end

local function unwrap(v)
	local state = proxies[v]
	return state and state.shadow or v
end

-- A copy of a written value as it is now, for the replay. Proxies are read through.
local function snapshot(v, open)
	v = unwrap(v)
	if type(v) ~= "table" or canon.is_fn(v) then
		return v
	end
	open = open or {}
	assert(not open[v], "trace: an output value contains itself")
	open[v] = true
	local copy = {}
	for k, item in next, v do
		copy[k] = snapshot(item, open)
	end
	open[v] = nil
	return copy
end

-- The file of a getinfo result's source, relative to PoB's src/.
local function source_file(source)
	return (source:gsub("^@", ""):gsub("^/pob/src/", ""):gsub("^%./", ""))
end

-- "<file relative to PoB src/>:<line>" for a getinfo result's source and `line`.
local function site(info, line)
	return source_file(info.source) .. ":" .. line
end

local proxy_meta = {}

-- The proxy over `shadow` at `keys` below `root`, made once per shadow table.
function Session:proxy(shadow, root, keys)
	local existing = self.proxy_of[shadow]
	if existing then
		return existing
	end
	local actor = root.actor
	local first = keys[1]
	if actor == "player" and ACTOR_RECORDS[first] then
		actor = ACTOR_RECORDS[first]
	end
	local p = setmetatable({}, proxy_meta)
	proxies[p] = { session = self, shadow = shadow, root = root, keys = keys, actor = actor }
	self.proxy_of[shadow] = p
	self.all_proxies[#self.all_proxies + 1] = p
	return p
end

function proxy_meta.__index(p, k)
	local state = proxies[p]
	local v = state.shadow[k]
	if type(v) ~= "table" then
		return v
	end
	local existing = state.session.proxy_of[v]
	if existing then
		return existing
	end
	if RECORDS[k] then
		local keys = { unpack(state.keys) }
		keys[#keys + 1] = k
		return state.session:proxy(v, state.root, keys)
	end
	return v
end

function proxy_meta.__newindex(p, k, v)
	local state = proxies[p]
	local session = state.session
	if session.recording then
		session:record_write(state, k, v, getinfo(2, "Sl"))
	end
	state.shadow[k] = unwrap(v)
end

-- Writes and calls ------------------------------------------------------------------------------

-- The path of key `k` of the table at `state`, relative to its actor's output.
local function path_of(state, k)
	local parts = {}
	local from = state.actor == state.root.actor and 1 or 2
	for i = from, #state.keys do
		parts[#parts + 1] = canon.encode_key(state.keys[i])
	end
	local last = canon.encode_key(k)
	if not last then
		error(format("trace: output key of type %s has no typed path", type(k)))
	end
	parts[#parts + 1] = last
	return "/" .. concat(parts, "/")
end

-- The innermost running call that owns outputs (calcs.perform), or nil.
function Session:output_owner()
	for i = #self.stack, 1, -1 do
		if self.stack[i].spec.owns_outputs then
			return self.stack[i]
		end
	end
end

function Session:record_write(state, k, v, info)
	local frame = self.stack[#self.stack]
	local root = state.root
	local owner = self:output_owner()
	if owner and owner ~= root.owner then
		error(format("trace: a write of %s %s from inside another calcs.perform", state.actor, path_of(state, k)))
	end
	local write = {
		segment = self.segment,
		index = #self.writes + 1,
		call_seq = frame and frame.seq,
		actor = state.actor,
		path = path_of(state, k),
		class = type(unwrap(v)),
		writer = site(info, info.currentline),
		["function"] = site(info, info.linedefined),
	}
	self.writes[#self.writes + 1] = write
	local keys = { unpack(state.keys) }
	keys[#keys + 1] = k
	self:check_segment_order(root, keys)
	-- A table value is copied when its segment closes, so filling it before the next call
	-- (`output.X = output.X or {}` then table.insert) is part of the write.
	local value = unwrap(v)
	if state.actor == "player" and #keys == 1 then
		value = output_identity.project(k, value)
	end
	local entry = { keys = keys, value = value }
	if type(entry.value) == "table" and not canon.is_fn(entry.value) then
		self.open_values[#self.open_values + 1] = entry
	end
	root.log[#root.log + 1] = entry
	local pending = root.pending[state.actor] or {}
	root.pending[state.actor] = pending
	pending[#pending + 1] = write
end

-- Ends the current segment: snapshots the table values written in it.
function Session:close_segment()
	for _, entry in ipairs(self.open_values) do
		entry.value = snapshot(entry.value)
	end
	self.open_values = {}
	self.segment = self.segment + 1
end

-- The trace lists a segment's writes by actor and path (§7.2), which is faithful only if no write
-- replaces a table whose contents the same segment wrote before.
function Session:check_segment_order(root, keys)
	if self.order_segment ~= self.segment then
		self.order_segment, self.order_paths = self.segment, {}
	end
	local parts = { root.id }
	for i, key in ipairs(keys) do
		parts[i + 1] = canon.encode_key(key)
	end
	local path = concat(parts, "/")
	local prefix = path .. "/"
	for earlier in next, self.order_paths do
		if earlier:sub(1, #prefix) == prefix then
			error(format("trace: a write of %s replaces values written earlier in the same segment",
				concat(parts, "/", 2)))
		end
	end
	self.order_paths[path] = true
end

-- Actors ----------------------------------------------------------------------------------------

-- The proxy for a table just assigned to an actor's `output`: a new root, or `v` itself when it is
-- already a proxy or nil. A new output must be empty, so every value in it is a recorded write.
function Session:root_proxy(v, label)
	if v == nil or is_proxy(v) then
		return v
	end
	if type(v) ~= "table" or next(v) ~= nil then
		error(format("trace: %s output assigned a %s that is not an empty table", label, type(v)))
	end
	local root = { id = #self.roots + 1, actor = label, shadow = v, log = {}, pending = {},
		owner = self:output_owner() }
	self.roots[#self.roots + 1] = root
	return self:proxy(v, root, {})
end

-- Makes `actor.output` virtual: reading it gives the current proxy, assigning it makes one.
function Session:instrument_actor(actor, label)
	if self.actor_slot[actor] then
		return
	end
	if getmetatable(actor) ~= nil or rawget(actor, "output") ~= nil then
		error(format("trace: the %s actor already has a metatable or an output", label))
	end
	local slot = { label = label }
	self.actor_slot[actor] = slot
	self.actors[#self.actors + 1] = actor
	local session = self
	setmetatable(actor, {
		__index = function(_, k)
			if k == "output" then
				return slot.proxy
			end
		end,
		__newindex = function(t, k, v)
			if k == "output" then
				slot.proxy = session:root_proxy(v, label)
			else
				rawset(t, k, v)
			end
		end,
	})
end

-- Behaviour reference: Modules/CalcSetup.lua calcs.initEnv (env.player, env.enemy) @ 0ed218c5
function Session:instrument_env(env)
	if not self.env_seen[env] then
		self.env_seen[env] = true
		self.envs[#self.envs + 1] = env
	end
	self:instrument_actor(env.player, "player")
	self:instrument_actor(env.enemy, "enemy")
end

-- "player", "enemy" or "minion": which actor of `env` the table `actor` is.
local function actor_label(env, actor)
	for _, label in ipairs(ACTORS) do
		if env[label] ~= nil and env[label] == actor then
			return label
		end
	end
	error("trace: a call's actor is none of the env's actors")
end

local function skill_id(skill)
	if skill == nil then
		return nil
	end
	local effect = skill.activeEffect
	local id = effect and effect.grantedEffect and effect.grantedEffect.id
	if type(id) ~= "string" then
		error("trace: an active skill has no granted effect id")
	end
	return id
end

-- Captures --------------------------------------------------------------------------------------

local function key_part(v)
	return v == nil and "-" or tostring(v)
end

-- The flattened output of `label` in `env` (without the records of other actors), or nil if the
-- actor has no output.
local function actor_output(env, label)
	local actor = env[label]
	local output = actor and actor.output
	if output == nil then
		return nil, nil
	end
	local state = proxies[output]
	if not state then
		error(format("trace: the %s output is not traced", label))
	end
	local view = {}
	for k, v in next, state.shadow do
		if label ~= "player" then
			view[k] = v
		elseif not ACTOR_RECORDS[k] then
			view[k] = output_identity.project(k, v)
		end
	end
	return next(view) == nil and '{"$t":"empty"}' or canon.encode_flat(view), state.root
end

-- The name of each table a state capture refers to instead of encoding: the env, its actors, the
-- outputs (and their records) and the game data's skills and gems (note 0011 §3).
function Session:names(env)
	local names = { [env] = "env" }
	for _, label in ipairs(ACTORS) do
		if env[label] ~= nil then
			names[env[label]] = "actor:" .. label
		end
	end
	local data = env.data
	if data ~= nil then
		local by_data = self.data_names[data]
		if by_data == nil then
			by_data = { [data] = "data" }
			for id, skill in pairs(data.skills or {}) do
				by_data[skill] = "skill:" .. id
			end
			for id, gem in pairs(data.gems or {}) do
				by_data[gem] = "gem:" .. id
			end
			self.data_names[data] = by_data
		end
		setmetatable(names, { __index = by_data })
	end
	return function(t)
		local proxy = proxies[t]
		if proxy then
			return "output:" .. proxy.actor .. (#proxy.keys > 0 and "/" .. concat(proxy.keys, "/") or "")
		end
		return names[t]
	end
end

-- A local without the `breakdown` field PoB's offence passes hold, its display breakdown
-- (functions and text), not calculation state: a pass, or a list of passes.
-- Behaviour reference: Modules/CalcOffence.lua calcs.offence (lines 2694-2700, 2736-2748) @ 868135ae
local function without_breakdown(value)
	if type(value) ~= "table" or getmetatable(value) ~= nil then
		return value
	end
	local pass = rawget(value, "breakdown") ~= nil
	if not pass and rawget(value, 1) == nil then
		return value
	end
	local copy = {}
	for k, v in next, value do
		if not pass then
			copy[k] = type(k) == "number" and without_breakdown(v) or v
		elseif k ~= "breakdown" then
			copy[k] = v
		end
	end
	return copy
end

local function supports_of(list)
	local supports = {}
	for i, support in ipairs(list or {}) do
		supports[i] = { skill = support.grantedEffect, gem = support.gemData, level = support.level, quality = support.quality }
	end
	return supports
end

local function weapon_hand(data, cfg, range)
	if data ~= nil or cfg ~= nil or range ~= nil then
		return { data = data, cfg = cfg, range = range }
	end
end

-- The config inputs Modules/CalcOffence.lua reads. Of the other env tables it reads, the item
-- ModDB's multipliers are captured and the party members are excluded (see env_inputs).
-- Behaviour reference: Modules/CalcOffence.lua (lines 831, 1288-1365, 1485, 1959, 2092, 2933,
-- 3314, 3820, 3978-3981, 4467-4469, 4594, 4872-4879, 5945, 6012, 6127) @ 868135ae
local OFFENCE_INPUTS = {
	"ailmentMode", "ChanceToIgnoreEnemyPhysicalDamageReductionMode", "cooldownMode", "EEIgnoreHitDamage",
	"enemyIsBoss", "enemyLevel", "multiplierPvpTvalueOverride", "physMode", "PvpScaling", "repeatMode",
	"ruthlessSupportMode", "TotemsSummoned", "enemyPhysicalResist", "enemyLightningResist", "enemyColdResist",
	"enemyFireResist", "enemyChaosResist",
}

-- The number of mods in a ModDB's own lists.
local function mod_count(db)
	local n = 0
	for _, list in pairs(db and db.mods or {}) do
		n = n + #list
	end
	return n
end

-- The env inputs offence reads: the config inputs it reads, the enemy level, class, calc mode,
-- the keystones added and the item ModDB's multipliers (the flask scaling, :911-915). The party
-- members' ModDB and output (read by calcResistForType, :835-836) are not captured: the engine
-- has no party model, so only their mod count is, which a checkpoint refuses unless it is 0.
-- Behaviour reference: Modules/CalcOffence.lua (lines 462, 681, 2129-2147, 2561-2562, 2671-2711,
-- 2922-2933, 3602-3678, 3819, 4029-4206, 4442, 5077-5137, 5294-5318, 5714, 5923-5945,
-- 6349-6470, 835-836, 911-915); Modules/CalcPerform.lua (line 1429); Classes/ModDB.lua (lines
-- 27-36) @ 868135ae
local function env_inputs(env)
	local config = {}
	for _, name in ipairs(OFFENCE_INPUTS) do
		config[name] = env.configInput[name]
	end
	return {
		configInput = config, enemyLevel = env.enemyLevel, classId = env.classId, mode = env.mode,
		mode_buffs = env.mode_buffs, mode_combat = env.mode_combat, mode_effective = env.mode_effective,
		keystonesAdded = env.keystonesAdded, itemMultipliers = env.itemModDB and env.itemModDB.multipliers,
		partyMods = mod_count(env.partyMembers and env.partyMembers.modDB),
	}
end

-- The tables of the capture's kinds, as the plain table state_lib.capture encodes: the actors'
-- layers, the skill with its supports and weapons, the env inputs offence reads and the locals.
-- Behaviour reference: Modules/CalcOffence.lua calcs.offence (lines 670-686, 709-720, 940-958,
-- 978-994, 1660-1666, 2666-2750, 4363-4364, 4801); Modules/CalcActiveSkill.lua (lines
-- 704-725); Modules/CalcSetup.lua (lines 2187-2220) @ 868135ae
local function state_root(kinds, frame, env, label, locals)
	local root = {}
	if kinds.modDB or kinds.conditions or kinds.multipliers then
		root.layers = {}
		for _, actor in ipairs(ACTORS) do
			if env[actor] ~= nil then
				root.layers[actor] = env[actor].modDB
			end
		end
	end
	local skill = frame.skill_table
	if kinds.skill then
		root.env = env_inputs(env)
	end
	if kinds.skill and skill ~= nil then
		local actor = env[label]
		local effect = skill.activeEffect
		local set = env.mode == "CALCS" and effect.statSetCalcs or effect.statSet
		root.skill = {
			flags = set and set.skillFlags, cfg = skill.skillCfg, data = skill.skillData, level = effect.level,
			supports = supports_of(skill.supportList),
			modList = skill.skillModList, weapons = {
				MainHand = weapon_hand(actor.weaponData1, skill.weapon1Cfg, actor.weaponRange1),
				OffHand = weapon_hand(actor.weaponData2, skill.weapon2Cfg, actor.weaponRange2),
			},
		}
	end
	if locals ~= nil then
		root.locals = {}
		for name, value in pairs(locals) do
			root.locals[name] = without_breakdown(value)
		end
	end
	return root
end

-- The `state` member of a capture of `label` at a point with state kinds.
function Session:capture_state(kinds, frame, env, label, locals)
	local root = state_root(kinds, frame, env, label, locals)
	local ok, members = pcall(state_lib.capture, self.pool, root, { name = self:names(env), kinds = kinds })
	if not ok then
		error(format("trace: the state of %s at calcs.%s: %s", label, frame.spec.fn, tostring(members)))
	end
	if kinds.stats then
		local stats = {}
		for _, other in ipairs(ACTORS) do
			if other ~= label then
				local output = actor_output(env, other)
				if output ~= nil then
					stats[#stats + 1] = { other, output }
				end
			end
		end
		members[#members + 1] = { "stats", doc.object(stats) }
	end
	return doc.object(members)
end

function Session:capture_actor(point, frame, env, label, hand, locals)
	local output, root = actor_output(env, label)
	local key = concat({ point.id, label, key_part(frame.skill), key_part(hand), frame.pass }, "|")
	local occurrence = (self.occurrences[key] or 0) + 1
	self.occurrences[key] = occurrence
	local instance = key .. "|" .. occurrence
	self.captures[#self.captures + 1] = {
		point = point.id, actor = label, skill = frame.skill, hand = hand, pass = frame.pass,
		occurrence = occurrence, call_seq = frame.seq, output = output,
		state = point.kinds and self:capture_state(point.kinds, frame, env, label, locals),
	}
	local pending = root and root.pending[label]
	if pending then
		for _, write in ipairs(pending) do
			write.instance = instance
		end
		root.pending[label] = nil
	end
	return self.captures[#self.captures]
end

-- A call point yields one instance for the call's actor, or, for a call without one, one per env
-- actor that has an output at that moment.
function Session:capture(frame, when, env)
	local points = self.points_at[frame.spec.fn .. "." .. when]
	if not points or env == nil then
		return
	end
	for _, point in ipairs(points) do
		if frame.actor then
			self:capture_actor(point, frame, env, frame.actor)
		else
			for _, label in ipairs(ACTORS) do
				if env[label] ~= nil and env[label].output ~= nil then
					self:capture_actor(point, frame, env, label)
				end
			end
		end
	end
end

-- The hand of an offence pass by its label; "Skill" is the pass of a skill with no weapon.
-- Behaviour reference: Modules/CalcOffence.lua calcs.offence (passList, lines 2667-2750) @ 868135ae
local HANDS = { ["Main Hand"] = "MainHand", ["Off Hand"] = "OffHand", Skill = false }

-- Every named local active at stack `level` (as debug.getlocal counts it from the caller), by
-- name; an inner local shadows an outer one of the same name.
local function locals_at(level)
	local found = {}
	local i = 1
	while true do
		local name, value = getlocal(level + 1, i)
		if name == nil then
			return found
		end
		if name:sub(1, 1) ~= "(" then
			found[name] = { value = value }
		end
		i = i + 1
	end
end

-- Takes the line points `points` of one source line, run by the function at stack `level`.
function Session:capture_line(points, level)
	local frame = self.stack[#self.stack]
	local found = locals_at(level + 1)
	self:close_segment()
	for _, point in ipairs(points) do
		if not frame or not frame.actor then
			error(format("trace: line point %s ran outside every traced call with an actor", point.id))
		end
		local locals = {}
		for _, name in ipairs(point.locals) do
			local slot = found[name]
			if slot == nil then
				error(format("trace: line point %s finds no local %s at %s:%d", point.id, name, point.file,
					point.line))
			end
			locals[name] = slot.value
		end
		local hand
		if point.hand then
			local pass = locals[point.hand]
			local label = type(pass) == "table" and pass.label
			hand = HANDS[label]
			if hand == nil then
				error(format("trace: line point %s: local %s is no offence pass", point.id, point.hand))
			end
			hand = hand or nil
		end
		point.hits = point.hits + 1
		self:capture_actor(point, frame, frame.env, frame.actor, hand, locals)
	end
end

-- The hook of an install with line points. Line events take the points of their line; call
-- events note which line points' files ran, and return events which points' functions returned
-- from a later line, for check_lines. LuaJIT reports a line again when a Lua function or
-- metamethod called from it returns before the line's last instruction: after taking a line, the
-- hook ignores that line in the same function until the function reports another line.
function Session:line_hook()
	local by_line, by_file, session = self.line_points, self.lines_by_file, self
	local files = {}
	local function file_of(source)
		local file = files[source]
		if file == nil then
			file = source_file(source)
			files[source] = file
		end
		return file
	end
	local taken_fn, taken_line
	return function(event, line)
		if event == "line" then
			if taken_fn ~= nil and getinfo(2, "f").func == taken_fn then
				if line == taken_line then
					return
				end
				taken_fn, taken_line = nil, nil
			end
			local at = by_line[line]
			if at == nil then
				return
			end
			local points = at[file_of(getinfo(2, "S").source)]
			if points then
				session:capture_line(points, 2)
				taken_fn, taken_line = getinfo(2, "f").func, line
			end
		elseif event == "return" then
			local info = getinfo(2, "Sl")
			local points = by_file[file_of(info.source)]
			if points then
				for _, point in ipairs(points) do
					if info.linedefined <= point.line and point.line < info.currentline then
						point.reached = true
					end
				end
			end
		else
			local file = file_of(getinfo(2, "S").source)
			if by_file[file] then
				session.files_run[file] = true
			end
		end
	end
end

-- Raises an error for an enabled line point whose file never ran a function, or whose function
-- returned from a later line without its line being hooked: a line hook can miss lines (compiled
-- code, a wrong file), and a missing capture must not pass silently. A function that returns
-- before the line (calcs.offence of a disabled skill) does not count.
function Session:check_lines()
	for file, points in pairs(self.lines_by_file) do
		for _, point in ipairs(points) do
			if not self.files_run[file] then
				error(format("trace: line point %s: no function of %s ran", point.id, file))
			elseif point.reached and point.hits == 0 then
				error(format("trace: line point %s: a function holding %s:%d ran past it, but the line hook "
					.. "never reached that line", point.id, file, point.line))
			end
		end
	end
end

-- Calls -----------------------------------------------------------------------------------------

local function arg(n, ...)
	if n then
		return (select(n, ...))
	end
end

function Session:enter(spec, ...)
	local env = arg(spec.env, ...)
	local parent = self.stack[#self.stack]
	local actor = arg(spec.actor, ...)
	if spec.needs_env and not self.actor_slot[env.player] then
		error(format("trace: calcs.%s on an env that the traced calcs.initEnv did not return", spec.fn))
	end
	local skill
	if spec.skill then
		skill = arg(spec.skill, ...)
	elseif actor then
		skill = actor.mainSkill
	elseif env then
		skill = env.player.mainSkill
	end
	self.seq = self.seq + 1
	self:close_segment()
	local frame = {
		spec = spec, env = env, seq = self.seq, depth = #self.stack,
		actor = actor and actor_label(env, actor),
		skill = skill_id(skill), skill_table = skill,
		mode = arg(spec.mode, ...) or env and env.mode,
		pass = spec.pass or parent and parent.pass or "none",
	}
	self.calls[#self.calls + 1] = frame
	self.stack[#self.stack + 1] = frame
	self:capture(frame, "entry", env)
	return frame
end

function Session:leave(frame, ...)
	if self.stack[#self.stack] ~= frame then
		error(format("trace: a call inside calcs.%s raised an error that was caught", frame.spec.fn))
	end
	local env = frame.env
	if frame.spec.returns_env then
		env = (...)
		if frame.spec.makes_env then
			self:instrument_env(env)
		end
	end
	self:capture(frame, "exit", env)
	self.stack[#self.stack] = nil
	self:close_segment()
	return ...
end

-- Session ---------------------------------------------------------------------------------------

function trace.fingerprint(path, line)
	local f = io.open(path, "rb")
	if not f then
		return nil
	end
	local text = f:read("*a")
	f:close()
	local parts, n, pos = {}, 0, 1
	while n < line + 2 do
		local nl = text:find("\n", pos, true)
		if not nl then
			return nil
		end
		n = n + 1
		if n >= line - 2 then
			parts[#parts + 1] = text:sub(pos, nl)
		end
		pos = nl + 1
	end
	return sha2.sha256(concat(parts))
end

-- One source line without its strings and comment, strings kept as empty quotes; nil when the
-- line opens a long bracket, which this does not read.
local function code_of(text)
	local out, i, n = {}, 1, #text
	while i <= n do
		local c = text:sub(i, i)
		if text:find("^%[=*%[", i) or text:find("^%-%-%[=*%[", i) then
			return nil
		elseif c == "-" and text:sub(i + 1, i + 1) == "-" then
			break
		elseif c == '"' or c == "'" then
			local j = i + 1
			while j <= n and text:sub(j, j) ~= c do
				j = j + (text:sub(j, j) == "\\" and 2 or 1)
			end
			out[#out + 1] = c .. c
			i = j + 1
		else
			out[#out + 1] = c
			i = i + 1
		end
	end
	return concat(out)
end

-- Whether code ends in a way that continues the statement on the next line.
local function continues(code)
	return code:match("[,%(%{%[=<>~%+%-%*/%%%^%.]%s*$") ~= nil
		or code:match("%f[%w_]and%s*$") ~= nil or code:match("%f[%w_]or%s*$") ~= nil
		or code:match("%f[%w_]not%s*$") ~= nil
end

-- Whether code begins by continuing the statement of the line before.
local function continued(code)
	return code:match("^%s*[%)%}%]%.,=<>~%+%*/%%%^]") ~= nil
		or code:match("^%s*and%f[^%w_]") ~= nil or code:match("^%s*or%f[^%w_]") ~= nil
		or code:match("^%s*then%f[^%w_]") ~= nil or code:match("^%s*do%f[^%w_]") ~= nil
end

-- The bracket depth after `code`, from `depth` before it. A function body starts at depth 0,
-- even inside a call's brackets, and the depth outside comes back at its `end`; `blocks` is the
-- stack of open blocks, each with the depth to restore or false.
local function scan_depth(code, depth, blocks)
	local i, n = 1, #code
	while i <= n do
		local word = code:match("^[%a_][%w_]*", i)
		if word then
			if word == "function" then
				blocks[#blocks + 1] = depth
				depth = 0
			elseif word == "if" or word == "do" or word == "repeat" then
				blocks[#blocks + 1] = false
			elseif (word == "end" or word == "until") and #blocks > 0 then
				local outside = table.remove(blocks)
				if outside then
					depth = outside
				end
			end
			i = i + #word
		else
			local c = code:sub(i, i)
			if c == "(" or c == "{" or c == "[" then
				depth = depth + 1
			elseif c == ")" or c == "}" or c == "]" then
				depth = depth - 1
			end
			i = i + 1
		end
	end
	return depth
end

-- Why the hook cannot take line `line` of `text` once per pass, or nil if it can. LuaJIT reports
-- a statement spanning lines again on its first line when the call runs, a loop header once per
-- iteration and once more at the end, and every line of a function defined on the line; so a
-- point must be on a one-line statement that is no loop header and defines no function.
function trace.statement_problem(text, line)
	local depth, previous, codes, n, blocks = 0, "", {}, 0, {}
	for raw in (text .. "\n"):gmatch("([^\n]*)\n") do
		n = n + 1
		local code = code_of(raw)
		if code == nil then
			return "a long bracket opens on or before it"
		end
		codes[n] = { code = code, depth = depth, after = previous }
		depth = scan_depth(code, depth, blocks)
		if code:match("%S") then
			previous = code
		end
		if n > line then
			break
		end
	end
	local here, next_line = codes[line], codes[line + 1]
	if here == nil then
		return "the file has no such line"
	end
	local code = here.code
	if code:match("%f[%w_]for%f[^%w_]") or code:match("%f[%w_]while%f[^%w_]")
		or code:match("%f[%w_]repeat%f[^%w_]") or code:match("%f[%w_]until%f[^%w_]") then
		return "it holds a loop header"
	elseif code:match("%f[%w_]function%f[^%w_]") then
		return "it defines a function"
	elseif here.depth ~= 0 or continues(here.after) or continued(code) then
		return "it continues a statement of an earlier line"
	elseif (next_line and next_line.depth ~= 0) or continues(code)
		or (next_line and continued(next_line.code)) then
		return "its statement continues on the next line"
	end
	return nil
end

-- Checks a point's common fields and that it captures `output` only.
local STATE_KINDS = {}
for _, kind in ipairs(state_lib.KINDS) do
	STATE_KINDS[kind] = true
end

-- Checks a point's `when` and `state`; returns the set of its state kinds besides output, or nil
-- when it captures output only.
local function check_point(point, id)
	if point.when ~= "entry" and point.when ~= "exit" then
		error(format("trace: capture point %s has no entry or exit", id))
	elseif type(point.state) ~= "table" or point.state[1] ~= "output" then
		error(format("trace: capture point %s does not capture output first", id))
	end
	local kinds, n = {}, 0
	for i = 2, #point.state do
		local kind = point.state[i]
		if not STATE_KINDS[kind] or kinds[kind] then
			error(format("trace: capture point %s lists the state %s, unknown or twice", id, tostring(kind)))
		end
		kinds[kind], n = true, n + 1
	end
	return n > 0 and kinds or nil
end

-- Checks a line point; returns it in the form the hook reads, or nil if its fingerprint does not
-- match the source.
local function line_point(point, id, kinds)
	if point.when ~= "entry" then
		error(format("trace: line point %s is not taken at entry, before its line runs", id))
	elseif type(point.file) ~= "string" or type(point.line) ~= "number" or point.line < 3
		or point.line % 1 ~= 0 then
		error(format("trace: line point %s has no file, or no line from 3 on", id))
	elseif type(point.fingerprint) ~= "string" or not point.fingerprint:match("^%x+$")
		or #point.fingerprint ~= 64 then
		error(format("trace: line point %s has no sha256 fingerprint", id))
	end
	local locals = point.locals or {}
	local listed = {}
	for _, name in ipairs(locals) do
		listed[name] = true
	end
	if point.hand ~= nil and not listed[point.hand] then
		error(format("trace: line point %s takes its hand from %s, which it does not list as a local",
			id, tostring(point.hand)))
	end
	local actual = trace.fingerprint(point.file, point.line)
	if actual == nil then
		error(format("trace: line point %s: %s has no lines %d to %d", id, point.file, point.line - 2,
			point.line + 2))
	elseif actual ~= point.fingerprint:lower() then
		io.stderr:write(format("trace: line point %s is disabled: %s:%d has fingerprint %s\n", id,
			point.file, point.line, actual))
		return nil
	end
	local f = assert(io.open(point.file, "rb"))
	local problem = trace.statement_problem(f:read("*a"), point.line)
	f:close()
	if problem then
		error(format("trace: line point %s cannot be taken once per pass at %s:%d: %s", id, point.file,
			point.line, problem))
	end
	return {
		id = id, file = point.file, line = point.line, locals = locals, hand = point.hand, kinds = kinds,
		hits = 0,
	}
end

function trace.new(calcs, points)
	local self = setmetatable({
		calcs = calcs, points_at = {}, line_points = {}, lines_by_file = {}, files_run = {},
		has_lines = false, disabled = {},
		originals = {}, wrappers = {}, open_values = {},
		proxy_of = setmetatable({}, { __mode = "k" }), all_proxies = {}, roots = {},
		actor_slot = {}, actors = {}, env_seen = {}, envs = {},
		stack = {}, seq = 0, segment = 0, calls = {}, writes = {}, captures = {}, occurrences = {},
		recording = false, has_state = false, pool = state_lib.pool(), data_names = {},
	}, Session)
	local wrapped, ids = {}, {}
	for _, spec in ipairs(trace.ENTRY_POINTS) do
		wrapped["calcs." .. spec.fn] = spec.fn
	end
	for _, point in ipairs(points) do
		local id = tostring(point.id)
		if ids[id] then
			error(format("trace: capture point %s is listed twice", id))
		end
		ids[id] = true
		local kinds = check_point(point, id)
		self.has_state = self.has_state or kinds ~= nil
		if point.kind == "call" then
			local fn = wrapped[point.fn]
			if not fn then
				error(format("trace: capture point %s names %s, which is not a traced call", id, tostring(point.fn)))
			end
			local at = fn .. "." .. point.when
			self.points_at[at] = self.points_at[at] or {}
			table.insert(self.points_at[at], { id = id, kinds = kinds })
		elseif point.kind == "line" then
			local line = line_point(point, id, kinds)
			if line then
				local at = self.line_points[line.line] or {}
				self.line_points[line.line] = at
				at[line.file] = at[line.file] or {}
				table.insert(at[line.file], line)
				self.lines_by_file[line.file] = self.lines_by_file[line.file] or {}
				table.insert(self.lines_by_file[line.file], line)
				self.has_lines = true
			else
				self.disabled[#self.disabled + 1] = id
			end
		else
			error(format("trace: capture point %s is a %s point, neither call nor line", id, tostring(point.kind)))
		end
	end
	return self
end

function Session:install()
	assert(not self.recording, "trace: install called twice")
	for _, spec in ipairs(trace.ENTRY_POINTS) do
		local original = self.calcs[spec.fn]
		if type(original) ~= "function" then
			error("trace: calcs." .. spec.fn .. " is not a function")
		end
		local session = self
		local wrapper = function(...)
			return session:leave(session:enter(spec, ...), original(...))
		end
		self.originals[spec.fn], self.wrappers[spec.fn] = original, wrapper
		self.calcs[spec.fn] = wrapper
	end
	if self.has_lines then
		if debug.gethook() ~= nil then
			error("trace: another debug hook is set")
		end
		-- LuaJIT runs compiled traces without calling the hook, so the line points need the
		-- interpreter: drop the compiled code and compile no more until uninstall.
		self.jit_was_on = jit.status()
		jit.off()
		jit.flush()
		debug.sethook(self:line_hook(), "clr")
	end
	self.recording = true
end

-- A proxy's own table must stay empty: anything in it bypassed __newindex (rawset, table.insert).
local function check_empty(p)
	local k = next(p)
	if k ~= nil then
		local state = proxies[p]
		error(format("trace: a raw write of key %s bypassed the %s output proxy at %s", tostring(k),
			state.actor, "/" .. concat(state.keys, "/")))
	end
end

function Session:uninstall()
	assert(self.recording, "trace: uninstall without install")
	self.recording = false
	if self.has_lines then
		debug.sethook()
		if self.jit_was_on then
			jit.on()
		end
	end
	self:close_segment()
	for _, spec in ipairs(trace.ENTRY_POINTS) do
		if self.calcs[spec.fn] ~= self.wrappers[spec.fn] then
			error("trace: calcs." .. spec.fn .. " was replaced while traced")
		end
		self.calcs[spec.fn] = self.originals[spec.fn]
	end
	for _, actor in ipairs(self.actors) do
		local slot = self.actor_slot[actor]
		setmetatable(actor, nil)
		rawset(actor, "output", unwrap(slot.proxy))
	end
	-- Minion actors are plain tables that PoB may reuse across envs (accelerate.skills).
	local function unwrap_minion(minion)
		if minion ~= nil and is_proxy(rawget(minion, "output")) then
			rawset(minion, "output", unwrap(rawget(minion, "output")))
		end
	end
	for _, env in ipairs(self.envs) do
		unwrap_minion(env.minion)
		for _, skill in ipairs(env.player.activeSkillList or {}) do
			unwrap_minion(skill.minion)
		end
	end
	for _, p in ipairs(self.all_proxies) do
		check_empty(p)
	end
end

-- Completeness ----------------------------------------------------------------------------------

-- Replays a root's recorded writes, in order, into a fresh table.
local function replay(root)
	local out = {}
	for _, entry in ipairs(root.log) do
		local t = out
		for i = 1, #entry.keys - 1 do
			t = t[entry.keys[i]]
			if type(t) ~= "table" then
				error("trace: a recorded write lies under a value that is not a table")
			end
		end
		t[entry.keys[#entry.keys]] = snapshot(entry.value)
	end
	return out
end

-- A root's output as golden.json encodes it: the player's top-level values projected.
local function projected(root)
	if root.actor ~= "player" then
		return root.shadow
	end
	local view = {}
	for k, v in next, root.shadow do
		view[k] = output_identity.project(k, v)
	end
	return view
end

-- Every write has a writer and a call, and each traced output is exactly what its recorded writes
-- build: a write that bypassed the proxies, or a table value changed in place after it was
-- written, makes the replay differ.
-- The bytes of `a` around the first byte where it differs from `b`, and that byte's offset.
local function first_difference(a, b)
	local at = 1
	while a:byte(at) == b:byte(at) do
		at = at + 1
	end
	return a:sub(math.max(1, at - 40), at + 40), at
end

function Session:check_complete()
	assert(not self.recording, "trace: check_complete before uninstall")
	self:check_lines()
	for _, write in ipairs(self.writes) do
		if write.call_seq == nil or write.writer == nil then
			error(format("trace: the write of %s %s is not attributed", write.actor, write.path))
		end
	end
	for _, root in ipairs(self.roots) do
		local want, got = canon.encode(projected(root)), canon.encode(replay(root))
		if want ~= got then
			error(format("trace: the %s output holds a value no recorded write explains, near %q",
				root.actor, (first_difference(want, got))))
		end
	end
end

-- Validity (§7.1): the traced run's encoded outputs must equal the untraced ones byte for byte.
function trace.check_valid(traced, untraced)
	if traced ~= untraced then
		local near, at = first_difference(traced, untraced)
		error(format("trace: the traced outputs differ from the untraced ones at byte %d: %q", at, near))
	end
end

-- Encoding --------------------------------------------------------------------------------------

local leaf, object = doc.leaf, doc.object

local function call_json(c)
	return object({
		{ "seq", leaf(c.seq) }, { "fn", leaf("calcs." .. c.spec.fn) }, { "actor", leaf(c.actor) },
		{ "skill", leaf(c.skill) }, { "mode", leaf(c.mode) }, { "pass", leaf(c.pass) },
		{ "depth", leaf(c.depth) },
	})
end

local function write_json(w)
	return object({
		{ "call_seq", leaf(w.call_seq) }, { "actor", leaf(w.actor) }, { "path", leaf(w.path) },
		{ "class", leaf(w.class) }, { "writer", leaf(w.writer) }, { "function", leaf(w["function"]) },
		{ "instance", leaf(w.instance) },
	})
end

local function capture_json(c)
	local members = {
		{ "point", leaf(c.point) }, { "actor", leaf(c.actor) }, { "skill", leaf(c.skill) },
		{ "hand", leaf(c.hand) }, { "pass", leaf(c.pass) }, { "occurrence", leaf(c.occurrence) },
		{ "call_seq", leaf(c.call_seq) }, { "output", c.output or "null" },
	}
	if c.state then
		members[#members + 1] = { "state", c.state }
	end
	return object(members)
end

local ACTOR_ORDER = {}
for i, label in ipairs(ACTORS) do
	ACTOR_ORDER[label] = i
end

-- Spec: crosscheck.md §7.2. Segments in order; within one, by actor and path; writes to one path
-- in execution order. PoB writes some keys in pairs() order, which changes between processes
-- (§15), so the order between keys of one segment is not reproducible.
local function write_order(a, b)
	if a.segment ~= b.segment then
		return a.segment < b.segment
	elseif a.actor ~= b.actor then
		return ACTOR_ORDER[a.actor] < ACTOR_ORDER[b.actor]
	elseif a.path ~= b.path then
		return a.path < b.path
	end
	return a.index < b.index
end

-- Spec: crosscheck.md §7.2
function Session:encode(input, points_sha256)
	assert(not self.recording, "trace: encode before uninstall")
	local writes = {}
	for i, write in ipairs(self.writes) do
		writes[i] = write
	end
	table.sort(writes, write_order)
	local members = {
		{ "schema", leaf(self.has_state and "trace.v2" or "trace.v1") },
		{ "input", object({
			{ "id", leaf(input.id) }, { "level", leaf(input.level) }, { "sha256", leaf(input.sha256) },
		}) },
	}
	if points_sha256 then
		members[#members + 1] = { "capture_points", leaf(points_sha256) }
	end
	members[#members + 1] = { "calls", doc.array(self.calls, call_json) }
	members[#members + 1] = { "writes", doc.array(writes, write_json) }
	members[#members + 1] = { "captures", doc.array(self.captures, capture_json) }
	if self.has_state then
		members[#members + 1] = { "objects", self.pool:encode() }
	end
	return object(members)
end

trace.is_proxy = is_proxy

return trace
