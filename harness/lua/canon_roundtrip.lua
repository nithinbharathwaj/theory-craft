-- Cross-language round trips of lib/canon.lua against tc_core::canon (docs/design/crosscheck.md §3,
-- PLAN M0-06). Run it with `cargo xtask harness run canon_roundtrip <input>`, where <input> is a
-- file under tests/crosscheck/fixtures; crates/core/tests/canon_lua writes those files. It does
-- not boot PoB.
--
-- Each input line is `nested <json>` or `flat <json>`. The script decodes the JSON with the form's
-- decoder, re-encodes it and writes the line back with the same prefix, so the output file
-- `.cache/harness/canon_roundtrip/<input file name>` lines up with the input. It also writes
-- `native.txt`: Lua tables built here, covering every collision case of §3.4, in both forms.
-- Every output line is decoded and re-encoded once more, and the script fails unless that gives
-- the same bytes, so a line that Rust also reproduces round-trips Lua → Rust → Lua.
--
-- A failure names the input line on stderr and exits 1; nothing is written then.

local canon = require("lib.canon")
local emit = require("lib.emit")

local OUT = ".cache/harness/canon_roundtrip/"

local NEG_ZERO = -0.0
local TWO_53 = 2 ^ 53
assert(1 / NEG_ZERO < 0, "-0.0 is not negative zero")

local CODECS = {
	nested = { encode = canon.encode, decode = canon.decode },
	flat = { encode = canon.encode_flat, decode = canon.decode_flat },
}

local function die(where, message)
	io.stderr:write("canon_roundtrip: ", where, ": ", tostring(message), "\n")
	os.exit(1)
end

-- Encodes `value` in `form` and checks that decoding and re-encoding the result is the identity.
local function encode_stable(form, value, where)
	local codec = CODECS[form]
	local ok, bytes = pcall(codec.encode, value)
	if not ok then
		die(where, bytes)
	end
	local again_ok, again = pcall(function()
		return codec.encode(codec.decode(bytes))
	end)
	if not again_ok or again ~= bytes then
		die(where, again_ok and "re-encoding its own output changed it" or again)
	end
	return form .. " " .. bytes
end

local function round_trip(path)
	local file, err = io.open(path, "rb")
	if not file then
		die(path, err)
	end
	local out, n = {}, 0
	for line in file:lines() do
		n = n + 1
		local where = path .. ":" .. n
		local form, json = line:match("^(%a+) (.*)$")
		if not CODECS[form] then
			die(where, "line is not `nested <json>` or `flat <json>`")
		end
		local ok, value = pcall(CODECS[form].decode, json)
		if not ok then
			die(where, value)
		end
		out[n] = encode_stable(form, value, where)
	end
	file:close()
	return out
end

-- Lua-native tables for the Lua → Rust → Lua direction, one per collision case of §3.4.
local NATIVE = {
	{ ["1"] = "string", [1] = "index" },
	{ ["#1"] = 1, [1] = 2, ["#"] = 3 },
	{ ["a/b"] = 1, a = { b = 2 } },
	{ ["~"] = 1, ["~1"] = 2, ["/"] = 3, ["~0"] = 4 },
	{ ["$f"] = "-0", ["$t"] = "empty", x = NEG_ZERO, y = 0 },
	{ a = {}, b = { c = { {} } }, d = { {}, {} } },
	{ 1, 2, 3, x = { 4 }, [5] = 5 },
	{ [0] = "zero", [-1] = "minus one", "one" },
	{ [TWO_53] = TWO_53, [-TWO_53] = -TWO_53, [TWO_53 - 1] = 1 - TWO_53 },
	{ NEG_ZERO, 0, math.huge, -math.huge, 0 / 0, 0.1, 1 / 3, 5e-324, 1.7976931348623157e308 },
	{ f = canon.fn("Modules/CalcTools.lua:12", "k"), ["$fn"] = "x", key = "y" },
	{ s = '"\\\b\t\n\f\r\0\1\31\127/\226\128\168é' },
}

local function native()
	local out = {}
	for i, value in ipairs(NATIVE) do
		out[#out + 1] = encode_stable("nested", value, "native " .. i)
		out[#out + 1] = encode_stable("flat", value, "native " .. i)
	end
	return out
end

local input = ...
if type(input) ~= "string" then
	die("arguments", "expected one input path")
end
local name = input:match("([^/]+)$")
local lines = round_trip(input)
local native_lines = native()
emit.file(OUT .. name, #lines > 0 and table.concat(lines, "\n") .. "\n" or "")
emit.file(OUT .. "native.txt", table.concat(native_lines, "\n") .. "\n")
emit.finish()
io.stderr:write(string.format("canon_roundtrip: %d input lines, %d native lines\n", #lines, #native_lines))
