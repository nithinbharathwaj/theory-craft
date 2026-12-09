-- Batch smoke test: boots PoB and prints one JSON object to stdout.
-- Minimal hand-written JSON until lib/emit.lua (M0-20) replaces this line.

require("boot")

io.stdout:write(string.format(
	'{"script":"hello","ok":true,"jit":"%s","tree_version":"%s"}\n',
	jit.version,
	latestTreeVersion
))
