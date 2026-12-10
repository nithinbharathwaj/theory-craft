-- Golden writer (docs/design/crosscheck.md §5): `golden.lua /in/L4/<id>.json` builds the staged
-- fixture (§4.1) and emits build.xml.txt, golden.json and mods.json under
-- .cache/harness/golden/L4/<id>/ through the framed stream.

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local scenario = require("scenario")
local sha2 = require("sha2")

local LEVELS = { ["fixture-l4.v1"] = "L4" }

local function read_all(path)
	local file = assert(io.open(path, "rb"))
	local text = file:read("*a")
	file:close()
	return text
end

-- Spec: crosscheck.md §5.1. A JSON object with its members in the given order; each field is
-- { name, encoded value }.
local function object(fields)
	local members = {}
	for i, field in ipairs(fields) do
		members[i] = canon.encode(field[1]) .. ":" .. field[2]
	end
	return "{" .. table.concat(members, ",") .. "}"
end

-- A canon leaf, or null for nil.
local function leaf(value)
	if value == nil then
		return "null"
	end
	return canon.encode(value)
end

local function actor(output)
	if output == nil then
		return "null"
	end
	return object({ { "output", canon.encode_flat(output) } })
end

-- The player's output without its Minion table, which golden.json holds as the minion actor.
local function player_output(output)
	local player = {}
	for key, value in pairs(output) do
		if key ~= "Minion" then
			player[key] = value
		end
	end
	return player
end

-- Spec: crosscheck.md §5.1
local function golden_json(pob, input)
	local env = build.calcsTab.mainEnv
	local output = build.calcsTab.mainOutput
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

-- The DB and each parent in turn, up to the DB without one.
local function layers(db)
	local list = {}
	while type(db) == "table" do
		list[#list + 1] = { mods = db.mods }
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

local staged = canon.decode(read_all(assert(staged_path, "usage: golden.lua /in/L4/<id>.json")))
local fixture = staged.fixture
local level = LEVELS[fixture.schema] or error("unsupported fixture schema " .. tostring(fixture.schema))
local input = { id = fixture.id, level = level, sha256 = sha2.sha256(canon.encode(fixture)) }

scenario.build(fixture)
local xml = build:SaveDB(fixture.id) or error("PoB could not write the build XML")
local golden = golden_json(staged.pob, input)
local mods = mods_json(input)

local dir = ".cache/harness/golden/" .. level .. "/" .. fixture.id .. "/"
emit.file(dir .. "build.xml.txt", xml)
emit.file(dir .. "golden.json", golden)
emit.file(dir .. "mods.json", mods)
emit.finish()
