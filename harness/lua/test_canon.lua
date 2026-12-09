-- Self-test for lib/canon.lua, the canonical encoding of docs/design/crosscheck.md §3.
-- Run it with `cargo xtask harness run test_canon`. A failing case prints its name and a byte diff
-- to stderr, and the script exits 1. If every case passes, it prints one JSON line to stdout.
--
-- Expected bytes are copied from the Rust goldens; each table names its source test in
-- crates/core/tests/. Rows marked "derived" are not in the Rust suite. They follow §3 and were
-- checked against tc_core::canon, except for the Lua-only rows (invalid UTF-8, unsupported Lua
-- types, mod sort order).
--
-- API that lib/canon.lua provides (`require("lib.canon")`):
--
--   canon.encode(v) -> string
--     The nested form (§3.1 to §3.3). Numbers, booleans and strings are leaves. -0, +inf, -inf and
--     NaN are plain Lua numbers that encode as their `$f` markers. A table is an array, an object or
--     {"$t":"empty"} according to its keys alone. Raises an error for:
--       - a key that is neither a string nor an integer-valued number with |k| <= 2^53;
--       - invalid UTF-8 in any string or key;
--       - any other value type: a raw function, a coroutine or a userdata.
--   canon.encode_flat(t) -> string
--     The flattened form (§3.4). Raises every error encode raises, and also an error unless t is a
--     non-empty table that is not a marker. It does not check depth (§3.6).
--   canon.fn(site, key) -> marker
--     The value that encodes as {"$fn":site,"key":key}. `site` is "<file relative to PoB
--     src/>:<linedefined>" and `key` is the stable key (ADR-0002, embedded functions). A marker
--     is a leaf in both forms. A raw function value is an error, because its stable key cannot be
--     derived from it; the caller converts it to a marker. A marker is recognised by identity (a
--     private metatable or a weak-keyed registry), never by its keys: a plain table with the
--     keys "$fn" and "key", "$f" or "$t" is an ordinary table whose keys are escaped (§3.2).
--   canon.is_fn(v) -> boolean
--     True exactly for a marker made by canon.fn or returned by decode.
--   canon.decode(s) -> value
--   canon.decode_flat(s) -> table
--     The inverses of encode and encode_flat. `$f` markers become numbers, {"$t":"empty"} becomes
--     a new {}, `$fn` becomes a canon.fn marker and `#k` keys become number keys. Both raise an
--     error on any input that §3.4 or §3.6 rejects.
--   canon.sort_mods(mods) -> array
--     Returns a new array of the elements of the array `mods`, sorted ascending by the bytes of
--     canon.encode(element) (§3.5). `mods` is not changed. Elements with equal encodings may come
--     in any order. Raises an error if an element cannot be encoded.
--
-- Requiring lib.canon creates no globals.

local before = {}
for name in pairs(_G) do
	before[name] = true
end

local loaded, canon = pcall(require, "lib.canon")
if not loaded then
	io.stderr:write("test_canon: cannot load lib.canon: ", tostring(canon), "\n")
	os.exit(1)
end

local NEG_ZERO = -0.0
local INF = math.huge
local NAN = 0 / 0
local TWO_53 = 2 ^ 53
assert(NEG_ZERO == 0 and 1 / NEG_ZERO == -INF, "test setup: -0.0 is not negative zero")
assert(NAN ~= NAN, "test setup: 0/0 is not NaN")

-- Case bookkeeping ------------------------------------------------------------------------------

local categories = {}
local tally = {}
local failed_total = 0
local run_total = 0

