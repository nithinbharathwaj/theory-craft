-- Identities for the player output values the canon encoding cannot hold (docs/design/crosscheck.md
-- §5.1): `require("lib.output_identity")`. Used by golden_build.lua and lib/trace.lua, so a golden
-- and its trace project the same way. Requiring it creates no globals.
--
-- API:
--   output_identity.project(key, value) -> value
--     The value golden.json holds for the player output key `key`: the identity of a requirement
--     source for `ReqStrItem`, `ReqDexItem` and `ReqIntItem`, and `value` itself for any other
--     key.

local output_identity = {}

local REQUIREMENT_SOURCES = { ReqStrItem = true, ReqDexItem = true, ReqIntItem = true }

-- PoB stores the requirements table entry itself, which refers back to the item or gem.
-- Behaviour reference: Modules/CalcSetup.lua calcs.initEnv (requirementsTableItems,
-- requirementsTableGems); Modules/CalcPerform.lua calcs.perform (Req<Attr>Item) @ 868135ae
local function requirement_source(key, source)
	if type(source) ~= "table" then
		error(string.format("output_identity: %s is a %s, not a requirement source", key, type(source)))
	elseif source.source == "Item" then
		return { source = "Item", slot = source.sourceSlot }
	elseif source.source == "Gem" then
		return { source = "Gem", skill_id = source.sourceGem.skillId }
	elseif source.source == "Support Gems" then
		return { source = "Support Gems" }
	end
	error(string.format("output_identity: %s has the unknown requirement source %s", key, tostring(source.source)))
end

function output_identity.project(key, value)
	if REQUIREMENT_SOURCES[key] then
		return requirement_source(key, value)
	end
	return value
end

return output_identity
