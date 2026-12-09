-- Batch smoke test: boots PoB and emits one JSON file.

require("boot")
local emit = require("lib.emit")

emit.file(".cache/harness/hello/hello.json", string.format(
	'{"script":"hello","ok":true,"jit":"%s","tree_version":"%s"}\n',
	jit.version,
	latestTreeVersion
))
emit.finish()
