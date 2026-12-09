-- Framed output smoke test: emits a text file, every byte value and an empty file. It does not
-- boot PoB.

local emit = require("lib.emit")

local bytes = {}
for value = 0, 255 do
	bytes[#bytes + 1] = string.char(value)
end

emit.file(".cache/harness/emit_test/a.txt", "framed output\n")
emit.file(".cache/harness/emit_test/bin/bytes.bin", table.concat(bytes))
emit.file(".cache/harness/emit_test/empty.txt", "")
emit.finish()
