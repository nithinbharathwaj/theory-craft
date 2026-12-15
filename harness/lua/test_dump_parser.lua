-- Self-test for lib/parser_functions.lua, the function records of the parser dump
-- (dump_parser.lua; docs/design/crosscheck.md §16), on synthetic closures. Run it with
-- `cargo xtask harness run test_dump_parser`. A failing check prints its name to stderr and the
-- script exits 1. If every check passes, it emits one JSON line as
-- .cache/harness/test_dump_parser/result.json through lib/emit.lua.

require("boot")
local emit = require("lib.emit")
local parser_functions = require("lib.parser_functions")

local format = string.format

local run, failed = 0, 0

local function check(name, ok, detail)
	run = run + 1
	if not ok then
		failed = failed + 1
		io.stderr:write(format("FAIL %s%s\n", name, detail and (": " .. tostring(detail)) or ""))
	end
end

-- A recorder over the functions of `sources`, each with its source text; any other function
-- reads as `return`. Sites are `T:<n>`, numbered in the order functions are first asked for.
local function recorder(sources, exempt)
	local sites, next_site = {}, 0
	local function site(f)
		if not sites[f] then
			next_site = next_site + 1
			sites[f] = "T:" .. next_site
		end
		return sites[f]
	end
	return parser_functions.recorder({
		source = function(f)
			return sources and sources[f] or "return"
		end,
		site = site,
		last_line = function()
			return 1
		end,
		digest = function(text)
			return format("%016x", #text)
		end,
		dumped = {},
		exempt = exempt or {},
	}), site
end

-- The records of `r` by key, and their number.
local function by_key(r)
	local keys, n = {}, 0
	for _, record in ipairs(r.functions) do
		keys[record.key] = record
		n = n + 1
	end
	return keys, n
end

-- Records `list`'s functions as `parser:l/<pattern>` after discovering them, as the dump does.
local function record_list(r, list)
	r.discover(list)
	for pattern, f in next, list do
		r.record(f, "parser:l/" .. pattern)
	end
end

-- Helper cycles -------------------------------------------------------------------------------

do
	local rec
	rec = function(n)
		if n > 0 then
			return rec(n - 1)
		end
	end
	local r = recorder()
	record_list(r, { a = function()
		return rec(1)
	end })
	local keys, n = by_key(r)
	check("a recursive helper is recorded once", n == 2 and keys["local:rec"] ~= nil, n)
	local up = keys["local:rec"] and keys["local:rec"].upvalues[1]
	check("a recursive helper's upvalue marks its own record", up and up.value and up.value.key == "local:rec")
end

do
	local ping, pong
	ping = function()
		return pong()
	end
	pong = function()
		return ping()
	end
	local r = recorder()
	record_list(r, { a = function()
		return ping()
	end })
	local keys, n = by_key(r)
	check("mutually recursive helpers are recorded once each", n == 3 and keys["local:ping"] and keys["local:pong"], n)
	local up = keys["local:pong"] and keys["local:pong"].upvalues[1]
	check("mutually recursive helpers mark each other", up and up.value and up.value.key == "local:ping")
end

-- Closures under one name ---------------------------------------------------------------------

do
	local function make(k)
		local v = function()
			return k
		end
		return function()
			return v()
		end
	end
	local r = recorder()
	record_list(r, { a = make(1), b = make(2) })
	local keys, n = by_key(r)
	local va, vb = keys["parser:l/a/upvalue:v"], keys["parser:l/b/upvalue:v"]
	check("a name holding two functions keys each under its owner", n == 4 and va and vb, n)
	check("each closure record holds its own capture", va and vb and va.upvalues[1].value == 1 and vb.upvalues[1].value == 2)
	check("no helper record for a name holding two functions", keys["local:v"] == nil)
end

do
	local function make(k)
		local self_
		self_ = function()
			return self_, k
		end
		return function()
			return self_()
		end
	end
	local r = recorder()
	record_list(r, { a = make(1), b = make(2) })
	local keys, n = by_key(r)
	local own = keys["parser:l/a/upvalue:self_"]
	check("a recursive closure is recorded once per owner", n == 4 and own, n)
	check("a recursive closure marks its own record", own and own.upvalues[1].value.key == "parser:l/a/upvalue:self_")
end

do
	local h = function() end
	local h2 = h
	local r = recorder()
	local ok, err = pcall(record_list, r, { a = function()
		h()
		h2()
	end })
	check("one function under two helper names is refused", not ok and tostring(err):find("dump_parser: one function is the helpers", 1, true), err)
end

-- `data` reads --------------------------------------------------------------------------------

do
	local reads, other = parser_functions.data_access("local x = data.gems[id] or data . skills; y = skill.data")
	check("data.<field> reads are found", reads.gems and reads.skills and not reads.data and next(reads, next(reads, next(reads))) == nil)
	check("data.<field> reads alone are not other uses", not other)
	for _, text in ipairs({
		"local d = data",
		"return data[k]",
		"f(data)",
		"return data",
		"local t = { data }",
		"a, b = x, data",
		"x = data..y",
		"data:get()",
		"function(node, out, data) return data.modList end",
	}) do
		local _, used = parser_functions.data_access(text)
		check("other use of data is found: " .. text, used)
	end
end

do
	local alias = function() end
	local r, site = recorder({ [alias] = "local d = data return d.gems" })
	local ok, err = pcall(r.discover, { alias })
	check("an alias of data outside the exempt sites is refused", not ok and tostring(err):find("uses data other than", 1, true), err)
	check("the refusal names the site", not ok and tostring(err):find(site(alias), 1, true), err)
end

do
	local own = function() end
	local text = "function(node, out, data) data[k] = 1 end local x = data.skills"
	local r = recorder({ [own] = text })
	local ok = pcall(r.discover, { own })
	check("a function with its own data outside the exempt sites is refused", not ok)
	local exempt = recorder({ [own] = text }, { ["T:1"] = true })
	ok = pcall(exempt.discover, { own })
	check("a function at an exempt site is allowed", ok and exempt.data_reads.skills)
end

-- Summary -------------------------------------------------------------------------------------

io.stderr:write(format("test_dump_parser: %d checks, %d failed\n", run, failed))
if failed > 0 then
	os.exit(1)
end
emit.file(".cache/harness/test_dump_parser/result.json", format('{"script":"test_dump_parser","ok":true,"checks":%d}\n', run))
emit.finish()
