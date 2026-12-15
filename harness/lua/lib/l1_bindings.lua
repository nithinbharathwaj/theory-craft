-- The `bindings` lines of the L1 parse corpus (docs/design/crosscheck.md §8.3): mod lines for the
-- parser-table functions the Rust parser binds a handler to (design note 0007 §7.3) that no other
-- origin of the oracle reaches. `local l1_bindings = require("lib.l1_bindings")` returns a list of
-- groups, one per function, each
--   { list = <table upvalue name>, pattern = <the function's pattern>, lines = { … } }
-- gen_l1.lua checks that PoB's parse of every line, its cache entry set aside, has no tie, equals
-- its cached answer and calls that function: for `specialModList`, the whole-line match that
-- answers; for `modTagList` and `preFlagList`, the best match of a scan of the pass PoB answers
-- with, and that pass answers with a non-empty mod list, which parseMod gives only once it has
-- merged the function's result into every mod. It fails the run when a line misses. Requiring it
-- creates no globals.
--
-- Lines marked with a file are taken from PoB's data at the pin, verbatim or with a range rolled;
-- the others are written in the shape of the function's pattern to reach a branch the data lines
-- do not: a resource or direction the function maps, the `nil` it returns for any other, a
-- capture of two words, captures of distinct values.
-- Behaviour reference: Modules/ModParser.lua specialModList, preFlagList, modTagList @ 868135ae

return {
	{ list = "specialModList", pattern = "^%+(%d+)%% to maximum effect of shock$", lines = {
		"+40% to Maximum Effect of Shock", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^(%a+%s?%a*) leech recovers based on y?o?u?r? ?(%a+) damage instead of physical damage$", lines = {
		"Life Leech recovers based on your Chaos damage instead of Physical damage", -- Data/ModItemExclusive.lua
		"Energy Shield Leech recovers based on your Cold damage instead of Physical damage",
		"Rage Leech recovers based on your Fire damage instead of Physical damage",
	} },
	{ list = "specialModList", pattern = "^(%a+) damage also contributes to bleeding magnitude$", lines = {
		"Cold Damage also Contributes to Bleeding Magnitude", -- Data/Bases/sword.lua
	} },
	{ list = "specialModList", pattern = "^(%a+) damage is pinning$", lines = {
		"Physical Damage is Pinning", -- Data/Bases/traptool.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% (%a+) magnitude of elemental ailments you inflict with spells$", lines = {
		"35% increased Magnitude of Elemental Ailments you inflict with Spells", -- Data/ModCache.lua
		"15% reduced Magnitude of Elemental Ailments you inflict with Spells",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased golem damage for each type of golem you have summoned$", lines = {
		"18% increased Golem Damage for each Type of Golem you have Summoned", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased minion attack speed per (%d+) dexterity$", lines = {
		"2% increased Minion Attack Speed per 50 Dexterity", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased minion movement speed per (%d+) dexterity$", lines = {
		"2% increased Minion Movement Speed per 50 Dexterity", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased reservation efficiency of skills which create undead minions$", lines = {
		"12% increased Reservation Efficiency of Skills which create Undead Minions", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% reduced movement speed penalty while actively blocking$", lines = {
		"10% reduced Movement Speed Penalty while Actively Blocking", -- TreeData/0_5/tree.lua
	} },
	{ list = "specialModList", pattern = "^all damage from hits against (%a+) targets contributes to (%a+) magnitude$", lines = {
		"All Damage from Hits against Bleeding targets Contributes to Chill Magnitude", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^all damage from hits with this weapon contributes to (%a+%s*%a*) buildup$", lines = {
		"All Damage from Hits with this Weapon Contributes to Pin Buildup", -- Data/ModItemExclusive.lua
		"All Damage from Hits with this Weapon Contributes to Heavy Stun Buildup",
	} },
	{ list = "specialModList", pattern = "^all damage from hits with this weapon contributes to (%a+) magnitude$", lines = {
		"All Damage from Hits with this Weapon Contributes to Chill Magnitude", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^all damage with this weapon causes (%a+%s*%a*) buildup$", lines = {
		"All damage with this Weapon causes Electrocution buildup", -- Data/ModItemExclusive.lua
		"All damage with this Weapon causes Heavy Stun buildup",
	} },
	{ list = "specialModList", pattern = "^bow attacks consume (%d+)%% of your maximum life flask charges if possible to deal added physical damage equal to (%d+)%% of flask's life recovery amount$", lines = {
		"Bow Attacks consume 10% of your maximum Life Flask Charges if possible to deal added Physical damage equal to 8% of Flask's Life Recovery amount", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^defend against hits as though you had (%d+)%% more armour per (%d+)%% current energy shield$", lines = {
		"Defend against Hits as though you had 1% more Armour per 1% current Energy Shield", -- Data/ModItemExclusive.lua
		"Defend against Hits as though you had 2% more Armour per 5% current Energy Shield",
	} },
	{ list = "specialModList", pattern = "^defend with (%d+)%% of armour during effect$", lines = {
		"Defend with 200% of Armour during effect", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^defend with (%d+)%% of armour while you have energy shield$", lines = {
		"Defend with 175% of Armour while you have Energy Shield", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies take (%d+)%% increased damage for each elemental ailment type among your ailments on them$", lines = {
		"Enemies take 5% increased Damage for each Elemental Ailment type among your Ailments on them", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^golems summoned in the past 8 seconds deal (%d+)%% increased damage$", lines = {
		"Golems Summoned in the past 8 seconds deal 40% increased Damage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^hazards have (%d+)%% chance to rearm after they are triggered$", lines = {
		"Hazards have 15% chance to rearm after they are triggered", -- TreeData/0_2/tree.lua
	} },
	{ list = "specialModList", pattern = "^ignites you inflict with attacks deal damage (%d+)%% faster$", lines = {
		"Ignites you inflict with Attacks deal Damage 35% faster", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^immun[ei]t?y? to elemental ailments while on consecrated ground if you have at least (%d+) devotion$", lines = {
		"Immune to Elemental Ailments while on Consecrated Ground if you have at least 150 Devotion", -- Data/TimelessJewelData/LegionPassives.lua
	} },
	{ list = "specialModList", pattern = "^leech ([%a ]+) (%d+)%% more quickly$", lines = {
		"Leech Life 25% more quickly",
		"Leech Energy Shield 10% more quickly",
		"Leech Rage 10% more quickly",
	} },
	{ list = "specialModList", pattern = "^leeche?s? ([%d%.]+)%% of (%a+) attack damage as life$", lines = {
		"Leech 8.45% of Physical Attack Damage as Life", -- Data/ModItem.lua, rolled
	} },
	{ list = "specialModList", pattern = "^leeche?s? ([%d%.]+)%% of (%a+) attack damage as mana$", lines = {
		"Leech 5.45% of Physical Attack Damage as Mana", -- Data/ModItem.lua, rolled
	} },
	{ list = "specialModList", pattern = "^leeches ([%d%.]+)%% of (%a+) damage as life$", lines = {
		"Leeches 6.45% of Physical Damage as Life", -- Data/ModItem.lua, rolled
	} },
	{ list = "specialModList", pattern = "^leeches ([%d%.]+)%% of (%a+) damage as mana$", lines = {
		"Leeches 7.45% of Physical Damage as Mana", -- Data/ModItem.lua, rolled
	} },
	{ list = "specialModList", pattern = "^loads? (%d+) additional bolts?$", lines = {
		"Loads 2 additional bolts", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^meta skills gain (%d+)%% reduced energy$", lines = {
		"Meta Skills gain 0% reduced Energy", -- Data/ModCache.lua
		"Meta Skills gain 20% reduced Energy",
	} },
	{ list = "specialModList", pattern = "^minions deal (%d+)%% increased damage per (%d+) dexterity$", lines = {
		"Minions deal 1% increased Damage per 5 Dexterity", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^minions have (%d+)%% chance to poison enemies on hit$", lines = {
		"Minions have 60% chance to Poison Enemies on Hit", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^minions' resistances are equal to yours$", lines = {
		"Minions' Resistances are equal to yours", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^modifiers to stun buildup apply to freeze buildup instead for (%a+)$", lines = {
		"Modifiers to Stun Buildup apply to Freeze Buildup instead for Parry", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^non%-channelling spells have (%d+)%% increased magnitude of ailments per (%d+) maximum life$", lines = {
		"Non-Channelling Spells have 3% increased Magnitude of Ailments per 100 maximum Life", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^totems fire (%d+) additional projectiles$", lines = {
		"Totems fire 2 additional Projectiles", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "against enemies affected by at least (%d+) poisons", lines = {
		"Attacks with this Weapon deal 80 to 120 added Chaos Damage against Enemies affected by at least 5 Poisons", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "for each (%d+) total mana y?o?u? ?h?a?v?e? ?spent recently", lines = {
		"15% increased Spell damage for each 200 total Mana you have Spent Recently", -- Data/ModCache.lua
		"8% increased Cost of Skills for each 200 total Mana Spent Recently", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "for each poison on you up to a maximum of (%d+)%%", lines = {
		"10% increased Movement Speed for each Poison on you up to a maximum of 50%", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "for every (%d+) intelligence", lines = {
		"Regenerate 2 Life per second for every 10 Intelligence", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "if you have (%d+) primordial items socketed or equipped", lines = {
		"+1 to maximum number of Summoned Golems if you have 3 Primordial Items Socketed or Equipped", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) accuracy rating", lines = {
		"1% increased Projectile Attack Damage per 200 Accuracy Rating", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) devotion", lines = {
		"4% increased Elemental Damage per 10 Devotion", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) evasion rating", lines = {
		"1% increased Attack Damage per 450 Evasion Rating", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) evasion rating, up to (%d+)%%", lines = {
		"1% increased Movement Speed per 600 Evasion Rating, up to 75%", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) life cost", lines = {
		"Skills Gain 1% of Damage as Chaos Damage per 3 Life Cost", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) life spent in the past 4 seconds", lines = {
		"Regenerate 1 Life per second per 16 Life spent in the past 4 seconds", -- Data/TimelessJewelData/LegionPassives.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) of the lowest of armour and evasion rating", lines = {
		"1% increased Attack Damage per 200 of the lowest of Armour and Evasion Rating", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) player levels", lines = {
		"Adds 1 to 2 Physical Damage to Attacks with this Weapon per 3 Player Levels", -- Data/StatDescriptions/stat_descriptions.lua, rolled
		"+1 to Evasion Rating per 2 Player Levels",
	} },
	{ list = "modTagList", pattern = "per (%d+) rampage kills", lines = {
		"2% increased Area of Effect per 25 Rampage Kills", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) runic ward cost", lines = {
		"Skills Gain 6% of damage as Extra Lightning damage per 50 Runic Ward Cost", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) spirit", lines = {
		"10% increased Spell Damage per 10 Spirit", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) t?o?t?a?l? ?(i?t?e?m? ?)armour on equipped armour items", lines = {
		"4% increased Block chance per 100 total Item Armour on Equipped Armour Items", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) total attributes", lines = {
		"2% increased Mana Reservation Efficiency of Skills per 250 total Attributes", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per (%d+) tribute", lines = {
		"3% increased Flask Effect Duration per 25 Tribute", -- Data/TimelessJewelData/LegionPassives.lua
	} },
	{ list = "modTagList", pattern = "per (%d+)%% (%a+) resistance above 75%%", lines = {
		"18% increased Lightning Damage per 1% Lightning Resistance above 75%", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "per (%d+)%% block chance", lines = {
		"Hits with this weapon have 2 to 5 Added Physical Damage per 1% Block Chance", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "per (%d+)%% chill magnitude on enemy", lines = {
		"Gain 1% of Cold damage as Extra Fire damage per 1% Chill Magnitude on enemy", -- Data/ModItemExclusive.lua
	} },
	{ list = "modTagList", pattern = "per equipped item with a (%a+) resistance modifier", lines = {
		"+15% to Cold and Lightning Resistances per Equipped Item with a Fire Resistance Modifier", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "w?h?i[lf]e? you have at least (%d+) devotion", lines = {
		"+1 to Minimum Power Charges while you have at least 150 Devotion", -- Data/TimelessJewelData/LegionPassives.lua
	} },
	{ list = "modTagList", pattern = "w?h?i[lf]e? you have at least (%d+) dexterity", lines = {
		"+40 to Spirit while you have at least 200 Dexterity", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "w?h?i[lf]e? you have at least (%d+) intelligence", lines = {
		"20% increased Poison Duration if you have at least 150 Intelligence", -- Data/ModCache.lua
	} },
	{ list = "modTagList", pattern = "w?h?i[lf]e? you have at least (%d+) strength", lines = {
		"Gain 18 Rage when any Life Flask effect ends if you have at least 200 Strength", -- Data/ModCache.lua
	} },
	{ list = "preFlagList", pattern = "^enemies (%a+) by ", lines = {
		"Enemies Ignited by your Hits deal 5 to 10 added Fire Damage",
		"Enemies Frozen by your Hits Penetrate 10% Cold Resistance",
	} },
}
