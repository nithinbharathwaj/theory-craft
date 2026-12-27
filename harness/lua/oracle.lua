-- Live oracle (docs/design/crosscheck.md §11): one JSON request per stdin line, one JSON response
-- per stdout line. A failed request gets an `ok:false` response and the loop keeps running.
--
--   hello                 answers with the pin the host staged at /in/pob.json, so the client
--                         knows which PoB it talks to
--   scenario <fixture>    builds the fixture-l4.v1 object as golden.lua does and answers with its
--                         golden files as strings: build_xml, golden and mods
--   build <xml> <ops>     loads the build XML, applies the l6-ops.v1 list and answers with the
--                         build saved as XML: build_xml
--   edit <xml> <ops> <edit>  as build, then makes PoB's own tree edit (alloc, dealloc or
--                         set_variant of a node, or set_ascendancy) and answers with the build
--                         saved: build_xml

require("boot")
local canon = require("lib.canon")
local dkjson = require("dkjson")
local golden_build = require("lib.golden_build")
local l6_ops = require("lib.l6_ops")
require("lib.latest_tree")

local MAX_REQUEST = 4 * 1024 * 1024

local pin_file = assert(io.open("/in/pob.json", "rb"))
local pin_json = pin_file:read("*a")
pin_file:close()
local pin = canon.decode(pin_json)

-- Each handler returns the response fields after `"ok":true`, as a JSON fragment.
local handlers = {
	hello = function()
		return '"op":"hello","pob":' .. pin_json
	end,
	scenario = function(request)
		if type(request.scenario) ~= "table" then
			error("scenario must be a fixture-l4.v1 object", 0)
		end
		local _, files = golden_build.files(pin, request.scenario)
		return '"op":"scenario","build_xml":' .. canon.encode(files.build_xml)
			.. ',"golden":' .. canon.encode(files.golden)
			.. ',"mods":' .. canon.encode(files.mods)
	end,
	build = function(request)
		if type(request.xml) ~= "string" then
			error("xml must be a string", 0)
		elseif type(request.ops) ~= "table" then
			error("ops must be an l6-ops.v1 list", 0)
		end
		return '"op":"build","build_xml":' .. canon.encode(l6_ops.build(request.xml, request.ops))
	end,
	edit = function(request)
		if type(request.xml) ~= "string" then
			error("xml must be a string", 0)
		elseif type(request.ops) ~= "table" then
			error("ops must be an l6-ops.v1 list", 0)
		elseif type(request.edit) ~= "table" then
			error("edit must be an object", 0)
		end
		local xml = l6_ops.edit(request.xml, request.ops, request.edit)
		return '"op":"edit","build_xml":' .. canon.encode(xml)
	end,
}

local function handle(line)
	if #line > MAX_REQUEST then
		return nil, "request exceeds 4 MB"
	end
	local request = dkjson.decode(line)
	if type(request) ~= "table" then
		return nil, "request is not a JSON object"
	end
	local id = request.request_id
	if type(id) ~= "number" or id ~= math.floor(id) or math.abs(id) > 2 ^ 53 then
		return nil, "request_id must be an integer"
	end
	local handler = handlers[request.op]
	if not handler then
		return id, "unknown op " .. dkjson.encode(tostring(request.op))
	end
	local ok, fields = pcall(handler, request)
	if not ok then
		return id, tostring(fields)
	end
	return id, nil, fields
end

for line in io.stdin:lines() do
	local ok, id, err, fields = pcall(handle, line)
	if not ok then
		id, err = nil, tostring(id)
	end
	local prefix = '{"request_id":' .. (id and string.format("%d", id) or "null")
	if err then
		io.stdout:write(prefix, ',"ok":false,"error":', dkjson.encode(err), "}\n")
	else
		io.stdout:write(prefix, ',"ok":true,', fields, "}\n")
	end
	io.stdout:flush()
end
