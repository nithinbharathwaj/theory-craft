-- The `bindings` lines of the L1 parse corpus (docs/design/crosscheck.md §8.3): mod lines for the
-- parser-table functions the Rust parser binds a handler to (design note 0007 §7.3) that no other
-- origin of the oracle reaches. `local l1_bindings = require("lib.l1_bindings")` returns a list of
-- groups, one per function, each
--   { list = <table upvalue name>, pattern = <the function's pattern>, lines = { … } }
-- gen_l1.lua checks that PoB's parse of every line, its cache entry set aside, has no tie, equals
-- its cached answer and calls that function: for `specialModList`, the whole-line match that
-- answers; for `modTagList` and `preFlagList`, the best match of a scan of the pass PoB answers
-- with, and that pass answers with a non-empty mod list, which parseMod gives only once it has
-- merged the function's result into every mod; for `jewelFuncList`, the only pattern of
-- parseMod's first loop that matches with a capture, whose function PoB calls with the captures.
-- It fails the run when a line misses. Requiring it creates no globals.
--
-- Lines marked with a file are taken from PoB's data at the pin, verbatim or with a range rolled;
-- the others are written in the shape of the function's pattern to reach a branch the data lines
-- do not: a resource or direction the function maps, the `nil` it returns for any other, a
-- capture of two words, captures of distinct values.
-- Behaviour reference: Modules/ModParser.lua specialModList, preFlagList, modTagList,
-- jewelFuncList @ 868135ae

return {
	{ list = "specialModList", pattern = "^%+(%d+) energy shield gained on killing a shocked enemy$", lines = {
		"+225 Energy Shield gained on killing a Shocked enemy", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^%+(%d+) mana gained on killing a frozen enemy$", lines = {
		"+23 Mana gained on Killing a Frozen Enemy", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^%+(%d+) weapon range per 10%% quality$", lines = {
		"+1 Weapon Range per 10% Quality", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^%+(%d+)%% chance to block attack damage if you have not blocked recently$", lines = {
		"+5% Chance to Block Attack Damage if you have not Blocked Recently",
	} },
	{ list = "specialModList", pattern = "^%+(%d+)%% chance to block spell damage for each (%d+)%% overcapped chance to block attack damage$", lines = {
		"+1% Chance to Block Spell Damage for each 4% overcapped Chance to Block Attack Damage",
	} },
	{ list = "specialModList", pattern = "^%+(%d+)%% to critical damage bonus per power charge$", lines = {
		"+10% to Critical Damage Bonus per Power Charge",
	} },
	{ list = "specialModList", pattern = "^%+(%d+)%% to maximum effect of shock$", lines = {
		"+40% to Maximum Effect of Shock", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^%+(%d+)%% to off hand critical damage bonus per murderous eye jewel affecting you, up to a maximum of %+(%d+)%%$", lines = {
		"+10% to Off Hand Critical Damage Bonus per Murderous Eye Jewel affecting you, up to a maximum of +100%",
	} },
	{ list = "specialModList", pattern = "^%+?(%d+)%% of armour also applies to (%a+) damage taken from hits$", lines = {
		"+15% of Armour also applies to Cold Damage taken from Hits",
	} },
	{ list = "specialModList", pattern = "^%+?(%d+)%% of armour also applies to (%a+) damage while on full energy shield$", lines = {
		"20% of Armour also applies to Fire Damage while on Full Energy Shield",
	} },
	{ list = "specialModList", pattern = "^%-(%d+)%% of toxic rain physical damage converted to chaos damage$", lines = {
		"-20% of Toxic Rain Physical Damage Converted to Chaos Damage",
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
	{ list = "specialModList", pattern = "^(%a+) skills convert (%d+)%% of (%a+) damage to (%a+) damage$", lines = {
		"Bear Skills Convert 80% of Physical Damage to Fire Damage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+) rage regenerated for every (%d+) mana regeneration per second$", lines = {
		"1 Rage Regenerated for every 25 Mana Regeneration per Second", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% (%a+) magnitude of elemental ailments you inflict with spells$", lines = {
		"35% increased Magnitude of Elemental Ailments you inflict with Spells", -- Data/ModCache.lua
		"15% reduced Magnitude of Elemental Ailments you inflict with Spells",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% chance for hits to deal (%d+)%% of physical damage as extra damage of a random element$", lines = {
		"25% chance for Hits to deal 30% of Physical Damage as Extra Damage of a random Element",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% chance to defend with double armour$", lines = {
		"25% chance to Defend with Double Armour",
		"150% chance to Defend with Double Armour",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% chance to defend with double your armour for each time you've been hit by an enemy recently, up to (%d+)%%$", lines = {
		"10% chance to Defend with Double your Armour for each time you've been Hit by an Enemy Recently, up to 50%",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% chance to gain a flask charge when you deal a critical hit$", lines = {
		"20% chance to gain a Flask Charge when you deal a Critical Hit",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% chance to inflict cold exposure on hit with cold damage$", lines = {
		"25% chance to inflict Cold Exposure on Hit with Cold Damage",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% faster dodge roll$", lines = {
		"30% faster Dodge Roll", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased accuracy rating against enemies affected by abyssal wasting$", lines = {
		"30% increased Accuracy Rating against Enemies affected by Abyssal Wasting",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased area of effect per power charge, up to a maximum of (%d+)%%$", lines = {
		"5% increased Area of Effect per Power Charge, up to a maximum of 50%",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased area of effect while you don't have convergence$", lines = {
		"30% increased Area of Effect while you don't have Convergence",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased attack and cast speed if you've killed recently$", lines = {
		"10% increased Attack and Cast Speed if you've Killed Recently",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased attack speed per 8%% quality$", lines = {
		"1% increased Attack Speed per 8% Quality", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased blink arrow and mirror arrow cooldown recovery speed$", lines = {
		"25% increased Blink Arrow and Mirror Arrow Cooldown Recovery Speed",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased bonuses gained from ([lr][ei][fg][th]t?) equipped ring$", lines = {
		"30% increased bonuses gained from left Equipped Ring", -- Data/ModCache.lua
		"25% increased bonuses gained from right Equipped Ring", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased bonuses gained from equipped rings$", lines = {
		"80% increased bonuses gained from Equipped Rings", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased chance to inflict ailments against enemies affected by abyssal wasting$", lines = {
		"50% increased chance to inflict Ailments against Enemies affected by Abyssal Wasting", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased chaos damage per (%d+) maximum mana, up to a maximum of (%d+)%%$", lines = {
		"1% increased Chaos Damage per 40 maximum Mana, up to a maximum of 80%",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased critical hit chance per 4%% quality$", lines = {
		"1% increased Critical Hit Chance per 4% Quality", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased critical hit chance with arrows that fork$", lines = {
		"175% increased Critical Hit Chance with arrows that Fork", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased defences while you have at least four linked targets$", lines = {
		"20% increased Defences while you have at least four Linked Targets",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased effect of arcane surge on you per hypnotic eye jewel affecting you, up to a maximum of (%d+)%%$", lines = {
		"10% increased Effect of Arcane Surge on you per Hypnotic Eye Jewel affecting you, up to a maximum of 40%",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased effect of blind from melee weapons$", lines = {
		"30% increased Effect of Blind from Melee Weapons",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased effect of jewel socket passive skills containing corrupted (m?r?ag?r?i?e?c?) jewels$", lines = {
		"16% increased Effect of Jewel Socket Passive Skills containing Corrupted Rare Jewels", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased effect of non%-curse auras from your skills on enemies$", lines = {
		"15% increased Effect of Non-Curse Auras from your Skills on Enemies",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased golem damage for each type of golem you have summoned$", lines = {
		"18% increased Golem Damage for each Type of Golem you have Summoned", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased golem damage per summoned golem$", lines = {
		"20% increased Golem Damage per summoned Golem",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased immobilisation buildup against targets affected by abyssal wasting$", lines = {
		"35% increased Immobilisation buildup against targets affected by Abyssal Wasting", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased main hand critical hit chance per murderous eye jewel affecting you, up to a maximum of (%d+)%%$", lines = {
		"10% increased Main Hand Critical Hit Chance per Murderous Eye Jewel affecting you, up to a maximum of 100%",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased minion attack speed per (%d+) dexterity$", lines = {
		"2% increased Minion Attack Speed per 50 Dexterity", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased minion movement speed per (%d+) dexterity$", lines = {
		"2% increased Minion Movement Speed per 50 Dexterity", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased mirage archer duration$", lines = {
		"50% increased Mirage Archer Duration",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased movement speed while on full life$", lines = {
		"10% increased Movement Speed while on Full Life",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased movement speed while you have at least two linked targets$", lines = {
		"10% increased Movement Speed while you have at least two Linked Targets",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased quantity of items dropped by slain normal enemies$", lines = {
		"43% increased Quantity of Items Dropped by Slain Normal Enemies", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased rarity of items dropped by slain magic enemies$", lines = {
		"125% increased Rarity of Items Dropped by Slain Magic Enemies", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% increased reservation efficiency of skills which create undead minions$", lines = {
		"12% increased Reservation Efficiency of Skills which create Undead Minions", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% life recovery from flasks also applies to runic ward$", lines = {
		"25% Life Recovery from Flasks also applies to Runic Ward", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more attack damage if accuracy rating is higher than maximum life$", lines = {
		"20% more Attack Damage if Accuracy Rating is higher than Maximum Life",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more damage for each endurance charge lost recently, up to (%d+)%%$", lines = {
		"4% more Damage for each Endurance Charge lost recently, up to 40%",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more damage if you've lost an endurance charge in the past 8 seconds$", lines = {
		"20% more Damage if you've lost an Endurance Charge in the past 8 seconds",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more damage while there is at most one rare or unique enemy nearby$", lines = {
		"20% more Damage while there is at most one Rare or Unique Enemy nearby",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more damage with ignites you inflict with hits for which the highest damage type is fire$", lines = {
		"25% more Damage with Ignites you inflict with Hits for which the highest Damage Type is Fire",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more effect of cold ailments you inflict with hits for which the highest damage type is cold$", lines = {
		"25% more Effect of Cold Ailments you inflict with Hits for which the highest Damage Type is Cold",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more effect of lightning ailments you inflict with hits if the highest damage type is lightning$", lines = {
		"25% more Effect of Lightning Ailments you inflict with Hits if the highest Damage Type is Lightning",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more maximum life if you have at least (%d+) life masteries allocated$", lines = {
		"10% more maximum Life if you have at least 6 Life Masteries allocated",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% more skill speed while off hand is empty and you have a one%-handed martial weapon equipped in your main hand$", lines = {
		"10% more Skill Speed while Off Hand is empty and you have a One-Handed Martial Weapon equipped in your Main Hand",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of ([lm][ia][fn][ea]) leeched from targets affected by abyssal wasting is instant$", lines = {
		"30% of Mana Leeched from targets affected by Abyssal Wasting is Instant", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of armour applies to fire, cold and lightning damage taken from hits$", lines = {
		"35% of Armour applies to Fire, Cold and Lightning Damage taken from Hits",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of consecrated path and purifying flame fire damage converted to chaos damage$", lines = {
		"50% of Consecrated Path and Purifying Flame Fire Damage Converted to Chaos Damage",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of damage from deflected hits is taken from damageable companion's life before you$", lines = {
		"13% of Damage from Deflected Hits is taken from Damageable Companion's Life before you", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of damage from hits is taken from your spectres' life before you$", lines = {
		"5% of Damage from Hits is taken from your Spectres' Life before you", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of exsanguinate and reap physical damage converted to fire damage$", lines = {
		"60% of Exsanguinate and Reap Physical Damage Converted to Fire Damage",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of manabond and stormbind lightning damage converted to cold damage$", lines = {
		"50% of Manabond and Stormbind Lightning Damage Converted to Cold Damage",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of maximum life taken as chaos damage per second$", lines = {
		"25% of Maximum Life taken as Chaos Damage per second", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of physical damage converted to a random element$", lines = {
		"30% of Physical Damage Converted to a random Element",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of physical damage from hits with this weapon is converted to a random element$", lines = {
		"25% of Physical Damage from Hits with this Weapon is Converted to a random Element",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of physical, cold and lightning damage converted to fire damage$", lines = {
		"40% of Physical, Cold and Lightning Damage Converted to Fire Damage",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of shield crush and spectral shield throw physical damage converted to lightning damage$", lines = {
		"40% of Shield Crush and Spectral Shield Throw Physical Damage Converted to Lightning Damage",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% of strength requirements from boots, gloves and helmets also added to armour$", lines = {
		"120% of Strength Requirements from Boots, Gloves and Helmets also added to Armour",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% reduced damage taken while there are at least two rare or unique enemies nearby$", lines = {
		"10% reduced Damage taken while there are at least two Rare or Unique Enemies nearby",
	} },
	{ list = "specialModList", pattern = "^(%d+)%% reduced movement speed penalty while actively blocking$", lines = {
		"10% reduced Movement Speed Penalty while Actively Blocking", -- TreeData/0_5/tree.lua
	} },
	{ list = "specialModList", pattern = "^(%w+) recovery from non%-instant leech is not applied$", lines = {
		"Life Recovery from Non-Instant Leech is not applied",
	} },
	{ list = "specialModList", pattern = "^(%w+) recovery from regeneration is not applied$", lines = {
		"Life Recovery from Regeneration is not applied", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^([%+%-]%d+) to maximum number of eaten souls$", lines = {
		"+2 to maximum number of Eaten Souls",
	} },
	{ list = "specialModList", pattern = "^([%+%-]%d+)%% to critical damage bonus if you've shattered an enemy recently$", lines = {
		"+25% to Critical Damage Bonus if you've Shattered an Enemy Recently",
		"-10% to Critical Damage Bonus if you've Shattered an Enemy Recently",
	} },
	{ list = "specialModList", pattern = "^([%+%-][%d%.]+) seconds to avian's flight duration$", lines = {
		"+1.5 seconds to Avian's Flight Duration",
	} },
	{ list = "specialModList", pattern = "^([%+%-][%d%.]+) seconds to avian's might duration$", lines = {
		"+2 seconds to Avian's Might Duration",
	} },
	{ list = "specialModList", pattern = "^([%+%-][%d%.]+) seconds to cat's agility duration$", lines = {
		"-1 seconds to Cat's Agility Duration",
	} },
	{ list = "specialModList", pattern = "^([%+%-][%d%.]+) seconds to cat's stealth duration$", lines = {
		"+0.5 seconds to Cat's Stealth Duration",
	} },
	{ list = "specialModList", pattern = "^([%-%+]%d+) to maximum number of sacred wisps$", lines = {
		"+1 to maximum number of Sacred Wisps",
	} },
	{ list = "specialModList", pattern = "^([%-%+]%d+) to maximum number of summoned mirage archers$", lines = {
		"+1 to maximum number of Summoned Mirage Archers",
	} },
	{ list = "specialModList", pattern = "^([%a%s]+) can affect hexproof enemies$", lines = {
		"Curses you inflict can affect Hexproof Enemies", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^([%a%s]+) has (%d+)%% increased effect$", lines = {
		"Herald of Ice has 20% increased Effect",
		"Unknown Buff has 20% increased Effect",
	} },
	{ list = "specialModList", pattern = "^([%a%s]+) has no reservation if cast as an aura$", lines = {
		"Despair has no Reservation if Cast as an Aura", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^([%a%s]+) has no reservation$", lines = {
		"Arctic Armour has no Reservation", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^([%d%.]+)%% of evasion rating is regenerated as life per second while focus?sed$", lines = {
		"0.5% of Evasion Rating is Regenerated as Life per second while Focused",
	} },
	{ list = "specialModList", pattern = "^(physical|fire|cold|lightning|chaos) damage with hits is lucky$", lines = {
		"Physical|Fire|Cold|Lightning|Chaos Damage with Hits is Lucky",
	} },
	{ list = "specialModList", pattern = "^abyssal wasting also applies %-(%d+)%% to (%a+) resistance$", lines = {
		"Abyssal Wasting also applies -13% to Fire Resistance", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^all damage ?w?i?t?h? ?h?i?t?s? can (%a+)$", lines = {
		"All Damage with Hits can Chill",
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
	{ list = "specialModList", pattern = "^all damage inflicts poison against enemies affected by at least (%d+) grasping vines$", lines = {
		"All Damage inflicts Poison against Enemies affected by at least 3 Grasping Vines",
	} },
	{ list = "specialModList", pattern = "^all damage with this weapon causes (%a+%s*%a*) buildup$", lines = {
		"All damage with this Weapon causes Electrocution buildup", -- Data/ModItemExclusive.lua
		"All damage with this Weapon causes Heavy Stun buildup",
	} },
	{ list = "specialModList", pattern = "^all mage's legacies have (%d+)%% increased effect per duplicate mage's legacy you have$", lines = {
		"All Mage's Legacies have 38% increased effect per duplicate Mage's Legacy you have", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^allocates (%d+) sinister jewel sockets?$", lines = {
		"Allocates 2 Sinister Jewel sockets", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^and nearby allies regenerate (%d+) life per second$", lines = {
		"and nearby Allies Regenerate 200 Life per second",
	} },
	{ list = "specialModList", pattern = "^armour also applies to (%a+) damage taken from hits$", lines = {
		"Armour also applies to Lightning Damage taken from Hits",
	} },
	{ list = "specialModList", pattern = "^armour also applies to (%a+) damage$", lines = {
		"Armour also applies to Chaos Damage",
	} },
	{ list = "specialModList", pattern = "^attack skills have added lightning damage equal to (%d+)%% of maximum mana$", lines = {
		"Attack Skills have Added Lightning Damage equal to 3% of maximum Mana", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^attacks chain (%d+) additional times$", lines = {
		"Attacks Chain 2 additional times", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^attacks cost an additional (%d+)%% of your maximum mana$", lines = {
		"Attacks cost an additional 6% of your maximum Mana", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^attacks have added (%a+) damage equal to (%d+)%% of maximum life$", lines = {
		"Attacks have added Chaos damage equal to 3% of maximum Life", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^attacks have added maximum lightning damage equal to (%d+)%% of maximum mana$", lines = {
		"Attacks have Added maximum Lightning Damage equal to 9% of maximum Mana", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^attacks with this weapon gain (%d+)%% of physical damage as extra damage of each element$", lines = {
		"Attacks with this Weapon Gain 50% of Physical damage as extra damage of each Element", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^attacks with this weapon have added (%a+) damage equal to (%d+)%% to (%d+)%% of maximum (%a+)$", lines = {
		"Attacks with this Weapon have Added Cold Damage equal to 4% to 7% of maximum Mana", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^aura buffs from skills have (%d+)%% increased effect on you for each herald affecting you$", lines = {
		"Aura Buffs from Skills have 5% increased Effect on you for each Herald affecting you",
	} },
	{ list = "specialModList", pattern = "^aura buffs from skills have (%d+)%% increased effect on you for each herald affecting you, up to (%d+)%%$", lines = {
		"Aura Buffs from Skills have 5% increased Effect on you for each Herald affecting you, up to 40%",
	} },
	{ list = "specialModList", pattern = "^auras from your skills have (%d+)%% increased effect on you for each herald affecting you, up to (%d+)%%$", lines = {
		"Auras from your Skills have 5% increased Effect on you for each Herald affecting you, up to 40%",
	} },
	{ list = "specialModList", pattern = "^auras from your skills have (%d+)%% increased effect on you$", lines = {
		"Auras from your Skills have 15% increased Effect on you",
	} },
	{ list = "specialModList", pattern = "^auras from your skills have (%d+)%% more effect on you$", lines = {
		"Auras from your Skills have 25% more Effect on you",
	} },
	{ list = "specialModList", pattern = "^barrage and frenzy have (%d+)%% increased critical hit chance per endurance charge$", lines = {
		"Barrage and Frenzy have 8% increased Critical Hit Chance per Endurance Charge",
	} },
	{ list = "specialModList", pattern = "^base critical hit chance for attacks with weapons is ([%d%.]+)%%$", lines = {
		"Base Critical Hit Chance for Attacks with Weapons is 8%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^bleeding enemies you kill explode, dealing (%d+)%% of their maximum life as (.+) damage$", lines = {
		"Bleeding Enemies you Kill Explode, dealing 5% of their Maximum Life as Physical Damage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^bow attacks consume (%d+)%% of your maximum life flask charges if possible to deal added physical damage equal to (%d+)%% of flask's life recovery amount$", lines = {
		"Bow Attacks consume 10% of your maximum Life Flask Charges if possible to deal added Physical damage equal to 8% of Flask's Life Recovery amount", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^bow attacks fire (%d+) additional arrows$", lines = {
		"Bow Attacks fire 3 additional Arrows", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^break (%d+)%% increased armour on enemies affected by ailments$", lines = {
		"Break 25% increased Armour on Enemies affected by Ailments",
	} },
	{ list = "specialModList", pattern = "^can allocate passives from the (%a+)'s starting point$", lines = {
		"Can Allocate Passives from the Witch's starting point",
	} },
	{ list = "specialModList", pattern = "^cannot be stunned while you have at least (%d+) rage$", lines = {
		"Cannot be Stunned while you have at least 25 Rage",
	} },
	{ list = "specialModList", pattern = "^causes enemies to explode on critical kill, for (%d+)%% of their life as (.+) damage$", lines = {
		"Causes Enemies to Explode on Critical kill, for 10% of their Life as Physical Damage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^chills from your hits always reduce action speed by at least (%d+)%%$", lines = {
		"Chills from your Hits always reduce Action Speed by at least 10%",
	} },
	{ list = "specialModList", pattern = "^cobra lash and venom gyre have %-(%d+)%% of physical damage converted to chaos damage$", lines = {
		"Cobra Lash and Venom Gyre have -20% of Physical Damage Converted to Chaos Damage",
	} },
	{ list = "specialModList", pattern = "^cold exposure you inflict applies an extra (%-?%d+)%% to cold resistance$", lines = {
		"Cold Exposure you inflict applies an extra -5% to Cold Resistance",
	} },
	{ list = "specialModList", pattern = "^cold exposure you inflict lowers total cold resistance by an extra (%d+)%%$", lines = {
		"Cold Exposure you inflict lowers Total Cold Resistance by an extra 25%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^cold skills have a (%d+)%% chance to apply cold exposure on hit$", lines = {
		"Cold Skills have a 20% chance to apply Cold Exposure on Hit",
	} },
	{ list = "specialModList", pattern = "^consecrated ground created during effect applies (%d+)%% increased damage taken to enemies$", lines = {
		"Consecrated Ground created during Effect applies 9% increased Damage taken to Enemies", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^consecrated ground you create while affected by zealotry causes enemies to take (%d+)%% increased damage$", lines = {
		"Consecrated Ground you create while affected by Zealotry causes Enemies to take 10% increased Damage",
	} },
	{ list = "specialModList", pattern = "^convert (%d+)%% of (%a+) damage of (%a+) skills to (%a+) damage$", lines = {
		"Convert 50% of Physical Damage of Attack Skills to Fire Damage",
		"Convert 20% of Lightning Damage of Minion Skills to Cold Damage",
	} },
	{ list = "specialModList", pattern = "^convert (%d+)%% of requirements to (%a+)$", lines = {
		"Convert 40% of Requirements to Strength", -- Data/ModRunes.lua
	} },
	{ list = "specialModList", pattern = "^convert ([%d%.]+)%% of maximum life to twice as much armour per ([%d%.]+)%% chaos resistance above 0%%$", lines = {
		"Convert 1% of maximum Life to twice as much Armour per 1% Chaos Resistance above 0%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^counterattacks have a (%d+)%% chance to debilitate on hit for (%d+) seconds?$", lines = {
		"Counterattacks have a 50% chance to Debilitate on Hit for 1 second",
	} },
	{ list = "specialModList", pattern = "^critical hits penetrate (%d+)%% of enemy elemental resistances while affected by zealotry$", lines = {
		"Critical Hits Penetrate 10% of Enemy Elemental Resistances while affected by Zealotry",
	} },
	{ list = "specialModList", pattern = "^curse enemies with (%D+) on %a+$", lines = {
		"Curse Enemies with Enfeeble on Block", -- Data/ModCache.lua
		"Curse Enemies with Flammability on Hit", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^cursed enemies you or your minions kill have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$", lines = {
		"Cursed Enemies you or your Minions Kill have a 10% chance to Explode, dealing a quarter of their maximum Life as Chaos Damage",
	} },
	{ list = "specialModList", pattern = "^curses on enemies in your chilling areas have (%d+)%% increased effect$", lines = {
		"Curses on Enemies in your Chilling Areas have 15% increased Effect",
	} },
	{ list = "specialModList", pattern = "^damage taken recouped as (%a+) is also recouped as energy shield$", lines = {
		"Damage taken Recouped as Life is also Recouped as Energy Shield", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^deal (%d+)%% increased damage with hits to rare or unique enemies for each second they've ever been in your presence, up to a maximum of (%d+)%%$", lines = {
		"Deal 4% increased Damage with Hits to Rare or Unique Enemies for each second they've ever been in your Presence, up to a maximum of 200%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^deal (%d+)%% less damage$", lines = {
		"Deal 10% less Damage",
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
	{ list = "specialModList", pattern = "^during f?l?a?s?k? ?effect, (%d+)%% reduced damage taken of each element for which your uncapped elemental resistance is lowest$", lines = {
		"During Effect, 6% reduced Damage taken of each Element for which your Uncapped Elemental Resistance is lowest", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^during f?l?a?s?k? ?effect, damage penetrates (%d+)%% o?f? ?resistance of each element for which your uncapped elemental resistance is highest$", lines = {
		"During Effect, Damage Penetrates 7% Resistance of each Element for which your Uncapped Elemental Resistance is highest", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies cursed by you have malediction if (%d+)%% of curse duration expired$", lines = {
		"Enemies Cursed by you have Malediction if 33% of Curse Duration expired",
	} },
	{ list = "specialModList", pattern = "^enemies ignited by you have (%d+)%% of (%a+) damage they deal converted to (%a+)$", lines = {
		"Enemies Ignited by you have 20% of Physical Damage they deal Converted to Fire",
	} },
	{ list = "specialModList", pattern = "^enemies ignited or chilled by you have (%-%d+)%% to elemental resistances$", lines = {
		"Enemies Ignited or Chilled by you have -20% to Elemental Resistances", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies in your chilling areas take (%d+)%% increased lightning damage$", lines = {
		"Enemies in your Chilling Areas take 25% increased Lightning Damage",
	} },
	{ list = "specialModList", pattern = "^enemies in your presence have (%a+) resistance equal to yours$", lines = {
		"Enemies in your Presence have Lightning Resistance equal to yours", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies in your presence have at least (%d+)%% of life reserved$", lines = {
		"Enemies in your Presence have at least 10% of Life Reserved", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies killed near corpses affected by your curses explode, dealing (%d+)%% of their life as (.+) damage$", lines = {
		"Enemies Killed near Corpses affected by your Curses Explode, dealing 3% of their Life as Physical Damage",
	} },
	{ list = "specialModList", pattern = "^enemies killed with attack or spell hits explode, dealing (%d+)%% of their life as (.+) damage$", lines = {
		"Enemies Killed with Attack or Spell Hits Explode, dealing 10% of their Life as Fire Damage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies killed with wand hits have a (%d+)%% chance to explode, dealing a (.+) of their life as (.+) damage$", lines = {
		"Enemies Killed with Wand Hits have a 5% chance to Explode, dealing a tenth of their Life as Lightning Damage",
	} },
	{ list = "specialModList", pattern = "^enemies maimed by you take (%d+)%% increased damage over time$", lines = {
		"Enemies Maimed by you take 10% increased Damage over Time",
	} },
	{ list = "specialModList", pattern = "^enemies near your totems take (%d+)%% increased physical and fire damage$", lines = {
		"Enemies near your Totems take 10% increased Physical and Fire Damage",
	} },
	{ list = "specialModList", pattern = "^enemies on fungal ground you kill explode, dealing (%d+)%% of their life as (.+) damage$", lines = {
		"Enemies on Fungal Ground you Kill Explode, dealing 10% of their Life as Chaos Damage",
	} },
	{ list = "specialModList", pattern = "^enemies shocked by you have (%d+)%% of (%a+) damage they deal converted to (%a+)$", lines = {
		"Enemies Shocked by you have 20% of Physical Damage they deal Converted to Lightning",
	} },
	{ list = "specialModList", pattern = "^enemies take (%d+)%% increased damage for each elemental ailment type among your ailments on them$", lines = {
		"Enemies take 5% increased Damage for each Elemental Ailment type among your Ailments on them", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies take (%d+)%% increased elemental damage from your hits for each withered you have inflicted on them$", lines = {
		"Enemies take 5% increased Elemental Damage from your Hits for each Withered you have inflicted on them", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies taunted by your warcries explode on death, dealing (%d+)%% of their maximum life as (.+) damage$", lines = {
		"Enemies Taunted by your Warcries Explode on death, dealing 8% of their maximum Life as Fire Damage",
	} },
	{ list = "specialModList", pattern = "^enemies taunted by your warcries take (%d+)%% increased damage$", lines = {
		"Enemies Taunted by your Warcries take 6% increased Damage",
	} },
	{ list = "specialModList", pattern = "^enemies you apply incision to take (%d+)%% increased physical damage per incision$", lines = {
		"Enemies you apply Incision to take 1% increased Physical Damage per Incision",
	} },
	{ list = "specialModList", pattern = "^enemies you hit with elemental damage temporarily get (%+%d+)%% resistance to those elements and (%-%d+)%% resistance to other elements$", lines = {
		"Enemies you hit with Elemental Damage temporarily get +25% Resistance to those Elements and -50% Resistance to other Elements",
	} },
	{ list = "specialModList", pattern = "^enemies you kill during effect have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as damage of a random element$", lines = {
		"Enemies you Kill during Effect have a 20% chance to Explode, dealing a tenth of their maximum Life as Damage of a Random Element",
	} },
	{ list = "specialModList", pattern = "^enemies you kill explode, dealing (%d+)%% of their life as (.+) damage$", lines = {
		"Enemies you Kill Explode, dealing 5% of their Life as Physical Damage",
	} },
	{ list = "specialModList", pattern = "^enemies you kill have ?a? ?(%d+)%% chance to explode, dealing (%d+)%% of their maximum life as (.+) damage$", lines = {
		"Enemies you Kill have 15% chance to Explode, dealing 100% of their maximum Life as Cold Damage",
	} },
	{ list = "specialModList", pattern = "^enemies you kill have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$", lines = {
		"Enemies you kill have a 8% chance to explode, dealing a quarter of their maximum Life as Chaos damage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^enemies you kill while affected by glorious madness have a (%d+)%% chance to explode, dealing a (.+) of their life as (.+) damage$", lines = {
		"Enemies you Kill while affected by Glorious Madness have a 9% chance to Explode, dealing a quarter of their Life as Chaos Damage",
	} },
	{ list = "specialModList", pattern = "^enemies you kill while using pride have (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$", lines = {
		"Enemies you Kill while using Pride have 25% chance to Explode, dealing a quarter of their maximum Life as Physical Damage",
	} },
	{ list = "specialModList", pattern = "^enemies you or your totems kill have (%d+)%% chance to explode, dealing (%d+)%% of their maximum life as (.+) damage$", lines = {
		"Enemies you or your Totems Kill have 12% chance to Explode, dealing 250% of their maximum Life as Fire Damage",
	} },
	{ list = "specialModList", pattern = "^equipment and skill gems have (%d+)%% increased attribute requirements$", lines = {
		"Equipment and Skill Gems have 50% increased Attribute Requirements", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^every (%d+) seconds, gain (%d+)%% of physical damage as extra fire damage for (%d+) seconds$", lines = {
		"Every 4 seconds, gain 25% of Physical Damage as Extra Fire Damage for 2 seconds",
	} },
	{ list = "specialModList", pattern = "^every (%d+) seconds, regenerate energy shield equal to (%d+)%% of evasion rating over (%d+) second$", lines = {
		"Every 4 seconds, Regenerate Energy Shield equal to 10% of Evasion Rating over 1 second",
	} },
	{ list = "specialModList", pattern = "^every (%d+) seconds, regenerate life equal to (%d+)%% of armour and evasion rating over (%d+) second$", lines = {
		"Every 10 seconds, Regenerate Life equal to 3% of Armour and Evasion Rating over 3 second",
	} },
	{ list = "specialModList", pattern = "^exerted attacks deal (%d+)%% more attack damage if a warcry sacrificed rage recently$", lines = {
		"Exerted Attacks deal 20% more Attack Damage if a Warcry Sacrificed Rage Recently",
	} },
	{ list = "specialModList", pattern = "^exposure you inflict applies an extra (%-?%d+)%% to the affected resistance$", lines = {
		"Exposure you inflict applies an extra -5% to the affected Resistance",
	} },
	{ list = "specialModList", pattern = "^exposure you inflict applies at least (%-%d+)%% to the affected resistance$", lines = {
		"Exposure you inflict applies at least -18% to the affected Resistance",
	} },
	{ list = "specialModList", pattern = "^exposure you inflict lowers the affected resistance by an additional (%-?%d+)%%$", lines = {
		"Exposure you inflict lowers the affected Resistance by an additional 5%",
	} },
	{ list = "specialModList", pattern = "^fire exposure you inflict applies an extra (%-?%d+)%% to fire resistance$", lines = {
		"Fire Exposure you inflict applies an extra -5% to Fire Resistance",
	} },
	{ list = "specialModList", pattern = "^fire exposure you inflict lowers total fire resistance by an extra (%d+)%%$", lines = {
		"Fire Exposure you inflict lowers Total Fire Resistance by an extra 5%",
	} },
	{ list = "specialModList", pattern = "^fire skills have a (%d+)%% chance to apply fire exposure on hit$", lines = {
		"Fire Skills have a 20% chance to apply Fire Exposure on Hit",
	} },
	{ list = "specialModList", pattern = "^flasks applied to you have (%d+)%% increased effect$", lines = {
		"Flasks applied to you have 8% increased Effect", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^flasks gain (%d*%.?%d+) charges? per second$", lines = {
		"Flasks gain 1 charges per Second", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^for each element you've been hit by damage of recently, (%d+)%% increased damage of that element$", lines = {
		"For each Element you've been Hit by Damage of Recently, 10% increased Damage of that Element",
	} },
	{ list = "specialModList", pattern = "^for each element you've been hit by damage of recently, (%d+)%% reduced damage taken of that element$", lines = {
		"For each Element you've been Hit by Damage of Recently, 8% reduced Damage taken of that Element",
	} },
	{ list = "specialModList", pattern = "^gain %+(%d+) life when you hit a bleeding enemy$", lines = {
		"Gain +10 Life when you Hit a Bleeding Enemy",
	} },
	{ list = "specialModList", pattern = "^gain (%d+) grasping vines each second while stationary$", lines = {
		"Gain 2 Grasping Vines each second while Stationary",
	} },
	{ list = "specialModList", pattern = "^gain (%d+) life per cursed enemy hit with attacks$", lines = {
		"Gain 6 Life per Cursed Enemy Hit with Attacks", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^gain (%d+) life per ignited enemy killed$", lines = {
		"Gain 10 Life per Ignited Enemy Killed", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^gain (%d+) mana per cursed enemy hit with attacks$", lines = {
		"Gain 6 Mana per Cursed Enemy Hit with Attacks", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% increased area of effect for %d+ seconds$", lines = {
		"Gain 20% increased Area of Effect for 4 seconds",
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% increased elemental damage for %d+ seconds$", lines = {
		"Gain 15% increased Elemental Damage for 4 seconds",
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of bow physical damage as extra damage of each element$", lines = {
		"Gain 10% of Bow Physical Damage as Extra Damage of each Element",
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of damage as extra damage of all elements$", lines = {
		"Gain 5% of Damage as Extra Damage of all Elements", -- Data/ModRunes.lua
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of physical damage as a random element if you've cast (.-) in the past (%d+) seconds$", lines = {
		"Gain 20% of Physical Damage as a Random Element if you've cast Elemental Weakness in the past 10 seconds",
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of physical damage as extra damage of a random element while you are ignited$", lines = {
		"Gain 15% of Physical Damage as Extra Damage of a random Element while you are Ignited",
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of physical damage as extra damage of a random element$", lines = {
		"Gain 33% of Physical Damage as Extra Damage of a random Element", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of physical damage as extra damage of each element per spirit charge$", lines = {
		"Gain 5% of Physical Damage as Extra Damage of each Element per Spirit Charge", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of weapon physical damage as extra damage of an? r?a?n?d?o?m? ?element$", lines = {
		"Gain 10% of Weapon Physical Damage as Extra Damage of a random Element",
	} },
	{ list = "specialModList", pattern = "^gain (%d+)%% of weapon physical damage as extra damage of each element$", lines = {
		"Gain 10% of Weapon Physical Damage as Extra Damage of each Element",
	} },
	{ list = "specialModList", pattern = "^gain arcane surge after spending a total of (%d+) life$", lines = {
		"Gain Arcane Surge after Spending a total of 200 Life",
	} },
	{ list = "specialModList", pattern = "^gain arcane surge after spending a total of (%d+) mana$", lines = {
		"Gain Arcane Surge after Spending a total of 800 Mana",
	} },
	{ list = "specialModList", pattern = "^glorifying the defilement of (%d+) souls in tribute to (.+)$", lines = {
		"Glorifying the defilement of 8000 souls in tribute to Ulaman", -- Data/ModCache.lua
		"Glorifying the defilement of 8000 souls in tribute to Tecrod", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^golems summoned in the past 8 seconds deal (%d+)%% increased damage$", lines = {
		"Golems Summoned in the past 8 seconds deal 40% increased Damage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^grants (%d+)%% increased accuracy per (%d+)%% quality$", lines = {
		"Grants 1% increased Accuracy per 2% Quality", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^grants (%d+)%% increased area of effect per (%d+)%% quality$", lines = {
		"Grants 1% increased Area of Effect per 4% Quality", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^grants (%d+)%% increased elemental damage per (%d+)%% quality$", lines = {
		"Grants 1% increased Elemental Damage per 2% Quality", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^grants skill: level (%d+) (.+)$", lines = {
		"Grants Skill: Level 20 Malice", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^has (%d+) to (%d+) (%a+) damage, %+(%d+) to %+(%d+) per boss's face broken$", lines = {
		"Has 9 to 14 Fire damage, +3 to +5 per Boss's Face Broken", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^hazards have (%d+)%% chance to rearm after they are triggered$", lines = {
		"Hazards have 15% chance to rearm after they are triggered", -- TreeData/0_2/tree.lua
	} },
	{ list = "specialModList", pattern = "^hits have (%d+)%% chance to ignore enemy monster physical damage reduction$", lines = {
		"Hits have 43% chance to ignore Enemy Monster Physical Damage Reduction", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^hits have (%d+)%% increased critical hit chance against you$", lines = {
		"Hits have 20% increased Critical Hit Chance against you",
	} },
	{ list = "specialModList", pattern = "^hits have (%d+)%% reduced critical hit chance against you$", lines = {
		"Hits have 21% reduced Critical Hit Chance against you", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^hits that deal elemental damage remove exposure to those elements and inflict exposure to other elements exposure inflicted this way applies (%-%d+)%% to resistances$", lines = {
		"Hits that deal Elemental Damage remove Exposure to those Elements and inflict Exposure to other Elements Exposure inflicted this way applies -25% to Resistances",
	} },
	{ list = "specialModList", pattern = "^hits with this weapon shock enemies as though dealing (%d+)%% more damage$", lines = {
		"Hits with this Weapon Shock Enemies as though dealing 300% more Damage", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^i?n?f?l?i?c?t? ?(%a-) exposure on hit if you've cast (.-) in the past (%d+) seconds$", lines = {
		"Inflict Cold Exposure on Hit if you've cast Elemental Weakness in the past 10 seconds",
	} },
	{ list = "specialModList", pattern = "^if you consumed a corpse recently, you and nearby allies regenerate (%d+)%% of life per second$", lines = {
		"If you Consumed a Corpse Recently, you and nearby Allies Regenerate 5% of Life per second",
	} },
	{ list = "specialModList", pattern = "^if you have blocked recently, you and nearby allies regenerate (%d+)%% of life per second$", lines = {
		"If you have Blocked Recently, you and nearby Allies Regenerate 5% of Life per second",
	} },
	{ list = "specialModList", pattern = "^if you've impaled an enemy recently, you and nearby allies have %+(%d+) to armour$", lines = {
		"If you've Impaled an Enemy Recently, you and nearby Allies have +500 to Armour",
	} },
	{ list = "specialModList", pattern = "^if you've warcried recently, you and nearby allies have (%d+)%% increased attack speed$", lines = {
		"If you've Warcried Recently, you and nearby allies have 10% increased Attack Speed",
	} },
	{ list = "specialModList", pattern = "^if you've warcried recently, you and nearby allies have (%d+)%% increased attack, cast and movement speed$", lines = {
		"If you've Warcried Recently, you and nearby allies have 20% increased Attack, Cast and Movement Speed", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^ignites you inflict with attacks deal damage (%d+)%% faster$", lines = {
		"Ignites you inflict with Attacks deal Damage 35% faster", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^immobilise enemies at (%d+)%% buildup instead of (%d+)%%$", lines = {
		"Immobilise enemies at 50% buildup instead of 100%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^immun[ei]t?y? to elemental ailments while on consecrated ground if you have at least (%d+) devotion$", lines = {
		"Immune to Elemental Ailments while on Consecrated Ground if you have at least 150 Devotion", -- Data/TimelessJewelData/LegionPassives.lua
	} },
	{ list = "specialModList", pattern = "^increases and reductions to armour also apply to energy shield recharge rate at (%d+)%% of their value$", lines = {
		"Increases and Reductions to Armour also apply to Energy Shield Recharge Rate at 20% of their value",
	} },
	{ list = "specialModList", pattern = "^increases and reductions to cast speed apply to attack speed at (%d+)%% of their value$", lines = {
		"Increases and Reductions to Cast Speed apply to Attack Speed at 50% of their value",
	} },
	{ list = "specialModList", pattern = "^increases and reductions to cast speed apply to attack speed$", lines = {
		"Increases and Reductions to Cast Speed apply to Attack Speed", -- Data/ModScalability.lua
	} },
	{ list = "specialModList", pattern = "^increases and reductions to maximum mana also apply to shock effect at (%d+)%% of their value$", lines = {
		"Increases and reductions to Maximum Mana also apply to Shock Effect at 30% of their value", -- Data/ModScalability.lua
	} },
	{ list = "specialModList", pattern = "^increases and reductions to minion damage also affect dominating blow and absolution at (%d+)%% of their value$", lines = {
		"Increases and Reductions to Minion Damage also affect Dominating Blow and Absolution at 150% of their value", -- Data/ModScalability.lua
	} },
	{ list = "specialModList", pattern = "^increases and reductions to minion damage also affects? you at (%d+)%% of their value$", lines = {
		"Increases and Reductions to Minion Damage also affect you at 150% of their value", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^increases and reductions to spell damage also apply to attacks at (%d+)%% of their value$", lines = {
		"Increases and Reductions to Spell Damage also apply to Attacks at 150% of their value", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^infinite parry range$", lines = {
		"Infinite Parry Range", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^inflict (%w+) exposure on hit, applying %-(%d+)%% to (%w+) resistance$", lines = {
		"Inflict Fire Exposure on Hit, applying -10% to Fire Resistance",
	} },
	{ list = "specialModList", pattern = "^inflict corrupted blood for ([%d%.]+) seconds on block, dealing ([%d%.]+)%% of your maximum life as physical damage per second$", lines = {
		"Inflict Corrupted Blood for 2.01 seconds on Block, dealing 2.5% of your maximum Life as Physical Damage per second",
	} },
	{ list = "specialModList", pattern = "^inflict decay on enemies you curse with hex or mark skills, dealing (%d+) chaos damage per second for %d+ seconds$", lines = {
		"Inflict Decay on Enemies you Curse with Hex or Mark Skills, dealing 700 Chaos Damage per Second for 8 Seconds",
	} },
	{ list = "specialModList", pattern = "^inflict decay on enemies you curse with hex skills, dealing (%d+) chaos damage per second for %d+ seconds$", lines = {
		"Inflict Decay on Enemies you Curse with Hex Skills, dealing 700 Chaos Damage per Second for 8 Seconds",
	} },
	{ list = "specialModList", pattern = "^inflict elemental exposure on hit, lowering total elemental resistances by (%d+)%%$", lines = {
		"Inflict Elemental Exposure on Hit, lowering Total Elemental Resistances by 60%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^inflict withered for (%d+) seconds on hit if you've cast (.-) in the past (%d+) seconds$", lines = {
		"Inflict Withered for 2 seconds on Hit if you've cast Temporal Chains in the past 10 seconds",
	} },
	{ list = "specialModList", pattern = "^iron grip$", lines = {
		"Iron Grip", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^iron will$", lines = {
		"Iron Will", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^leech (%d+)%% faster$", lines = {
		"Leech 30% faster", -- Data/ModCache.lua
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
	{ list = "specialModList", pattern = "^legacy of (%w+)$", lines = {
		"Legacy of 8", -- Data/ModCache.lua
		"Legacy of Ruby", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^lightning exposure you inflict applies an extra (%-?%d+)%% to lightning resistance$", lines = {
		"Lightning Exposure you inflict applies an extra -5% to Lightning Resistance",
	} },
	{ list = "specialModList", pattern = "^lightning exposure you inflict lowers total lightning resistance by an extra (%d+)%%$", lines = {
		"Lightning Exposure you inflict lowers Total Lightning Resistance by an extra 5%",
	} },
	{ list = "specialModList", pattern = "^lightning skills have a (%d+)%% chance to apply lightning exposure on hit$", lines = {
		"Lightning Skills have a 20% chance to apply Lightning Exposure on Hit",
	} },
	{ list = "specialModList", pattern = "^link skills have (%d+)%% increased buff effect if you have linked to a target recently$", lines = {
		"Link Skills have 20% increased Buff Effect if you have Linked to a target Recently",
	} },
	{ list = "specialModList", pattern = "^loads? (%d+) additional bolts?$", lines = {
		"Loads 2 additional bolts", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^lose (%d+)%% life per second while you have no runic ward during effect$", lines = {
		"Lose 5% Life per second while you have no Runic Ward during Effect", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^lose (%d+)%% of ?m?a?x?i?m?u?m? life on kill$", lines = {
		"Lose 1% of maximum Life on Kill", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^lose ([%d%.]+)%% of life per second per rage while you are not losing rage$", lines = {
		"Lose 0.5% of Life per second per Rage while you are not losing Rage",
	} },
	{ list = "specialModList", pattern = "^mana reservation of herald skills is always (%d+)%%$", lines = {
		"Mana Reservation of Herald Skills is always 45%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^maximum (%d+) eaten souls$", lines = {
		"Maximum 10 Eaten Souls",
	} },
	{ list = "specialModList", pattern = "^maximum chance to dodge spell hits is (%d+)%%$", lines = {
		"Maximum Chance to Dodge Spell Hits is 50%",
	} },
	{ list = "specialModList", pattern = "^maximum damage reduction for any damage type is (%d+)%%$", lines = {
		"Maximum Damage Reduction for any Damage Type is 50%",
	} },
	{ list = "specialModList", pattern = "^maximum energy shield is (%d+)$", lines = {
		"Maximum Energy Shield is 1",
	} },
	{ list = "specialModList", pattern = "^meta skills gain (%d+)%% increased energy while on full mana$", lines = {
		"Meta Skills gain 25% increased Energy while on Full Mana", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^meta skills gain (%d+)%% reduced energy$", lines = {
		"Meta Skills gain 0% reduced Energy", -- Data/ModCache.lua
		"Meta Skills gain 20% reduced Energy",
	} },
	{ list = "specialModList", pattern = "^minions deal (%d+)%% increased damage per (%d+) dexterity$", lines = {
		"Minions deal 1% increased Damage per 5 Dexterity", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^minions have %+(%d+)%% to damage over time multiplier per ghastly eye jewel affecting you, up to a maximum of %+(%d+)%%$", lines = {
		"Minions have +3% to Damage over Time Multiplier per Ghastly Eye Jewel affecting you, up to a maximum of +15%",
	} },
	{ list = "specialModList", pattern = "^minions have (%d+)%% chance to poison enemies on hit$", lines = {
		"Minions have 60% chance to Poison Enemies on Hit", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^minions' resistances are equal to yours$", lines = {
		"Minions' Resistances are equal to yours", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^modifiers to critical damage bonus also apply to damage over time multiplier for ailments from critical hits at (%d+)%% of their value$", lines = {
		"Modifiers to Critical Damage Bonus also apply to Damage over Time Multiplier for Ailments from Critical Hits at 50% of their value",
	} },
	{ list = "specialModList", pattern = "^modifiers to stun buildup apply to freeze buildup instead for (%a+)$", lines = {
		"Modifiers to Stun Buildup apply to Freeze Buildup instead for Parry", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^nearby allies have %+(%d+)%% to critical damage bonus per (%d+) dexterity you have$", lines = {
		"Nearby Allies have +7% to Critical Damage Bonus per 100 Dexterity you have", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^nearby allies have (%d+)%% chance to block attack damage per (%d+) strength you have$", lines = {
		"Nearby Allies have 1% Chance to Block Attack Damage per 100 Strength you have", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^nearby allies have (%d+)%% increased cast speed per (%d+) intelligence you have$", lines = {
		"Nearby Allies have 3% increased Cast Speed per 100 Intelligence you have", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^nearby allies have (%d+)%% increased defences per (%d+) strength you have$", lines = {
		"Nearby Allies have 2% increased Defences per 100 Strength you have",
	} },
	{ list = "specialModList", pattern = "^nearby corpses explode when you warcry, dealing (%d+)%% of their life as (.+) damage$", lines = {
		"Nearby Corpses Explode when you Warcry, dealing 5% of their Life as Physical Damage",
	} },
	{ list = "specialModList", pattern = "^nearby enemies convert (%d+)%% of their (%a+) damage to (%a+)$", lines = {
		"Nearby Enemies Convert 25% of their Physical Damage to Fire",
	} },
	{ list = "specialModList", pattern = "^nearby enemies have (%-%d+)%% to all resistances$", lines = {
		"Nearby Enemies have -10% to all Resistances",
	} },
	{ list = "specialModList", pattern = "^nearby enemies have an additional (%d+)%% chance to receive a critical hit$", lines = {
		"Nearby Enemies have an additional 2% chance to receive a Critical Hit",
	} },
	{ list = "specialModList", pattern = "^non%-aura hexes expire upon reaching (%d+)%% of base effect non%-aura hexes gain (%d+)%% increased effect per second$", lines = {
		"Non-Aura Hexes expire upon reaching 200% of base Effect Non-Aura Hexes gain 20% increased Effect per second",
	} },
	{ list = "specialModList", pattern = "^non%-aura vaal skills require (%d+)%% reduced souls per use during effect$", lines = {
		"Non-Aura Vaal Skills require 20% reduced Souls per Use during Effect",
	} },
	{ list = "specialModList", pattern = "^non%-aura vaal skills require (%d+)%% reduced souls per use$", lines = {
		"Non-Aura Vaal Skills require 30% reduced Souls per Use",
	} },
	{ list = "specialModList", pattern = "^non%-channelling spells cost an additional (%d+)%% of your maximum life$", lines = {
		"Non-Channelling Spells cost an additional 6% of your maximum Life", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^non%-channelling spells have (%d+)%% increased magnitude of ailments per (%d+) maximum life$", lines = {
		"Non-Channelling Spells have 3% increased Magnitude of Ailments per 100 maximum Life", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^non%-critical hits deal (%d+)%% damage$", lines = {
		"Non-Critical Hits deal 70% Damage",
	} },
	{ list = "specialModList", pattern = "^non%-critical hits deal (%d+)%% less damage$", lines = {
		"Non-Critical Hits deal 30% less Damage",
	} },
	{ list = "specialModList", pattern = "^passives in radius of ([%a%s']+) can be allocated without being connected to your tree$", lines = {
		"Passives in radius of Oasis can be Allocated without being connected to your tree", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^poison you inflict with critical hits deals (%d+)%% more damage$", lines = {
		"Poison you inflict with Critical Hits deals 30% more Damage",
	} },
	{ list = "specialModList", pattern = "^projectiles deal (%d+)%% increased damage for each remaining chain$", lines = {
		"Projectiles deal 5% increased Damage for each remaining Chain",
	} },
	{ list = "specialModList", pattern = "^projectiles deal (%d+)%% increased damage with hits and ailments for each remaining chain$", lines = {
		"Projectiles deal 6% increased Damage with Hits and Ailments for each remaining Chain",
	} },
	{ list = "specialModList", pattern = "^projectiles deal (%d+)%% more damage for each remaining chain$", lines = {
		"Projectiles deal 7% more Damage for each remaining Chain",
	} },
	{ list = "specialModList", pattern = "^projectiles gain damage as they travel farther, dealing up to (%d+)%% increased damage with hits to targets$", lines = {
		"Projectiles gain Damage as they travel farther, dealing up to 50% increased Damage with Hits to targets",
	} },
	{ list = "specialModList", pattern = "^projectiles gain damage as they travel farther, dealing up to (%d+)%% more damage with hits and ailments$", lines = {
		"Projectiles gain Damage as they travel farther, dealing up to 30% more Damage with Hits and Ailments",
	} },
	{ list = "specialModList", pattern = "^projectiles pierce (%d+) additional targets while you have phasing$", lines = {
		"Projectiles Pierce 5 additional Targets while you have Phasing", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^projectiles pierce (%d+) additional targets?$", lines = {
		"Projectiles Pierce 2 additional Targets", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^projectiles split towards %+(%d) targets$", lines = {
		"Projectiles Split towards +2 targets", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^recover (%d+) runic ward when you block$", lines = {
		"Recover 20 Runic Ward when you Block", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^recover (%d+)%% of  ?m?a?x?i?m?u?m? life when you block$", lines = {
		"Recover 4% of maximum Life when you Block", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^recover (%d+)%% of your maximum mana when you block$", lines = {
		"Recover 5% of your maximum Mana when you Block", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^recover energy shield equal to (%d+)%% of armour when you block$", lines = {
		"Recover Energy Shield equal to 2% of Armour when you Block", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^regenerate (%d+) life over 1 second for each spell you cast$", lines = {
		"Regenerate 3 Life over 1 second for each Spell you Cast",
	} },
	{ list = "specialModList", pattern = "^regenerate (%d+) life per second for each (%d+)%% uncapped fire resistance$", lines = {
		"Regenerate 15 Life per second for each 2% Uncapped Fire Resistance",
	} },
	{ list = "specialModList", pattern = "^regenerate (%d+) rage per second$", lines = {
		"Regenerate 5 Rage per second", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^regenerate (%d+)%% life over one second when hit while sane$", lines = {
		"Regenerate 5% Life over one second when Hit while Sane",
	} },
	{ list = "specialModList", pattern = "^regenerate (%d+)%% of life per second for each different ailment affecting you$", lines = {
		"Regenerate 1% of Life per second for each different Ailment affecting you",
	} },
	{ list = "specialModList", pattern = "^regenerate ([%d%.]+) life per second per maximum energy shield$", lines = {
		"Regenerate 0.05 Life per second per Maximum Energy Shield", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^remembrancing (%d+) songworthy deeds by the line of (.+)$", lines = {
		"Remembrancing 8000 songworthy deeds by the line of Olroth", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^require (%d+) fewer enemies to be surrounded$", lines = {
		"Require 4 fewer enemies to be Surrounded", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^retaliation skills debilitate enemies for (%d+) seconds on hit$", lines = {
		"Retaliation Skills Debilitate Enemies for 4 seconds on Hit",
	} },
	{ list = "specialModList", pattern = "^shield crush and spectral shield throw gains (%d+) to (%d+) added lightning damage per (%d+) energy shield on shield$", lines = {
		"Shield Crush and Spectral Shield Throw gains 3 to 5 Added Lightning Damage per 15 Energy Shield on Shield",
	} },
	{ list = "specialModList", pattern = "^shocked enemies you kill explode, dealing (%d+)%% of their life as (.+) damage which cannot shock$", lines = {
		"Shocked Enemies you Kill Explode, dealing 5% of their Life as Lightning Damage which cannot Shock", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^shocks from your hits always increase damage taken by at least (%d+)%%$", lines = {
		"Shocks from your Hits always increase Damage taken by at least 20%",
	} },
	{ list = "specialModList", pattern = "^skill gems have no attribute requirements$", lines = {
		"Skill Gems have no Attribute Requirements", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills chain %+(%d) times$", lines = {
		"Skills Chain +2 times", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills cost %+(%d+) rage$", lines = {
		"Skills Cost +3 Rage", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills fire (%d+) additional projectiles for 4 seconds after you consume a total of 12 steel shards$", lines = {
		"Skills Fire 3 additional Projectiles for 4 seconds after you consume a total of 12 Steel Shards", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills from corrupted gems have (%d+)%% increased cost efficiency during any flask effect$", lines = {
		"Skills from Corrupted Gems have 25% increased Cost Efficiency during any Flask Effect", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills from corrupted gems have (%d+)%% of mana costs converted to life costs$", lines = {
		"Skills from Corrupted Gems have 50% of Mana Costs Converted to Life Costs", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills from equipped (.+) are supported by level (%d+) (.+)$", lines = {
		"Skills from equipped Gloves are Supported by Level 10 Knockback",
	} },
	{ list = "specialModList", pattern = "^skills gain (%d+)%% of mana cost as extra life cost$", lines = {
		"Skills Gain 50% of Mana Cost as Extra Life Cost", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills have %+(%d+) to limit$", lines = {
		"Skills have +1 to Limit", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills have %-([%d%.]+) seconds to cooldown$", lines = {
		"Skills have -1 seconds to Cooldown", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills have a (%d+)%% longer perfect timing window$", lines = {
		"Skills have a 51% longer Perfect Timing window", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^skills reserve (%d+)%% less (.+)$", lines = {
		"Skills reserve 50% less Spirit", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^socketed [%a+]* ?gems a?r?e? ?supported by level (%d+) (.+)$", lines = {
		"Socketed Gems are Supported by Level 10 Knockback", -- Data/ModCache.lua
		"Socketed Gems are Supported by Level 20 Mana Flare",
	} },
	{ list = "specialModList", pattern = "^socketed projectile spells have %+([%d%.]+) seconds to cooldown$", lines = {
		"Socketed Projectile Spells have +0.5 seconds to Cooldown",
	} },
	{ list = "specialModList", pattern = "^socketed support gems can also support skills from y?o?u?r? ?e?q?u?i?p?p?e?d? ?([%a%s]+)$", lines = {
		"Socketed Support Gems can also Support Skills from Equipped Body Armour", -- Data/ModScalability.lua
		"Socketed Support Gems can also Support Skills from your Main Hand", -- Data/ModScalability.lua
	} },
	{ list = "specialModList", pattern = "^stuns from critical hits have (%d+)%% increased duration$", lines = {
		"Stuns from Critical Hits have 30% increased Duration",
	} },
	{ list = "specialModList", pattern = "^targets affected by abyssal wasting you inflict are (%a+)$", lines = {
		"Targets affected by Abyssal Wasting you inflict are Blinded", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^temporal chains has (%d+)%% reduced effect on you$", lines = {
		"Temporal Chains has 50% reduced Effect on you",
	} },
	{ list = "specialModList", pattern = "^totems explode on death, dealing (%d+)%% of their life as (.+) damage$", lines = {
		"Totems Explode on Death, dealing 15% of their Life as Fire Damage",
	} },
	{ list = "specialModList", pattern = "^totems fire (%d+) additional projectiles$", lines = {
		"Totems fire 2 additional Projectiles", -- Data/ModItemExclusive.lua
	} },
	{ list = "specialModList", pattern = "^trigger (.+) every [%d%.]+ metres travelled$", lines = {
		"Trigger Decompose every 1.2 metres travelled", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^trigger (.+) skill on .+$", lines = {
		"Trigger Lightning Bolt Skill on Critical Hit", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^vaal skills used during effect have (%d+)%% reduced soul gain prevention duration$", lines = {
		"Vaal Skills used during Effect have 40% reduced Soul Gain Prevention Duration",
	} },
	{ list = "specialModList", pattern = "^vaal volcanic fissure and vaal molten strike have (%d+)%% reduced soul gain prevention duration$", lines = {
		"Vaal Volcanic Fissure and Vaal Molten Strike have 80% reduced Soul Gain Prevention Duration",
	} },
	{ list = "specialModList", pattern = "^warcries count as having (%d+) additional nearby enemies$", lines = {
		"Warcries count as having 5 additional nearby Enemies",
	} },
	{ list = "specialModList", pattern = "^when taking damage from hits, (%d+)%% of life loss is prevented, then (%d+)%% of life loss prevented this way is lost over 4 seconds$", lines = {
		"When taking damage from Hits, 20% of Life Loss is prevented, then 150% of Life Loss prevented this way is Lost over 4 seconds", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^while a pinnacle atlas boss is in your presence, inflict (%w+) exposure on hit, applying %-(%d+)%% to (%w+) resistance$", lines = {
		"While a Pinnacle Atlas Boss is in your Presence, inflict Cold Exposure on Hit, applying -10% to Cold Resistance",
	} },
	{ list = "specialModList", pattern = "^while a unique enemy is in your presence, inflict (%w+) exposure on hit, applying %-(%d+)%% to (%w+) resistance$", lines = {
		"While a Unique Enemy is in your Presence, inflict Lightning Exposure on Hit, applying -10% to Lightning Resistance",
	} },
	{ list = "specialModList", pattern = "^while not on full life, sacrifice ([%d%.]+)%% of ?m?a?x?i?m?u?m? mana per second to recover that much life$", lines = {
		"While not on Full Life, Sacrifice 1% of maximum Mana per Second to Recover that much Life", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^you [ac][ro][eu][ n][ct][o ][na]si?d?e?r?e?d? on full (%a+) while at (%d+)%% of maximum (%a+) or above ?i?n?s?t?e?a?d?$", lines = {
		"You count as on Full Mana while at 90% of maximum Mana or above", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^you [ac][ro][eu][ n][ct][o ][na]si?d?e?r?e?d? on low (%a+) while at (%d+)%% of maximum (%a+) or below ?i?n?s?t?e?a?d?$", lines = {
		"You count as on Low Mana while at 35% of maximum Life or below", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^you and allies affected by your placed banners regenerate ([%d%.]+)%% of life per second for each stage$", lines = {
		"You and Allies affected by your placed Banners Regenerate 0.5% of Life per second for each Stage",
	} },
	{ list = "specialModList", pattern = "^you and allies near your banner regenerate ([%d%.]+)%% of life per second for each valour consumed for that banner$", lines = {
		"You and Allies near your Banner Regenerate 1% of Life per second for each Valour consumed for that Banner",
	} },
	{ list = "specialModList", pattern = "^you and your minions take (%d+)%% reduced reflected damage$", lines = {
		"You and your Minions take 40% reduced Reflected Damage", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^you are cursed with (%D+)$", lines = {
		"You are Cursed with Despair", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^you are cursed with (%D+), with (%d+)%% increased effect$", lines = {
		"You are Cursed with Temporal Chains, with 50% increased Effect",
	} },
	{ list = "specialModList", pattern = "^you are cursed with level (%d+) (%D+)$", lines = {
		"You are Cursed with Level 10 Vulnerability",
	} },
	{ list = "specialModList", pattern = "^you can inflict bleeding on an enemy up to (%d+) times?$", lines = {
		"You can inflict Bleeding on an Enemy up to 8 times",
	} },
	{ list = "specialModList", pattern = "^you can only socket (%a+) jewels in this item$", lines = {
		"You can only Socket Ruby Jewels in this item", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^you can socket (%d+) additional copies of each lineage support gem, in different skills$", lines = {
		"You can Socket 2 additional copies of each Lineage Support Gem, in different Skills", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^you have (%d+) fortification$", lines = {
		"You have 20 Fortification",
	} },
	{ list = "specialModList", pattern = "^you take (%d+) chaos damage per second for 3 seconds on kill$", lines = {
		"You take 450 Chaos Damage per second for 3 seconds on Kill", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^you take (%d+)%% reduced extra damage from critical hits while you have no power charges$", lines = {
		"You take 50% reduced Extra Damage from Critical Hits while you have no Power Charges", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^your base energy shield recharge delay is (%d+) seconds$", lines = {
		"Your base Energy Shield Recharge Delay is 10 seconds", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^your chills can reduce action speed by up to a maximum of (%d+)%%$", lines = {
		"Your Chills can reduce Action Speed by up to a maximum of 50%",
	} },
	{ list = "specialModList", pattern = "^your critical damage bonus is (%d+)%%$", lines = {
		"Your Critical Damage Bonus is 250%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^your curses have (%d+)%% increased magnitudes if (%d+)%% of curse duration expired$", lines = {
		"Your Curses have 20% increased Magnitudes if 50% of Curse Duration expired",
	} },
	{ list = "specialModList", pattern = "^your hits can penetrate elemental resistances down to a minimum of %-(%d+)%%$", lines = {
		"Your Hits can Penetrate Elemental Resistances down to a minimum of -50%", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^your hits inflict decay, dealing (%d+) chaos damage per second for %d+ seconds$", lines = {
		"Your Hits inflict Decay, dealing 700 Chaos Damage per second for 8 seconds", -- Data/ModItem.lua
	} },
	{ list = "specialModList", pattern = "^your hits treat cold resistance as (%d+)%% higher than actual value$", lines = {
		"Your Hits treat Cold Resistance as 10% higher than actual value",
	} },
	{ list = "specialModList", pattern = "^your maximum energy shield is equal to (%d+)%% of your strength$", lines = {
		"Your maximum Energy Shield is equal to 300% of your Strength", -- Data/ModCache.lua
	} },
	{ list = "specialModList", pattern = "^your maximum resistances are (%d+)%%$", lines = {
		"Your Maximum Resistances are 82%", -- Data/ModCache.lua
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
	{ list = "jewelFuncList", pattern = "(%d+)%% increased effect of non%-keystone passive skills in radius", lines = {
		"50% increased Effect of non-Keystone Passive Skills in Radius", -- Data/ModItemExclusive.lua
	} },
	{ list = "jewelFuncList", pattern = "(%d+)%% increased effect of notable passive skills in radius$", lines = {
		"20% increased Effect of Notable Passive Skills in Radius", -- Data/ModJewel.lua
	} },
	{ list = "jewelFuncList", pattern = "(%d+)%% increased effect of small passive skills in radius$", lines = {
		"20% increased Effect of Small Passive Skills in Radius", -- Data/ModJewel.lua
	} },
	{ list = "jewelFuncList", pattern = "^(%w+) passive skills in radius also grant (.*)$", lines = {
		"Small Passive Skills in Radius also grant 2% increased Flask Effect Duration", -- Data/ModJewel.lua
		"Notable Passive Skills in Radius also grant 3% increased Attack Speed",
	} },
	{ list = "jewelFuncList", pattern = "conquered (%w+) passive skills also grant (.*)$", lines = {
		"Conquered Small Passive Skills also grant 4% increased Elemental Damage", -- Data/ModVeiled.lua
	} },
	{ list = "jewelFuncList", pattern = "increases and reductions to energy shield in radius are transformed to apply to armour at (%d+)%% of their value", lines = {
		"Increases and Reductions to Energy Shield in Radius are Transformed to apply to Armour at 200% of their value", -- Data/ModItemExclusive.lua
	} },
	{ list = "jewelFuncList", pattern = "increases and reductions to life in radius are transformed to apply to mana at (%d+)%% of their value", lines = {
		"Increases and Reductions to Life in Radius are Transformed to apply to Mana at 200% of their value", -- Data/ModItemExclusive.lua
	} },
	{ list = "jewelFuncList", pattern = "notable passive skills in radius are transformed to instead grant: (%d+)%% increased mana cost of skills and (%d+)%% increased spell damage", lines = {
		"Notable Passive Skills in Radius are Transformed to instead grant: 10% increased Mana Cost of Skills and 20% increased Spell Damage",
	} },
	{ list = "jewelFuncList", pattern = "notable passive skills in radius are transformed to instead grant: minions have (%d+)%% reduced movement speed", lines = {
		"Notable Passive Skills in Radius are Transformed to instead grant: Minions have 2% reduced Movement Speed",
	} },
	{ list = "jewelFuncList", pattern = "notable passive skills in radius are transformed to instead grant: minions take (%d+)%% increased damage", lines = {
		"Notable Passive Skills in Radius are Transformed to instead grant: Minions take 20% increased Damage",
	} },
	{ list = "jewelFuncList", pattern = "passives granting cold resistance or all elemental resistances in radius also grant chance to dodge attack hits at (%d+)%% of its value", lines = {
		"Passives granting Cold Resistance or all Elemental Resistances in Radius also grant Chance to Dodge Attack Hits at 50% of its value",
	} },
	{ list = "jewelFuncList", pattern = "passives granting cold resistance or all elemental resistances in radius also grant chance to dodge attacks at (%d+)%% of its value", lines = {
		"Passives granting Cold Resistance or all Elemental Resistances in Radius also grant Chance to Dodge Attacks at 35% of its value",
	} },
	{ list = "jewelFuncList", pattern = "passives granting cold resistance or all elemental resistances in radius also grant chance to suppress spell damage at (%d+)%% of its value", lines = {
		"Passives granting Cold Resistance or all Elemental Resistances in Radius also grant Chance to Suppress Spell Damage at 35% of its value",
	} },
	{ list = "jewelFuncList", pattern = "passives granting fire resistance or all elemental resistances in radius also grant chance to block at (%d+)%% of its value", lines = {
		"Passives granting Fire Resistance or all Elemental Resistances in Radius also grant Chance to Block at 35% of its value",
	} },
	{ list = "jewelFuncList", pattern = "passives granting fire resistance or all elemental resistances in radius also grant chance to block attack damage at (%d+)%% of its value", lines = {
		"Passives granting Fire Resistance or all Elemental Resistances in Radius also grant Chance to Block Attack Damage at 50% of its value", -- Data/ModItemExclusive.lua
	} },
	{ list = "jewelFuncList", pattern = "passives granting lightning resistance or all elemental resistances in radius also grant chance to block spell damage at (%d+)%% of its value", lines = {
		"Passives granting Lightning Resistance or all Elemental Resistances in Radius also grant Chance to Block Spell Damage at 50% of its value",
	} },
	{ list = "jewelFuncList", pattern = "passives granting lightning resistance or all elemental resistances in radius also grant chance to block spells at (%d+)%% of its value", lines = {
		"Passives granting Lightning Resistance or all Elemental Resistances in Radius also grant Chance to Block Spells at 35% of its value",
	} },
	{ list = "jewelFuncList", pattern = "with at least 40 dexterity in radius, dual strike has %+(%d+)%% to critical strike multiplier while wielding a dagger", lines = {
		"With at least 40 Dexterity in Radius, Dual Strike has +20% to Critical Strike Multiplier while wielding a Dagger",
	} },
	{ list = "jewelFuncList", pattern = "with at least 40 dexterity in radius, dual strike has (%d+)%% increased accuracy rating while wielding a sword", lines = {
		"With at least 40 Dexterity in Radius, Dual Strike has 30% increased Accuracy Rating while wielding a Sword",
	} },
	{ list = "jewelFuncList", pattern = "with at least 40 dexterity in radius, dual strike has (%d+)%% increased attack speed while wielding a claw", lines = {
		"With at least 40 Dexterity in Radius, Dual Strike has 12% increased Attack Speed while wielding a Claw",
	} },
	{ list = "jewelFuncList", pattern = "with at least 40 intelligence in radius, (%d+)%% of damage taken recouped as mana if you've warcried recently", lines = {
		"With at least 40 Intelligence in Radius, 10% of Damage taken Recouped as Mana if you've Warcried Recently",
	} },
	{ list = "jewelFuncList", pattern = "with at least 40 intelligence in radius, fireball has %+(%d+)%% chance to inflict scorch", lines = {
		"With at least 40 Intelligence in Radius, Fireball has +5% chance to inflict Scorch",
	} },
	{ list = "jewelFuncList", pattern = "with at least 40 intelligence in radius, fireball projectiles gain radius as they travel farther, up to %+(%d+) radius", lines = {
		"With at least 40 Intelligence in Radius, Fireball Projectiles gain Radius as they travel farther, up to +4 Radius",
	} },
}
