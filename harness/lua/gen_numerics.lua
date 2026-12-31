-- Numerics corpus (docs/design/crosscheck.md §8.1, schema l0-numerics.v1). For every Lua function,
-- arithmetic operator and Common.lua rounding helper in
-- tests/crosscheck/meta/numerics_inventory.toml, it evaluates at least 10,000 seeded cases with
-- PoB's own functions, after PoB has booted, and records typed argument and result tuples. Run it
-- with `cargo xtask harness run gen_numerics`.
--
-- Output: one JSON Lines file per function or operator, .cache/harness/gen_numerics/<fn>.jsonl.
-- Each line is a canon-encoded record {id, fn, args, results}; ids are "<fn>#<6 digits>", so the
-- lines are sorted by id. Operators are named op.add, op.sub, op.mul, op.div, op.mod, op.pow and
-- op.unm (unary minus).
--
-- Cases: first the edge cases (each edge value alone, then every ordered pair of edge values for
-- functions of two or more arguments), then seeded random argument lists up to CASES. The random
-- stream of a function depends only on its name, so the output is byte-identical across runs.
--
-- Domains: math.* and the operators take any double. bit.* take integers within ±(2^51 - 1),
-- where LuaJIT defines their results. AND64, OR64 and NOT64 take flag sets, integers in
-- [0, 2^53). tonumber takes strings (alone or with a base in 2..36), doubles, nil and booleans.
-- tostring takes doubles; string.format takes each inventoried conversion with a finite double
-- (1,500 cases per conversion). math.pow and op.pow mostly take moderate powers (pow_spec).
-- math.sin, math.cos and math.tan take the float edges, multiples of pi/4 and every angle of the
-- latest tree's orbitAnglesByOrbit, then mostly angles in [-2pi, 2pi]; math.atan2 takes every
-- pair of those edges but the tree's, then mostly coordinates within ±30,000 (trig_spec).
-- math.rad takes any double, whole degrees among its edges.
-- The helpers round, floor, roundSymmetric, floorSymmetric, ceilSymmetric and alwaysPositiveRound
-- take (val[, dec]); ceil_b and floor_b (x[, base]); triangular any double (decimal_helper,
-- step_helper). math.average takes a table, which has no typed form, so it has no corpus.
-- Every NaN argument is LuaJIT's canonical NaN; other NaN payloads cannot be held in a Lua number.
--
-- pairs: a table has no typed form, so a case's one argument is a string of table stores applied
-- to a fresh {} in order, separated by spaces: "k" stores true at integer key k, "!k" stores nil.
-- Its two results are the keys in pairs() order and the keys of PoB's copyTable copy in pairs()
-- order, each separated by spaces. Sequences are sized like PoB's tree node tables, including a
-- ResetNodes-sized run of nil stores (design note 0003 §3.3).

require("boot")

local bit = require("bit")
local ffi = require("ffi")
local canon = require("lib.canon")
local emit = require("lib.emit")
local latest = require("lib.latest_tree")

local bxor, lshift, rshift, tobit = bit.bxor, bit.lshift, bit.rshift, bit.tobit
local byte, char, format, rep = string.byte, string.char, string.format, string.rep
local concat = table.concat
local floor, huge = math.floor, math.huge

local CASES = 10000
local OUT = ".cache/harness/gen_numerics/"
local TWO_32 = 2 ^ 32

assert(ffi.abi("le"), "gen_numerics: needs a little-endian double layout")

-- Doubles and their bits -------------------------------------------------------------------------

local cell = ffi.new("union { double d; uint64_t u; uint32_t w[2]; }")
local ONE = ffi.new("uint64_t", 1)

local NAN = 0 / 0

-- The double in `cell`. LuaJIT tags its non-number values inside NaN bit patterns, so a NaN
-- read raw could come back as another value; every NaN pattern is read as the canonical NaN.
local function read_cell()
	local hi, lo = cell.w[1], cell.w[0]
	if hi % 0x80000000 >= 0x7ff00000 and (hi % 0x100000 ~= 0 or lo ~= 0) then
		return NAN
	end
	return cell.d
end

local function from_words(hi, lo)
	cell.w[1], cell.w[0] = hi, lo
	return read_cell()
end

local function hex(x)
	cell.d = x
	return format("%08x%08x", cell.w[1], cell.w[0])
end

