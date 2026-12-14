-- Parser table dump (PLAN M2-05, design note 0007 §3.1): every table `parseMod` in
-- Modules/ModParser.lua reads as an upvalue, the functions in them, and the module locals and
-- `data` fields those functions read, as canon nested JSON (crosscheck.md §3) written through
-- lib/emit.lua under .cache/harness/dump_parser/.
--
-- Files:
--   patterns.jsonl   one entry per line: {list, pattern, value}, by list name, then pattern
--   functions.jsonl  one function of the dumped values per line, by key:
--                    {key, site, last_line, source_digest, upvalues}
--   locals.json      the module locals: every table upvalue name, of those functions and the
--                    helper functions they reach, that holds one table in all of them and is
--                    not a dumped list; by name, its functions keyed `local:<name>[/<key>…]`
--   globals.json     {"data": {...}, "reads": {...}}: every field of PoB's `data` a function's
--                    source reads, under `reads` as `dumped` (its value is under `data`; a
--                    table of gems holds each gem's id), `data_dump` (the data dump holds it)
--                    or `absent` (PoB's `data` has no such field: a variable of the function's
--                    own named `data`); functions in a dumped field are keyed
--                    `data:<field>[/<key>…]`
--   manifest.json    schema, the entries of each list, and the files
--
-- `list` is the upvalue's name in ModParser.lua (formList, specialModList, …), `pattern` the
-- entry's key and `value` its value. A function is a `$fn` marker keyed `parser:<list>` and its
-- typed path in the list (crosscheck.md §3.4: `/<pattern>[/<key>…]`, keys escaped). Every list
-- is a hash table that PoB walks with pairs(), whose order varies between processes
-- (crosscheck.md §15), so the entries are sorted; values keep their sequences in PoB's order.
--
-- A function record's `upvalues` are in index order: a string, number or boolean, or a table the
-- closure captured (its name holds other tables in other closures), as {name, value}; a Lua
-- function as {name, value} with a `$fn` marker of its own record, keyed `local:<name>` for a
-- helper every closure shares (the name holds one function in all of them, recorded once) and
-- `<owner key>/upvalue:<name>` for any other; nil as {name, nil = true}; a module local, a
-- dumped list or a C function as {name}. `source_digest` is the first 16 hex digits of
-- the sha256 of its source lines, `site` through `last_line`, with each run of whitespace made
-- one space and the ends trimmed, so that a handler can notice when PoB changes the function.

require("boot")
local canon = require("lib.canon")
local emit = require("lib.emit")
local pob_value = require("lib.pob_value")
local sha2 = require("sha2")

local sorted_keys = pob_value.sorted_keys

local OUT = ".cache/harness/dump_parser/"
-- Spec: crosscheck.md §2. Half the 64 MiB per-file cap.
local MAX_BYTES = 32 * 1024 * 1024

-- The `data` fields the data dump already holds (crosscheck.md §15).
local IN_DATA_DUMP = { gems = true, itemBases = true, itemMods = true, rares = true, skills = true, skillStatMap = true, uniques = true }

-- The upvalues of `f`, by name.
local function upvalues(f)
	local found = {}
	local i = 1
	while true do
		local name, value = debug.getupvalue(f, i)
		if not name then
			return found
		end
		found[name] = value
		i = i + 1
	end
end

-- modLib.parseMod is the caching wrapper ModParser.lua returns; parseMod is its upvalue.
-- Behaviour reference: Modules/ModParser.lua parseMod @ 868135ae
local parse_mod = upvalues(modLib.parseMod).parseMod
assert(type(parse_mod) == "function", "dump_parser: modLib.parseMod has no parseMod upvalue")

local lists, dumped = {}, {}
for name, value in next, upvalues(parse_mod) do
	if type(value) == "table" then
		lists[name] = value
		dumped[value] = true
	end
end

-- The lines of each source file read so far, by path relative to PoB's src/.
local sources = {}

-- Lines `first` through `last` of `file`, whitespace normalised.
local function source_text(file, first, last)
	if not sources[file] then
		local lines = {}
		for line in io.lines(file) do
			lines[#lines + 1] = line
		end
		sources[file] = lines
	end
	local text = table.concat(sources[file], "\n", first, last)
	return (text:gsub("%s+", " "):gsub("^ ", ""):gsub(" $", ""))
end

-- The gem ids of PoB's gem tables, which a `data` field's table may hold.
local gem_ids = {}
for id, gem in next, data.gems do
	gem_ids[gem] = id
end

-- The gem id of each key of `t`, if every value of `t` is a gem; else nil.
local function gem_map(t)
	if type(t) ~= "table" or next(t) == nil then
		return nil
	end
	local ids = {}
	for k, gem in next, t do
		ids[k] = gem_ids[gem]
		if ids[k] == nil then
			return nil
		end
	end
	return ids
end

-- Discovery: every Lua function reachable from the lists through values and upvalues (helpers
-- such as `extraSupport` included), the tables each upvalue name holds across all of them, and
-- the `data` fields their sources read.
-- A table upvalue name that holds one table is a module local (locals.json); one that holds a
-- different table in different closures is data each closure captured, which its record holds.
local seen, names, fn_names, data_reads = {}, {}, {}, {}

local function discover(v)
	if (type(v) ~= "function" and type(v) ~= "table") or seen[v] then
		return
	end
	seen[v] = true
	if type(v) == "table" then
		for _, child in next, v do
			discover(child)
		end
		return
	end
	local info = debug.getinfo(v, "S")
	if info.what ~= "Lua" then
		return
	end
	local text = source_text(pob_value.fn_site(v):match("^(.*):%d+$"), info.linedefined, info.lastlinedefined)
	for field in text:gmatch("%f[%w_.]data%.([%a_][%w_]*)") do
		data_reads[field] = true
	end
	-- The reads are found by their text, so PoB's `data` must not be indexed otherwise or aliased.
	-- A function that declares its own `data` (a parameter, a loop variable or a local, as parseMod
	-- and the radius jewel functions do) indexes that one.
	local own = text:find("local%s+data%f[^%w_]") or text:find("for%s[^=]-%f[%w_]data%f[^%w_][^=]-%sin%s")
		or text:find("function%s*[%w_.:]*%s*%([^)]-%f[%w_]data%f[^%w_][^)]-%)")
	local aliased = text:find("%f[%w_.]data%s*%[") or text:find("=%s*data%f[^%w_]%s*[^%.%s]")
		or text:find("=%s*data%s*$")
	assert(own or not aliased, "dump_parser: " .. pob_value.fn_site(v) .. " reads data other than as data.<field>")
	local i = 1
	while true do
		local name, value = debug.getupvalue(v, i)
		if not name then
			return
		end
		if type(value) == "table" and not dumped[value] then
			names[name] = names[name] or {}
			names[name][value] = true
			discover(value)
		elseif type(value) == "function" then
			fn_names[name] = fn_names[name] or {}
			fn_names[name][value] = true
			discover(value)
		end
		i = i + 1
	end
end

for _, list in next, lists do
	discover(list)
end
-- Each `data` field read: `dumped` into globals.json, in the `data_dump`, or `absent` from PoB's
-- `data` (a variable of the function's own named `data`). A dumped field can read more.
local reads = {}
repeat
	local found = false
	for _, field in ipairs(sorted_keys(data_reads)) do
		if reads[field] == nil then
			found = true
			if IN_DATA_DUMP[field] then
				reads[field] = "data_dump"
			elseif data[field] == nil then
				reads[field] = "absent"
			else
				reads[field] = "dumped"
				if not gem_map(data[field]) then
					discover(data[field])
				end
			end
		end
	end
until not found

-- Whether the upvalue table name `name` is a module local.
local function is_local(name)
	return next(names[name], next(names[name])) == nil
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

local functions, function_keys = {}, {}

-- Adds `record` to the function records; a key may name one function only.
local function add_function(record)
	assert(not function_keys[record.key], "dump_parser: two functions are keyed " .. record.key)
	function_keys[record.key] = true
	functions[#functions + 1] = record
end

-- The key of each shared helper recorded so far, and of each closure being recorded.
local helper_keys, recording = {}, {}

local function_record

-- The marker of the Lua function `f`, upvalue `name` of the function at `owner`, after recording
-- it: a helper every closure shares (the name holds one function in all of them) once, keyed
-- `local:<name>`; any other closure keyed `<owner>/upvalue:<name>`.
local function upvalue_function(f, name, owner)
	local key
	if next(fn_names[name], next(fn_names[name])) == nil then
		key = "local:" .. canon.encode_key(name)
		if not helper_keys[f] then
			helper_keys[f] = key
			add_function(function_record(f, key))
		end
	else
		key = recording[f] or owner .. "/" .. canon.encode_key("upvalue:" .. name)
		if not recording[f] then
			add_function(function_record(f, key))
		end
	end
	return canon.fn(pob_value.fn_site(f), key)
end

-- A function's upvalues in index order: a string, number or boolean, a captured table, or a Lua
-- function (as a marker of its own record), with its value; a module local, a dumped list or a C
-- function by name only.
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
		elseif kind == "table" and not dumped[value] and not is_local(name) then
			records[i] = { name = name, value = captured(value, key .. " upvalue " .. name) }
		elseif kind == "function" and debug.getinfo(value, "S").what == "Lua" then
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
function function_record(f, key)
	local info = debug.getinfo(f, "S")
	local site = pob_value.fn_site(f)
	local text = source_text(site:match("^(.*):%d+$"), info.linedefined, info.lastlinedefined)
	recording[f] = key
	local record = {
		key = key,
		site = site,
		last_line = info.lastlinedefined,
		source_digest = sha2.sha256(text):sub(1, 16),
		upvalues = upvalue_records(f, key),
	}
	recording[f] = nil
	return record
end

-- A copy of `v` with no metatables, each function a canon.fn marker keyed `key` and its typed
-- path in `v`, and recorded in `functions`. A cycle is an error.
local function plain(v, key, open)
	local kind = type(v)
	if kind == "function" then
		add_function(function_record(v, key))
		return canon.fn(pob_value.fn_site(v), key)
	elseif kind ~= "table" then
		return v
	end
	open = open or {}
	assert(not open[v], "dump_parser: cycle at " .. key)
	open[v] = true
	local copy = {}
	for k, child in next, v do
		copy[k] = plain(child, key .. "/" .. assert(canon.encode_key(k), "dump_parser: key at " .. key), open)
	end
	open[v] = nil
	return copy
end

local counts, lines = {}, {}
for _, list in ipairs(sorted_keys(lists)) do
	local patterns = sorted_keys(lists[list])
	for _, pattern in ipairs(patterns) do
		assert(type(pattern) == "string", "dump_parser: " .. list .. " has a key that is not a string")
		local value = plain(lists[list][pattern], "parser:" .. list .. "/" .. canon.encode_key(pattern))
		lines[#lines + 1] = canon.encode({ list = list, pattern = pattern, value = value }) .. "\n"
	end
	counts[list] = #patterns
end

local local_values = {}
for _, name in ipairs(sorted_keys(names)) do
	if is_local(name) then
		local_values[name] = plain(next(names[name]), "local:" .. canon.encode_key(name))
	end
end

-- PoB fills data.gemForBaseName in pairs() order over data.gems (Data.lua setupGem), so a name
-- two gems share maps to either, varying between processes (crosscheck.md §15). ModParser.lua
-- reads it only at `<skill name> support` (extraSupport), so the dump keeps those names, and
-- asserts that no two gems claim one by setupGem's rule, unique triggered gems included: a
-- support's name and " Support" (Barrage excepted), another gem's name, or its base type name.
local function support_names(map)
	local claims = {}
	for id, gem in next, data.gems do
		local base = gem.name
		if data.skills[gem.grantedEffectId].support and gem.grantedEffectId ~= "SupportBarrage" then
			base = base .. " Support"
		end
		for _, name in ipairs({ base, gem.baseTypeName }) do
			local key = name:lower()
			claims[key] = claims[key] or {}
			claims[key][id] = true
		end
	end
	local kept = {}
	for name, id in next, map do
		if name:match(" support$") then
			assert(next(claims[name]) == id and next(claims[name], id) == nil,
				"dump_parser: two gems claim gemForBaseName[" .. name .. "]")
			kept[name] = id
		end
	end
	return kept
end

local globals = {}
for _, field in ipairs(sorted_keys(reads)) do
	if reads[field] == "dumped" then
		local value = field == "gemForBaseName" and support_names(data[field]) or data[field]
		globals[field] = gem_map(value) or plain(value, "data:" .. canon.encode_key(field))
	end
end

local files = {}

local function write(name, text, records)
	assert(#text <= MAX_BYTES, "dump_parser: " .. name .. " is over the size cap")
	emit.file(OUT .. name, text)
	files[#files + 1] = { path = name, records = records }
	print(string.format("dump_parser: %s (%d bytes, %d records)", name, #text, records))
end

write("patterns.jsonl", table.concat(lines), #lines)
write("locals.json", canon.encode(local_values) .. "\n", 1)
write("globals.json", canon.encode({ data = globals, reads = reads }) .. "\n", 1)

table.sort(functions, function(a, b)
	return a.key < b.key
end)
local function_lines = {}
for i, record in ipairs(functions) do
	function_lines[i] = canon.encode(record) .. "\n"
end
write("functions.jsonl", table.concat(function_lines), #functions)

emit.file(OUT .. "manifest.json", canon.encode({
	schema = "dump-parser-manifest.v0",
	counts = counts,
	files = files,
}) .. "\n")
emit.finish()
