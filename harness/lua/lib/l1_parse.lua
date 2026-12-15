-- PoB's mod-line parser as the L1 generators record it (docs/design/crosscheck.md §8.3, §8.4):
-- `local l1_parse = require("lib.l1_parse")` after `require("boot")`. Requiring it creates no
-- globals.
--
-- `l1_parse.new(prepare)` loads a fresh copy of Modules/ModParser, with pristine tables, and its
-- cache preloaded from Data/ModCache.lua as Main:Init loads it, calls `prepare`, when given, with
-- parseMod's tables by upvalue name before it snapshots them (tests use it to add entries), and
-- returns a parser `p`:
--   p.parse_line     PoB's cached parser (modLib.parseMod), made pure: after any line that
--                    changed a parser table, the tables are restored and the line is listed in
--                    p.mutated
--   p.modcache       the set of keys of Data/ModCache.lua
--   p.uncached(line, encode)
--                    every answer of the line with its cache entry set aside (see below)
--   p.trace(line)    the line parsed once with its cache entry set aside, ties at choice 1:
--                    { retried, orders }, each order { list, extra, scans } in call order, each
--                    scan { list (the table's upvalue name), candidates (`l1_parse.candidates`) }
--                    of an outermost parseMod call. Order 2 is parsed even when PoB does not
--                    retry. Nil when PoB's parser raises on the line
--   p.tables         parseMod's tables by upvalue name
--
-- Its `scan` is `l1_parse.best`, which breaks a full tie, left to pairs() order by PoB, by a
-- forced choice: by default the lowest pattern bytes. `uncached` runs the parse once per
-- combination of tied candidates across its scans (`l1_parse.each_combination`), both retry
-- orders as the cached parser does, and returns { answers, tied, form, special }: the distinct
-- answers as { key, list, extra }, where `key` is `encode(list, extra)`, in ascending key order;
-- whether any scan tied; and the `formList` value and the whole-line `specialModList` pattern of
-- the first combination's last outermost parseMod call. It returns nil when the line has more
-- than MAX_COMBINATIONS combinations.

local l1_parse = {}

-- Spec: crosscheck.md §8.4.
l1_parse.MAX_COMBINATIONS = 64

-- The upvalue `name` of `f`: its index and value.
local function upvalue(f, name)
	for i = 1, math.huge do
		local n, v = debug.getupvalue(f, i)
		if n == nil then
			error("l1_parse: no upvalue " .. name)
		elseif n == name then
			return i, v
		end
	end
end

-- Every table reachable from the tables in `roots` through keys and values, each with a shallow
-- copy of its fields.
local function snapshot(roots)
	local copies = {}
	local function visit(v)
		if type(v) ~= "table" or copies[v] then
			return
		end
		local copy = {}
		copies[v] = copy
		for k, x in next, v do
			copy[k] = x
			visit(k)
			visit(x)
		end
	end
	for _, root in ipairs(roots) do
		visit(root)
	end
	return copies
end

-- Whether every table of `copies` still holds exactly its copied fields.
local function unchanged(copies)
	for t, copy in next, copies do
		local n = 0
		for k, x in next, t do
			if not rawequal(copy[k], x) then
				return false
			end
			n = n + 1
		end
		for _ in next, copy do
			n = n - 1
		end
		if n ~= 0 then
			return false
		end
	end
	return true
end

-- Puts every table of `copies` back to its copied fields, in place.
local function restore(copies)
	for t, copy in next, copies do
		for k in next, t do
			if copy[k] == nil then
				rawset(t, k, nil)
			end
		end
		for k, x in next, copy do
			rawset(t, k, x)
		end
	end
end

-- Behaviour reference: Modules/ModParser.lua scan @ 868135ae
-- Every pattern of `list` that matches `line`, as { pattern, start, end } over the lowered line,
-- in PoB's order of preference: the earliest start, then the latest end, then the longest
-- pattern, and among full ties ascending pattern bytes.
function l1_parse.candidates(line, list, plain_find)
	local lower, found = line:lower(), {}
	for pattern in next, list do
		local start, stop = lower:find(pattern, 1, plain_find)
		if start then
			found[#found + 1] = { pattern = pattern, start = start, ["end"] = stop }
		end
	end
	table.sort(found, function(a, b)
		if a.start ~= b.start then
			return a.start < b.start
		elseif a["end"] ~= b["end"] then
			return a["end"] > b["end"]
		elseif #a.pattern ~= #b.pattern then
			return #a.pattern > #b.pattern
		end
		return a.pattern < b.pattern
	end)
	return found
end

-- PoB's best match of `list` in `line`. On a full tie, which PoB breaks by pairs() order,
-- `choose(n)` picks among the n tied patterns in ascending byte order. Returns the value, the line
-- with the match cut out, the captures, the pattern and the candidates, or nil, the line, nil, nil
-- and the candidates when nothing matches.
function l1_parse.best(line, list, plain_find, choose)
	local found = l1_parse.candidates(line, list, plain_find)
	local top = found[1]
	if not top then
		return nil, line, nil, nil, found
	end
	local ties = 1
	while found[ties + 1] and found[ties + 1].start == top.start and found[ties + 1]["end"] == top["end"]
		and #found[ties + 1].pattern == #top.pattern do
		ties = ties + 1
	end
	if ties > 1 then
		top = found[choose(ties)]
	end
	local _, _, c1, c2, c3, c4, c5 = line:lower():find(top.pattern, 1, plain_find)
	local rest = line:sub(1, top.start - 1) .. line:sub(top["end"] + 1, -1)
	return list[top.pattern], rest, { c1, c2, c3, c4, c5 }, top.pattern, found
end

-- Runs `run(choose)` once per combination of tie choices: `choose(n)` gives the choice, 1 to n,
-- for the run's next tie of n candidates, and a run's later ties may depend on its earlier
-- choices. The first run takes 1 everywhere. Returns the number of runs, or nil when there are
-- more than `max`.
function l1_parse.each_combination(run, max)
	local choices, runs = {}, 0
	while runs < max do
		runs = runs + 1
		local sizes = {}
		run(function(n)
			sizes[#sizes + 1] = n
			return choices[#sizes] or 1
		end)
		-- Advance the last tie that has a candidate left, and reset every later one.
		local i = #sizes
		while i > 0 and (choices[i] or 1) >= sizes[i] do
			i = i - 1
		end
		if i == 0 then
			return runs
		end
		choices[i] = (choices[i] or 1) + 1
		for j = i + 1, #choices do
			choices[j] = nil
		end
	end
	return nil
end

local function first()
	return 1
end

function l1_parse.new(prepare)
	-- Behaviour reference: Modules/ModTools.lua (modLib.parseMod) @ 868135ae
	local cached, cache = LoadModule("Modules/ModParser")
	-- Behaviour reference: Modules/Main.lua main:Init (Load mod cache) @ 868135ae
	local modcache = {}
	for line, entry in next, LoadModule("Data/ModCache") do
		cache[line] = entry
		modcache[line] = true
	end

	-- Behaviour reference: Modules/ModParser.lua parseMod, scan, the returned cached parser @ 868135ae
	local parse_index, parse_mod = upvalue(cached, "parseMod")
	local scan_index = upvalue(parse_mod, "scan")
	local _, special_list = upvalue(parse_mod, "specialModList")
	local _, form_list = upvalue(parse_mod, "formList")
	local roots, named = {}, {}
	for i = 1, math.huge do
		local n, v = debug.getupvalue(parse_mod, i)
		if n == nil then
			break
		elseif type(v) == "table" then
			roots[#roots + 1] = v
			named[n] = v
		end
	end
	if prepare then
		prepare(named)
	end
	local tables = snapshot(roots)

	local list_names = {}
	for n, v in next, named do
		list_names[v] = n
	end

	-- How scans break full ties, what the last outermost parseMod call scanned, and the outermost
	-- calls p.trace is recording, if any.
	local choose, depth, seen, orders = first, 0, {}, nil

	debug.setupvalue(parse_mod, scan_index, function(line, list, plain_find)
		local value, rest, caps, pattern, found = l1_parse.best(line, list, plain_find, choose)
		if depth == 1 then
			if list == special_list then
				seen.special = value ~= nil and rest == "" and pattern or nil
			elseif list == form_list then
				seen.form = value
			end
			if orders then
				local scans = orders[#orders].scans
				scans[#scans + 1] = { list = list_names[list], candidates = found }
			end
		end
		return value, rest, caps
	end)
	local function outer(line, order)
		depth = depth + 1
		if depth == 1 then
			seen = {}
			if orders then
				orders[#orders + 1] = { scans = {} }
			end
		end
		local list, extra = parse_mod(line, order)
		depth = depth - 1
		if depth == 0 and orders then
			orders[#orders].list, orders[#orders].extra = list, extra
		end
		return list, extra
	end
	debug.setupvalue(cached, parse_index, outer)
	-- LuaJIT compiles an upvalue that is never assigned as a constant, so traces recorded before
	-- would still call the original functions.
	jit.flush()

	local p = { modcache = modcache, mutated = {}, tables = named }

	-- Runs `f`, then puts the parser tables back if it changed them, naming `line` in p.mutated.
	local function pure(line, f, ...)
		local a, b = f(...)
		if not unchanged(tables) then
			restore(tables)
			p.mutated[line] = true
		end
		return a, b
	end

	function p.parse_line(line, ...)
		if cache[line] then
			return cached(line, ...)
		end
		return pure(line, cached, line, ...)
	end

	function p.uncached(line, encode)
		local saved = cache[line]
		local answers, keys, ties = {}, {}, 0
		local probe
		local runs = l1_parse.each_combination(function(next_choice)
			choose = function(n)
				ties = ties + 1
				return next_choice(n)
			end
			cache[line] = nil
			local list, extra = pure(line, cached, line)
			probe = probe or { form = seen.form, special = seen.special }
			local key = encode(list, extra)
			if not keys[key] then
				keys[key] = true
				answers[#answers + 1] = { key = key, list = list, extra = extra }
			end
		end, l1_parse.MAX_COMBINATIONS)
		choose, cache[line] = first, saved
		if not runs then
			return nil
		end
		table.sort(answers, function(a, b)
			return a.key < b.key
		end)
		probe.answers, probe.tied = answers, ties > 0
		return probe
	end

	function p.trace(line)
		local saved = cache[line]
		orders, cache[line] = {}, nil
		local ok = pcall(pure, line, cached, line)
		local retried = #orders == 2
		if ok and not retried then
			ok = pcall(pure, line, outer, line, 2)
		end
		local trace = ok and { retried = retried, orders = orders } or nil
		if not ok then
			depth = 0
			restore(tables)
		end
		orders, cache[line] = nil, saved
		return trace
	end

	return p
end

return l1_parse
