-- One `l1-parse.v1` record (docs/design/crosscheck.md §8.3, §8.4) from a lib/l1_parse.lua parser:
-- `local l1_record = require("lib.l1_record")`. Requiring it creates no globals.
--
-- `l1_record.build(parser, line, origin, more)`, with `origin` the record's origins in order and
-- `more`, if given, further fields as { name, encoded value }, returns nil when the line has too
-- many tie combinations, otherwise
--   { id, text, list, extra, probe, own, results, answer }:
-- the id (sha1 of the line), the JSON line, PoB's answer, the probe of `parser.uncached`, the
-- encoded answer, the encoded answers of its tie combinations, and the encoder of an answer.
-- A tied record gets `order_dependent` and `tie_results`; an untied one whose uncached answer
-- differs from PoB's gets `uncached`.

local canon = require("lib.canon")
local doc = require("lib.doc")
local pob_value = require("lib.pob_value")
local sha2 = require("sha2")

local leaf, object = doc.leaf, doc.object
local plain = pob_value.plain

local l1_record = {}

local function encode_mods(list, key)
	if list == nil then
		return "null"
	end
	return doc.array(list, function(mod)
		return canon.encode(plain(mod, key))
	end)
end

-- The encoder of an answer `{ extra, mods }` of the line with id `id`.
function l1_record.encoder(id)
	local key = "l1:" .. id
	return function(list, extra)
		return object({ { "extra", leaf(extra) }, { "mods", encode_mods(list, key) } })
	end
end

function l1_record.build(parser, line, origin, more)
	local id = sha2.sha1(line)
	local key = "l1:" .. id
	local answer = l1_record.encoder(id)
	local list, extra = parser.parse_line(line)
	local probe = parser.uncached(line, answer)
	if not probe then
		return nil
	end
	local own = answer(list, extra)
	local fields = {
		{ "extra", leaf(extra) },
		{ "form", leaf(probe.form) },
		{ "id", leaf(id) },
		{ "line", leaf(line) },
		{ "mods", encode_mods(list, key) },
	}
	local results, among = {}, false
	for i, result in ipairs(probe.answers) do
		results[i] = result.key
		among = among or result.key == own
	end
	assert(among or not probe.tied, "l1_record: the answer of a tied line is none of its tie results")
	if probe.tied then
		fields[#fields + 1] = { "order_dependent", "true" }
	end
	fields[#fields + 1] = { "origin", canon.encode(origin) }
	fields[#fields + 1] = { "special_pattern", leaf(probe.special) }
	if probe.tied then
		fields[#fields + 1] = { "tie_results", "[" .. table.concat(results, ",") .. "]" }
	elseif results[1] ~= own then
		fields[#fields + 1] = { "uncached", results[1] }
	end
	for _, field in ipairs(more or {}) do
		fields[#fields + 1] = field
	end
	table.sort(fields, function(a, b)
		return a[1] < b[1]
	end)
	return {
		id = id,
		text = object(fields) .. "\n",
		list = list,
		extra = extra,
		probe = probe,
		own = own,
		results = results,
		answer = answer,
	}
end

return l1_record
