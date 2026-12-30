-- The build golden files (docs/design/crosscheck.md §5) of an L4 fixture: `require("lib.golden_build")`
-- after `boot`. Used by golden.lua and oracle.lua, which must give the same bytes, and by trace.lua,
-- whose traced golden.json must equal the untraced one. Requiring it creates no globals.

local canon = require("lib.canon")
local doc = require("lib.doc")
local output_identity = require("lib.output_identity")
local pob_value = require("lib.pob_value")
local scenario = require("scenario")
local sha2 = require("sha2")

local leaf, object = doc.leaf, doc.object

local golden_build = {}

local function actor(output)
	if output == nil then
		return "null"
	end
	return object({ { "output", canon.encode_flat(output) } })
end

-- The player's output without its Minion table, which golden.json holds as the minion actor, and
-- with each value the encoding cannot hold projected to its identity.
local function player_output(output)
	local player = {}
	for key, value in pairs(output) do
		if key ~= "Minion" then
			player[key] = output_identity.project(key, value)
		end
	end
	return player
end

-- Spec: crosscheck.md §5.1. `env` is the env of calcs.buildOutput(build, "MAIN"), whose player
-- output is build.calcsTab.mainOutput.
-- Behaviour reference: Classes/CalcsTab.lua CalcsTabClass:BuildOutput @ 0ed218c5
function golden_build.json(pob, input, env)
	local output = env.player.output
	local main_skill = env.player.mainSkill
	local effect = main_skill and main_skill.activeEffect
	return object({
		{ "schema", leaf("golden-build.v1") },
		{ "pob", object({
			{ "commit", leaf(pob.commit) },
			{ "image", leaf(pob.image) },
			{ "harness_version", leaf(pob.harness_version) },
			{ "tree_version", leaf(pob.tree_version) },
		}) },
		{ "input", object({
			{ "id", leaf(input.id) },
			{ "level", leaf(input.level) },
			{ "sha256", leaf(input.sha256) },
		}) },
		{ "main_skill", object({
			{ "group", leaf(build.mainSocketGroup) },
			{ "skill_id", leaf(effect and effect.grantedEffect.id) },
			{ "part", leaf(main_skill and main_skill.skillPart) },
		}) },
		{ "actors", object({
			{ "player", actor(player_output(output)) },
			{ "minion", actor(output.Minion) },
		}) },
	})
end

-- The stable key of each radius jewel function PoB's parser gave while the build loaded, as the
-- engine names it (crosscheck.md §9.3): `parser:jewelFuncList/<entry>/func` for an entry's own
-- function, with `()` for the closure the entry's function returned from the captures of the
-- first pattern, in parseMod's `pairs` order, that matches the line with one.
-- Behaviour reference: Modules/ModParser.lua parseMod (the jewelFuncList loop and lookup,
-- lines 6682-6691) @ 868135ae
local jewel_keys = {}

local function upvalue(f, name)
	for i = 1, math.huge do
		local n, v = debug.getupvalue(f, i)
		assert(n, "golden_build: no upvalue " .. name)
		if n == name then
			return v
		end
	end
end

local function jewel_key(entry, called)
	return "parser:jewelFuncList/" .. entry:gsub("~", "~0"):gsub("/", "~1") .. "/func" .. (called and "()" or "")
end

-- Runs `f` with modLib.parseMod recording the key of each JewelFunc closure it answers with.
local function recording_jewel_funcs(f)
	local parse = modLib.parseMod
	local list = upvalue(upvalue(parse, "parseMod"), "jewelFuncList")
	for entry, v in pairs(list) do
		jewel_keys[v.func] = jewel_key(entry, false)
	end
	modLib.parseMod = function(line, ...)
		local mods, extra = parse(line, ...)
		local func = mods and #mods == 1 and mods[1].name == "JewelFunc" and mods[1].value.func
		if func and not jewel_keys[func] then
			local lower = line:lower()
			for entry in pairs(list) do
				if select(3, lower:find(entry, 1)) ~= nil then
					jewel_keys[func] = jewel_key(entry, true)
					break
				end
			end
		end
		return mods, extra
	end
	local ok, result = pcall(f)
	modLib.parseMod = parse
	assert(ok, result)
	return result
end

-- A copy of `v` with each function replaced by its jewel function marker; a cycle is an error.
local function with_markers(v, open)
	if type(v) == "function" then
		local key = assert(jewel_keys[v], "golden_build: a mod holds a function no jewel line gave")
		return canon.fn(pob_value.fn_site(v), key)
	elseif type(v) ~= "table" then
		return v
	end
	open = open or {}
	assert(not open[v], "golden_build: a mod table contains itself")
	open[v] = true
	local copy = {}
	for k, child in next, v do
		copy[k] = with_markers(child, open)
	end
	open[v] = nil
	return copy
end

-- The DB and each parent in turn, up to the DB without one, each function a marker.
local function layers(db)
	local list = {}
	while type(db) == "table" do
		list[#list + 1] = { mods = with_markers(db.mods) }
		db = db.parent
	end
	return list
end

-- Every mod of every layer, sorted by its canonical encoding (§3.5).
local function sorted_mods(list)
	local mods = {}
	for _, layer in ipairs(list) do
		local names = {}
		for name in pairs(layer.mods) do
			names[#names + 1] = name
		end
		table.sort(names)
		for _, name in ipairs(names) do
			for _, mod in ipairs(layer.mods[name]) do
				mods[#mods + 1] = mod
			end
		end
	end
	return canon.sort_mods(mods)
end

-- Spec: crosscheck.md §5.2. The state after initEnv, before perform: no minion ModDB yet.
-- Behaviour reference: Modules/CalcSetup.lua calcs.initEnv @ 0ed218c5
local function mods_json(input)
	local env = build.calcsTab.calcs.initEnv(build, "MAIN")
	local actors = {}
	for _, name in ipairs({ "player", "enemy" }) do
		local list = layers(env[name].modDB)
		actors[name] = { layers = list, sorted = sorted_mods(list) }
	end
	return canon.encode({ schema = "golden-mods.v1", input = input, actors = actors })
end

local LEVELS = { ["fixture-l4.v1"] = "L4" }

-- The `input` member of a fixture's goldens: its id, level and the sha256 of its canonical form.
function golden_build.input(fixture)
	local level = LEVELS[fixture.schema] or error("unsupported fixture schema " .. tostring(fixture.schema))
	return { id = fixture.id, level = level, sha256 = sha2.sha256(canon.encode(fixture)) }
end

-- Reads the staged fixture at `path` (§4.1). Returns the staged document ({ fixture, pob }) and
-- its `input` member.
function golden_build.load(path)
	local file = assert(io.open(path, "rb"))
	local staged = canon.decode(file:read("*a"))
	file:close()
	return staged, golden_build.input(staged.fixture)
end

-- Builds `fixture` as scenario.build_loaded does and returns its `input` member and its golden
-- files: { build_xml, golden, mods }, the bytes of build.xml, golden.json and mods.json, with
-- `pob` recorded as the pin.
function golden_build.files(pob, fixture)
	local input = golden_build.input(fixture)
	local xml = recording_jewel_funcs(function()
		return scenario.build_loaded(fixture)
	end)
	local golden = golden_build.json(pob, input, build.calcsTab.mainEnv)
	return input, { build_xml = xml, golden = golden, mods = mods_json(input) }
end

return golden_build
