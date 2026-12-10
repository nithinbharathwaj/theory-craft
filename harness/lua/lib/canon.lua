-- Canonical encoding of Lua values as JSON (docs/design/crosscheck.md §3), the inverse decoders,
-- and the mod-list sort. Pure LuaJIT: no PoB, no globals, no clock and no randomness.
--
-- API (`require("lib.canon")`). harness/lua/test_canon.lua pins it. Every error is raised as
-- "canon: <rule>: <typed path>" and quotes no input beyond that path.
--
--   canon.encode(v) -> string
--     The nested form (§3.1 to §3.3). Numbers, booleans and strings are leaves. -0, +inf, -inf and
--     NaN are plain Lua numbers that encode as their `$f` markers. A table is an array, an object or
--     {"$t":"empty"} according to its keys alone. Raises an error for:
--       - a key that is neither a string nor an integer-valued number with |k| <= 2^53;
--       - invalid UTF-8 in any string or key;
--       - any other value type: a raw function, a coroutine or a userdata;
--       - a table that contains itself at any depth (§3.6). A table reached through two parents is
--         not a cycle and encodes at each occurrence.
--   canon.encode_flat(t) -> string
--     The flattened form (§3.4). Raises every error encode raises, and also an error unless t is a
--     non-empty table that is not a marker. It does not check depth (§3.6).
--   canon.fn(site, key) -> marker
--     The value that encodes as {"$fn":site,"key":key}. `site` is "<file relative to PoB
--     src/>:<linedefined>" and `key` is the stable key (ADR-0002, embedded functions). A marker
--     is a leaf in both forms. A raw function value is an error, because its stable key cannot be
--     derived from it; the caller converts it to a marker. A marker is recognised by its private
--     metatable, never by its keys: a plain table with the keys "$fn" and "key", "$f" or "$t" is
--     an ordinary table whose keys are escaped (§3.2).
--   canon.encode_key(k) -> string or nil
--     The §3.2 encoding of the table key `k`, before JSON string escaping: one component of a
--     typed path. nil for a key that has no encoding.
--   canon.is_fn(v) -> boolean
--     True exactly for a marker made by canon.fn or returned by decode.
--   canon.decode(s) -> value
--   canon.decode_flat(s) -> table
--     The inverses of encode and encode_flat. `$f` markers become numbers, {"$t":"empty"} becomes
--     a new {}, `$fn` becomes a canon.fn marker and `#k` keys become number keys. Both raise an
--     error on any input that §3.4 or §3.6 rejects.
--   canon.MAX_DEPTH
--     127, the deepest container level a decoder accepts (§3.6).
--   canon.sort_mods(mods) -> array
--     Returns a new array of the elements of the array `mods`, sorted ascending by the bytes of
--     canon.encode(element) (§3.5). `mods` is not changed. Elements with equal encodings may come
--     in any order. Raises an error if an element cannot be encoded.
--
-- Requiring lib.canon creates no globals.

local byte, char, find, format, sub = string.byte, string.char, string.find, string.format, string.sub
local concat, sort = table.concat, table.sort
local floor, huge = math.floor, math.huge

local canon = {}

-- The deepest container a decoder accepts, as tc_core::canon::MAX_DEPTH (§3.6).
canon.MAX_DEPTH = 127
local MAX_DEPTH = canon.MAX_DEPTH
local MAX_INT_KEY = 2 ^ 53
local NEG_ZERO = -0.0

local function fail(rule, path)
	error("canon: " .. rule .. ": " .. path, 2)
end

-- The typed path of the first `n` encoded keys on a key stack (§3.4); the root is "".
local function path_of(keys, n)
	if n == 0 then
		return ""
	end
	return "/" .. concat(keys, "/", 1, n)
end

-- Function markers -------------------------------------------------------------------------------

local FN = {}

function canon.fn(site, key)
	if type(site) ~= "string" or type(key) ~= "string" then
		error("canon: function marker needs a string site and key", 2)
	end
	return setmetatable({ site = site, key = key }, FN)
end

-- Spec: crosscheck.md §3.1. A marker is known by its private metatable, never by
-- its shape, so a plain table with a "$fn" key encodes as ordinary keys.
local function is_fn(v)
	return type(v) == "table" and rawequal(getmetatable(v), FN)
