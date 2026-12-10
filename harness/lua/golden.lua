-- Golden writer (docs/design/crosscheck.md §5): `golden.lua /in/L4/<id>.json` builds the staged
-- fixture (§4.1), saves it as build XML and loads that XML into a fresh build, then emits
-- build.xml.txt and the loaded build's golden.json and mods.json under
-- .cache/harness/golden/L4/<id>/ through the framed stream.

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local scenario = require("scenario")
local golden_build = require("lib.golden_build")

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

local staged, input = golden_build.load(assert(staged_path, "usage: golden.lua /in/L4/<id>.json"))
local fixture = staged.fixture

local xml = scenario.build_loaded(fixture)
local golden = golden_build.json(staged.pob, input, build.calcsTab.mainEnv)
local mods = mods_json(input)

local dir = ".cache/harness/golden/" .. input.level .. "/" .. fixture.id .. "/"
emit.file(dir .. "build.xml.txt", xml)
emit.file(dir .. "golden.json", golden)
emit.file(dir .. "mods.json", mods)
emit.finish()
