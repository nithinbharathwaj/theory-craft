-- Trace writer (docs/design/crosscheck.md §7.1, §7.2): `trace.lua /in/L4/<id>.json` builds the
-- staged fixture as golden.lua does, then recalculates it once more under lib/trace.lua, capturing
-- at the points of meta/capture_points.toml (staged by the host as /in/meta/capture_points.json),
-- and emits trace.json and the traced golden.json under .cache/harness/trace/L4/<id>/.
--
-- It fails unless the trace is complete (every value in every traced output is explained by a
-- recorded write) and valid (the traced golden.json equals the untraced one byte for byte).

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local golden_build = require("lib.golden_build")
local scenario = require("scenario")
local trace = require("lib.trace")

local staged, input = golden_build.load(assert(staged_path, "usage: trace.lua /in/L4/<id>.json"))
local points_file = assert(io.open("/in/meta/capture_points.json", "rb"))
local points = canon.decode(points_file:read("*a")).point or {}
points_file:close()
scenario.build(staged.fixture)
local untraced = golden_build.json(staged.pob, input, build.calcsTab.mainEnv)

-- The recalculation that a changed build gets, without the UI around it.
-- Behaviour reference: Modules/Build.lua buildMode:OnFrame (buildFlag) and
-- Classes/CalcsTab.lua CalcsTabClass:BuildOutput @ 0ed218c5
local calcs = build.calcsTab.calcs
local session = trace.new(calcs, points)
session:install()
wipeGlobalCache()
local env = calcs.buildOutput(build, "MAIN")
session:uninstall()
session:check_complete()

local traced = golden_build.json(staged.pob, input, env)
trace.check_valid(traced, untraced)

local dir = ".cache/harness/trace/" .. input.level .. "/" .. input.id .. "/"
emit.file(dir .. "trace.json", session:encode(input))
emit.file(dir .. "golden.json", traced)
emit.finish()