end
canon.is_fn = is_fn

-- Strings ----------------------------------------------------------------------------------------

-- Spec: crosscheck.md §3.6. Strict UTF-8: no overlongs, no surrogates, nothing
-- above U+10FFFF and no truncated sequences.
local function valid_utf8(s)
	local i = find(s, "[\128-\255]")
	while i do
		local c, c2 = byte(s, i, i + 1)
		local len = c >= 0xF0 and 4 or c >= 0xE0 and 3 or 2
		local lo = (c == 0xE0 and 0xA0) or (c == 0xF0 and 0x90) or 0x80
		local hi = (c == 0xED and 0x9F) or (c == 0xF4 and 0x8F) or 0xBF
		if c < 0xC2 or c > 0xF4 or not c2 or c2 < lo or c2 > hi then
			return false
		end
		for j = i + 2, i + len - 1 do
			local cj = byte(s, j)
			if not cj or cj < 0x80 or cj > 0xBF then
				return false
			end
		end
		i = find(s, "[\128-\255]", i + len)
	end
	return true
end

-- Spec: crosscheck.md §3.1. RFC 8785 short escapes, lowercase \u00xx for the other
-- controls, everything else raw (U+007F included, so the class is not %c).
local ESCAPES = {
	['"'] = '\\"', ["\\"] = "\\\\", ["\b"] = "\\b", ["\t"] = "\\t", ["\n"] = "\\n", ["\f"] = "\\f", ["\r"] = "\\r",
}
for c = 0, 31 do
	ESCAPES[char(c)] = ESCAPES[char(c)] or format("\\u%04x", c)
end

local function quote(s, keys, depth)
	if not valid_utf8(s) then
		fail("invalid UTF-8", path_of(keys, depth))
	end
	return '"' .. s:gsub('[%z\1-\31"\\]', ESCAPES) .. '"'
end

-- Numbers ----------------------------------------------------------------------------------------

-- Spec: crosscheck.md §3.1. -0, the infinities and NaN (any sign) are markers.
local function number_text(x)
	if x ~= x then
		return '{"$f":"nan"}'
	elseif x == huge then
		return '{"$f":"inf"}'
	elseif x == -huge then
		return '{"$f":"-inf"}'
	elseif x == 0 then
		return 1 / x < 0 and '{"$f":"-0"}' or "0"
	end
	return format("%.17g", x)
end

-- Keys -------------------------------------------------------------------------------------------

-- Spec: crosscheck.md §3.2. Returns nil for a key that has no encoding.
local function encode_key(k)
	if type(k) == "string" then
		local s = k:gsub("~", "~0"):gsub("/", "~1")
		local first = byte(s, 1)
		if first == 35 then -- "#"
			s = "~2" .. sub(s, 2)
		elseif first == 36 then -- "$"
			s = "~3" .. sub(s, 2)
		end
		return s
	elseif type(k) == "number" and k == floor(k) and k >= -MAX_INT_KEY and k <= MAX_INT_KEY then
		return k == 0 and "#0" or format("#%.0f", k)
	end
	return nil
end
canon.encode_key = encode_key

-- The `n` of a table whose keys are exactly 1..n (n >= 1), else nil. Uses the key set, never `#`.
local function sequence_length(t)
	local count, max = 0, 0
	for k in next, t do
		if type(k) ~= "number" or k < 1 or k ~= floor(k) then
			return nil
		end
		count = count + 1
		if k > max then
			max = k
		end
	end
	if count > 0 and max == count then
		return count
	end
	return nil
end

-- Encoding ---------------------------------------------------------------------------------------

-- A non-empty table that is not a marker: an interior node of the flattened form.
local function is_branch(v)
	return type(v) == "table" and not is_fn(v) and next(v) ~= nil
end