local function record(category, passed)
	local entry = tally[category]
	if not entry then
		entry = { run = 0, failed = 0 }
		tally[category] = entry
		categories[#categories + 1] = category
	end
	entry.run = entry.run + 1
	run_total = run_total + 1
	if not passed then
		entry.failed = entry.failed + 1
		failed_total = failed_total + 1
	end
end

local function fail(category, name, detail)
	io.stderr:write("FAIL [", category, "] ", name, "\n", detail, "\n")
end

local function excerpt(s, at)
	local from = math.max(1, at - 40)
	local to = at + 40
	return (from > 1 and "..." or "") .. s:sub(from, to) .. (#s > to and "..." or "")
end

local function first_difference(a, b)
	local n = math.min(#a, #b)
	for i = 1, n do
		if a:byte(i) ~= b:byte(i) then
			return i
		end
	end
	return n + 1
end

-- Asserts that produce() returns exactly the bytes `want`.
local function expect_bytes(category, name, produce, want)
	local ok, got = pcall(produce)
	local passed = ok and got == want
	record(category, passed)
	if passed then
		return
	end
	if not ok then
		fail(category, name, "  raised: " .. tostring(got) .. "\n  want:   " .. excerpt(want, 1))
	elseif type(got) ~= "string" then
		fail(category, name, "  returned a " .. type(got) .. "\n  want: " .. excerpt(want, 1))
	else
		local at = first_difference(got, want)
		fail(category, name, string.format(
			"  first difference at byte %d (got %d bytes, want %d)\n  got:  %s\n  want: %s",
			at, #got, #want, excerpt(got, at), excerpt(want, at)
		))
	end
end

-- Asserts that produce() raises an error.
local function expect_error(category, name, produce)
	local ok, got = pcall(produce)
	record(category, not ok)
	if ok then
		local shown = type(got) == "string" and excerpt(got, 1) or type(got)
		fail(category, name, "  expected an error, returned: " .. shown)
	end
end

-- Asserts that decoding the JSON number text `json` gives exactly the double `want`.
local function expect_number(category, name, json, want)
	local ok, got = pcall(canon.decode, json)
	local passed = ok and type(got) == "number" and got == want
	record(category, passed)
	if not passed then
		local shown = ok and (type(got) == "number" and string.format("%.17g", got) or type(got))
			or ("raised: " .. tostring(got))
		fail(category, name, string.format("  got:  %s\n  want: %.17g", shown, want))
	end
end

local function encode(v)
	return function()
		return canon.encode(v)
	end
end

local function encode_flat(v)
	return function()
		return canon.encode_flat(v)
	end
end

-- Each nested vector encodes to its bytes, and its bytes decode and re-encode to the same bytes.
local function nested_vectors(category, vectors)
	for _, row in ipairs(vectors) do
		local name, value, bytes = row[1], row[2], row[3]
		expect_bytes(category, name, encode(value), bytes)
		expect_bytes("decode round trip", category .. ": " .. name, function()
			return canon.encode(canon.decode(bytes))
		end, bytes)
	end
end

local function fn(site, key)
	return canon.fn(site, key)
end

-- The module ------------------------------------------------------------------------------------

do
	local added = {}
	for name in pairs(_G) do
		if not before[name] then
			added[#added + 1] = tostring(name)
		end
	end
	table.sort(added)
	record("module", #added == 0)
	if #added > 0 then
		fail("module", "requiring lib.canon creates no globals", "  new globals: " .. table.concat(added, ", "))
	end
end

-- Leaf values: crates/core/tests/canon_vectors.rs, NUMBERS --------------------------------------

nested_vectors("number", {
	{ "positive zero", 0, "0" },
	{ "negative zero", NEG_ZERO, [==[{"$f":"-0"}]==] },
	{ "positive infinity", INF, [==[{"$f":"inf"}]==] },
	{ "negative infinity", -INF, [==[{"$f":"-inf"}]==] },
	{ "nan", NAN, [==[{"$f":"nan"}]==] },
	{ "one tenth", 0.1, "0.10000000000000001" },
	{ "one third", 1 / 3, "0.33333333333333331" },
	{ "1e21", 1e21, "1e+21" },
	{ "1e-7", 1e-7, "9.9999999999999995e-08" },
	{ "smallest subnormal", 2 ^ -1074, "4.9406564584124654e-324" },
	{ "largest subnormal", 2 ^ -1022 - 2 ^ -1074, "2.2250738585072009e-308" },
	{ "plus 2^53", TWO_53, "9007199254740992" },
	{ "minus 2^53", -TWO_53, "-9007199254740992" },
	{ "f64 max", (2 - 2 ^ -52) * 2 ^ 1023, "1.7976931348623157e+308" },
	{ "negative fraction", -1.5, "-1.5" },
	{ "exponent 16 is the last fixed", 1e16, "10000000000000000" },
	{ "exponent 17 is exponential", 1e17, "1e+17" },
	{ "exponent -4 is the last fixed", 1e-4, "0.0001" },
	{ "exponent -5 is exponential", 1e-5, "1.0000000000000001e-05" },
	{ "rounding tie to even", 1234567890123456.25, "1234567890123456.2" },
	{ "rounding tie up to even", 1234567890123456.75, "1234567890123456.8" },
	-- derived: §3.1, NaN sign is not preserved
	{ "nan with the sign bit set", -NAN, [==[{"$f":"nan"}]==] },
})

-- canon_vectors.rs, canon_value_and_table_vectors_match_exactly (first four rows)
nested_vectors("leaf", {
	{ "true", true, "true" },
	{ "false", false, "false" },
	{ "empty table", {}, [==[{"$t":"empty"}]==] },
	{ "function", fn("Modules/CalcTools.lua:12", "k"), [==[{"$fn":"Modules/CalcTools.lua:12","key":"k"}]==] },
	-- derived: §3.1, string escapes apply inside $fn
	{ "function site and key are escaped", fn('Mod"s/a.lua:3', "k\n"), [==[{"$fn":"Mod\"s/a.lua:3","key":"k\n"}]==] },
	-- derived: every marker as an array element
	{
		"every marker inside an array",
		{ NEG_ZERO, INF, -INF, NAN, {}, fn("x:1", "k") },
		[==[[{"$f":"-0"},{"$f":"inf"},{"$f":"-inf"},{"$f":"nan"},{"$t":"empty"},{"$fn":"x:1","key":"k"}]]==],
	},
})

-- Strings: canon_vectors.rs, STRINGS ------------------------------------------------------------

nested_vectors("string", {
	{ "quote and backslash", 'a"b\\c', [==["a\"b\\c"]==] },
	{ "backspace", "\8", [==["\b"]==] },
	{ "tab", "\t", [==["\t"]==] },
	{ "line feed", "\n", [==["\n"]==] },
	{ "form feed", "\12", [==["\f"]==] },
	{ "carriage return", "\r", [==["\r"]==] },
	{ "nul", "\0", [==["\u0000"]==] },
	{ "other control", "\1", [==["\u0001"]==] },
	{ "vertical tab in lowercase hex", "\11", [==["\u000b"]==] },
	{ "escape in lowercase hex", "\27", [==["\u001b"]==] },
	{ "last control", "\31", [==["\u001f"]==] },
	{
		"slash, delete, separators and non-ascii raw",
		"/\127\226\128\168\195\169",
		'"/\127\226\128\168\195\169"',
	},
	-- derived: §3.1
	{ "space after the last control is raw", "\31 ", [==["\u001f "]==] },
	{ "u+2029 and a four-byte character raw", "\226\128\169\240\159\152\128", '"\226\128\169\240\159\152\128"' },
	{ "u+e000 after the surrogates is raw", "\238\128\128", '"\238\128\128"' },
	{ "u+ffff is raw", "\239\191\191", '"\239\191\191"' },
	{ "u+10ffff is raw", "\244\143\191\191", '"\244\143\191\191"' },
})

-- Keys: canon_vectors.rs, STRING_KEYS, each as the only key of a table ---------------------------

do
	local keys = {
		{ "string 1 is not index 1", "1", "1" },
		{ "leading hash", "#1", "~21" },
		{ "slash", "a/b", "a~1b" },
		{ "tilde", "~", "~0" },
		{ "tilde then 1 is not a slash", "~1", "~01" },
		{ "leading dollar is not a marker", "$f", "~3f" },
		{ "only a leading hash or dollar is escaped", "a#$", "a#$" },
		{ "lone hash", "#", "~2" },
		{ "empty", "", "" },
		{ "control character", "a\tb", [==[a\tb]==] },
	}
	local vectors = {}
	for i, row in ipairs(keys) do
		vectors[i] = { row[1], { [row[2]] = 1 }, '{"' .. row[3] .. '":1}' }
	end
	nested_vectors("key", vectors)
end

-- Tables: canon_vectors.rs, canon_value_and_table_vectors_match_exactly ---------------------------

nested_vectors("table", {
	{ "sequence", { 1, "1" }, [==[[1,"1"]]==] },
	{
		"keys sort before json escaping",
		{ ["a#"] = 4, ['a"'] = 3, ["\t"] = 2, ["\1"] = 1 },
		[==[{"\u0001":1,"\t":2,"a\"":3,"a#":4}]==],
	},
	{
		"keys sort by encoded bytes",
		{ ["~"] = 1, a = 2, ["!"] = 3, [2] = 4, [10] = 5, [-1] = 6, [0] = 7 },
		[==[{"!":3,"#-1":6,"#0":7,"#10":5,"#2":4,"a":2,"~0":1}]==],
	},
	{ "mixed table", { 1, 2, x = 3 }, [==[{"#1":1,"#2":2,"x":3}]==] },
	{ "gapped integer keys", { 1, nil, 3 }, [==[{"#1":1,"#3":3}]==] },
	{
		"keys at plus and minus 2^53",
		{ [TWO_53] = 1, [-TWO_53] = 2 },
		[==[{"#-9007199254740992":2,"#9007199254740992":1}]==],
	},
	{ "empty table nested at depth", { a = { b = { {} } } }, [==[{"a":{"b":[{"$t":"empty"}]}}]==] },
	-- derived: the collision cases of §3.4 in nested form
	{ "string 1 versus index 1", { ["1"] = 1, [1] = 2 }, [==[{"#1":2,"1":1}]==] },
	{ "string #1 versus index 1", { ["#1"] = 1, [1] = 2 }, [==[{"#1":2,"~21":1}]==] },
	{ "string a/b versus nested a.b", { ["a/b"] = 1, a = { b = 2 } }, [==[{"a":{"b":2},"a~1b":1}]==] },
	{ "tilde, tilde 1 and slash", { ["~"] = 1, ["~1"] = 2, ["/"] = 3 }, [==[{"~0":1,"~01":2,"~1":3}]==] },
	{ "string $f versus a marker", { ["$f"] = "-0", x = NEG_ZERO }, [==[{"x":{"$f":"-0"},"~3f":"-0"}]==] },
	-- derived: §3.2 and §3.3
	{ "key -0 is the slot of key 0", { [NEG_ZERO] = 7 }, [==[{"#0":7}]==] },
	{ "key 0 does not start an array", { [0] = "z", "a" }, [==[{"#0":"z","#1":"a"}]==] },
	{ "keys compare as bytes, not by locale", { Z = 1, z = 2, ["\195\169"] = 3 }, '{"Z":1,"z":2,"\195\169":3}' },
	{ "a key that is a prefix sorts first", { a = 1, ["a\0"] = 2, ["a\1"] = 3 }, [==[{"a":1,"a\u0000":2,"a\u0001":3}]==] },
	{ "function marker as a value", { f = fn("x:1", "k") }, [==[{"f":{"$fn":"x:1","key":"k"}}]==] },
	-- derived: a plain table is never a marker, whatever its keys
	{ "plain table shaped like a function marker", { ["$fn"] = "x:1", key = "k" }, [==[{"key":"k","~3fn":"x:1"}]==] },
	{ "plain table shaped like a number marker", { ["$f"] = "-0" }, [==[{"~3f":"-0"}]==] },
	{ "plain table shaped like the empty marker", { ["$t"] = "empty" }, [==[{"~3t":"empty"}]==] },
})

-- Unsupported keys and values fail closed (§3.1, §3.2) ------------------------------------------

do
	local category = "encode error"
	local rows = {
		{ "boolean key", { [true] = 1 } },
		{ "table key", { [{}] = 1 } },
		{ "function key", { [print] = 1 } },
		{ "non-integer key", { [1.5] = 1 } },
		{ "infinite key", { [INF] = 1 } },
		{ "integer key above 2^53", { [TWO_53 + 2] = 1 } },
		{ "integer key below -2^53", { [-TWO_53 - 2] = 1 } },
		{ "non-integer key beside a sequence", { 1, 2, [2.5] = 3 } },
		{ "unsupported key nested at depth", { a = { { [false] = 1 } } } },
		{ "raw function value", print },
		{ "raw function in a table", { f = print } },
		{ "coroutine value", coroutine.create(print) },
		{ "userdata value", io.stderr },
		{ "lone continuation byte", "\128" },
		{ "byte 0xff", "\255" },
		{ "overlong encoding", "\192\128" },
		{ "utf-16 surrogate", "\237\160\128" },
		{ "truncated sequence", "\226\130" },
		{ "code point above u+10ffff", "\244\144\128\128" },
		{ "overlong three-byte encoding", "\224\128\128" },
		{ "overlong four-byte encoding", "\240\128\128\128" },
		{ "lead byte 0xf5", "\245\128\128\128" },
		{ "lead byte 0xc1", "\193\191" },
		{ "invalid utf-8 in a key", { ["\255"] = 1 } },
	}
	for _, row in ipairs(rows) do
		expect_error(category, row[1], encode(row[2]))
	end
	expect_error(category, "flat: boolean key", encode_flat({ a = { [true] = 1 } }))
end

-- Function markers are recognised by identity, never by their keys ------------------------------

do
	local category = "fn marker"
	local function is_fn(v)
		return function()
			return tostring(canon.is_fn(v))
		end
	end
	expect_bytes(category, "canon.fn makes a marker", is_fn(fn("x:1", "k")), "true")
	expect_bytes(category, "a plain table with the marker keys is not a marker", is_fn({ ["$fn"] = "x:1", key = "k" }), "false")
	expect_bytes(category, "decode makes a marker", function()
		return tostring(canon.is_fn(canon.decode([==[{"$fn":"x:1","key":"k"}]==])))
	end, "true")
	expect_bytes(category, "decoding escaped marker keys gives a plain table", function()
		return tostring(canon.is_fn(canon.decode([==[{"key":"k","~3fn":"x:1"}]==])))
	end, "false")
end

-- Insertion order never shows (§3.5) ------------------------------------------------------------

do
	local category = "insertion order"
	local golden = [==[{"!":3,"#-1":6,"#0":7,"#10":5,"#2":4,"a":2,"~0":1}]==]
	local entries = { { "~", 1 }, { "a", 2 }, { "!", 3 }, { 2, 4 }, { 10, 5 }, { -1, 6 }, { 0, 7 } }

	local function forward(list)
		local t = {}
		for i = 1, #list do
			t[list[i][1]] = list[i][2]
		end
		return t
	end

	local function reverse(list)
		local t = {}
		for i = #list, 1, -1 do
			t[list[i][1]] = list[i][2]
		end
		return t
	end

	local function churned(list)
		local t = {}
		for i = 1, 500 do
			t["junk" .. i] = i
		end
		for i = #list, 1, -1 do
			t[list[i][1]] = list[i][2]
		end
		for i = 1, 500 do
			t["junk" .. i] = nil
		end
		return t
	end

	local function strided(list)
		local t = {}
		local n = #list
		for i = 0, n - 1 do
			local entry = list[(i * 7) % n + 1]
			t[entry[1]] = entry[2]
		end
		return t
	end

	expect_bytes(category, "golden built forwards", encode(forward(entries)), golden)
	expect_bytes(category, "golden built backwards", encode(reverse(entries)), golden)
	expect_bytes(category, "golden built after inserting and deleting 500 keys", encode(churned(entries)), golden)
	expect_bytes(category, "flat golden built backwards", encode_flat(reverse(entries)),
		[==[{"/!":3,"/#-1":6,"/#0":7,"/#10":5,"/#2":4,"/a":2,"/~0":1}]==])

	local many = {}
	for i = 1, 150 do
		many[#many + 1] = { "k" .. i, i }
	end
	for i = 1, 100 do
		many[#many + 1] = { i, -i }
	end
	for i = 1, 50 do
		many[#many + 1] = { -i, { i, s = "x" .. i } }
	end
	assert(#many == 300 and 300 % 7 ~= 0, "test setup: the stride must be coprime to the count")
	local ok, reference = pcall(canon.encode, forward(many))
	local ok_flat, reference_flat = pcall(canon.encode_flat, forward(many))
	if ok and ok_flat then
		for _, build in ipairs({ { "backwards", reverse }, { "strided", strided }, { "churned", churned } }) do
			expect_bytes(category, "300 keys built " .. build[1] .. " match forwards", encode(build[2](many)), reference)
			expect_bytes(category, "flat 300 keys built " .. build[1] .. " match forwards",
				encode_flat(build[2](many)), reference_flat)
		end
	else
		record(category, false)
		fail(category, "300 keys built forwards", "  raised: " .. tostring(ok and reference_flat or reference))
	end

	-- canon_vectors.rs, encode_table_shape_follows_keys_not_variant: "object with keys 1..n"
	local backwards = {}
	backwards[2] = "b"
	backwards[1] = "a"
	expect_bytes(category, "keys 1..n inserted backwards still encode as an array", encode(backwards), [==[["a","b"]]==])
	-- derived: §3.3
	local shrunk = { 1, 2, 3 }
	shrunk[3] = nil
	expect_bytes(category, "a sequence whose last element was removed is a shorter array", encode(shrunk), "[1,2]")
end

-- Flattened form: crates/core/tests/canon_flat.rs, vectors() ------------------------------------

do
	local category = "flat"
	local vectors = {
		{
			"spec paths",
			{ MainHand = { PhysicalMin = 1 }, SkillDPS = { { dps = 2.5 } } },
			[==[{"/MainHand/PhysicalMin":1,"/SkillDPS/#1/dps":2.5}]==],
		},
		{ "string 1 versus index 1", { ["1"] = 1, [1] = 2 }, [==[{"/#1":2,"/1":1}]==] },
		{ "string #1 versus index 1", { ["#1"] = 1, [1] = 2 }, [==[{"/#1":2,"/~21":1}]==] },
		{ "string a/b versus nested a.b", { ["a/b"] = 1, a = { b = 2 } }, [==[{"/a/b":2,"/a~1b":1}]==] },
		{ "tilde, tilde 1 and slash", { ["~"] = 1, ["~1"] = 2, ["/"] = 3 }, [==[{"/~0":1,"/~01":2,"/~1":3}]==] },
		{ "string $f versus a marker", { ["$f"] = "-0", x = NEG_ZERO }, [==[{"/x":{"$f":"-0"},"/~3f":"-0"}]==] },
		{ "empty table nested at depth", { a = { b = {} } }, [==[{"/a/b":{"$t":"empty"}}]==] },
		{ "mixed array and hash", { 1, 2, x = { 3 } }, [==[{"/#1":1,"/#2":2,"/x/#1":3}]==] },
		{
			"keys at plus and minus 2^53",
			{ [TWO_53] = 1, [-TWO_53] = 2 },
			[==[{"/#-9007199254740992":2,"/#9007199254740992":1}]==],
		},
		{ "empty string keys", { [""] = { [""] = 1 } }, [==[{"//":1}]==] },
		{ "paths sort by bytes, not depth", { a = { b = 1 }, ["a!"] = 2 }, [==[{"/a!":2,"/a/b":1}]==] },
		{
			"paths sort before json escaping",
			{ ["a#"] = 4, ['a"'] = 3, ["\t"] = 2, ["\1"] = 1 },
			[==[{"/\u0001":1,"/\t":2,"/a\"":3,"/a#":4}]==],
		},
		{ "root array", { 1 }, [==[{"/#1":1}]==] },
		-- derived: a plain table shaped like a marker is a table, not a leaf
		{ "plain table shaped like a function marker", { ["$fn"] = "x:1", key = "k" }, [==[{"/key":"k","/~3fn":"x:1"}]==] },
		{ "plain table shaped like a number marker", { ["$f"] = "-0" }, [==[{"/~3f":"-0"}]==] },
		{ "plain table shaped like the empty marker", { ["$t"] = "empty" }, [==[{"/~3t":"empty"}]==] },
		-- derived: §3.4, every leaf kind; markers are leaves and are not descended into
		{
			"every leaf kind",
			{ b = true, e = {}, f = fn("x:1", "k"), n = NEG_ZERO, s = "x", z = 0, i = INF, j = -INF, q = NAN },
			[==[{"/b":true,"/e":{"$t":"empty"},"/f":{"$fn":"x:1","key":"k"},"/i":{"$f":"inf"},"/j":{"$f":"-inf"},"/n":{"$f":"-0"},"/q":{"$f":"nan"},"/s":"x","/z":0}]==],
		},
	}
	for _, row in ipairs(vectors) do
		local name, value, bytes = row[1], row[2], row[3]
		expect_bytes(category, name, encode_flat(value), bytes)
		expect_bytes("flat decode round trip", name, function()
			return canon.encode_flat(canon.decode_flat(bytes))
		end, bytes)
		local ok, nested = pcall(canon.encode, value)
		expect_bytes("flat decode round trip", name .. " (as nested)", function()
			assert(ok, nested)
			return canon.encode(canon.decode_flat(bytes))
		end, ok and nested or "")
	end

	-- canon_flat.rs, flat_root_that_is_not_a_non_empty_table_fails_closed
	expect_error("flat root error", "number", encode_flat(1))
	expect_error("flat root error", "empty table", encode_flat({}))
	-- derived: §3.4, a marker at the root is a leaf
	expect_error("flat root error", "function marker", encode_flat(fn("x:1", "k")))
end

-- Depth (§3.4, §3.6): canon_flat.rs decode_flat_depth_agrees_with_nested_decode and
-- canon_decode.rs decode_nesting_beyond_max_depth_fails_too_deep. MAX_DEPTH = 127.

do
	local category = "depth"
	local MAX_DEPTH = 127
	local MARKER = [==[{"$f":"-0"}]==]

	local function flat(keys, leaf)
		return '{"' .. string.rep("/a", keys) .. '":' .. leaf .. "}"
	end

	local function nest(levels, inner)
		return string.rep("[", levels) .. inner .. string.rep("]", levels)
	end

	local function deep(keys)
		local t = 1
		for _ = 1, keys do
			t = { a = t }
		end
		return t
	end

	-- derived: §3.6, encoders do not check depth
	expect_bytes(category, "encode_flat at the limit", encode_flat(deep(MAX_DEPTH)), flat(MAX_DEPTH, "1"))
	expect_bytes(category, "encode_flat past the limit still encodes", encode_flat(deep(MAX_DEPTH + 1)), flat(MAX_DEPTH + 1, "1"))
	expect_bytes(category, "encode past the limit still encodes", encode(deep(MAX_DEPTH + 1)),
		string.rep('{"a":', MAX_DEPTH + 1) .. "1" .. string.rep("}", MAX_DEPTH + 1))

	local function round_trip_flat(json)
		return function()
			return canon.encode_flat(canon.decode_flat(json))
		end
	end

	local function round_trip(json)
		return function()
			return canon.encode(canon.decode(json))
		end
	end

	expect_bytes(category, "decode_flat 127 keys", round_trip_flat(flat(MAX_DEPTH, "1")), flat(MAX_DEPTH, "1"))
	expect_bytes(category, "decode_flat 126 keys and a marker leaf", round_trip_flat(flat(MAX_DEPTH - 1, MARKER)), flat(MAX_DEPTH - 1, MARKER))
	expect_error(category, "decode_flat one key too many", function()
		return canon.decode_flat(flat(MAX_DEPTH + 1, "1"))
	end)
	expect_error(category, "decode_flat a marker leaf counts as a level", function()
		return canon.decode_flat(flat(MAX_DEPTH, MARKER))
	end)
	expect_error(category, "decode_flat far too deep", function()
		return canon.decode_flat(flat(100000, "1"))
	end)

	expect_bytes(category, "decode 127 arrays", round_trip(nest(MAX_DEPTH, "1")), nest(MAX_DEPTH, "1"))
	expect_bytes(category, "decode 126 arrays and a marker", round_trip(nest(MAX_DEPTH - 1, MARKER)), nest(MAX_DEPTH - 1, MARKER))
	expect_error(category, "decode one array too many", function()
		return canon.decode(nest(MAX_DEPTH + 1, "1"))
	end)
	expect_error(category, "decode a marker counts as a level", function()
		return canon.decode(nest(MAX_DEPTH, MARKER))
	end)
	expect_error(category, "decode far too deep", function()
		return canon.decode(nest(100000, "1"))
	end)
end

-- Mod lists sort by their complete canonical encoding (§3.5). Derived: the Rust side has no
-- mod sort; the order below is the byte order of the encodings, checked with tc_core::canon.

do
	local category = "mod sort"

	local function mod(name, kind, value, flags, source, tags)
		local m = { name = name, type = kind, value = value, flags = flags, keywordFlags = 0, source = source }
		for i, tag in ipairs(tags or {}) do
			m[i] = tag
		end
		return m
	end

	local function cond(var)
		return { type = "Condition", var = var }
	end

	local function mods()
		return {
			mod("Life", "BASE", 10, 0, "Tree:1"),
			mod("Life", "INC", 5, 0, "Tree:1"),
			mod("Mana", "BASE", 1, 0, "Item:1", { cond("B"), cond("A") }),
			mod("Life", "BASE", 9, 0, "Tree:1"),
			mod("Life", "BASE", 10, 1, "Tree:1"),
			mod("Mana", "BASE", 1, 0, "Item:1", { cond("X") }),
			mod("Life", "BASE", 10, 0, "Tree:1"),
			mod("Mana", "BASE", 1, 0, "Item:1", { cond("A"), cond("B") }),
		}
	end

	local life10 = [==[{"flags":0,"keywordFlags":0,"name":"Life","source":"Tree:1","type":"BASE","value":10}]==]
	local golden = "["
		.. [==[{"#1":{"type":"Condition","var":"A"},"#2":{"type":"Condition","var":"B"},"flags":0,"keywordFlags":0,"name":"Mana","source":"Item:1","type":"BASE","value":1},]==]
		.. [==[{"#1":{"type":"Condition","var":"B"},"#2":{"type":"Condition","var":"A"},"flags":0,"keywordFlags":0,"name":"Mana","source":"Item:1","type":"BASE","value":1},]==]
		.. [==[{"#1":{"type":"Condition","var":"X"},"flags":0,"keywordFlags":0,"name":"Mana","source":"Item:1","type":"BASE","value":1},]==]
		.. life10 .. "," .. life10 .. ","
		.. [==[{"flags":0,"keywordFlags":0,"name":"Life","source":"Tree:1","type":"BASE","value":9},]==]
		.. [==[{"flags":0,"keywordFlags":0,"name":"Life","source":"Tree:1","type":"INC","value":5},]==]
		.. [==[{"flags":1,"keywordFlags":0,"name":"Life","source":"Tree:1","type":"BASE","value":10}]==]
		.. "]"

	expect_bytes(category, "tags first, value 10 before 9, duplicates kept, tag order untouched", function()
		return canon.encode(canon.sort_mods(mods()))
	end, golden)
	expect_bytes(category, "reversed input gives the same bytes", function()
		local list, reversed = mods(), {}
		for i = #list, 1, -1 do
			reversed[#reversed + 1] = list[i]
		end
		return canon.encode(canon.sort_mods(reversed))
	end, golden)
	expect_bytes(category, "input list is left unchanged", function()
		local list = mods()
		local before_sort = canon.encode(list)
		canon.sort_mods(list)
		return canon.encode(list) == before_sort and "unchanged" or canon.encode(list)
	end, "unchanged")
	expect_bytes(category, "empty list sorts to the empty table", function()
		return canon.encode(canon.sort_mods({}))
	end, [==[{"$t":"empty"}]==])
	expect_error(category, "a mod that cannot be encoded raises", function()
		return canon.sort_mods({ mod("Life", "BASE", 1, 0, "Tree:1"), { [true] = 1 } })
	end)
end

-- Decoding (§3.6): crates/core/tests/canon_decode.rs ---------------------------------------------

do
	local category = "decode spelling"
	-- decode_any_json_spelling_reencodes_canonically
	expect_bytes(category, "unsorted function marker", function()
		return canon.encode(canon.decode([==[ { "key" : "k" , "$fn" : "x:1" } ]==]))
	end, [==[{"$fn":"x:1","key":"k"}]==])
	expect_bytes(category, "number spellings and escapes", function()
		return canon.encode(canon.decode([==[{ "b": 1.0, "a": [1E0, -0, "A\/"] }]==]))
	end, [==[{"a":[1,{"$f":"-0"},"A/"],"b":1}]==])
	-- derived: §3.6, any JSON string escape is accepted and re-encodes canonically
	local spellings = {
		{ "raw four-byte character", '"\240\159\152\128"', '"\240\159\152\128"' },
		{ "surrogate pair escape becomes raw", [==["\ud83d\ude00"]==], '"\240\159\152\128"' },
		{ "raw e acute", '"\195\169"', '"\195\169"' },
		{ "escaped e acute becomes raw", [==["\u00e9"]==], '"\195\169"' },
		{ "uppercase hex escape becomes lowercase", [==["\u001F"]==], [==["\u001f"]==] },
	}
	for _, row in ipairs(spellings) do
		local json = row[2]
		expect_bytes(category, row[1], function()
			return canon.encode(canon.decode(json))
		end, row[3])
	end

	-- decode_correctly_rounds_hard_cases
	local HALFWAY = "1.00000000000000011102230246251565404236316680908203125"
	category = "decode rounding"
	expect_number(category, "halfway above 1 ties to even", HALFWAY, 1)
	expect_number(category, "above halfway rounds up", HALFWAY .. "1", 1 + 2 ^ -52)
	expect_number(category, "2^53 + 1 ties to even", "9007199254740993", TWO_53)
	expect_number(category, "-(2^24 + 1) is exact", "-16777217", -16777217)
	expect_number(category, "-(2^53 + 1) ties to even", "-9007199254740993", -TWO_53)
	expect_number(category, "2^64 + 1 rounds to 2^64", "18446744073709551617", 2 ^ 64)

	category = "decode error"
	local rows = {
		-- decode_invalid_json_fails_with_syntax_error
		{ "unterminated object", "{" },
		{ "trailing data", "1 2" },
		{ "number beyond f64", "1e400" },
		{ "invalid utf-8", '"\255"' },
		{ "lone surrogate escape", [==["\ud800"]==] },
		-- derived: strict RFC 8259 JSON, which LuaJIT's tonumber does not enforce
		{ "leading zero", "01" },
		{ "negative leading zero", "-01" },
		{ "plus sign", "+1" },
		{ "no digit before the point", ".5" },
		{ "no digit after the point", "1." },
		{ "no digit in the exponent", "1e" },
		{ "hex number", "0x10" },
		{ "bare inf", "inf" },
		{ "bare NaN", "NaN" },
		{ "negative number beyond f64", "-1e400" },
		{ "raw tab in a string", '"a\tb"' },
		{ "trailing comma in an array", "[1,]" },
		{ "trailing comma in an object", [==[{"a":1,}]==] },
		{ "single-quoted string", "'a'" },
		{ "lone low surrogate escape", [==["\udc00"]==] },
		{ "high surrogate then a letter", [==["\ud800a"]==] },
		{ "high surrogate then an escaped letter", [==["\ud800\u0041"]==] },
		-- decode_non_canonical_error_names_the_path
		{ "null in a nested array", [==[{"a":[1,{"b":null}]}]==] },
		{ "bad key at the root", [==[{"a/b":{"~4":1}}]==] },
		{ "bad key in a nested table", [==[{"a~1b":{"~4":1}}]==] },
		-- decode_non_canonical_structure_fails_with_its_rule
		{ "null", "null" },
		{ "empty array", "[]" },
		{ "empty object", "{}" },
		{ "key #1 only", [==[{"#1":1}]==] },
		{ "keys #1 and #2", [==[{"#2":2,"#1":1}]==] },
		{ "unescaped slash", [==[{"a/b":1}]==] },
		{ "bare tilde", [==[{"a~":1}]==] },
		{ "unknown escape", [==[{"~4":1}]==] },
		{ "~2 not leading", [==[{"a~2":1}]==] },
		{ "~3 not leading", [==[{"a~3":1}]==] },
		{ "hash without digits", [==[{"#":1}]==] },
		{ "leading zero", [==[{"#01":1}]==] },
		{ "negative zero", [==[{"#-0":1}]==] },
		{ "plus sign", [==[{"#+1":1}]==] },
		{ "fraction", [==[{"#1.5":1}]==] },
		{ "same string key", [==[{"a":1,"a":2}]==] },
		{ "same int key", [==[{"#2":1,"#2":2}]==] },
		{ "unknown $f tag", [==[{"$f":"0"}]==] },
		{ "non-string $f", [==[{"$f":1}]==] },
		{ "unknown $t tag", [==[{"$t":"full"}]==] },
		{ "marker and key", [==[{"$f":"-0","a":1}]==] },
		{ "$fn without key", [==[{"$fn":"x:1"}]==] },
		{ "$fn numeric key", [==[{"$fn":"x:1","key":1}]==] },
		{ "$fn with site", [==[{"$fn":"x:1","site":"k"}]==] },
		{ "unknown marker", [==[{"$x":"y"}]==] },
		-- decode_integer_key_beyond_2_53_fails_out_of_range
		{ "key 2^53 + 1", [==[{"#9007199254740993":1}]==] },
		{ "key -(2^53 + 1)", [==[{"#-9007199254740993":1}]==] },
		{ "key beyond i64", [==[{"#99999999999999999999":1}]==] },
	}
	for _, row in ipairs(rows) do
		local json = row[2]
		expect_error(category, row[1], function()
			return canon.decode(json)
		end)
	end

	category = "flat decode error"
	rows = {
		-- canon_flat.rs, flat_root_that_is_not_a_non_empty_table_fails_closed
		{ "number root", "1" },
		{ "array root", "[1]" },
		{ "empty object root", "{}" },
		-- canon_flat.rs, decode_flat_malformed_paths_and_leaves_fail_with_their_rule
		{ "no leading slash", [==[{"a":1}]==] },
		{ "empty path", [==[{"":1}]==] },
		{ "malformed key", [==[{"/a/~4":1}]==] },
		{ "raw leading dollar", [==[{"/$f":1}]==] },
		{ "array leaf", [==[{"/a":[1]}]==] },
		{ "object leaf", [==[{"/a":{"b":1}}]==] },
		{ "leaf then deeper", [==[{"/a":1,"/a/b":2}]==] },
		{ "deeper then leaf", [==[{"/a/b":2,"/a":1}]==] },
		{ "empty then deeper", [==[{"/a":{"$t":"empty"},"/a/b":1}]==] },
		{ "same path twice", [==[{"/a":1,"/a":2}]==] },
	}
	for _, row in ipairs(rows) do
		local json = row[2]
		expect_error(category, row[1], function()
			return canon.decode_flat(json)
		end)
	end
end

-- Summary ---------------------------------------------------------------------------------------

for _, category in ipairs(categories) do
	local entry = tally[category]
	io.stderr:write(string.format("%-24s %3d run, %d failed\n", category, entry.run, entry.failed))
end
io.stderr:write(string.format("test_canon: %d cases, %d failed\n", run_total, failed_total))

if failed_total > 0 then
	os.exit(1)
end
io.stdout:write(string.format('{"script":"test_canon","ok":true,"cases":%d}\n', run_total))
