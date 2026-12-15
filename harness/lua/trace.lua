-- Trace writer (docs/design/crosscheck.md §7.1, §7.2): `trace.lua /in/L4/<id>.json` builds,
-- saves and reloads the staged fixture as golden.lua does, then recalculates the loaded build once
-- more under lib/trace.lua, capturing at the points of meta/capture_points.toml (staged by the
-- host as /in/meta/capture_points.json), and emits trace.json and the traced golden.json under
-- .cache/harness/trace/L4/<id>/. The trace records the sha256 of the staged capture points, so
-- an install can tell a stale trace.
--
-- It fails if a line point's fingerprint does not match the source at the pin, and unless the
-- trace is complete (every value in every traced output is explained by a
-- recorded write) and valid (the traced golden.json equals the untraced one byte for byte).

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local sha2 = require("sha2")
local canon = require("lib.canon")
local emit = require("lib.emit")
local golden_build = require("lib.golden_build")
local scenario = require("scenario")
local trace = require("lib.trace")

local staged, input = golden_build.load(assert(staged_path, "usage: trace.lua /in/L4/<id>.json"))
local points_file = assert(io.open("/in/meta/capture_points.json", "rb"))
local points_json = points_file:read("*a")
points_file:close()
local points = assert(canon.decode(points_json).point, "capture_points.json lists no point")
scenario.build_loaded(staged.fixture)
local untraced = golden_build.json(staged.pob, input, build.calcsTab.mainEnv)

-- The recalculation that a changed build gets, without the UI around it.
-- Behaviour reference: Modules/Build.lua buildMode:OnFrame (buildFlag) and
-- Classes/CalcsTab.lua CalcsTabClass:BuildOutput @ 0ed218c5
local calcs = build.calcsTab.calcs
local session = trace.new(calcs, points)
-- A line point whose source changed at a pin bump is disabled; its fingerprint, and maybe its
-- line, must be updated before the trace is regenerated.
if #session.disabled > 0 then
	error("trace: disabled line points (fingerprint mismatch): " .. table.concat(session.disabled, ", "))
end
session:install()
wipeGlobalCache()
local env = calcs.buildOutput(build, "MAIN")
session:uninstall()
session:check_complete()

local traced = golden_build.json(staged.pob, input, env)
trace.check_valid(traced, untraced)

local dir = ".cache/harness/trace/" .. input.level .. "/" .. input.id .. "/"
emit.file(dir .. "trace.json", session:encode(input, sha2.sha256(points_json)))
emit.file(dir .. "golden.json", traced)
emit.finish()
