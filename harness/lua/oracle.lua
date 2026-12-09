-- Live oracle (docs/design/crosscheck.md §11): one JSON request per stdin line, one JSON response
-- per stdout line. A failed request gets an `ok:false` response and the loop keeps running.

require("boot")
local dkjson = require("dkjson")

local MAX_REQUEST = 4 * 1024 * 1024

-- Each handler returns the response fields after `"ok":true`, as a JSON fragment.
local handlers = {
	hello = function()
		return '"op":"hello"'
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