-- The entries of a non-empty, non-marker table in canonical order (§3.3): whether it is an array,
-- its encoded keys and its values. An object's keys sort by the bytes of their §3.2 form; LuaJIT
-- compares strings bytewise (PUC Lua's strcoll does not), so `<` is that byte order.
local function entries(t, keys, depth)
	local encoded, values = {}, {}
	local n = sequence_length(t)
	if n then
		for i = 1, n do
			encoded[i], values[i] = "#" .. i, t[i]
		end
		return true, encoded, values
	end
	local raw = {}
	for k in next, t do
		local e = encode_key(k)
		if not e then
			fail("unsupported " .. type(k) .. " key", path_of(keys, depth))
		end
		encoded[#encoded + 1] = e
		raw[e] = k
	end
	sort(encoded)
	for i = 1, #encoded do
		values[i] = t[raw[encoded[i]]]
	end
	return false, encoded, values
end

-- `open` holds the tables on the current path, so a cycle fails instead of overflowing the stack.
local function enter(t, open, keys, depth)
	if open[t] then
		fail("table contains itself", path_of(keys, depth))
	end
	open[t] = true
end

-- Appends the nested encoding of `v` to `out`; `keys[1..depth]` is the encoded path to `v`.
local function encode_into(v, out, keys, depth, open)
	local kind = type(v)
	if kind == "number" then
		out[#out + 1] = number_text(v)
	elseif kind == "string" then
		out[#out + 1] = quote(v, keys, depth)
	elseif kind == "boolean" then
		out[#out + 1] = v and "true" or "false"
	elseif kind == "table" and is_fn(v) then
		out[#out + 1] = '{"$fn":' .. quote(v.site, keys, depth) .. ',"key":' .. quote(v.key, keys, depth) .. "}"
	elseif kind == "table" and next(v) == nil then
		-- Spec: crosscheck.md §3.1. Lua cannot tell [] from {}; one explicit shape.
		out[#out + 1] = '{"$t":"empty"}'
	elseif kind == "table" then
		enter(v, open, keys, depth)
		local is_array, encoded, values = entries(v, keys, depth)
		out[#out + 1] = is_array and "[" or "{"
		for i = 1, #encoded do
			if i > 1 then
				out[#out + 1] = ","
			end
			if not is_array then
				out[#out + 1] = quote(encoded[i], keys, depth) .. ":"
			end
			keys[depth + 1] = encoded[i]
			encode_into(values[i], out, keys, depth + 1, open)
		end
		out[#out + 1] = is_array and "]" or "}"
		open[v] = nil
	else
		fail("unsupported " .. kind .. " value", path_of(keys, depth))
	end
end

function canon.encode(v)
	local out = {}
	encode_into(v, out, {}, 0, {})
	return concat(out)
end

-- Spec: crosscheck.md §3.4. Paths sort by their bytes as a whole, not per level, so
-- "/a!" comes before "/a/b"; markers and empty tables are leaves.
function canon.encode_flat(t)
	if not is_branch(t) then
		fail("flattened form needs a non-empty table at the root", "")
	end
	local paths, leaves, keys, open = {}, {}, {}, {}
	local function collect(v, depth)
		if not is_branch(v) then
			local path, out = path_of(keys, depth), {}
			encode_into(v, out, keys, depth, open)
			paths[#paths + 1] = path
			leaves[path] = concat(out)
			return
		end
		enter(v, open, keys, depth)
		local _, encoded, values = entries(v, keys, depth)
		for i = 1, #encoded do
			keys[depth + 1] = encoded[i]
			collect(values[i], depth + 1)
		end
		open[v] = nil
	end
	collect(t, 0)
	sort(paths)
	local out = {}
	for i, path in ipairs(paths) do
		out[i] = quote(path, keys, 0) .. ":" .. leaves[path]
	end
	return "{" .. concat(out, ",") .. "}"
end

-- Mod lists sort by the bytes of each mod's complete nested encoding (§3.5).
function canon.sort_mods(mods)
	local n = type(mods) == "table" and (next(mods) == nil and 0 or sequence_length(mods))
	if not n then
		fail("mod list is not an array", "")
	end
	local items, sorted = {}, {}
	for i = 1, n do
		items[i] = { canon.encode(mods[i]), mods[i] }
	end
	sort(items, function(a, b)
		return a[1] < b[1]
	end)
	for i = 1, n do
		sorted[i] = items[i][2]
	end
	return sorted
end

-- Decoding ---------------------------------------------------------------------------------------

local TOO_DEEP = "nested deeper than " .. MAX_DEPTH .. " levels"
local KEY_ESCAPES = { ["0"] = "~", ["1"] = "/" }
local LEADING_KEY_ESCAPES = { ["0"] = "~", ["1"] = "/", ["2"] = "#", ["3"] = "$" }

-- Spec: crosscheck.md §3.2 and §3.6. The table key of an encoded key, or nil and a
-- rule for a key the encoder cannot produce.
local function decode_key(s)
	local first = byte(s, 1)
	if first == 35 then -- "#"
		if s == "#0" then
			return 0
		end
		local sign, digits = s:match("^#(%-?)([1-9]%d*)$")
		if not digits then
			return nil, "malformed key"
		end
		-- Compare digits, not the parsed double: 2^53 + 1 would round down to 2^53.
		if #digits > 16 or (#digits == 16 and digits > "9007199254740992") then
			return nil, "integer table key is outside ±2^53"
		end
		return tonumber(sign .. digits)
	elseif first == 36 or find(s, "/", 1, true) then -- a raw "$" or "/"
		return nil, "malformed key"
	end
	local parts, from = {}, 1
	while true do
		local at = find(s, "~", from, true)
		if not at then
			break
		end
		local unescaped = (at == 1 and LEADING_KEY_ESCAPES or KEY_ESCAPES)[sub(s, at + 1, at + 1)]
		if not unescaped then
			return nil, "malformed key"
		end
		parts[#parts + 1] = sub(s, from, at - 1) .. unescaped
		from = at + 2
	end
	parts[#parts + 1] = sub(s, from)
	return concat(parts)
end

local function skip(s, pos)
	local _, last = find(s, "^[ \t\n\r]*", pos)
	return last + 1
end

local function syntax(pos, keys, depth)
	fail("invalid JSON at byte " .. pos, path_of(keys, depth))
end

local function utf8_char(cp)
	if cp < 0x80 then
		return char(cp)
	elseif cp < 0x800 then
		return char(0xC0 + floor(cp / 0x40), 0x80 + cp % 0x40)
	elseif cp < 0x10000 then
		return char(0xE0 + floor(cp / 0x1000), 0x80 + floor(cp / 0x40) % 0x40, 0x80 + cp % 0x40)
	end
	local low = 0x80 + floor(cp / 0x40) % 0x40
	return char(0xF0 + floor(cp / 0x40000), 0x80 + floor(cp / 0x1000) % 0x40, low, 0x80 + cp % 0x40)
end

local UNESCAPES = { ['"'] = '"', ["\\"] = "\\", ["/"] = "/", b = "\b", f = "\f", n = "\n", r = "\r", t = "\t" }

local function hex4(s, at)
	local digits = s:match("^\\u(%x%x%x%x)", at)
	return digits and tonumber(digits, 16)
end

-- Parses the string whose opening quote is at `pos`; returns it and the position after it.
local function parse_string(s, pos, keys, depth)
	local parts, i = {}, pos + 1
	while true do
		local at = find(s, '["\\%z\1-\31]', i)
		if not at then
			syntax(#s + 1, keys, depth)
		end
		parts[#parts + 1] = sub(s, i, at - 1)
		local c = byte(s, at)
		if c == 34 then
			i = at + 1
			break
		elseif c ~= 92 then
			syntax(at, keys, depth)
		end
		local cp = hex4(s, at)
		if cp then
			i = at + 6
			-- Spec: crosscheck.md §3.6. A surrogate escape must be a complete pair.
			if cp >= 0xD800 and cp <= 0xDFFF then
				local low = cp <= 0xDBFF and hex4(s, i)
				if not low or low < 0xDC00 or low > 0xDFFF then
					fail("lone surrogate escape", path_of(keys, depth))
				end
				cp = 0x10000 + (cp - 0xD800) * 0x400 + (low - 0xDC00)
				i = i + 6
			end
			parts[#parts + 1] = utf8_char(cp)
		else
			local unescaped = UNESCAPES[sub(s, at + 1, at + 1)]
			if not unescaped then
				syntax(at, keys, depth)
			end
			parts[#parts + 1] = unescaped
			i = at + 2
		end
	end
	local str = concat(parts)
	if not valid_utf8(str) then
		fail("invalid UTF-8", path_of(keys, depth))
	end
	return str, i
end

-- Spec: crosscheck.md §3.6. LuaJIT's tonumber (lj_strscan) rounds a decimal literal
-- correctly, ties to even; the JSON grammar is checked first because tonumber accepts more.
local function parse_number(s, pos, keys, depth)
	local sign, int = s:match("^(%-?)(%d+)", pos)
	if not int or (#int > 1 and byte(int, 1) == 48) then
		syntax(pos, keys, depth)
	end
	local _, mantissa = find(s, "^%.%d+", pos + #sign + #int)
	mantissa = mantissa or pos + #sign + #int - 1
	local _, exp = find(s, "^[eE][+-]?%d+", mantissa + 1)
	local last = exp or mantissa
	local x = tonumber(sub(s, pos, last))
	-- LuaJIT's tonumber returns nil once an exponent passes about 6.5 million. Such a literal is
	-- ±0 if its mantissa is zero or its exponent negative (§3.6: underflow), else it overflows.
	if x == nil and exp then
		if find(sub(s, pos, mantissa), "[1-9]") and byte(s, mantissa + 2) ~= 45 then -- "-"
			fail("number outside the double range", path_of(keys, depth))
		end
		x = 0
	end
	if x == nil then
		fail("number did not parse", path_of(keys, depth))
	elseif x == huge or x == -huge then
		fail("number outside the double range", path_of(keys, depth))
	elseif x == 0 and sign == "-" then
		x = NEG_ZERO
	end
	return x, last + 1
end

local MARKERS = {
	["$f"] = { ["-0"] = NEG_ZERO, inf = huge, ["-inf"] = -huge, nan = 0 / 0 },
	["$t"] = { empty = true },
}

-- Spec: crosscheck.md §3.6. An object with a `$` key is exactly one marker.
local function marker(names, values, keys, depth)
	if #names == 1 and type(values[1]) == "string" then
		local value = MARKERS[names[1]] and MARKERS[names[1]][values[1]]
		if value == true then
			return {}
		elseif value ~= nil then
			return value
		end
	elseif #names == 2 and type(values[1]) == "string" and type(values[2]) == "string" then
		if names[1] == "$fn" and names[2] == "key" then
			return canon.fn(values[1], values[2])
		elseif names[1] == "key" and names[2] == "$fn" then
			return canon.fn(values[2], values[1])
		end
	end
	fail("malformed marker", path_of(keys, depth))
end

local parse_value

-- Parses the members of the array or object opening at `pos`, calling item(pos) -> pos for each,
-- and returns the position after the closing byte. A container's JSON level (§3.6) is 1 at the
-- top and its path is keys[1..level - 1]. The level is checked before descending, so too deep an
-- input fails without growing the C stack.
local function members(s, pos, keys, level, close, item)
	local depth = level - 1
	if level > MAX_DEPTH then
		fail(TOO_DEEP, path_of(keys, depth))
	end
	pos = skip(s, pos + 1)
	if byte(s, pos) == close then
		fail("empty array or object", path_of(keys, depth))
	end
	while true do
		pos = skip(s, item(pos))
		local c = byte(s, pos)
		if c == close then
			return pos + 1
		elseif c ~= 44 then -- ","
			syntax(pos, keys, depth)
		end
		pos = skip(s, pos + 1)
	end
end

-- Parses `"name":` at `pos`; returns the name and the position of the value.
local function member_name(s, pos, keys, depth)
	if byte(s, pos) ~= 34 then
		syntax(pos, keys, depth)
	end
	local name
	name, pos = parse_string(s, pos, keys, depth)
	pos = skip(s, pos)
	if byte(s, pos) ~= 58 then -- ":"
		syntax(pos, keys, depth)
	end
	return name, skip(s, pos + 1)
end

local function parse_array(s, pos, keys, level)
	local t, n = {}, 0
	pos = members(s, pos, keys, level, 93, function(at)
		n = n + 1
		keys[level] = "#" .. n
		t[n], at = parse_value(s, at, keys, level + 1)
		return at
	end)
	return t, pos
end

local function parse_object(s, pos, keys, level)
	local t, names, values, has_marker = {}, {}, {}, false
	pos = members(s, pos, keys, level, 125, function(at)
		local name, key, rule
		name, at = member_name(s, at, keys, level - 1)
		if byte(name, 1) == 36 then -- "$": the object must be a marker
			has_marker = true
		else
			key, rule = decode_key(name)
			if key == nil then
				fail(rule, path_of(keys, level - 1))
			end
		end
		keys[level] = name
		local value
		value, at = parse_value(s, at, keys, level + 1)
		names[#names + 1], values[#values + 1] = name, value
		if key ~= nil then
			if t[key] ~= nil then
				fail("duplicate key", path_of(keys, level - 1))
			end
			t[key] = value
		end
		return at
	end)
	if has_marker then
		return marker(names, values, keys, level - 1), pos
	elseif sequence_length(t) then
		fail("object with the keys of an array", path_of(keys, level - 1))
	end
	return t, pos
end

-- Parses the value at `pos`; `level` is its JSON level if it is a container.
function parse_value(s, pos, keys, level)
	local c = byte(s, pos)
	if c == 123 then
		return parse_object(s, pos, keys, level)
	elseif c == 91 then
		return parse_array(s, pos, keys, level)
	elseif c == 34 then
		return parse_string(s, pos, keys, level - 1)
	elseif c == 45 or (c and c >= 48 and c <= 57) then
		return parse_number(s, pos, keys, level - 1)
	elseif sub(s, pos, pos + 3) == "true" then
		return true, pos + 4
	elseif sub(s, pos, pos + 4) == "false" then
		return false, pos + 5
	elseif sub(s, pos, pos + 3) == "null" then
		fail("null has no encoding", path_of(keys, level - 1))
	end
	syntax(pos, keys, level - 1)
end

-- Runs parse(pos) -> pos on the whole of `s`, rejecting anything but whitespace after it.
local function parse_all(s, parse)
	if type(s) ~= "string" then
		fail("input is not a string", "")
	end
	local pos = skip(s, parse(skip(s, 1)))
	if pos <= #s then
		syntax(pos, {}, 0)
	end
end

function canon.decode(s)
	local value
	parse_all(s, function(pos)
		value, pos = parse_value(s, pos, {}, 1)
		return pos
	end)
	return value
end

-- Splits a typed path into its decoded keys, writing the encoded keys to `keys` for messages.
-- Stops past MAX_DEPTH keys, so a huge path costs no more than a legal one.
local function split_path(path, keys)
	if byte(path, 1) ~= 47 then -- "/"
		fail("malformed typed path", "")
	end
	local decoded, n, from = {}, 0, 2
	repeat
		if n == MAX_DEPTH then
			fail(TOO_DEEP, path_of(keys, n))
		end
		local at = find(path, "/", from, true)
		local segment = sub(path, from, at and at - 1 or #path)
		local key, rule = decode_key(segment)
		if key == nil then
			fail(rule, path_of(keys, n))
		end
		n = n + 1
		keys[n], decoded[n] = segment, key
		from = at and at + 1
	until not at
	return decoded, n
end

-- Spec: crosscheck.md §3.4. `interior` marks the tables that paths run through, so
-- a path through a leaf ({"$t":"empty"} included) or a leaf on an interior path fails.
local function insert(root, interior, decoded, n, leaf, keys)
	local node = root
	for i = 1, n - 1 do
		local child = node[decoded[i]]
		if child == nil then
			child = {}
			interior[child] = true
			node[decoded[i]] = child
		elseif not interior[child] then
			fail("path is both a leaf and a table", path_of(keys, i))
		end
		node = child
	end
	local existing = node[decoded[n]]
	if existing ~= nil then
		fail(interior[existing] and "path is both a leaf and a table" or "duplicate path", path_of(keys, n))
	end
	node[decoded[n]] = leaf
end

function canon.decode_flat(s)
	local root, interior, keys = {}, {}, {}
	interior[root] = true
	parse_all(s, function(pos)
		if byte(s, pos) ~= 123 then -- "{"
			fail("flattened form needs a non-empty table at the root", "")
		end
		return members(s, pos, keys, 1, 125, function(at)
			local path
			path, at = member_name(s, at, keys, 0)
			local decoded, n = split_path(path, keys)
			-- A leaf at n keys is at nested level n + 1, so a marker leaf is held to the nested
			-- form's limit (§3.4: at most 127 keys, or 126 with a marker leaf).
			local leaf
			leaf, at = parse_value(s, at, keys, n + 1)
			if is_branch(leaf) then
				fail("table where a leaf belongs", path_of(keys, n))
			end
			insert(root, interior, decoded, n, leaf, keys)
			return at
		end)
	end)
	return root
end

return canon
