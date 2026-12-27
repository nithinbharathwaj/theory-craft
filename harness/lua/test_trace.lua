-- Self-test for lib/trace.lua (docs/design/crosscheck.md §7.1) and lib/state.lua (design note 0011). Run it with
-- `cargo xtask harness run test_trace L4/empty-warrior-l1.toml`. It builds the fixture, then
-- traces calcs.buildOutput with planted writes. A failing case prints its name to stderr and the
-- script exits 1. If every case passes, it emits .cache/harness/test_trace/result.json.
--
-- At the pin the empty Warrior's main skill is MeleeUnarmedPlayer, an attack, so calcs.offence
-- creates output.MainHand.

local staged_path = arg[1]

require("boot")
local before = {}
for name in pairs(_G) do
	before[name] = true
end
local trace = require("lib.trace")
local state = require("lib.state")
local canon = require("lib.canon")
local dkjson = require("dkjson")
local golden_build = require("lib.golden_build")
local scenario = require("scenario")

local run, failed = 0, 0

local function check(name, condition, why)
	run = run + 1
	if not condition then
		failed = failed + 1
		io.stderr:write("FAIL ", name, ": ", tostring(why), "\n")
	end
end

local new_globals = {}
for name in pairs(_G) do
	if not before[name] then
		new_globals[#new_globals + 1] = tostring(name)
	end
end
check("requiring lib.trace creates no globals", #new_globals == 0, table.concat(new_globals, ", "))

-- A fake calcs table with PoB's shapes. buildOutput runs the main perform, which creates the
-- outputs and the main minion's output under the player's Minion and calls defence for the
-- minion; then calcFullDPS runs perform twice for one skill and buildActiveSkill once more; then
-- buildOutput writes one more key. `edit(fake)` may replace functions.
local function line()
	return debug.getinfo(2, "l").currentline
end

local function skill(id)
	return { activeEffect = { grantedEffect = { id = id } } }
end

local at = {}
local function make_fake(edit)
	local fake = {}
	function fake.buildOutput(build, mode)
		local env = fake.initEnv(build, mode)
		fake.perform(env)
		fake.calcFullDPS(build, "CALCULATOR")
		env.player.output.Total = 1; at.total = line()
		return env
	end
	function fake.calcFullDPS(build, mode)
		local env
		for _ = 1, 2 do
			env = fake.initEnv(build, mode)
			fake.perform(env)
		end
		fake.buildActiveSkill(env, mode, env.player.mainSkill)
	end
	function fake.buildActiveSkill(env, mode, active)
		local skillEnv = fake.initEnv(env.build, mode)
		skillEnv.player.mainSkill = active
		fake.perform(skillEnv)
	end
	function fake.initEnv(_, mode)
		return { mode = mode, player = { mainSkill = skill("A") }, enemy = {} }
	end
	function fake.perform(env)
		env.player.output = {}
		env.enemy.output = {}
		local output = env.player.output
		output.Mana = 3; at.mana = line()
		output.Life = 9; at.life1 = line()
		output.Life = 10; at.life2 = line()
		if env.mode == "MAIN" then
			output.Minion = {}; at.minion = line()
			env.minion = { mainSkill = skill("B") }
			env.minion.output = output.Minion
			env.minion.output.Life = 5; at.minion_life = line()
			fake.defence(env, env.minion)
		end
	end
	function fake.defence(_, actor)
		actor.output.Armour = 1; at.armour = line()
	end
	for _, fn in ipairs({ "buildDefenceEstimations", "triggers", "offence" }) do
		fake[fn] = function() end
	end
	if edit then
		edit(fake)
	end
	return fake
end

-- The call capture points of the trace before meta/capture_points.toml, which these cases pin.
local POINTS = { { id = "perform.exit", kind = "call", fn = "calcs.perform", when = "exit", state = { "output" } } }
for _, fn in ipairs({ "defence", "buildDefenceEstimations", "triggers", "offence" }) do
	for _, when in ipairs({ "entry", "exit" }) do
		POINTS[#POINTS + 1] = { id = fn .. "." .. when, kind = "call", fn = "calcs." .. fn, when = when,
			state = { "output" } }
	end
end

-- trace.new refuses a point list the trace cannot honour.
do
	local function point(fields)
		local p = { id = "defence.exit", kind = "call", fn = "calcs.defence", when = "exit", state = { "output" } }
		for k, v in pairs(fields) do
			p[k] = v
		end
		return p
	end
	local refused = {
		["a point of another kind"] = { point({ kind = "state" }) },
		["an untraced fn"] = { point({ fn = "calcs.missing" }) },
		["a fn outside calcs"] = { point({ fn = "defence" }) },
		["a bad when"] = { point({ when = "middle" }) },
		["state without output first"] = { point({ state = { "modDB", "output" } }) },
		["an unknown state kind"] = { point({ state = { "output", "locals" } }) },
		["a state kind twice"] = { point({ state = { "output", "skill", "skill" } }) },
		["a repeated id"] = { point({}), point({ when = "entry" }) },
	}
	for case, points in pairs(refused) do
		local ok = pcall(trace.new, make_fake(), points)
		check("trace.new refuses " .. case, not ok, "accepted")
	end
	check("trace.new accepts the default points", (pcall(trace.new, make_fake(), POINTS)), "refused")
	check("trace.new accepts an injection point",
		(pcall(trace.new, make_fake(), { point({ state = { "output", "modDB", "stats", "skill" } }) })), "refused")
end

-- Runs fake.buildOutput under a trace; returns the session and env, or nil and the error.
local function run_fake(fake)
	local session = trace.new(fake, POINTS)
	local ok, env = pcall(function()
		session:install()
		local env = fake.buildOutput(nil, "MAIN")
		session:uninstall()
		session:check_complete()
		return env
	end)
	if session.recording then
		pcall(session.uninstall, session)
	end
	if not ok then
		return nil, env
	end
	return session, env
end

do
	local fake = make_fake()
	local defined = {
		perform = debug.getinfo(fake.perform, "S").linedefined,
		defence = debug.getinfo(fake.defence, "S").linedefined,
		buildOutput = debug.getinfo(fake.buildOutput, "S").linedefined,
	}
	local session, env = run_fake(fake)
	check("a fake run traces completely", session, env)
	if session then
		check("the minion output is plain and shared after uninstall",
			not trace.is_proxy(env.minion.output) and rawequal(env.minion.output, env.player.output.Minion),
			"the minion output is still a proxy")
		local function q(v)
			return v == nil and "null" or '"' .. v .. '"'
		end
		local function call(seq, fn, actor, skill_id, mode, pass, depth)
			return string.format('{"seq":%d,"fn":"calcs.%s","actor":%s,"skill":%s,"mode":"%s","pass":"%s","depth":%d}',
				seq, fn, q(actor), q(skill_id), mode, pass, depth)
		end
		local function write(seq, actor, path, class, where, fn, instance)
			return string.format('{"call_seq":%d,"actor":"%s","path":"%s","class":"%s","writer":'
				.. '"/harness/lua/test_trace.lua:%d","function":"/harness/lua/test_trace.lua:%d","instance":%s}',
				seq, actor, path, class, where, defined[fn], q(instance))
		end
		local function capture(point, actor, skill_id, pass, occurrence, seq, output)
			return string.format('{"point":"%s","actor":"%s","skill":"%s","hand":null,"pass":"%s",'
				.. '"occurrence":%d,"call_seq":%d,"output":%s}', point, actor, skill_id, pass, occurrence, seq, output)
		end
		-- Within a segment, /Life sorts before /Mana although /Mana was written first, and the two
		-- /Life writes keep their order.
		local function performed(seq, instance)
			return {
				write(seq, "player", "/Life", "number", at.life1, "perform", instance),
				write(seq, "player", "/Life", "number", at.life2, "perform", instance),
				write(seq, "player", "/Mana", "number", at.mana, "perform", instance),
			}
		end
		local writes = performed(3, "perform.exit|player|A|-|main|1")
		writes[4] = write(3, "player", "/Minion", "table", at.minion, "perform", "perform.exit|player|A|-|main|1")
		writes[5] = write(3, "minion", "/Life", "number", at.minion_life, "perform", "defence.entry|minion|B|-|main|1")
		writes[6] = write(4, "minion", "/Armour", "number", at.armour, "defence", "defence.exit|minion|B|-|main|1")
		for _, more in ipairs({
			performed(7, "perform.exit|player|A|-|fulldps|1"),
			performed(9, "perform.exit|player|A|-|fulldps|2"),
			performed(12, "perform.exit|player|A|-|skill|1"),
		}) do
			for _, w in ipairs(more) do
				writes[#writes + 1] = w
			end
		end
		writes[#writes + 1] = write(1, "player", "/Total", "number", at.total, "buildOutput", nil)
		local player, empty, minion = '{"/Life":10,"/Mana":3}', '{"$t":"empty"}', '{"/Armour":1,"/Life":5}'
		local want = '{"schema":"trace.v1","input":{"id":"x","level":"L4","sha256":"' .. ("0"):rep(64) .. '"},'
			.. '"calls":[' .. table.concat({
				call(1, "buildOutput", nil, nil, "MAIN", "main", 0),
				call(2, "initEnv", nil, nil, "MAIN", "main", 1),
				call(3, "perform", nil, "A", "MAIN", "main", 1),
				call(4, "defence", "minion", "B", "MAIN", "main", 2),
				call(5, "calcFullDPS", nil, nil, "CALCULATOR", "fulldps", 1),
				call(6, "initEnv", nil, nil, "CALCULATOR", "fulldps", 2),
				call(7, "perform", nil, "A", "CALCULATOR", "fulldps", 2),
				call(8, "initEnv", nil, nil, "CALCULATOR", "fulldps", 2),
				call(9, "perform", nil, "A", "CALCULATOR", "fulldps", 2),
				call(10, "buildActiveSkill", nil, "A", "CALCULATOR", "skill", 2),
				call(11, "initEnv", nil, nil, "CALCULATOR", "skill", 3),
				call(12, "perform", nil, "A", "CALCULATOR", "skill", 3),
			}, ",") .. '],'
			.. '"writes":[' .. table.concat(writes, ",") .. '],'
			.. '"captures":[' .. table.concat({
				capture("defence.entry", "minion", "B", "main", 1, 4, '{"/Life":5}'),
				capture("defence.exit", "minion", "B", "main", 1, 4, minion),
				capture("perform.exit", "player", "A", "main", 1, 3, player),
				capture("perform.exit", "enemy", "A", "main", 1, 3, empty),
				capture("perform.exit", "minion", "A", "main", 1, 3, minion),
				capture("perform.exit", "player", "A", "fulldps", 1, 7, player),
				capture("perform.exit", "enemy", "A", "fulldps", 1, 7, empty),
				capture("perform.exit", "player", "A", "fulldps", 2, 9, player),
				capture("perform.exit", "enemy", "A", "fulldps", 2, 9, empty),
				capture("perform.exit", "player", "A", "skill", 1, 12, player),
				capture("perform.exit", "enemy", "A", "skill", 1, 12, empty),
			}, ",") .. ']}'
		local got = session:encode({ id = "x", level = "L4", sha256 = ("0"):rep(64) })
		check("a fake run encodes as pinned", got == want, "got  " .. got .. "\nwant " .. want)
		local sha = ("1"):rep(64)
		local with_points = session:encode({ id = "x", level = "L4", sha256 = ("0"):rep(64) }, sha)
		local points_want = want:gsub('"},"calls":', '"},"capture_points":"' .. sha .. '","calls":', 1)
		check("the capture points hash follows the input", with_points == points_want, with_points)
	end
end

-- The guards of a fake run.
do
	-- Validity: a run that writes one more value only when traced does not match the untraced one.
	local function outputs(fake, traced)
		local env
		if traced then
			env = select(2, run_fake(fake))
		else
			env = fake.buildOutput(nil, "MAIN")
		end
		return canon.encode(env.player.output)
	end
	local fake = make_fake(function(f)
		local perform = f.perform
		f.perform = function(env)
			perform(env)
			if trace.is_proxy(env.player.output) then
				env.player.output.OnlyTraced = true
			end
		end
	end)
	local ok, err = pcall(trace.check_valid, outputs(fake, true), outputs(fake, false))
	check("traced outputs that differ from untraced ones fail validity",
		not ok and err:find("differ from the untraced", 1, true), err)
	local same = make_fake()
	ok, err = pcall(trace.check_valid, outputs(same, true), outputs(same, false))
	check("a fake run is valid", ok, err)

	local _
	_, err = run_fake(make_fake(function(f)
		f.defence = function(env, actor)
			pcall(f.triggers, env, actor)
		end
		f.triggers = function()
			error("planted")
		end
	end))
	check("an error caught inside a traced call fails the trace",
		err and err:find("raised an error that was caught", 1, true), err)

	_, err = run_fake(make_fake(function(f)
		local calcFullDPS = f.calcFullDPS
		f.calcFullDPS = function(build, mode)
			calcFullDPS(build, mode)
			f.perform({ mode = mode, player = {}, enemy = {} })
		end
	end))
	check("perform on an env that initEnv did not return fails the trace",
		err and err:find("did not return", 1, true), err)

	_, err = run_fake(make_fake(function(f)
		local kept
		local perform = f.perform
		f.perform = function(env)
			perform(env)
			if kept then
				kept.Stale = 1
			end
			kept = kept or env.player.output
		end
	end))
	check("a write into an output from another perform fails the trace",
		err and err:find("from inside another calcs.perform", 1, true), err)
end

-- Requirement sources (§5.1): PoB writes a table that refers back to itself, and the trace and
-- golden.json hold its identity instead.
do
	local function requirement(source)
		return make_fake(function(f)
			local perform = f.perform
			f.perform = function(env)
				perform(env)
				local entry = { source = source, sourceSlot = "Body Armour", sourceGem = { skillId = "FireballPlayer" } }
				entry.sourceItem = { requirement = entry }
				env.player.output.ReqStrItem = entry
			end
		end)
	end
	local session, err = run_fake(requirement("Item"))
	check("a requirement source traces completely", session, err)
	local exit = session and session.captures[3]
	check("a capture holds a requirement source's identity",
		exit and exit.point == "perform.exit" and exit.actor == "player"
			and exit.output == '{"/Life":10,"/Mana":3,"/ReqStrItem/slot":"Body Armour","/ReqStrItem/source":"Item"}',
		exit and exit.output)
	_, err = run_fake(requirement("Charm"))
	check("an unknown requirement source fails the trace",
		err and err:find("ReqStrItem has the unknown requirement source Charm", 1, true), err)

	local output_identity = require("lib.output_identity")
	local function identity(key, value)
		return canon.encode(output_identity.project(key, value))
	end
	check("a gem requirement source is its skill id",
		identity("ReqDexItem", { source = "Gem", sourceGem = { skillId = "SparkPlayer" } })
			== '{"skill_id":"SparkPlayer","source":"Gem"}', identity("ReqDexItem", { source = "Gem", sourceGem = { skillId = "SparkPlayer" } }))
	check("the support gem requirement source is its kind",
		identity("ReqIntItem", { source = "Support Gems", Int = 5 }) == '{"source":"Support Gems"}',
		identity("ReqIntItem", { source = "Support Gems", Int = 5 }))
	check("another output value is kept", identity("ReqStr", 10) == "10", identity("ReqStr", 10))
end

-- Line points (§7.1): a planted offence with PoB's pass loop, hooked at the line below `hit_line`.
local hit_line
local function offence_fake(labels)
	return make_fake(function(f)
		local perform = f.perform
		f.perform = function(env)
			perform(env)
			if env.mode == "MAIN" then
				f.offence(env, env.player, env.player.mainSkill)
			end
		end
		f.offence = function(_, actor)
			local output = actor.output
			output.MainHand, output.OffHand = {}, {}
			local passList = {}
			for _, label in ipairs(labels) do
				passList[#passList + 1] = { label = label, output = label == "Off Hand" and output.OffHand or output.MainHand,
					breakdown = { format = print } }
			end
			for _, pass in ipairs(passList) do
				pass.output.Hit = 1
			end
		end
		-- The line of `pass.output.Hit = 1`.
		hit_line = debug.getinfo(f.offence, "S").lastlinedefined - 2
	end)
end
offence_fake({})
local THIS = debug.getinfo(1, "S").source:gsub("^@", "")

-- An offence whose hooked line calls a Lua function and reads the traced output before its last
-- instruction, so LuaJIT reports the line again on each return: hooked at `call_line`.
local call_line
local function call_fake(labels)
	return make_fake(function(f)
		local perform = f.perform
		f.perform = function(env)
			perform(env)
			if env.mode == "MAIN" then
				f.offence(env, env.player, env.player.mainSkill)
			end
		end
		local function one()
			return 1
		end
		f.offence = function(_, actor)
			if labels[1] == nil then
				return
			end
			local output = actor.output
			output.Hit = 0
			local passList = {}
			for _, label in ipairs(labels) do
				passList[#passList + 1] = { label = label }
			end
			for _, pass in ipairs(passList) do
				output.Hit = one() + output.Hit + #pass.label
			end
		end
		-- The line of `output.Hit = one() + output.Hit + #pass.label`.
		call_line = debug.getinfo(f.offence, "S").lastlinedefined - 2
	end)
end
call_fake({})

-- An offence whose pass loop touches no traced output, so LuaJIT can run it compiled: hooked at
-- `warm_line`.
local warm_line
local function warm_fake(labels)
	return make_fake(function(f)
		local perform = f.perform
		f.perform = function(env)
			perform(env)
			if env.mode == "MAIN" then
				f.offence(env, env.player, env.player.mainSkill)
			end
		end
		f.offence = function(_, actor)
			local passList = {}
			for _, label in ipairs(labels) do
				passList[#passList + 1] = { label = label }
			end
			local count = 0
			for _, pass in ipairs(passList) do
				count = count + #pass.label
			end
			actor.output.Hit = count
		end
		-- The line of `count = count + #pass.label`.
		warm_line = debug.getinfo(f.offence, "S").lastlinedefined - 3
	end)
end

local function line_point(fields)
	local p = { id = "offence.hit", kind = "line", file = THIS, line = hit_line,
		fingerprint = trace.fingerprint(THIS, hit_line), when = "entry", locals = { "pass" }, hand = "pass",
		state = { "output" } }
	for k, v in pairs(fields) do
		p[k] = v ~= false and v or nil
	end
	return p
end

-- Runs a fake under `points` (the call points and the given line points), after `before` if
-- given; as run_fake.
local function run_lines(fake, lines, before)
	local points = { unpack(POINTS) }
	for _, p in ipairs(lines) do
		points[#points + 1] = p
	end
	local session = trace.new(fake, points)
	if before then
		before()
	end
	local ok, err = pcall(function()
		session:install()
		fake.buildOutput(nil, "MAIN")
		session:uninstall()
		session:check_complete()
	end)
	if session.recording then
		pcall(session.uninstall, session)
	end
	return ok and session or nil, err, session
end

local function line_keys(session)
	local keys = {}
	for _, c in ipairs(session.captures) do
		if c.point == "offence.hit" then
			keys[#keys + 1] = table.concat({ c.point, c.actor, c.skill, c.hand or "-", c.pass, c.occurrence }, "|")
		end
	end
	return table.concat(keys, " ")
end

do
	check("trace.fingerprint hashes lines line-2..line+2", trace.fingerprint(THIS, hit_line) ~= nil
		and trace.fingerprint(THIS, hit_line) ~= trace.fingerprint(THIS, hit_line + 1)
		and trace.fingerprint("/no/such/file.lua", 3) == nil, "fingerprint")

	local session, err = run_lines(offence_fake({ "Main Hand", "Off Hand", "Main Hand" }), { line_point({}) })
	check("a line point traces completely", session, err)
	if session then
		local want = "offence.hit|player|A|MainHand|main|1 offence.hit|player|A|OffHand|main|1"
			.. " offence.hit|player|A|MainHand|main|2"
		check("a line point captures per hand and occurrence", line_keys(session) == want, line_keys(session))
		check("uninstall removes the line hook", debug.gethook() == nil, "a hook is left")
		local got = session:encode({ id = "x", level = "L4", sha256 = ("0"):rep(64) })
		check("a line capture encodes its hand", got:find('"point":"offence.hit","actor":"player","skill":"A",'
			.. '"hand":"OffHand","pass":"main","occurrence":1', 1, true), got)
		local hit
		for _, w in ipairs(session.writes) do
			if w.path == "/MainHand/Hit" then
				hit = hit or w
			end
		end
		check("a write before a line capture belongs to the next capture",
			hit and hit.instance == "offence.hit|player|A|OffHand|main|1", hit and hit.instance)
	end

	session, err = run_lines(offence_fake({ "Skill" }), { line_point({}) })
	check("a pass of no weapon has no hand", session and line_keys(session) == "offence.hit|player|A|-|main|1",
		session and line_keys(session) or err)

	session, err = run_lines(offence_fake({ "Main Hand" }), { line_point({ hand = false, locals = { "pass", "output" } }) })
	check("a line point without hand has none", session and line_keys(session) == "offence.hit|player|A|-|main|1",
		session and line_keys(session) or err)

	local _, missing = run_lines(offence_fake({ "Main Hand" }), { line_point({ locals = { "pass", "nope" } }) })
	check("a missing local fails the trace", missing and tostring(missing):find("finds no local nope", 1, true),
		missing)
	check("a failed line capture leaves no hook", debug.gethook() == nil, "a hook is left")

	local _, odd = run_lines(offence_fake({ "Third Hand" }), { line_point({}) })
	check("a hand local that is no pass fails the trace", odd and tostring(odd):find("is no offence pass", 1, true),
		odd)

	local disabled
	disabled, err = run_lines(offence_fake({ "Main Hand" }), { line_point({ fingerprint = ("0"):rep(64) }) })
	check("a fingerprint mismatch disables the point", disabled and disabled.disabled[1] == "offence.hit"
		and line_keys(disabled) == "", disabled and line_keys(disabled) or err)

	local function refuses(fields, why)
		local ok = pcall(trace.new, make_fake(), { line_point(fields) })
		check("trace.new refuses a line point " .. why, not ok, "accepted")
	end
	refuses({ when = "exit" }, "taken at exit")
	refuses({ line = 2 }, "before line 3")
	refuses({ fingerprint = "abc" }, "without a sha256")
	refuses({ hand = "output" }, "whose hand local is not listed")
	refuses({ line = 1e6 }, "past the end of its file")

	-- Compiled code skips the hook: a fake warmed untraced, just before install, is still captured
	-- on every pass.
	local labels = {}
	for i = 1, 200 do
		labels[i] = i % 2 == 0 and "Off Hand" or "Main Hand"
	end
	local warm = warm_fake(labels)
	session, err = run_lines(warm, { line_point({ line = warm_line, fingerprint = trace.fingerprint(THIS, warm_line) }) },
		function()
			for _ = 1, 500 do
				warm.buildOutput(nil, "MAIN")
			end
		end)
	local _, captured = (session and line_keys(session) or ""):gsub("offence%.hit|", "")
	check("a line point captures every pass of code compiled before install", captured == 200,
		session and captured or err)
	check("uninstall turns the JIT back on", jit.status(), "the JIT is off")

	session, err = run_lines(call_fake({ "Main Hand", "Off Hand" }),
		{ line_point({ line = call_line, fingerprint = trace.fingerprint(THIS, call_line) }) })
	check("a line reported again after a call on it returns is taken once per pass",
		session and line_keys(session) == "offence.hit|player|A|MainHand|main|1 offence.hit|player|A|OffHand|main|1",
		session and line_keys(session) or err)

	session, err = run_lines(call_fake({}), { line_point({ line = call_line,
		fingerprint = trace.fingerprint(THIS, call_line) }) })
	check("a line point whose function returns before its line has no capture",
		session and line_keys(session) == "", session and line_keys(session) or err)

	local _, unreached = run_lines(offence_fake({}), { line_point({}) })
	check("a line point whose function runs without its line fails the trace",
		unreached and tostring(unreached):find("never reached that line", 1, true), unreached)
	local script = "/harness/lua/trace.lua"
	local text = assert(io.open(script, "rb")):read("*a")
	local _, script_line = text:sub(1, text:find("local calcs = build.calcsTab.calcs", 1, true)):gsub("\n", "")
	script_line = script_line + 1
	local _, idle = run_lines(offence_fake({ "Main Hand" }), { line_point({ file = script, line = script_line,
		fingerprint = trace.fingerprint(script, script_line), hand = false, locals = {} }) })
	check("a line point in a file that never runs fails the trace",
		idle and tostring(idle):find("no function of /harness/lua/trace.lua ran", 1, true), idle)
end

-- Statement shapes the hook does not take once per pass (trace.statement_problem).
local function shapes(t)
	local n = math.max(
		t[1], t[2])
	for i = 1, 2 do
		n = n + i
	end
	local f = function() return n end
	return f()
end
do
	local at = debug.getinfo(shapes, "S").linedefined
	local function refuses_shape(offset, why)
		local line = at + offset
		local ok, err = pcall(trace.new, make_fake(), { line_point({ line = line,
			fingerprint = trace.fingerprint(THIS, line) }) })
		check("trace.new refuses a line point on " .. why, not ok and tostring(err):find("once per pass", 1, true),
			err or "accepted")
	end
	refuses_shape(1, "the first line of a statement spanning lines")
	refuses_shape(2, "the last line of a statement spanning lines")
	refuses_shape(3, "a for header")
	refuses_shape(6, "a line defining a function")
	check("trace.new accepts a line point in a loop body", (pcall(trace.new, make_fake(), { line_point({
		line = at + 4, fingerprint = trace.fingerprint(THIS, at + 4) }) })), "refused")
	check("statement_problem reads conditions spanning lines",
		trace.statement_problem("if a and\n\tb then\n\tc()\nend\n", 2) ~= nil
			and trace.statement_problem("if a and\n\tb then\n\tc()\nend\n", 3) == nil
			and trace.statement_problem("x = '(' -- (\ny = 1\n", 2) == nil
			and trace.statement_problem("x = f(\n'a')\ny = 1\n", 3) == nil,
		"statement_problem")
end

local staged = golden_build.load(assert(staged_path, "usage: test_trace.lua /in/L4/<id>.json"))
scenario.build(staged.fixture)

local calcs = build.calcsTab.calcs
local originals = {}
for _, spec in ipairs(trace.ENTRY_POINTS) do
	originals[spec.fn] = calcs[spec.fn]
end

-- Traces one calcs.buildOutput(build, "MAIN") with `plants` = { { fn, make } }: each calcs[fn] is
-- replaced by make(original) before the trace is installed. `after(session, env)` runs before
-- uninstall. Returns the session and env, or nil and the error; the plants are always removed.
local function traced(plants, after, points)
	for _, plant in ipairs(plants) do
		calcs[plant[1]] = plant[2](calcs[plant[1]])
	end
	local session = trace.new(calcs, points or POINTS)
	local ok, env = pcall(function()
		session:install()
		wipeGlobalCache()
		local env = calcs.buildOutput(build, "MAIN")
		if after then
			after(session, env)
		end
		session:uninstall()
		session:check_complete()
		return env
	end)
	if session.recording then
		pcall(session.uninstall, session)
	end
	for _, plant in ipairs(plants) do
		calcs[plant[1]] = originals[plant[1]]
	end
	if not ok then
		return nil, env
	end
	return session, env
end

local function find_write(session, path)
	for _, write in ipairs(session.writes) do
		if write.path == path then
			return write
		end
	end
end

-- Planted writes through aliases of the player output, as PoB takes them.
local alias_line, holder_line, nested_line
local seen_proxy
local session, env = traced({
	{ "defence", function(original)
		return function(env, actor)
			local output = actor.output
			local alias = output
			local holder = { out = output }
			seen_proxy = trace.is_proxy(alias)
			alias.PlantedAlias = 1; alias_line = debug.getinfo(1, "l").currentline
			holder.out.PlantedHolder = 2; holder_line = debug.getinfo(1, "l").currentline
			return original(env, actor)
		end
	end },
	{ "offence", function(original)
		return function(env, actor, skill)
			original(env, actor, skill)
			local mainHand = actor.output.MainHand
			mainHand.PlantedNested = 3; nested_line = debug.getinfo(1, "l").currentline
		end
	end },
})
check("a planted alias run traces", session ~= nil, env)
if session then
	check("an alias of an output is a proxy", seen_proxy, "local output = actor.output is not a proxy")
	for _, case in ipairs({
		{ "/PlantedAlias", alias_line, "local alias" },
		{ "/PlantedHolder", holder_line, "a table holding the output" },
		{ "/MainHand/PlantedNested", nested_line, "a nested record" },
	}) do
		local write = find_write(session, case[1])
		check("a write through " .. case[3] .. " is recorded", write, case[1] .. " has no write record")
		if write then
			check("a write through " .. case[3] .. " names its writer",
				write.writer == "/harness/lua/test_trace.lua:" .. case[2] and write.actor == "player"
					and write.call_seq ~= nil,
				string.format("%s %s call %s", write.writer, write.actor, tostring(write.call_seq)))
		end
	end
	local defence = find_write(session, "/PlantedAlias")
	check("a write in calcs.defence belongs to defence.exit",
		defence and defence.instance == "defence.exit|player|MeleeUnarmedPlayer|-|main|1",
		defence and defence.instance)
	check("the planted values reach the output", env.player.output.PlantedAlias == 1
		and env.player.output.MainHand.PlantedNested == 3, "values missing")
	check("uninstall leaves plain outputs", getmetatable(env.player) == nil
		and not trace.is_proxy(env.player.output) and rawget(env.player, "output") ~= nil,
		"the player actor or output is still instrumented")
	local restored = true
	for _, spec in ipairs(trace.ENTRY_POINTS) do
		restored = restored and calcs[spec.fn] == originals[spec.fn]
	end
	check("uninstall restores every calcs entry point", restored, "a wrapper is left in calcs")
	check("calls are recorded in order", session.calls[1].spec.fn == "buildOutput"
		and session.calls[1].depth == 0 and session.calls[2].spec.fn == "initEnv"
		and session.calls[2].pass == "main", "unexpected first calls")
end

-- After uninstall a proxy PoB kept elsewhere passes writes through and records nothing.
local kept
session = traced({ { "offence", function(original)
	return function(env, actor, skill)
		original(env, actor, skill)
		kept = actor.output
	end
end } })
if session then
	local count = #session.writes
	kept.PlantedLate = 4
	check("a kept proxy passes writes through after uninstall", #session.writes == count
		and trace.is_proxy(kept) and kept.PlantedLate == 4, "write recorded or lost")
end

-- LuaJIT at the pin has no __pairs or __len: a proxy looks empty to them. PoB never applies them
-- to an output (§7.1); if this changes, the invisibility argument of §7.1 must be revisited.
if kept then
	check("a proxy is empty to pairs, next and # at the pin", next(kept) == nil and #kept == 0,
		"the runtime honours __pairs or __len")
end

-- Writes that bypass the proxies make the trace fail.
local _, err = traced({ { "defence", function(original)
	return function(env, actor)
		rawset(actor.output, "PlantedRaw", 1)
		return original(env, actor)
	end
end } })
check("a raw write into a proxy fails uninstall", err and err:find("bypassed", 1, true), err)

-- As Calcs.lua:545-546 fills the cost warning lists: assign a list, then insert into it.
local listed
listed, err = traced({ { "defence", function(original)
	return function(env, actor)
		local output = actor.output
		output.PlantedList = output.PlantedList or {}
		table.insert(output.PlantedList, "x")
		return original(env, actor)
	end
end } })
check("a list filled in the segment that wrote it is complete", listed, err)

_, err = traced({
	{ "defence", function(original)
		return function(env, actor)
			actor.output.PlantedList = {}
			return original(env, actor)
		end
	end },
	{ "offence", function(original)
		return function(env, actor, skill)
			table.insert(actor.output.PlantedList, "x")
			return original(env, actor, skill)
		end
	end },
})
check("a table value changed in a later segment fails completeness",
	err and err:find("no recorded write explains", 1, true), err)

_, err = traced({ { "offence", function(original)
	return function(env, actor, skill)
		original(env, actor, skill)
		actor.output.MainHand.PlantedChild = 1
		actor.output.MainHand = {}
	end
end } })
check("replacing a table written in the same segment fails",
	err and err:find("replaces values written earlier", 1, true), err)

_, err = traced({}, function(_, env)
	env.player.output.PlantedOutside = 1
end)
check("a write outside every traced call fails completeness",
	err and err:find("is not attributed", 1, true), err)

-- State captures (design note 0011 §3): plain tables inline, layers and inheriting tables pooled,
-- named tables referenced, and anything else refused.
local ModDBClass = { _className = "ModDB" }
ModDBClass.__index = ModDBClass
local ModListClass = { _className = "ModList" }
ModListClass.__index = ModListClass

-- Layers as PoB's new() makes them, with its class machinery (Modules/Common.lua:203-221).
local function layers(actor)
	local mod = { name = "Life", type = "BASE", value = 5, flags = 0, keywordFlags = 0, source = "Tree",
		[2] = { type = "Condition", var = "Gapped" } }
	local db = setmetatable({ mods = { Life = { mod } }, conditions = { Moving = true },
		multipliers = { Rage = 3 }, parent = false, actor = actor, _parentInit = { [ModDBClass] = true } }, ModDBClass)
	db.Object = db
	local proxy = { _object = db, __index = function() end }
	db.ModStore = setmetatable(proxy, proxy)
	local list = setmetatable({ mod, parent = db, actor = actor, conditions = {}, multipliers = {} },
		ModListClass)
	return db, list
end

do
	local function members(root, kinds, name)
		local pool = state.pool()
		local ok, got = pcall(state.capture, pool, root, { kinds = kinds or {}, name = name or function() end })
		if not ok then
			return nil, got
		end
		local fields = {}
		for _, m in ipairs(got) do
			fields[#fields + 1] = canon.encode(m[1]) .. ":" .. m[2]
		end
		return "{" .. table.concat(fields, ",") .. "}", pool
	end
	local function objects(pool)
		return dkjson.decode(pool:encode())
	end
	local function object(held, ref)
		return held and type(ref) == "string" and held[ref:match("^object:(%x+)$")]
	end

	local got = members({ a = 1, b = { c = -0.0 }, e = {} })
	check("a plain state is inlined in canon form", got == '{"data":{"a":1,"b":{"c":{"$f":"-0"}},"e":{"$t":"empty"}},'
		.. '"refs":{"$t":"empty"}}', got)

	local actor, env = {}, {}
	local named = function(t)
		return (t == actor and "actor:player") or (t == env and "env") or nil
	end
	got = members({ x = { owner = actor, n = 1 }, env = env }, {}, named)
	check("a named table is a reference by path", got == '{"data":{"x":{"n":1}},'
		.. '"refs":{"/env":"env","/x/owner":"actor:player"}}', got)
	got = members({ a = 1 })
	check("a state without references has empty refs", got == '{"data":{"a":1},"refs":{"$t":"empty"}}', got)

	local db, list = layers(actor)
	local pool
	got, pool = members({ layers = { player = list } }, { conditions = true }, named)
	local decoded = got and dkjson.decode(got)
	local held = pool and objects(pool)
	local list_object = object(held, decoded and decoded.refs["/layers/player"])
	check("a ModList is pooled with the kinds' fields and its parent by reference",
		list_object and list_object.class == "ModList" and list_object.data["#1"] == nil
		and list_object.data.conditions ~= nil and list_object.data.multipliers == nil
		and list_object.refs["/actor"] == "actor:player", got)
	local parent = list_object and object(held, list_object.refs["/parent"])
	check("a ModDb layer keeps only the kinds' fields", parent and parent.class == "ModDB"
		and parent.data.mods == nil and parent.data.conditions.Moving == true and parent.data.multipliers == nil
		and parent.data.parent == false, pool and pool:encode())

	got, pool = members({ layers = { player = list } }, { modDB = true }, named)
	held = pool and objects(pool)
	local gapped
	for _, held_object in pairs(held or {}) do
		if held_object.class == "ModList" then
			gapped = held_object.data[1]
		end
	end
	check("a mod keeps its gapped tags in place", gapped and gapped["#1"] == nil and gapped["#2"].var == "Gapped",
		pool and pool:encode())

	local function base_mod(name, value)
		return { name = name, type = "BASE", value = value, flags = 0, keywordFlags = 0, source = "Tree" }
	end
	local function mod_list(mods)
		local list = {}
		for i, mod in ipairs(mods) do
			list[i] = mod
		end
		return setmetatable(list, ModListClass)
	end
	local function mod_db(mods)
		return setmetatable({ mods = mods, conditions = {}, multipliers = {}, parent = false }, ModDBClass)
	end
	local mod_kinds = { modDB = true }
	local life, mana, armour = base_mod("Life", 5), base_mod("Mana", 2), base_mod("Armour", 1)
	local sorted_names = {}
	for i, mod in ipairs(canon.sort_mods({ life, mana, armour })) do
		sorted_names[i] = mod.name
	end
	local captured = {}
	for i, order in ipairs({ { life, mana, armour }, { armour, life, mana }, { mana, armour, life } }) do
		local got_list, list_pool = members({ l = mod_list(order) }, mod_kinds)
		captured[i] = { got_list, list_pool and list_pool:encode() }
	end
	local names = {}
	local first_held = captured[1][2] and dkjson.decode(captured[1][2])
	for _, held_object in pairs(first_held or {}) do
		for i, mod in ipairs(held_object.data) do
			names[i] = mod.name
		end
	end
	check("permuted ModList mods pool as one object with identical bytes",
		captured[1][1] ~= nil and captured[1][1] == captured[2][1] and captured[1][1] == captured[3][1]
		and captured[1][2] == captured[2][2] and captured[1][2] == captured[3][2],
		tostring(captured[1][2]) .. " / " .. tostring(captured[2][2]) .. " / " .. tostring(captured[3][2]))
	check("ModList mods are written in canon.sort_mods order",
		table.concat(names, ",") == table.concat(sorted_names, ","), table.concat(names, ","))

	local db_a = members({ d = mod_db({ Life = { life, base_mod("Life", 9) }, Mana = { mana } }) }, mod_kinds)
	local db_b = members({ d = mod_db({ Life = { base_mod("Life", 9), life }, Mana = { mana } }) }, mod_kinds)
	local _, db_pool_a = members({ d = mod_db({ Life = { life, base_mod("Life", 9) } }) }, mod_kinds)
	local _, db_pool_b = members({ d = mod_db({ Life = { base_mod("Life", 9), life } }) }, mod_kinds)
	check("a ModDb name's permuted mods pool as one object with identical bytes",
		db_a ~= nil and db_a == db_b and db_pool_a and db_pool_a:encode() == db_pool_b:encode(),
		tostring(db_a) .. " / " .. tostring(db_b))

	local gapped_mod = base_mod("Mana", 1)
	gapped_mod[2] = { type = "Condition", var = "Gapped", owner = actor }
	got, pool = members({ l = mod_list({ life, gapped_mod }) }, mod_kinds, named)
	decoded = got and dkjson.decode(got)
	held = pool and objects(pool)
	local sorted_list = object(held, decoded and decoded.refs["/l"])
	local moved = sorted_list and sorted_list.data[1]
	check("a gapped mod keeps its #k slots and its references follow its sorted index",
		moved and moved.name == "Mana" and moved["#1"] == nil and moved["#2"].var == "Gapped"
		and sorted_list.refs["/#1/#2/owner"] == "actor:player" and sorted_list.data[2].name == "Life",
		pool and pool:encode())

	local function refused_mods(root, rule)
		local _, err = members(root, mod_kinds)
		check("state refuses " .. rule, err and tostring(err):find(rule, 1, true), err)
	end
	local bad = base_mod("Life", 1)
	bad.value = { print }
	refused_mods({ l = mod_list({ life, bad }) }, "a mod canon cannot encode")
	refused_mods({ l = mod_list({ life, bad }) }, "at /l/#2")
	refused_mods({ d = mod_db({ Life = { bad } }) }, "at /d/mods/Life/#1")
	refused_mods({ d = mod_db({ Life = { [1] = life, [3] = life } }) }, "a mod list that is not an array at /d/mods/Life")

	local shared = state.pool()
	local opts = { kinds = { modDB = true, conditions = true, multipliers = true }, name = named }
	state.capture(shared, { a = db }, opts)
	local first = shared:encode()
	state.capture(shared, { b = db, c = db }, opts)
	check("the pool holds an identical layer once", shared:encode() == first, shared:encode())

	local base = { CriticalStrike = false, Hand = "Main" }
	local cond = setmetatable({ Hand = "Off" }, { __index = base })
	got, pool = members({ cfg = { skillCond = cond } })
	decoded = got and dkjson.decode(got)
	held = pool and objects(pool)
	local inheriting = object(held, decoded and decoded.refs["/cfg/skillCond"])
	local index = inheriting and object(held, inheriting.index)
	check("an inheriting table is pooled with its __index table by reference",
		inheriting and inheriting.data.Hand == "Off" and index and index.data.Hand == "Main"
		and index.data.CriticalStrike == false, got)

	local function refused(root, rule)
		local _, err = members(root)
		check("state refuses " .. rule, err and tostring(err):find(rule, 1, true), err)
	end
	local loop = {}
	loop.self = { back = loop }
	refused({ a = loop }, "a cycle at /a/self/back")
	refused({ f = { print } }, "a function at /f/#1")
	refused({ o = setmetatable({}, { __index = function() end }) }, "unknown metatable at /o")
	refused({ o = setmetatable({}, { _className = "Item" }) }, "unknown metatable (Item) at /o")
end

-- An injection point on the fake's offence call and on its pass loop line: the call's actor layers,
-- skill and the other actors' outputs, and the line's locals.
do
	local fake = offence_fake({ "Main Hand" })
	local skill = fake.initEnv(nil, "MAIN").player.mainSkill
	local perform = fake.perform
	fake.perform = function(env)
		local db = layers(env.player)
		env.player.modDB, env.enemy.modDB = db, (layers(env.enemy))
		skill.skillCfg = { flags = 1, skillCond = {} }
		skill.skillData = { attackTime = 500 }
		skill.skillModList = setmetatable({ parent = db, actor = env.player, conditions = {}, multipliers = {} },
			ModListClass)
		skill.activeEffect.statSet = { skillFlags = { attack = true } }
		skill.weapon1Cfg = { skillCond = setmetatable({}, { __index = skill.skillCfg.skillCond }) }
		env.player.weaponData1 = { type = "One Handed Mace", PhysicalMin = 2 }
		env.player.weaponData2 = { type = "Wand" }
		env.player.weaponRange1 = 16
		env.configInput = { repeatMode = "AVERAGE", unread = true }
		env.itemModDB = { multipliers = { LifeFlaskRecovery = 2 } }
		env.partyMembers = { modDB = { mods = { Life = { {}, {} }, Mana = { {} } } } }
		env.enemyLevel, env.keystonesAdded = 70, { ["Precise Technique"] = true }
		skill.activeEffect.level = 7
		skill.supportList = { { grantedEffect = { id = "S" }, gemData = { id = "G" }, level = 3, quality = 20, isSupporting = { [skill] = true } } }
		env.player.mainSkill = skill
		perform(env)
	end
	local all = { "output", "modDB", "conditions", "multipliers", "stats", "skill" }
	local entry = { id = "offence.inject", kind = "call", fn = "calcs.offence", when = "entry", state = all }
	local points = { entry }
	points[#points + 1] = line_point({ state = { "output", "skill" }, locals = { "pass", "passList" } })
	local session, err = run_lines(fake, points)
	check("an injection run traces completely", session, err)
	if session then
		local got = session:encode({ id = "x", level = "L4", sha256 = ("0"):rep(64) })
		local decoded = dkjson.decode(got)
		check("an injection run encodes as trace.v2 with objects", decoded.schema == "trace.v2"
			and type(decoded.objects) == "table" and next(decoded.objects) ~= nil, got:sub(1, 200))
		local by_point = {}
		for _, c in ipairs(decoded.captures) do
			by_point[c.point] = c
		end
		local at_entry = by_point["offence.inject"].state
		check("an injection call point captures layers, skill and stats",
			at_entry.refs["/layers/player"] and at_entry.refs["/layers/enemy"]
			and at_entry.refs["/skill/modList"] and at_entry.refs["/skill/weapons/MainHand/cfg/skillCond"]
			and at_entry.data.skill.data.attackTime == 500 and at_entry.data.skill.flags.attack == true
			and at_entry.data.skill.weapons.MainHand.data.PhysicalMin == 2 and at_entry.stats.enemy ~= nil
			and at_entry.stats.player == nil, got)
		check("an injection point captures the weapon data of a hand without a cfg",
			at_entry.data.skill.weapons.OffHand.data.type == "Wand" and at_entry.data.skill.weapons.OffHand.cfg == nil
			and at_entry.refs["/skill/weapons/OffHand/cfg/skillCond"] == nil
			and at_entry.data.skill.level == 7 and at_entry.data.skill.supports[1].level == 3
			and at_entry.data.skill.supports[1].quality == 20 and at_entry.data.skill.supports[1].isSupporting == nil and at_entry.data.skill.weapons.MainHand.range == 16 and at_entry.data.skill.weapons.OffHand.range == nil, got)
		local at_line = by_point["offence.hit"].state
		check("an injection line point captures its locals, with outputs by name",
			at_line.refs["/locals/pass/output"] == "output:player/MainHand" and at_line.data.locals.pass.label
			== "Main Hand" and at_line.data.locals.pass.breakdown == nil and at_line.data.layers == nil
			and at_line.stats == nil, got)
		check("an injection line point captures a list of passes without their breakdowns",
			at_line.data.locals.passList[1].label == "Main Hand" and at_line.data.locals.passList[1].breakdown == nil
			and at_line.refs["/locals/passList/#1/output"] == "output:player/MainHand", got)
		local inputs = at_entry.data.env
		check("an injection point captures the env inputs offence reads",
			inputs.configInput.repeatMode == "AVERAGE" and inputs.configInput.unread == nil and inputs.enemyLevel == 70
			and inputs.mode == "MAIN" and inputs.keystonesAdded["Precise Technique"] == true
			and inputs.itemMultipliers.LifeFlaskRecovery == 2 and inputs.partyMods == 3, got)
		check("a point with output only has no state", by_point["perform.exit"].state == nil, got)
	end
end

-- A line point in PoB's offence pass loop. The pinned line is `local source = pass.source`.
-- Behaviour reference: Modules/CalcOffence.lua calcs.offence (lines 2845-2847) @ 868135ae
do
	local file, at = "Modules/CalcOffence.lua", 2847
	local points = { unpack(POINTS) }
	points[#points + 1] = { id = "offence.pass", kind = "line", file = file, line = at,
		fingerprint = trace.fingerprint(file, at), when = "entry", locals = { "pass", "skillModList" },
		hand = "pass", state = { "output" } }
	wipeGlobalCache()
	local untraced = canon.encode(calcs.buildOutput(build, "MAIN").player.output)
	local passes, perr = traced({}, nil, points)
	check("a line point in calcs.offence traces completely", passes, perr)
	if passes then
		local keys = {}
		for _, c in ipairs(passes.captures) do
			if c.point == "offence.pass" then
				keys[#keys + 1] = table.concat({ c.point, c.actor, c.skill, c.hand or "-", c.pass, c.occurrence }, "|")
			end
		end
		check("the offence pass of the unarmed attack is the main hand's, once per offence",
			table.concat(keys, " ") == "offence.pass|player|MeleeUnarmedPlayer|MainHand|main|1",
			table.concat(keys, " "))
		check("a line-hooked run leaves the outputs unchanged",
			canon.encode(perr.player.output) == untraced, "the traced outputs differ")
	end
end

-- An injection point at PoB's calcs.offence entry: every kind captures without a refused table,
-- and the traced outputs stay the untraced ones.
do
	local points = { unpack(POINTS) }
	points[#points + 1] = { id = "offence.inject", kind = "call", fn = "calcs.offence", when = "entry",
		state = { "output", "modDB", "conditions", "multipliers", "stats", "skill" } }
	wipeGlobalCache()
	local untraced = canon.encode(calcs.buildOutput(build, "MAIN").player.output)
	local session, env = traced({}, nil, points)
	check("an injection point in calcs.offence traces completely", session, env)
	if session then
		check("an injection run leaves the outputs unchanged",
			canon.encode(env.player.output) == untraced, "the traced outputs differ")
		local encoded = dkjson.decode(session:encode({ id = "x", level = "L4", sha256 = ("0"):rep(64) }))
		local states, complete = 0, true
		for _, c in ipairs(encoded.captures) do
			if c.point == "offence.inject" then
				states = states + 1
				local refs = c.state and c.state.refs or {}
				complete = complete and refs["/layers/player"] ~= nil and refs["/layers/enemy"] ~= nil
					and refs["/skill/modList"] ~= nil and refs["/skill/cfg/skillGrantedEffect"] ~= nil
					and c.state.data.skill.data ~= nil and c.state.stats.enemy ~= nil
			end
		end
		check("the unarmed attack's offence entry captures its layers, skill and stats",
			states == 1 and complete, states)
	end
end

io.stderr:write(string.format("test_trace: %d cases, %d failed\n", run, failed))
if failed > 0 then
	os.exit(1)
end
local emit = require("lib.emit")
emit.file(
	".cache/harness/test_trace/result.json",
	string.format('{"script":"test_trace","ok":true,"cases":%d}\n', run)
)
emit.finish()
