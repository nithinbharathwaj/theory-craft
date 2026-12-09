-- Framed output stream (docs/design/crosscheck.md §2): `require("lib.emit")`. Each file goes to
-- stdout as the header `file <len> <sha256> <path>\n` and then its raw bytes; `finish()` writes
-- `end <count>\n`. The host checks every record and writes the files itself. Nothing else may
-- write to stdout, so logs go to stderr.

local sha2 = require("sha2")

local emit = {}
local count = 0
local finished = false

-- Writes `bytes` as the output file `path`, relative to the repository root and under one of the
-- script's `outputs` in harness/scripts.toml.
function emit.file(path, bytes)
	assert(not finished, "emit.file after emit.finish")
	assert(type(path) == "string" and type(bytes) == "string", "emit.file takes two strings")
	io.stdout:write(string.format("file %d %s %s\n", #bytes, sha2.sha256(bytes), path), bytes)
	count = count + 1
end

-- Ends the stream. A script that stops without it has all of its files rejected.
function emit.finish()
	assert(not finished, "emit.finish called twice")
	finished = true
	io.stdout:write(string.format("end %d\n", count))
	io.stdout:flush()
end

return emit
