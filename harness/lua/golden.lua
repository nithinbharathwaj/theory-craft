-- Golden writer (docs/design/crosscheck.md §5): `golden.lua /in/L4/<id>.json` builds the staged
-- fixture (§4.1), saves it as build XML and loads that XML into a fresh build, then emits
-- build.xml.txt and the loaded build's golden.json and mods.json under
-- .cache/harness/golden/L4/<id>/ through the framed stream.

-- Read before boot: PoB's launch code replaces the global `arg`.
local staged_path = arg[1]

require("boot")
local emit = require("lib.emit")
local golden_build = require("lib.golden_build")

local staged = golden_build.load(assert(staged_path, "usage: golden.lua /in/L4/<id>.json"))
local input, files = golden_build.files(staged.pob, staged.fixture)

local dir = ".cache/harness/golden/" .. input.level .. "/" .. input.id .. "/"
emit.file(dir .. "build.xml.txt", files.build_xml)
emit.file(dir .. "golden.json", files.golden)
emit.file(dir .. "mods.json", files.mods)
emit.finish()
