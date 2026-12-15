-- The function records of the parser dump (dump_parser.lua; docs/design/crosscheck.md §16):
-- discovery of every Lua function reachable from the pattern tables, the `data` fields their
-- sources read, and one record per function with its upvalues.
--
-- `parser_functions.recorder(opts)` takes:
--   source(f)  the whitespace-normalised source text of the Lua function `f`
--   site(f)    its site, `<file>:<linedefined>`
--   last_line(f)  its `lastlinedefined`
--   digest(text)  the source digest of a text
--   dumped     the set of tables dumped as pattern lists, which records name only
--   exempt     the set of sites whose source may use `data` other than as `data.<field>`: those
--              that declare a `data` of their own, reviewed one by one
-- and returns a recorder with:
--   discover(v)       walks `v`, its tables and the upvalues of its Lua functions
--   record(f, key)    adds the record of `f` at `key` and its function upvalues'; returns its marker
--   is_local(name)    whether the upvalue table name `name` holds one table in every closure
--   names, fn_names   the tables and Lua functions each upvalue name holds, as sets
--   data_reads        the set of `data` fields the discovered sources read
--   functions         the records added, in the order added
-- Every guard raises a Lua error whose message starts with "dump_parser:".

local canon = require("lib.canon")

local parser_functions = {}

-- The `data` fields `text` reads as `data.<field>`, as a set, and whether it uses `data` any
-- other way: indexed with `[`, called, passed, returned, stored or declared.
function parser_functions.data_access(text)
	local reads, other = {}, false
	for at in text:gmatch("%f[%w_.]data%f[^%w_]()") do
		local field = text:match("^%s*%.%s*([%a_][%w_]*)", at)
		if field then
			reads[field] = true
		else
			other = true
		end
	end
	return reads, other
end

-- A copy of the captured table `v`, which must hold no function.
local function captured(v, where, open)
	if type(v) ~= "table" then
		assert(type(v) ~= "function", "dump_parser: a function in captured data at " .. where)
		return v
	end
	open = open or {}
	assert(not open[v], "dump_parser: cycle at " .. where)
	open[v] = true
	local copy = {}
	for k, child in next, v do
		copy[k] = captured(child, where, open)
	end
	open[v] = nil
	return copy
end

-- Whether the set `set` has exactly one member.
local function single(set)
	return next(set) ~= nil and next(set, next(set)) == nil
end

function parser_functions.recorder(opts)
	local r = { names = {}, fn_names = {}, data_reads = {}, functions = {} }
	local seen, function_keys, helper_keys, recording = {}, {}, {}, {}

	local function is_lua(f)
		return debug.getinfo(f, "S").what == "Lua"
	end

	function r.discover(v)
		if (type(v) ~= "function" and type(v) ~= "table") or seen[v] then
			return
		end
		seen[v] = true
		if type(v) == "table" then
			for _, child in next, v do
				r.discover(child)
			end
			return
		end
		if not is_lua(v) then
			return
		end
		-- The reads are found by their text, so a function that uses `data` any other way must be
		-- reviewed and its site listed as exempt: it reads a `data` of its own.
		local reads, other = parser_functions.data_access(opts.source(v))
		assert(not other or opts.exempt[opts.site(v)],
			"dump_parser: " .. opts.site(v) .. " uses data other than as data.<field>")
		for field in next, reads do
			r.data_reads[field] = true
		end
		local i = 1
		while true do
			local name, value = debug.getupvalue(v, i)
			if not name then
				return
			end
			if type(value) == "table" and not opts.dumped[value] then
				r.names[name] = r.names[name] or {}
				r.names[name][value] = true
				r.discover(value)
			elseif type(value) == "function" then
				r.fn_names[name] = r.fn_names[name] or {}
				r.fn_names[name][value] = true
				r.discover(value)
			end
			i = i + 1
		end
	end

	function r.is_local(name)
		return single(r.names[name])
	end

	-- Adds `record`; a key may name one function only.
	local function add(record)
		assert(not function_keys[record.key], "dump_parser: two functions are keyed " .. record.key)
		function_keys[record.key] = true
		r.functions[#r.functions + 1] = record
	end

	local record_of

	-- The marker of the Lua function `f`, upvalue `name` of the function at `owner`, after
	-- recording it: a helper every closure shares (the name holds one function in all of them)
	-- once, keyed `local:<name>`; any other closure keyed `<owner>/upvalue:<name>`.
	local function upvalue_function(f, name, owner)
		local key
		if single(r.fn_names[name]) then
			key = "local:" .. canon.encode_key(name)
			assert(helper_keys[f] == nil or helper_keys[f] == key,
				"dump_parser: one function is the helpers " .. tostring(helper_keys[f]) .. " and " .. key)
			if not helper_keys[f] then
				helper_keys[f] = key
				add(record_of(f, key))
			end
		else
			key = recording[f] or owner .. "/" .. canon.encode_key("upvalue:" .. name)
			if not recording[f] then
				add(record_of(f, key))
			end
		end
		return canon.fn(opts.site(f), key)
	end

	-- A function's upvalues in index order: a string, number or boolean, a captured table, or a
	-- Lua function (as a marker of its own record), with its value; nil as such; a module local,
	-- a dumped list or a C function by name only.
	local function upvalue_records(f, key)
		local records = {}
		local i = 1
		while true do
			local name, value = debug.getupvalue(f, i)
			if not name then
				return records
			end
			local kind = type(value)
			assert(kind ~= "userdata" and kind ~= "thread", "dump_parser: upvalue " .. name .. " of " .. key .. " is a " .. kind)
			if kind == "nil" then
				records[i] = { name = name, ["nil"] = true }
			elseif kind == "table" and not opts.dumped[value] and not r.is_local(name) then
				records[i] = { name = name, value = captured(value, key .. " upvalue " .. name) }
			elseif kind == "function" and is_lua(value) then
				records[i] = { name = name, value = upvalue_function(value, name, key) }
			elseif kind == "table" or kind == "function" then
				records[i] = { name = name }
			else
				records[i] = { name = name, value = value }
			end
			i = i + 1
		end
	end

	-- The record of the function `f` at `key`.
	function record_of(f, key)
		local outer = recording[f]
		recording[f] = key
		local record = {
			key = key,
			site = opts.site(f),
			last_line = opts.last_line(f),
			source_digest = opts.digest(opts.source(f)),
			upvalues = upvalue_records(f, key),
		}
		recording[f] = outer
		return record
	end

	function r.record(f, key)
		add(record_of(f, key))
		return canon.fn(opts.site(f), key)
	end

	return r
end

return parser_functions