-- The double `steps` bit patterns away from a finite, non-zero x: its neighbours in magnitude.
local function nudge(x, steps)
	if x ~= x or x == 0 or x == huge or x == -huge then
		return x
	end
	cell.d = x
	for _ = 1, steps < 0 and -steps or steps do
		cell.u = steps > 0 and cell.u + ONE or cell.u - ONE
	end
	return read_cell()
end

local function class_of(x)
	if x ~= x then
		return "nan"
	elseif x == huge or x == -huge then
		return "inf"
	elseif x == 0 then
		return "zero"
	end
	return "finite"
end

-- Spec: crosscheck.md §8.1. A typed value; `class` only on an f64 result.
local function typed(v, is_result)
	local kind = type(v)
	if kind == "number" then
		return { t = "f64", v = hex(v), class = is_result and class_of(v) or nil }
	elseif kind == "string" then
		return { t = "str", v = v }
	elseif kind == "boolean" then
		return { t = "bool", v = v }
	elseif kind == "nil" then
		return { t = "nil" }
	end
	error("gen_numerics: no typed form for a " .. kind)
end

-- Seeded random numbers --------------------------------------------------------------------------

-- 32-bit FNV-1a; h * 16777619 is split as h * 2^24 + h * 403 so every product stays exact.
local function fnv1a(s)
	local h = tobit(0x811c9dc5)
	for i = 1, #s do
		h = bxor(h, byte(s, i))
		h = tobit(lshift(h, 24) + h * 403)
	end
	return h
end

