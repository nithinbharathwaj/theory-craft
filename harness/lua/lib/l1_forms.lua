-- The `forms` lines of the L1 parse corpus (docs/design/crosscheck.md §8.3): hand-picked mod
-- lines for the parseMod forms and mod-list wrappers that no other origin of the oracle reaches.
-- `local l1_forms = require("lib.l1_forms")` returns a list of groups, each
--   { form = <formList value>, lines = { … } }   every line's uncached parse ends in that form
--   { wrapper = <mod name>, lines = { … } }      every line parses to a non-empty list of mods
--                                                 of that name
--   { raises = true, lines = { … } }             PoB's parser raises on every line
-- gen_l1.lua checks each expectation and fails the run when a line misses it; the lines of a
-- `raises` group are left out of the corpus. Requiring it creates no globals.
--
-- Lines marked with a file are taken from PoB's data at the pin, verbatim or with a range
-- rolled; the others are written in the shape of the form's own patterns to reach its branches:
-- an unknown damage or resource type, a modTag, the plain capture's tonumber edges ("5.", ".5",
-- "1.2.3", "."), zero and the -0 of "0% reduced".
-- Behaviour reference: Modules/ModParser.lua formList, parseMod (forms, misc wrappers) @ 868135ae

return {
	{ form = "DMG", lines = {
		"Adds 3 to 5 Fire Damage", -- Data/ModCache.lua
		"Adds 113 to 187 Chaos damage", -- Data/ModItemExclusive.lua
		"Adds 10 to 18 Physical Damage", -- Data/ModItem.lua LocalPhysicalDamage, rolled
		"Adds 1 to 20 Lightning Damage",
		"Adds 5 to 9 Cold Damage",
		"Adds 12-18 Fire Damage",
		"10 to 20 Added Fire Damage with Spears",
		"10 to 20 Additional Cold Damage",
		"1 to 3 Added Lightning Damage with Wand Attacks",
		"5 to 10 Fire Damage",
		"Adds 3 to 5 Fire Damage per Power Charge",
		"Adds 3 to 5 Fire Damage if you've Killed Recently",
		"Adds 7 to 12 Physical Damage per 10 Strength",
		"Adds 0 to 0 Fire Damage",
		"Adds 4 to 8 Holy Damage",
	} },
	{ form = "DMGSPELLS", lines = {
		"Adds 10 to 20 Cold Damage to Spells per Power Charge", -- Data/ModItemExclusive.lua
		"Adds 100 to 100 Fire Damage to Spells", -- Data/ModItemExclusive.lua
		"Adds 2 to 22 Lightning Damage to Spells", -- Data/ModItem.lua SpellAddedLightningDamage, rolled
		"Adds 4-8 Chaos Damage to Spells",
		"Adds 3 to 7 Fire Spell Damage",
		"Adds 3-7 Cold Spell Damage",
		"5 to 10 Added Spell Cold Damage",
		"Adds 2 to 4 Physical Damage to Spells while Dual Wielding",
		"Adds 6 to 11 Lightning Damage to Spells while you have Arcane Surge",
		"Adds 0 to 0 Cold Damage to Spells",
		"Adds 5 to 10 Holy Damage to Spells",
	} },
	{ form = "DMGBOTH", lines = {
		"Adds 5 to 10 Fire Damage to Attacks and Spells",
		"Adds 3-6 Cold Damage to Attacks and Spells",
		"Adds 7 to 12 Chaos Damage to Spells and Attacks",
		"Adds 7-12 Physical Damage to Spells and Attacks",
		"Adds 2 to 40 Lightning Damage to Hits",
		"Adds 4-9 Physical Damage to Hits",
		"Adds 1 to 1 Fire Damage to Hits",
		"Adds 5 to 10 Fire Damage to Attacks and Spells per Endurance Charge",
		"Adds 3 to 9 Cold Damage to Spells and Attacks per Power Charge",
		"Adds 5 to 10 Holy Damage to Attacks and Spells",
	} },
	{ form = "DMGTHORNS", lines = {
		"14 to 21 Physical Thorns damage", -- Data/ModRunes.lua
		"120 to 160 Physical Thorns damage", -- Data/ModRunes.lua
		"1 to 100 Lightning Thorns damage", -- Data/ModRunes.lua
		"20 to 30 Fire Thorns damage",
		"5 to 9 Cold Thorns damage",
		"10 to 15 Chaos Thorns damage per Endurance Charge",
		"7 to 11 Fire Thorns damage while on Full Life",
		"0 to 0 Physical Thorns damage",
		"3 to 6 Holy Thorns damage",
	} },
	{ form = "DMGTHORNSBASE", lines = {
		"Gain Cold Thorns Damage equal to 14% of your maximum Mana", -- Data/ModCache.lua
		"gain Fire Thorns damage equal to 90% of their maximum Life", -- Data/ModItemExclusive.lua, rolled
		"Gain Physical Thorns damage equal to 0.1% of Item Armour on Equipped Body Armour", -- Data/ModItemExclusive.lua, rolled
		"Gain Fire Thorns damage",
		"Gain Lightning Thorns damage",
		"Gain Chaos Thorns damage while on Low Life",
		"Gain Cold Thorns damage per Frenzy Charge",
		"Gain Physical Thorns damage equal to 5.5% - 10% of maximum Life",
		"Gain Holy Thorns damage",
	} },
	{ form = "DMGTHORNS_LIFE", lines = {
		"Gain Physical Thorns damage equal to 10% - 20% of maximum Life",
		"Gain Fire Thorns damage equal to 5% - 15% of maximum Life",
		"Gain Cold Thorns damage equal to 1% - 2% of maximum Life",
		"Gain Chaos Thorns damage equal to 0% - 100% of maximum Life",
		"Gain Lightning Thorns damage equal to 3% - 7% of maximum Life per Frenzy Charge",
		"Gain Holy Thorns damage equal to 10% - 20% of maximum Life",
	} },
	{ form = "DEGEN", lines = {
		"250 Chaos Damage taken per second", -- Data/ModItemExclusive.lua
		"450 Chaos Damage taken per second", -- Data/ModItemExclusive.lua
		"50 Chaos Damage taken per second", -- Data/ModItemExclusive.lua
		"50 Fire Damage per second",
		"1.5 Cold Damage taken per second",
		"5. Physical Damage taken per second",
		"1.2.3 Chaos Damage taken per second",
		". Fire Damage taken per second",
		"20 Holy Damage taken per second",
		"20 Arcane Damage per second",
	} },
	{ form = "DEGENFLAT", lines = {
		"100 Life lost per second",
		"5 Mana lost per second",
		"1.5 Energy Shield lost per second",
		"Lose 10 Life per second",
		"Lose 5 Mana per second",
		"Lose 2.5 Energy Shield per second",
		"Lose 10 Rage per second",
		"Lose 3 Life and Mana per second",
		"Lose 1.2.3 Life per second",
		"Lose . Mana per second",
		"10 Spirit lost per second",
	} },
	{ form = "GRANTS", lines = {
		"Grants 15 Life per Enemy Hit", -- Data/ModItemExclusive.lua
		"Grants 2 Mana per Enemy Hit", -- Data/ModItemExclusive.lua
		"Grants 10 Life and Mana per Enemy Hit", -- Data/ModItemExclusive.lua
		"Grants 4 Mana per Enemy Hit with this Weapon",
		"Grants 3 Physical Damage",
		"Grants 0 Life per Enemy Hit",
		"Grants 5. Life per Enemy Hit",
		"Grants 1.2.3 Life per Enemy Hit",
		"Grants . Mana per Enemy Hit",
	} },
	{ form = "REMOVES", lines = {
		"Removes 80% of your maximum Energy Shield on use", -- Data/ModItemExclusive.lua
		"Removes 15% of Life Recovered from Mana when used", -- Data/ModFlask.lua
		"Removes 5 Life per Enemy Hit",
		"Removes 1 Life per Enemy Hit",
		"Remove 10 Life per Enemy Hit",
		"Removes 3 of your Rage",
	} },
	{ form = "BASECOST", lines = {
		"Channelling Skills Cost -3 Mana", -- Data/ModItem.lua, rolled
		"Skills Cost +10 Mana",
		"Skills Cost -5 Mana",
		"Skills Cost 2 Life",
		"Skills Cost +3 Energy Shield",
		"Skills cost -2 Life and Mana",
		"Totem Skills Cost 5 Mana",
		"Skills Cost +1 Spirit",
	} },
	{ form = "TOTALCOST", lines = {
		"Attacks Cost +5 Mana",
		"Spells cost +10 Life",
		"Attacks Cost -2 Mana while Dual Wielding",
		"Warcries cost +4 Mana",
		"Your Attacks cost +7 Energy Shield",
		"Attacks Cost +5 Rage",
	} },
	{ form = "LOSE", lines = {
		"Lose 3 Mana per enemy killed", -- Data/ModItemExclusive.lua
		"Lose 10 Mana when you use a Skill",
	} },
	{ form = "RED", lines = {
		"0% reduced Fire Damage", -- Data/ModCache.lua
		"0% reduced Damage",
	} },
	{ form = "LESS", lines = {
		"0% less Damage",
	} },
	{ form = "BASE", lines = {
		"+.5 to Strength",
		"+5. to Strength",
		"+1.2.3 to Strength",
		"+.5% to Fire Resistance",
		"-.5 to Dexterity",
	} },
	{ form = "DOUBLED", lines = {
		"Chaos Resistance is doubled", -- Data/ModItemExclusive.lua
		"Accuracy Rating is Doubled", -- Data/ModItemExclusive.lua
		"Evasion Rating is doubled",
		"Doubles Elemental Resistances",
		"Fire and Cold Resistances are doubled",
		"All Resistances are doubled",
	} },
	{ wrapper = "ExtraAuraEffect", lines = {
		"Banners also grant +25% to all Elemental Resistances for affected targets", -- TreeData/1_0
		"Banners also grant 10% increased Damage",
		"Banners also grant +2 Life Regeneration per second",
		"Banners also grant +.5% to Fire Resistance",
		"Auras from your Skills grant 10% increased Damage",
		"Auras from your Skills grant 2% of Life Regenerated per second",
		"Auras from your Skills grant +10 to Strength",
		"Auras from your Skills grant 1.2.3% increased Damage",
		"Auras grant +1% to all Elemental Resistances",
		"Auras grant 3% increased Attack Speed",
		"Auras grant 5% more Damage",
		"Auras grant 0% reduced Damage",
	} },
	{ wrapper = "ExtraSkillMod", lines = {
		"Socketed Gems have 20% reduced Reservation Efficiency", -- Data/ModItemExclusive.lua
		"Socketed Gems have 25% increased Reservation Efficiency", -- Data/ModItemExclusive.lua
		"Socketed Curse Gems have 30% increased Reservation Efficiency", -- Data/ModItemExclusive.lua
		"Socketed Gems have 70% reduced Skill Effect Duration", -- Data/ModItemExclusive.lua
		"Socketed Projectile Spells fire 4 additional Projectiles", -- Data/ModItemExclusive.lua
		"Socketed Warcry Skills have +1 Cooldown Use", -- Data/ModItemExclusive.lua
		"Socketed Attacks have +10% to Critical Hit Chance",
		"Socketed Spells deal 20% more Damage",
		"Socketed Gems have 0% reduced Skill Effect Duration",
		"Socketed Spells have +1.2.3% to Critical Hit Chance",
		"Arctic Armour grants 10% increased Armour",
		"Arctic Armour grants an additional 5% to Cold Resistance",
		"Berserk grants 5% more Damage",
		"Barkskin grants +100 to Armour",
		"Archmage grants 10% increased Mana Regeneration Rate",
		"Archmage grants .5% of Mana Regenerated per second",
		"Blasphemy grants 20% increased Area of Effect",
		"Attrition grants 10% increased Damage",
		"Ancestral Warrior Totem totem grants 10% increased Attack Speed",
	} },
	{ raises = true, lines = {
		"Lose 1.2.3 Mana when you use a Skill",
		"Lose 1.2.3 Life per Enemy Hit",
		"You lose 1.2.3 Life per Enemy Hit",
		"Loses 1.2.3% of Life",
		"Removes 1.2.3 Mana per Enemy Hit",
		"Removes 1.2.3% of your Mana",
		"Removes . Life per Enemy Hit",
	} },
}
