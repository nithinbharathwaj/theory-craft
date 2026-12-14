-- golden.json (docs/design/crosscheck.md §5.1) of a calculated env: `require("lib.golden_build")`.
-- Used by golden.lua and by trace.lua, whose traced outputs must give the same bytes. Requiring it
-- creates no globals.

local canon = require("lib.canon")
local doc = require("lib.doc")
local output_identity = require("lib.output_identity")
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

local LEVELS = { ["fixture-l4.v1"] = "L4" }

-- Reads the staged fixture at `path` (§4.1). Returns the staged document ({ fixture, pob }) and
-- the `input` member: the fixture's id, level and the sha256 of its canonical form.
function golden_build.load(path)
	local file = assert(io.open(path, "rb"))
	local staged = canon.decode(file:read("*a"))
	file:close()
	local fixture = staged.fixture
	local level = LEVELS[fixture.schema] or error("unsupported fixture schema " .. tostring(fixture.schema))
	return staged, { id = fixture.id, level = level, sha256 = sha2.sha256(canon.encode(fixture)) }
end

return golden_build