-- Marsaglia's xorshift128 on 32-bit words, seeded by the hash of `name`.
local function new_rng(name)
	local x, y, z, w = fnv1a(name), tobit(0x6c078965), tobit(0x2545f491), tobit(0x9e3779b9)
	local rng = {}
	function rng.u32()
		local t = bxor(x, lshift(x, 11))
		x, y, z = y, z, w
		w = bxor(w, rshift(w, 19), t, rshift(t, 8))
		return w % TWO_32
	end
	-- An integer in [0, n), for n <= 2^21.
	function rng.below(n)
		return floor(rng.u32() / TWO_32 * n)
	end
	function rng.pick(list)
		return list[rng.below(#list) + 1]
	end
	function rng.sign()
		return rng.below(2) * 2 - 1
	end
	return rng
end

-- Argument samplers ------------------------------------------------------------------------------

local MIN_SUBNORMAL = from_words(0, 1)
local MAX_SUBNORMAL = from_words(0x000fffff, 0xffffffff)
local MIN_NORMAL = from_words(0x00100000, 0)
local MAX_FINITE = from_words(0x7fefffff, 0xffffffff)

local FLOAT_EDGES = {
	0, -0.0, MIN_SUBNORMAL, -MIN_SUBNORMAL, MAX_SUBNORMAL, -MAX_SUBNORMAL, MIN_NORMAL, -MIN_NORMAL,
	MAX_FINITE, -MAX_FINITE, huge, -huge, NAN,
	0.5, -0.5, nudge(0.5, -1), -nudge(0.5, -1), nudge(0.5, 1), 1, -1, 1.5, -1.5, 2, -2, 2.5, -2.5,
	nudge(2.5, -1), nudge(2.5, 1), -3.5, 0.1, 1 / 3, 3, 100, -100, 1e-9,
	2 ^ 31, -2 ^ 31, 2 ^ 32, 2 ^ 52 - 0.5, -(2 ^ 52 - 0.5), 2 ^ 52, 2 ^ 53 - 1, 2 ^ 53, -2 ^ 53,
	2 ^ 53 + 2, 2 ^ 63, 1e308,
}

local function float(rng)
	local kind = rng.below(6)
	if kind == 0 then -- any bit pattern: subnormals, NaNs and the whole exponent range
		return from_words(rng.u32(), rng.u32())
	elseif kind == 1 then -- magnitude within 2^±60, full mantissa
		local hi = rng.below(2) * 0x80000000 + (963 + rng.below(121)) * 0x100000 + rng.below(0x100000)
		return from_words(hi, rng.u32())
	elseif kind == 2 then -- quarters near zero: exact integers and .5 boundaries
		return (rng.below(2 ^ 21) - 2 ^ 20) / 4
	elseif kind == 3 then -- an edge or one of its neighbours
		return nudge(rng.pick(FLOAT_EDGES), rng.below(5) - 2)
	end
	-- integers and halves up to 2^53
	return (rng.below(2 ^ 21) * TWO_32 + rng.u32()) / 2 ^ rng.below(2) * rng.sign()
end

local INT_EDGES = {
	0, -0.0, 1, -1, 2 ^ 31 - 1, -2 ^ 31, 2 ^ 31, 2 ^ 32 - 1, 2 ^ 32, -2 ^ 32, 2 ^ 51 - 1, -(2 ^ 51 - 1),
}

local function int(rng)
	local kind = rng.below(4)
	if kind == 0 then
		return rng.u32() - 2 ^ 31
	elseif kind == 1 then
		return rng.u32()
	elseif kind == 2 then
		return (rng.below(2 ^ 19) * TWO_32 + rng.u32()) * rng.sign()
	end
	return rng.pick(INT_EDGES)
end

-- Behaviour reference: Data/Global.lua OR64 § 53-bit flag sets @ 0ed218c5
local FLAG_EDGES = { 0, 1, 2 ^ 31, 2 ^ 32 - 1, 2 ^ 32, 2 ^ 52, 2 ^ 53 - 1, 2 ^ 53 - TWO_32 }

local function flags(rng)
	local kind = rng.below(4)
	if kind == 0 then
		return 2 ^ rng.below(53)
	elseif kind == 1 then
		return rng.below(2 ^ 21) * TWO_32 + rng.u32()
	elseif kind == 2 then -- a few distinct bits
		local set, sum = {}, 0
		for _ = 1, 1 + rng.below(4) do
			local k = rng.below(53)
			if not set[k] then
				set[k], sum = true, sum + 2 ^ k
			end
		end
		return sum
	end
	return rng.pick(FLAG_EDGES)
end

-- Function specs ---------------------------------------------------------------------------------

-- A function of min_arity to max_arity arguments drawn by `sample`. Its edge cases are each edge
-- value alone (if it takes one argument) and every ordered pair (if it takes two).
local function numeric(name, fn, sample, edges, min_arity, max_arity)
	return {
		name = name,
		fn = fn,
		edges = function(add)
			for _, a in ipairs(edges) do
				if min_arity == 1 then
					add({ a }, 1)
				end
				if min_arity <= 2 and max_arity >= 2 then
					for _, b in ipairs(edges) do
						add({ a, b }, 2)
					end
				end
			end
		end,
		random = function(rng)
			local n, args = min_arity + rng.below(max_arity - min_arity + 1), {}
			for i = 1, n do
				args[i] = sample(rng)
			end
			return args, n
		end,
	}
end

local STRING_EDGES = {
	"", " ", "0", "-0", "+0", "+1", "-1", "1.", ".5", ".", "-.5", "5e", "5e+", "1e+5", "1E5", "1e-5",
	" 12 ", "\t7\n", "12abc", "1 2", "--1", "0x10", "0X1f", "-0x10", "0x", "0x1p-2", "0x1P+4", "0x.8",
	"0x7fffffffffffffff", "0xfffffffffffffffffff", "inf", "-inf", "nan", "NaN", "Infinity", "1e308",
	"1e309", "-1e309", "1e-400", "4.9e-324", "2.4703282292062327e-324", "2.4703282292062328e-324",
	"9007199254740993", "9007199254740992.5", "0.1", "1e23", "123456789012345678901234567890",
	"0." .. rep("0", 400) .. "1", rep("9", 400), "1e1000000", "0e1000000", "1\0", "\0", "0b101",
	"1_000", "\217\161", "\r5", "5\v", "\f5", "\v", "\194\160" .. "5", "5" .. "\194\160",
}

local DIGITS = "0123456789abcdefghijklmnopqrstuvwxyz"

local function digits(rng, base, n)
	local out = {}
	for i = 1, n do
		local d = rng.below(base) + 1
		out[i] = DIGITS:sub(d, d)
	end
	return concat(out)
end

-- Decimal spellings: libc formats of a double, or sign, digits, fraction, exponent, padding and
-- the odd stray character.
local function number_text(rng)
	local kind = rng.below(5)
	if kind == 0 then
		return format("%.17g", float(rng))
	elseif kind == 1 then
		return format("%.6g", float(rng))
	elseif kind == 2 then
		return format("%a", float(rng))
	elseif kind == 3 then
		return format("0x%x", rng.u32())
	end
	local parts = { rng.pick({ "", "", "-", "+", " " }), digits(rng, 10, rng.below(25)) }
	if rng.below(2) == 0 then
		parts[#parts + 1] = "." .. digits(rng, 10, rng.below(20))
	end
	if rng.below(3) == 0 then
		parts[#parts + 1] = rng.pick({ "e", "E", "e-", "e+" }) .. digits(rng, 10, rng.below(5))
	end
	parts[#parts + 1] = rng.pick({ "", "", "", " ", "\t", "\r", "\v", "\f", "x", "." })
	return concat(parts)
end

-- A string in `base`, with an optional sign, padding, 0x prefix or out-of-range digit.
local function based_text(rng, base)
	local prefix = rng.pick({ "", "", "-", "+", " ", base == 16 and "0x" or "" })
	local text = prefix .. digits(rng, base, rng.below(21))
	if rng.below(8) == 0 then
		text = text .. rng.pick({ " ", "z", "!", char(rng.below(26) + 65) })
	end
	return text
end

local BASES = { 16, 16, 16, 10, 2, 36 }

local tonumber_spec = {
	name = "tonumber",
	fn = tonumber,
	edges = function(add)
		for _, s in ipairs(STRING_EDGES) do
			add({ s }, 1)
			add({ s, 16 }, 2)
		end
		for _, v in ipairs(FLOAT_EDGES) do
			add({ v }, 1)
		end
		add({ nil }, 1)
		add({ true }, 1)
		add({ false }, 1)
	end,
	random = function(rng)
		local kind = rng.below(8)
		if kind == 0 then
			return { float(rng) }, 1
		elseif kind <= 2 then
			local base = rng.pick(BASES)
			return { based_text(rng, base), base }, 2
		end
		return { number_text(rng) }, 1
	end,
}

-- A uniform double in [0, 1).
local function unit(rng)
	return rng.u32() / TWO_32
end

-- Powers PoB takes: bases log-uniform in [1e-3, 1e6] with exponents in [-64, 64] (integers,
-- halves or any), and 10^k for k in -6..6. Only pairs with a finite, non-zero result are kept.
local function moderate_pow(rng)
	if rng.below(8) == 0 then
		return { 10, rng.below(13) - 6 }, 2
	end
	local base = 10 ^ (9 * unit(rng) - 3)
	while true do
		local kind, y = rng.below(3)
		if kind == 0 then
			y = rng.below(129) - 64
		elseif kind == 1 then
			y = (rng.below(257) - 128) / 2
		else
			y = 128 * unit(rng) - 64
		end
		local r = base ^ y
		if r == r and r ~= 0 and r ~= huge then
			return { base, y }, 2
		end
	end
end

-- op.pow and math.pow: the float edges and their pairs, then mostly moderate powers.
local function pow_spec(name, fn)
	local spec = numeric(name, fn, float, FLOAT_EDGES, 2, 2)
	spec.random = function(rng)
		if rng.below(4) == 0 then
			return { float(rng), float(rng) }, 2
		end
		return moderate_pow(rng)
	end
	return spec
end

-- Behaviour reference: Classes/PassiveTree.lua ProcessNode § true position, BuildConnector @ 868135ae
local pi = math.pi
local PI_EDGES = { pi / 4, -pi / 4, pi / 2, -pi / 2, 3 * pi / 4, pi, -pi, 3 * pi / 2, 2 * pi, -2 * pi }

-- The distinct angles of the latest tree's orbits, ascending.
local function tree_angles()
	local seen, angles = {}, {}
	for _, orbit in ipairs(latest.tree.orbitAnglesByOrbit) do
		for _, angle in ipairs(orbit) do
			if not seen[angle] then
				seen[angle], angles[#angles + 1] = true, angle
			end
		end
	end
	table.sort(angles)
	return angles
end

-- `lists` joined into one list.
local function joined(...)
	local all = {}
	for _, list in ipairs({ ... }) do
		for _, v in ipairs(list) do
			all[#all + 1] = v
		end
	end
	return all
end

-- math.sin, math.cos and math.tan (arity 1) or math.atan2 (arity 2): the edges, then mostly angles in
-- [-2pi, 2pi] or coordinates within ±30,000, as the tree's geometry takes.
local function trig_spec(name, fn, arity)
	local edges = joined(FLOAT_EDGES, PI_EDGES, arity == 1 and tree_angles() or {})
	local spec = numeric(name, fn, float, edges, arity, arity)
	local span = arity == 1 and 2 * pi or 30000
	spec.random = function(rng)
		local args = {}
		for i = 1, arity do
			args[i] = rng.below(4) == 0 and float(rng) or span * (2 * unit(rng) - 1)
		end
		return args, arity
	end
	return spec
end

-- Display values: decimals with up to 6 places, their rounding ties and their neighbours.
local function display(rng)
	local places = rng.below(7)
	local x = (rng.below(2 ^ 21) + rng.pick({ 0, 0.5, 0.25 })) / 10 ^ places * rng.sign()
	return nudge(x, rng.below(3) - 1)
end

-- Numbers as PoB formats them: any double, display values and integers.
local function shown(rng)
	local kind = rng.below(3)
	if kind == 0 then
		return float(rng)
	elseif kind == 1 then
		return display(rng)
	end
	return (rng.below(2 ^ 21) - 2 ^ 20) * rng.pick({ 1, 1, 1000, 1e6 })
end

-- PoB also passes a second argument, which tostring ignores.
-- Behaviour reference: Modules/ItemTools.lua itemLib.applyRange § tostring of a rolled value @ 0ed218c5
local tostring_spec = numeric("tostring", tostring, shown, FLOAT_EDGES, 1, 2)

-- The numeric conversions PoB's literal formats use (numerics_inventory.toml [[format]]), with
-- the values each is given: %X formats bytes and 32-bit words, %d finite numbers below
-- 2^63 in magnitude (C leaves larger ones undefined), the rest any finite shown number.
local FORMATS = { "%d", "%.f", "%.0f", "%.1f", "%.2f", "%.3f", "%.4f", "%g", "%+g", "%02X", "%08X" }
local FORMAT_CASES = 1500

-- Whether `x` is in the domain of conversion `spec`: finite, and below 2^63 in magnitude for %d.
local function formattable(spec, x)
	local limit = spec == "%d" and 2 ^ 63 or huge
	return x == x and x < limit and x > -limit
end

-- A value for conversion `spec`: a byte for %02X, a 32-bit word for %08X, and otherwise a shown
-- number drawn until it is formattable.
local function format_value(rng, spec)
	if spec == "%02X" then
		return rng.below(256)
	elseif spec == "%08X" then
		return rng.u32()
	end
	while true do
		local x = shown(rng)
		if formattable(spec, x) then
			return x
		end
	end
end

local format_spec = {
	name = "string.format",
	fn = format,
	cases = FORMAT_CASES * #FORMATS,
	edges = function(add)
		for _, spec in ipairs(FORMATS) do
			if spec:sub(-1) == "X" then
				for _, v in ipairs({ 0, 1, 15, 16, 255, 2 ^ 31, 2 ^ 32 - 1 }) do
					add({ spec, v }, 2)
				end
			else
				for _, v in ipairs(FLOAT_EDGES) do
					if formattable(spec, v) then
						add({ spec, v }, 2)
					end
				end
			end
		end
	end,
}

do
	local turn = 0
	format_spec.random = function(rng)
		turn = turn % #FORMATS + 1
		local spec = FORMATS[turn]
		return { spec, format_value(rng, spec) }, 2
	end
end

-- math.log alone, and with the bases PoB passes (10, 2) or any positive base.
local log_spec = numeric("math.log", math.log, float, FLOAT_EDGES, 1, 2)
log_spec.random = function(rng)
	local x = rng.below(4) == 0 and float(rng) or 10 ^ (24 * unit(rng) - 12)
	if rng.below(2) == 0 then
		return { x }, 1
	end
	return { x, rng.pick({ 10, 10, 2, float(rng), 10 ^ (6 * unit(rng) - 3) }) }, 2
end

-- Rounding helpers (Modules/Common.lua) ----------------------------------------------------------

-- The decimal places PoB passes (0..4 nearly always, 6 at most) and wider ones it could pass:
-- 10^dec stops being exact past 22 (23 and -23 pin how the power is computed) and inverts for
-- negative dec; a fractional dec, 10^dec overflowing or underflowing (±400), and an infinite
-- or NaN dec pin the power off the integers.
local DECS = { 0, 1, 2, 3, 4 }
local WIDE_DECS = { 5, 6, 8, 10, 15, 23, -1, -2, -3, -23, 0.5, 400, -400, huge, NAN }
-- Integer parts of the ties and floor boundaries below.
local TIE_UNITS = { 0, 1, 2, 3, 4, 5, 9, 12, 99, 100, 1000, 123456 }
-- Decimal ties a double cannot hold, with their places: 1.005 is 1.00499999999999989…
local CLASSIC_TIES = {
	{ 1.005, 2 }, { 0.125, 2 }, { 2.675, 2 }, { 1.115, 2 }, { 0.285, 2 }, { 0.045, 2 }, { 8.345, 2 },
	{ 1.0005, 3 }, { 0.15, 1 }, { 0.35, 1 }, { 1.45, 1 }, { 2.5, 0 }, { 0.5, 0 },
}

-- `v` and its two neighbours, with either sign, at `dec` places; also alone when dec is 0.
local function add_around(add, v, dec)
	for _, sign in ipairs({ 1, -1 }) do
		for step = -1, 1 do
			local x = nudge(sign * v, step)
			add({ x, dec }, 2)
			if dec == 0 then
				add({ x }, 1)
			end
		end
	end
end

-- A (val, dec) helper: every float edge alone, with an explicit nil and with every dec; the .5
-- ties at 0..4 places and floor's boundary (k + 1 - 0.0001) / 10^dec, with their neighbours; the
-- classic decimal ties. Random cases: dec absent, nil, 0..4 or wide; val any double, a display
-- value, a tie at dec or a moderate double.
local function decimal_helper(name, fn)
	local spec = { name = name, fn = fn }
	spec.edges = function(add)
		for _, v in ipairs(FLOAT_EDGES) do
			add({ v }, 1)
			add({ v, nil }, 2)
			for _, list in ipairs({ DECS, WIDE_DECS }) do
				for _, dec in ipairs(list) do
					add({ v, dec }, 2)
				end
			end
		end
		for _, dec in ipairs(DECS) do
			for _, k in ipairs(TIE_UNITS) do
				add_around(add, (k + 0.5) / 10 ^ dec, dec)
				add_around(add, (k + 1 - 0.0001) / 10 ^ dec, dec)
			end
		end
		for _, tie in ipairs(CLASSIC_TIES) do
			add_around(add, tie[1], tie[2])
		end
	end
	spec.random = function(rng)
		local kind, dec = rng.below(16), nil
		if kind >= 6 then
			dec = rng.pick(DECS)
		elseif kind >= 4 then
			dec = rng.pick(WIDE_DECS)
		end
		local pick, val = rng.below(4), nil
		if pick == 0 then
			val = float(rng)
		elseif pick == 1 then
			val = display(rng)
		elseif pick == 2 then
			val = nudge((rng.below(2 ^ 21) + 0.5) / 10 ^ (dec or 0) * rng.sign(), rng.below(3) - 1)
		else -- magnitude within 2^±30, full mantissa
			local hi = rng.below(2) * 0x80000000 + (993 + rng.below(61)) * 0x100000 + rng.below(0x100000)
			val = from_words(hi, rng.u32())
		end
		if kind <= 2 then
			return { val }, 1
		end
		return { val, dec }, 2
	end
	return spec
end

-- Step bases for ceil_b and floor_b; 0 and -1 are outside what callers mean but still defined.
local STEPS = { 1, 2, 3, 5, 10, 100, 0.5, 0.25, 0.1, 0.01, 0, -1 }

-- An (x, base) helper: every float edge alone, with an explicit nil and with every base; the
-- multiples k * base and (k + 0.5) * base with their neighbours. Random cases: base absent, nil,
-- a listed step or any double; x any double, a display value or near a multiple of base.
local function step_helper(name, fn)
	local spec = { name = name, fn = fn }
	spec.edges = function(add)
		for _, v in ipairs(FLOAT_EDGES) do
			add({ v }, 1)
			add({ v, nil }, 2)
			for _, base in ipairs(STEPS) do
				add({ v, base }, 2)
			end
		end
		for _, base in ipairs(STEPS) do
			for _, k in ipairs(TIE_UNITS) do
				add_around(add, k * base, base)
				add_around(add, (k + 0.5) * base, base)
			end
		end
	end
	spec.random = function(rng)
		local kind, base = rng.below(16), nil
		if kind >= 6 then
			base = rng.pick(STEPS)
		elseif kind >= 4 then
			base = rng.below(2) == 0 and float(rng) or display(rng)
		end
		local pick, x = rng.below(3), nil
		if pick == 0 then
			x = float(rng)
		elseif pick == 1 then
			x = display(rng)
		else
			x = nudge((rng.below(2 ^ 21) - 2 ^ 20) * (base or 1), rng.below(3) - 1)
		end
		if kind <= 2 then
			return { x }, 1
		end
		return { x, base }, 2
	end
	return spec
end

-- Table order ----------------------------------------------------------------------------------

-- The stores of one pairs case, parsed into parallel arrays before they run, so that the store
-- loop is a plain loop the JIT compiles once it is hot, as PoB's own loops are.
local function table_order(ops)
	local keys, nils, n = {}, {}, 0
	for op in ops:gmatch("%S+") do
		n = n + 1
		local nil_store = op:sub(1, 1) == "!"
		nils[n] = nil_store
		keys[n] = assert(tonumber(nil_store and op:sub(2) or op), "gen_numerics: bad pairs op")
	end
	local t = {}
	for i = 1, n do
		if nils[i] then
			t[keys[i]] = nil
		else
			t[keys[i]] = true
		end
	end
	local order, copied = {}, {}
	for k in pairs(t) do
		order[#order + 1] = k
	end
	for k in pairs(copyTable(t, true)) do
		copied[#copied + 1] = k
	end
	return concat(order, " "), concat(copied, " ")
end

-- A tree node id: PoB's ids are below 2^16.
local function node_id(rng)
	return rng.below(65535) + 1
end

-- PoB's load path (PassiveSpec ImportFromNodeList): one start node, nil stores over up to 5,000
-- node ids, the start node cleared, the new start node, then up to 300 allocated ids, ascending
-- or not.
local function load_path(rng)
	local ops, start = {}, node_id(rng)
	ops[1] = start
	for _ = 1, rng.below(5000) + 1 do
		ops[#ops + 1] = "!" .. node_id(rng)
	end
	ops[#ops + 1] = "!" .. start
	ops[#ops + 1] = node_id(rng)
	local allocated = {}
	for i = 1, rng.below(300) + 1 do
		allocated[i] = node_id(rng)
	end
	if rng.below(2) == 0 then
		table.sort(allocated)
	end
	for _, id in ipairs(allocated) do
		ops[#ops + 1] = id
	end
	return ops
end

-- Mixed stores over a pool of keys, so keys are stored, cleared and stored again. Small pools
-- with 0 and negative keys exercise the array part.
local function mixed(rng)
	local small = rng.below(4) == 0
	local pool = {}
	for i = 1, rng.below(small and 64 or 400) + 1 do
		pool[i] = small and rng.below(80) - 8 or node_id(rng)
	end
	local ops = {}
	for i = 1, rng.below(400) + 1 do
		local key = rng.pick(pool)
		ops[i] = rng.below(10) < 3 and "!" .. key or key
	end
	return ops
end

local PAIRS_EDGES = {
	"", "1", "!1", "0", "-1", "1 2 3 4 5", "5 4 3 2 1", "1 !1", "!1 1", "1 2 !1 !2 3",
	"54447 4203 9485", "54447 4203 9485 61525 13855", "2147483647 -2147483648",
	"1 2 3 4 5 6 7 8 9 10 !2 !3 !4 !5 !6 !7 !8 1000 1001 1002",
}

local pairs_spec = {
	name = "pairs",
	fn = table_order,
	edges = function(add)
		for _, ops in ipairs(PAIRS_EDGES) do
			add({ ops }, 1)
		end
	end,
	random = function(rng)
		local ops = rng.below(20) == 0 and load_path(rng) or mixed(rng)
		return { concat(ops, " ") }, 1
	end,
}

-- PoB's global helpers, read after boot. This file's local `floor` is math.floor, so PoB's global
-- floor(val, dec) is read through _G.
assert(_G.floor ~= math.floor, "gen_numerics: PoB's global floor is math.floor")
local HELPER = {
	-- Behaviour reference: Modules/Common.lua round @ 0ed218c5
	round = round,
	-- Behaviour reference: Modules/Common.lua floor @ 0ed218c5
	floor = _G.floor,
	-- Behaviour reference: Modules/Common.lua roundSymmetric @ 0ed218c5
	roundSymmetric = roundSymmetric,
	-- Behaviour reference: Modules/Common.lua floorSymmetric @ 0ed218c5
	floorSymmetric = floorSymmetric,
	-- Behaviour reference: Modules/Common.lua ceilSymmetric @ 0ed218c5
	ceilSymmetric = ceilSymmetric,
	-- Behaviour reference: Modules/Common.lua alwaysPositiveRound @ 0ed218c5
	alwaysPositiveRound = alwaysPositiveRound,
	-- Behaviour reference: Modules/Common.lua ceil_b @ 0ed218c5
	ceil_b = ceil_b,
	-- Behaviour reference: Modules/Common.lua floor_b @ 0ed218c5
	floor_b = floor_b,
	-- Behaviour reference: Modules/Common.lua triangular @ 0ed218c5
	triangular = triangular,
}

-- A spec of `make` for PoB's helper `name`, which must be defined.
local function helper(make, name)
	assert(type(HELPER[name]) == "function", "gen_numerics: PoB did not define " .. name)
	return make(name, HELPER[name])
end

local SPECS = {
	numeric("math.abs", math.abs, float, FLOAT_EDGES, 1, 1),
	numeric("math.ceil", math.ceil, float, FLOAT_EDGES, 1, 1),
	numeric("math.floor", math.floor, float, FLOAT_EDGES, 1, 1),
	numeric("math.max", math.max, float, FLOAT_EDGES, 1, 8),
	numeric("math.min", math.min, float, FLOAT_EDGES, 1, 8),
	numeric("math.modf", math.modf, float, FLOAT_EDGES, 1, 1),
	log_spec,
	pow_spec("math.pow", math.pow),
	numeric("math.sqrt", math.sqrt, float, FLOAT_EDGES, 1, 1),
	trig_spec("math.sin", math.sin, 1),
	trig_spec("math.cos", math.cos, 1),
	trig_spec("math.tan", math.tan, 1),
	trig_spec("math.atan2", math.atan2, 2),
	numeric("math.rad", math.rad, float, joined(FLOAT_EDGES, { 30, 45, 90, 180, 360, -90 }), 1, 1),
	numeric("bit.band", bit.band, int, INT_EDGES, 1, 8),
	numeric("bit.bnot", bit.bnot, int, INT_EDGES, 1, 1),
	numeric("bit.bor", bit.bor, int, INT_EDGES, 1, 8),
	numeric("bit.bxor", bit.bxor, int, INT_EDGES, 1, 8),
	numeric("bit.lshift", bit.lshift, int, INT_EDGES, 2, 2),
	numeric("bit.rshift", bit.rshift, int, INT_EDGES, 2, 2),
	numeric("bit.tobit", bit.tobit, int, INT_EDGES, 1, 1),
	tonumber_spec,
	tostring_spec,
	format_spec,
	numeric("AND64", AND64, flags, FLAG_EDGES, 1, 8),
	numeric("OR64", OR64, flags, FLAG_EDGES, 1, 8),
	numeric("NOT64", NOT64, flags, FLAG_EDGES, 1, 1),
	numeric("op.add", function(a, b) return a + b end, float, FLOAT_EDGES, 2, 2),
	numeric("op.sub", function(a, b) return a - b end, float, FLOAT_EDGES, 2, 2),
	numeric("op.mul", function(a, b) return a * b end, float, FLOAT_EDGES, 2, 2),
	numeric("op.div", function(a, b) return a / b end, float, FLOAT_EDGES, 2, 2),
	numeric("op.mod", function(a, b) return a % b end, float, FLOAT_EDGES, 2, 2),
	pow_spec("op.pow", function(a, b) return a ^ b end),
	numeric("op.unm", function(a) return -a end, float, FLOAT_EDGES, 1, 1),
	pairs_spec,
	helper(decimal_helper, "round"),
	helper(decimal_helper, "floor"),
	helper(decimal_helper, "roundSymmetric"),
	helper(decimal_helper, "floorSymmetric"),
	helper(decimal_helper, "ceilSymmetric"),
	helper(decimal_helper, "alwaysPositiveRound"),
	helper(step_helper, "ceil_b"),
	helper(step_helper, "floor_b"),
	helper(function(name, fn)
		return numeric(name, fn, float, FLOAT_EDGES, 1, 1)
	end, "triangular"),
}

-- Generation -------------------------------------------------------------------------------------

local function pack(...)
	return { n = select("#", ...), ... }
end

-- The canon-encoded records of one spec: its edge cases, then random cases up to CASES.
local function generate(spec)
	local rng, lines = new_rng(spec.name), {}
	local function add(args, n)
		local results = pack(spec.fn(unpack(args, 1, n)))
		assert(results.n > 0, "gen_numerics: " .. spec.name .. " returned no value")
		local record = { id = format("%s#%06d", spec.name, #lines + 1), fn = spec.name, args = {}, results = {} }
		for i = 1, n do
			record.args[i] = typed(args[i], false)
		end
		for i = 1, results.n do
			record.results[i] = typed(results[i], true)
		end
		lines[#lines + 1] = canon.encode(record)
	end
	spec.edges(add)
	while #lines < (spec.cases or CASES) do
		add(spec.random(rng))
	end
	return lines
end

for _, spec in ipairs(SPECS) do
	local lines = generate(spec)
	emit.file(OUT .. spec.name .. ".jsonl", concat(lines, "\n") .. "\n")
	io.stderr:write(format("gen_numerics: %s %d cases\n", spec.name, #lines))
end
emit.finish()
