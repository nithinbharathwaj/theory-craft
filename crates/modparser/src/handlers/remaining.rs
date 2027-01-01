//! The "Knockback" to "handled in item parsing" sections of `specialModList`, and the functions
//! defined after the table (design note 0007 §7.4, M2-23).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 5711, 5716, 5724, 5731, 5737,
// 5777, 5780, 5783, 5786, 5789, 5795, 5797, 5804, 5825, 5828, 5835, 5842, 5850, 5852, 5856, 5899,
// 5900, 5934, 5942, 5955, 5960, 5961, 5963, 5965, 5969, 5976, 5982, 6000, 6058, 6095, 6129, 6130,
// 6132, 6141, 6145, 6152, 6156, 6157, 6158, 6160, 6168, 6238, 6245, 6256, 6279, 6308, 6319, 6332,
// 6335, 6338, 6341, 6364, 6365, 6390, 6409, 6410, 6413, 6416, 6417, 6418, 6419, 6420, 6421, 6426,
// 6427, 6485, 6486, 6487, 6488, 6490, 6491, 6504, 6507, 6547, 6550, 6554, 6555) @ 60e8e7c4

use tc_core::ParseResult;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::{HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};

use super::combinators::Field::{
    self, Arg as Param, Bool, Div, GemId, List, Num, SkillType, SkillTypeUpper, Str, Table,
    ToNumber, Upper,
};
use super::combinators::Source::{Cap, First};
use super::combinators::{
    Mods, TagLit, cap, field, fields, flag, list_mod, lit, num, per, sequence, skill_type, stat,
    stat_upper, table, while_,
};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};
use crate::pipeline::mod_bytes;

/// `{ type = "SkillId", skillId = gemIdLookup[name] }`, `name` the first capture.
const NAMED_SKILL: TagLit = table(&[("type", Str("SkillId")), ("skillId", GemId(Cap(1)))]);

/// `{ type = "SkillType", skillType = SkillType.Blessing, neg = true }`.
const NOT_BLESSING: TagLit = table(&[
    ("type", Str("SkillType")),
    ("skillType", SkillType("Blessing")),
    ("neg", Bool(true)),
]);

/// The tags of `([%a%s]+) has no reservation if cast as an aura`.
const AS_AURA: &[TagLit] = &[NAMED_SKILL, skill_type("Aura"), NOT_BLESSING];

/// The tags of `([%a%s]+) has no reservation`.
const ANY_WAY: &[TagLit] = &[NAMED_SKILL, NOT_BLESSING];

/// `value = 0` of a `SkillData` table.
const ZERO: (&str, Field) = ("value", Num(0.0));

/// The tags of `attacks have added (%a+) damage equal to (%d+)%% of maximum life`.
const LIFE_ATTACKS: &[TagLit] = &[
    table(&[
        ("type", Str("PercentStat")),
        ("stat", Str("Life")),
        ("percent", ToNumber(Cap(2))),
    ]),
    skill_type("Attack"),
];

/// `{ type = "Multiplier", var = "BossFaceBroken" }`.
const FACE_BROKEN: TagLit = per("BossFaceBroken").tag();

/// `{ type = "Multiplier", var = "QualityOn{SlotName}", div = tonumber(cap[2]) }`.
const QUALITY: TagLit = per("QualityOn{SlotName}").div(ToNumber(Cap(2))).tag();

/// `{ type = "SkillType", skillTypeList = { SkillType.Storm, SkillType.Plant } }`.
const STORM_OR_PLANT: TagLit = table(&[
    ("type", Str("SkillType")),
    (
        "skillTypeList",
        List(&[SkillType("Storm"), SkillType("Plant")]),
    ),
]);

/// Wildsurge Incantation: three spell mods for storm and plant skills.
static WILDSURGE: Mods<3> = Mods([
    stat("Damage")
        .more(num())
        .keyword(KeywordFlags::SPELL)
        .tag(STORM_OR_PLANT),
    stat("Cost")
        .more(field(ToNumber(Cap(2))).neg())
        .keyword(KeywordFlags::SPELL)
        .tag(STORM_OR_PLANT),
    stat("Duration")
        .more(field(ToNumber(Cap(3))).neg())
        .keyword(KeywordFlags::SPELL)
        .tag(STORM_OR_PLANT),
]);

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^life flasks gain (%d*%.?%d+) charges? per second$",
        "9019d61040634cbf",
        &Mods([stat("LifeFlaskChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^mana flasks gain (%d*%.?%d+) charges? per second$",
        "598db9dd3d8dcca4",
        &Mods([stat("ManaFlaskChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^charms gain (%d*%.?%d+) charges? per second$",
        "341f027f11cfc754",
        &Mods([stat("CharmChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^h?a?s? ?+?(%d+) charm slots?$",
        "3d878c932ea8802c",
        &Mods([stat("CharmLimit").base(num())]),
    ),
    Binding::special(
        "^non%-unique time%-lost jewels have (%d+)%% increased radius$",
        "58567993a54fa5a7",
        &Mods([stat("NonUniqueTimeLostJewelRadius").inc(num())]),
    ),
    Binding::special(
        "^remnants you create have (%d+)%% increased effect$",
        "d9c0ee7a483420a3",
        &Mods([stat("RemnantEffect").inc(num())]),
    ),
    Binding::special(
        "^reserves (%d+)%% of life$",
        "53909db116ea1f4b",
        &Mods([stat("ExtraLifeReserved").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of physical damage from hits taken as damage of a random element$",
        "787d488e92f1d1b2",
        &Mods([
            stat("PhysicalDamageFromHitsTakenAsFire").base(field(Div(First, 3.0))),
            stat("PhysicalDamageFromHitsTakenAsCold").base(field(Div(First, 3.0))),
            stat("PhysicalDamageFromHitsTakenAsLightning").base(field(Div(First, 3.0))),
        ]),
    ),
    Binding::special(
        "^equipment and skill gems have (%d+)%% reduced attribute requirements$",
        "693f66c7a70c5eb1",
        &Mods([stat("GlobalAttributeRequirements").inc(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% increased total power counted by warcries$",
        "63b420646720663d",
        &Mods([stat("WarcryPower").inc(num())]),
    ),
    Binding::special(
        "^warcries have a minimum of (%d+) power$",
        "41d05432c75adf2f",
        &Mods([stat("MinimumWarcryPower").base(num())]),
    ),
    Binding::special(
        "^inherent loss of rage is (%d+)%% slower$",
        "a7d7731c860755c7",
        &Mods([stat("InherentRageLoss").inc(num().neg())]),
    ),
    Binding::special(
        "^inherent rage loss starts (%d+) seconds? later$",
        "4fa0afa842cb045e",
        &Mods([stat("InherentRageLossDelay").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty from using skills while moving$",
        "ca4ad0a9be7b4acb",
        &Mods([stat("MovementSpeedPenalty").inc(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty while readied$",
        "22ecfd52d99b6a0f",
        &Mods([stat("MovementSpeedPenalty")
            .inc(num().neg())
            .tag(while_("Readied"))]),
    ),
    Binding::special(
        "^(%d+)%% less movement speed penalty from using skills while moving$",
        "57068648197b90c5",
        &Mods([stat("MovementSpeedPenalty").more(num().neg())]),
    ),
    Binding::special(
        "^charms applied to you have (%d+)%% increased effect$",
        "667ecbded974ef78",
        &Mods([stat("CharmEffect").inc(num()).tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("player")),
        ]))]),
    ),
    Binding::special(
        "^warcries empower an additional attack$",
        "0677475e87a4c372",
        &Mods([stat("ExtraEmpoweredAttacks").base(lit(1.0))]),
    ),
    Binding::special(
        "^triple attribute requirements of martial weapons$",
        "804d0dd0972a95d5",
        &Mods([stat("GlobalWeaponAttributeRequirements").more(lit(200.0))]),
    ),
    Binding::special(
        "^(%d+)%% increased reservation efficiency of skills which create undead minions$",
        "a856ef321c542f3b",
        &Mods([stat("ReservationEfficiency")
            .inc(num())
            .tag(skill_type("CreatesUndeadMinion"))]),
    ),
    Binding::special(
        "^base critical hit chance for spells is (%d+)%%$",
        "fda06f3abc1c2551",
        &Mods([stat("CritChanceBase")
            .override_(num())
            .tag(skill_type("Spell"))]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty from using (%D+) skills while moving$",
        "305bf3a7239fb24f",
        &Mods([stat("MovementSpeedPenalty").inc(cap(1).neg()).tag(table(&[
            ("type", Str("SkillType")),
            ("skillType", SkillTypeUpper(Cap(2))),
        ]))]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty while actively blocking$",
        "227f9894312acecd",
        &Mods([stat("MovementSpeedPenalty")
            .inc(num().neg())
            .tag(skill_type("ActiveBlock"))]),
    ),
    Binding::special(
        "^(%d+)%% reduced movement speed penalty while blocking$",
        "80176bfe894c4847",
        &Mods([stat("MovementSpeedPenalty")
            .inc(num().neg())
            .tag(skill_type("ActiveBlock"))]),
    ),
    Binding::special(
        "^(%d+)%% of maximum life taken as chaos damage per second$",
        "d522a41576144e06",
        &Mods([stat("ChaosDegen").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Life")),
            ("percent", Param(First)),
        ]))]),
    ),
    Binding::special(
        "^when taking damage from hits, (%d+)%% of life loss is prevented, then (%d+)%% of life loss prevented this way is lost over 4 seconds$",
        "650a682a637ba7a0",
        &Mods([
            stat("LifeLossPrevented").base(num()),
            stat("LifeLossLost").base(cap(2)),
        ]),
    ),
    Binding::special(
        "^consecrated ground created during effect applies (%d+)%% increased damage taken to enemies$",
        "bc447adc9f226e3a",
        &Mods([(stat("DamageTakenConsecratedGround")
            .inc(num())
            .tag(while_("OnConsecratedGround")))
        .inside_with("EnemyModifier", &[while_("UsingFlask")])]),
    ),
    Binding::special(
        "^flasks gain (%d*%.?%d+) charges? per second$",
        "e111792525d1a1e1",
        &Mods([stat("FlaskChargesGenerated").base(num())]),
    ),
    Binding::special(
        "^non%-keystone passive skills in ([%a ]+) radius of allocated keystone passive skills can be allocated without being connected to your tree$",
        "c699fac45e6b64fc",
        &allocate_from_keystone_radius,
    ),
    Binding::special(
        "^passives in radius of ([%a%s']+) can be allocated without being connected to your tree$",
        "d5d53e4e850434e1",
        &Mods([
            stat("JewelData").list(field(Table(&[
                ("key", Str("fromNothingKeystone")),
                ("value", Param(Cap(1))),
            ]))),
            stat("FromNothingKeystones").list(field(Table(&[
                ("key", Param(Cap(1))),
                ("value", Bool(true)),
            ]))),
        ]),
    ),
    Binding::special(
        "^flasks applied to you have (%d+)%% increased effect$",
        "d39ec15b2cc25b75",
        &Mods([stat("FlaskEffect").inc(num()).tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("player")),
        ]))]),
    ),
    Binding::special(
        "^you can only socket (%a+) jewels in this item$",
        "5dfc928be04b1c54",
        &Mods([
            flag("JewelSocketRestriction"),
            stat_upper("CanSocketJewelBase", Cap(1), "").flag(),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased effect of jewel socket passive skills containing corrupted (m?r?ag?r?i?e?c?) jewels$",
        "fcf6d04040120775",
        &Mods([stat("JewelData").list(field(Table(&[
            ("key", Upper("corrupted", Cap(2), "JewelIncEffect")),
            ("value", Param(First)),
        ])))]),
    ),
    Binding::special(
        "^legacy of (%w+)$",
        "52be4314b16895e1",
        &Mods([
            stat_upper("LegacyOf", Cap(1), "").base(lit(1.0)),
            flag("MagebloodEquipped"),
        ]),
    ),
    Binding::special(
        "^all mage's legacies have (%d+)%% increased effect per duplicate mage's legacy you have$",
        "0fe1f940975a48b7",
        &Mods([stat("MagesLegacyEffect").inc(num())]),
    ),
    Binding::special(
        "^([%a%s]+) can affect hexproof enemies$",
        "52ac74181d32a43d",
        &Mods([stat("SkillData")
            .list(field(Table(&[
                ("key", Str("ignoreHexproof")),
                ("value", Bool(true)),
            ])))
            .tag(table(&[
                ("type", Str("SkillId")),
                ("skillId", GemId(Cap(1))),
            ]))]),
    ),
    Binding::special(
        "^equipment and skill gems have (%d+)%% increased attribute requirements$",
        "6ba4aaef2d5d9de4",
        &Mods([stat("GlobalAttributeRequirements").inc(num())]),
    ),
    Binding::special(
        "^skill gems have no attribute requirements$",
        "4d9448202ecaee25",
        &Mods([stat("GlobalGemAttributeRequirements").more(lit(-100.0))]),
    ),
    Binding::special(
        "^mana reservation of herald skills is always (%d+)%%$",
        "04200e3cf6e5232e",
        &Mods([stat("SkillData")
            .list(field(Table(&[
                ("key", Str("ManaReservationPercentForced")),
                ("value", Param(First)),
            ])))
            .tag(skill_type("Herald"))]),
    ),
    Binding::special(
        "^([%a%s]+) has no reservation$",
        "70c6248ba4949789",
        &Mods([
            stat("SkillData")
                .list(field(Table(&[("key", Str("manaReservationFlat")), ZERO])))
                .tags(ANY_WAY),
            stat("SkillData")
                .list(field(Table(&[("key", Str("lifeReservationFlat")), ZERO])))
                .tags(ANY_WAY),
            stat("SkillData")
                .list(field(Table(&[
                    ("key", Str("manaReservationPercent")),
                    ZERO,
                ])))
                .tags(ANY_WAY),
            stat("SkillData")
                .list(field(Table(&[
                    ("key", Str("lifeReservationPercent")),
                    ZERO,
                ])))
                .tags(ANY_WAY),
        ]),
    ),
    Binding::special(
        "^([%a%s]+) has no reservation if cast as an aura$",
        "c63fd3fc4f174d2d",
        &Mods([
            stat("SkillData")
                .list(field(Table(&[("key", Str("manaReservationFlat")), ZERO])))
                .tags(AS_AURA),
            stat("SkillData")
                .list(field(Table(&[("key", Str("lifeReservationFlat")), ZERO])))
                .tags(AS_AURA),
            stat("SkillData")
                .list(field(Table(&[
                    ("key", Str("manaReservationPercent")),
                    ZERO,
                ])))
                .tags(AS_AURA),
            stat("SkillData")
                .list(field(Table(&[
                    ("key", Str("lifeReservationPercent")),
                    ZERO,
                ])))
                .tags(AS_AURA),
        ]),
    ),
    Binding::special(
        "^skills have %-([%d%.]+) seconds to cooldown$",
        "a9dfff2bcba98aa2",
        &Mods([stat("CooldownRecoveryFromTemporalis").base(num().neg())]),
    ),
    Binding::special(
        "^regenerate (%d+) rage per second$",
        "0bf9995e1049c634",
        &Mods([stat("RageRegen").base(num()), flag("Condition:CanGainRage")]),
    ),
    Binding::special(
        "^your maximum energy shield is equal to (%d+)%% of your strength$",
        "12380a5a82261a30",
        &Mods([stat("EnergyShield").override_(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Str")),
            ("percent", Param(First)),
        ]))]),
    ),
    Binding::special(
        "^your critical damage bonus is (%d+)%%$",
        "68016d94afb45d29",
        &Mods([stat("CritMultiplier").override_(num())]),
    ),
    Binding::special(
        "^base critical hit chance for attacks with weapons is ([%d%.]+)%%$",
        "6f931c7379b6df8f",
        &Mods([stat("WeaponBaseCritChance").override_(num())]),
    ),
    Binding::special(
        "^allocates (%d+) sinister jewel sockets?$",
        "be14250777f02bf6",
        &Mods([stat("GrantedPassive").list(field(Table(&[
            ("type", Str("SinisterJewelSockets")),
            ("count", Param(First)),
        ])))]),
    ),
    Binding::special(
        "^enemies in your presence have (%a+) resistance equal to yours$",
        "b906aaf1cc054691",
        &Mods([stat_upper("Enemy", Cap(1), "ResistEqualToYours")
            .flag()
            .tag(while_("EnemyInPresence"))]),
    ),
    Binding::special(
        "^skills gain (%d+)%% of mana cost as extra life cost$",
        "43696f5003f6530c",
        &Mods([stat("BaseManaCostAsLifeCost").base(num())]),
    ),
    Binding::special(
        "^skills from corrupted gems have (%d+)%% of mana costs converted to life costs$",
        "688aab2b12f3b6f0",
        &Mods([stat("HybridManaAndLifeCost_Life")
            .base(num())
            .tag(while_("GemCorrupted"))]),
    ),
    Binding::special(
        "^skills from corrupted gems have (%d+)%% increased cost efficiency during any flask effect$",
        "16456daf4b404ea0",
        &Mods([stat("CostEfficiency")
            .inc(num())
            .tags(&[while_("GemCorrupted"), while_("UsingFlask")])]),
    ),
    Binding::special(
        "^skills have %+(%d+) to limit$",
        "c56b93a8ae4b770b",
        &Mods([stat("SkillLimit").base(num())]),
    ),
    Binding::special(
        "^hits have (%d+)%% chance to ignore enemy monster physical damage reduction$",
        "78f2aa04a4feab5e",
        &Mods([stat("PartialIgnoreEnemyPhysicalDamageReduction").base(num())]),
    ),
    Binding::special(
        "^skills have a (%d+)%% longer perfect timing window$",
        "5be544850d1ee540",
        &Mods([stat("PerfectTiming").inc(num())]),
    ),
    Binding::special(
        "^attacks have added maximum lightning damage equal to (%d+)%% of maximum mana$",
        "5a54e3bb54191c50",
        &Mods([stat("LightningMax").base(lit(1.0)).tags(&[
            table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("Mana")),
                ("percent", Param(First)),
            ]),
            skill_type("Attack"),
        ])]),
    ),
    Binding::special(
        "^(%d+)%% increased quantity of items dropped by slain normal enemies$",
        "4bbfbd80d7156d6d",
        &Mods([stat("LootQuantityNormalEnemies").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased rarity of items dropped by slain magic enemies$",
        "460c54d03c7b7067",
        &Mods([stat("LootRarityMagicEnemies").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased critical hit chance per 4%% quality$",
        "87c629e5aa47d6f9",
        &Mods([stat("AlternateQualityLocalCritChancePer4Quality").inc(num())]),
    ),
    Binding::special(
        "^grants (%d+)%% increased accuracy per (%d+)%% quality$",
        "b98d7e10fa53568a",
        &Mods([stat("Accuracy").inc(num()).tag(QUALITY)]),
    ),
    Binding::special(
        "^(%d+)%% increased attack speed per 8%% quality$",
        "5a1d8a67cdb6dafa",
        &Mods([stat("AlternateQualityLocalAttackSpeedPer8Quality").inc(num())]),
    ),
    Binding::special(
        "^%+(%d+) weapon range per 10%% quality$",
        "588a1afa20ffe969",
        &Mods([stat("AlternateQualityLocalWeaponRangePer10Quality").base(num())]),
    ),
    Binding::special(
        "^grants (%d+)%% increased elemental damage per (%d+)%% quality$",
        "3b235cdc5a86ba00",
        &Mods([stat("ElementalDamage").inc(num()).tag(QUALITY)]),
    ),
    Binding::special(
        "^grants (%d+)%% increased area of effect per (%d+)%% quality$",
        "751819d4a0e8cea9",
        &Mods([stat("AreaOfEffect").inc(num()).tag(QUALITY)]),
    ),
    Binding::special(
        "^you take (%d+)%% reduced extra damage from critical hits while you have no power charges$",
        "8db8d4c9a6b92532",
        &Mods([stat("ReduceCritExtraDamage").base(num()).tag(table(&[
            ("type", Str("StatThreshold")),
            ("stat", Str("PowerCharges")),
            ("threshold", Num(0.0)),
            ("upper", Bool(true)),
        ]))]),
    ),
    Binding::special(
        "^you can socket (%d+) additional copies of each lineage support gem, in different skills$",
        "64057f17b7f0cd30",
        &Mods([stat("MaxLineageCount").base(num())]),
    ),
    Binding::special(
        "^can attack as though using a quarterstaff while both of your hand slots are empty unarmed attacks that would use an equipped quarterstaff's damage have: base unarmed physical damage replaced with damage based on their skill level (%d+)%% more attack speed per (%d+) item evasion on equipped armour items %+(%d+%.?%d*)%% to critical hit chance per (%d+) item energy shield on equipped armour items$",
        "b9044099a1a42b17",
        &Mods([
            stat("Speed").more(num()).flags(ModFlags::ATTACK).tags(&[
                while_("HollowPalm"),
                table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("EvasionOnAllArmourItems")),
                    ("div", ToNumber(Cap(2))),
                ]),
            ]),
            stat("CritChance")
                .base(field(ToNumber(Cap(3))))
                .flags(ModFlags::ATTACK)
                .tags(&[
                    while_("HollowPalm"),
                    table(&[
                        ("type", Str("PerStat")),
                        ("stat", Str("EnergyShieldOnAllArmourItems")),
                        ("div", ToNumber(Cap(4))),
                    ]),
                ]),
        ]),
    ),
    Binding::special(
        "^attacks cost an additional (%d+)%% of your maximum mana$",
        "f3c2973d3e42d7c4",
        &Mods([stat("ManaCostBase")
            .base(lit(1.0))
            .keyword(KeywordFlags::ATTACK)
            .tag(table(&[
                ("type", Str("PercentStat")),
                ("percent", Param(First)),
                ("stat", Str("Mana")),
                ("floor", Bool(true)),
            ]))]),
    ),
    Binding::special(
        "^attack skills have added lightning damage equal to (%d+)%% of maximum mana$",
        "14ed0b84fbef3fd8",
        &Mods([
            stat("LightningMin")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK)
                .tag(table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Mana")),
                    ("percent", Param(First)),
                ])),
            stat("LightningMax")
                .base(lit(1.0))
                .flags(ModFlags::ATTACK)
                .tag(table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Mana")),
                    ("percent", Param(First)),
                ])),
        ]),
    ),
    Binding::special(
        "^non%-channelling spells cost an additional (%d+)%% of your maximum life$",
        "2035a46ae35033bd",
        &Mods([stat("LifeCostBase")
            .base(lit(1.0))
            .keyword(KeywordFlags::SPELL)
            .tags(&[
                table(&[
                    ("type", Str("PercentStat")),
                    ("percent", Param(First)),
                    ("stat", Str("Life")),
                    ("floor", Bool(true)),
                ]),
                table(&[
                    ("type", Str("SkillType")),
                    ("skillType", SkillType("Channel")),
                    ("neg", Bool(true)),
                ]),
            ])]),
    ),
    Binding::special(
        "^deal (%d+)%% increased damage with hits to rare or unique enemies for each second they've ever been in your presence, up to a maximum of (%d+)%%$",
        "b7036de7c027f1a2",
        &Mods(
            [stat("Damage").inc(num()).keyword(KeywordFlags::HIT).tags(&[
                per("EnemyPresenceSeconds")
                    .actor("enemy")
                    .limit(ToNumber(Cap(2)))
                    .limit_total()
                    .tag(),
                table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("RareOrUnique")),
                ]),
            ])],
        ),
    ),
    Binding::special(
        "^nearby allies have (%d+)%% chance to block attack damage per (%d+) strength you have$",
        "39fd8420786a1211",
        &Mods([(stat("BlockChance").base(num())).inside_table(
            "ExtraAura",
            &[("onlyAllies", Bool(true))],
            &[table(&[
                ("type", Str("PerStat")),
                ("stat", Str("Str")),
                ("div", ToNumber(Cap(2))),
            ])],
        )]),
    ),
    Binding::special(
        "^convert ([%d%.]+)%% of maximum life to twice as much armour per ([%d%.]+)%% chaos resistance above 0%%$",
        "1a1d097d6ce00305",
        &Mods([
            stat("LifeConvertToArmour").base(num()).tag(table(&[
                ("type", Str("PerStat")),
                ("stat", Str("ChaosResist")),
                ("div", ToNumber(Cap(2))),
            ])),
            stat("LifeGainAsArmour").base(num()).tag(table(&[
                ("type", Str("PerStat")),
                ("stat", Str("ChaosResist")),
                ("div", ToNumber(Cap(2))),
            ])),
        ]),
    ),
    Binding::special(
        "^during f?l?a?s?k? ?effect, (%d+)%% reduced damage taken of each element for which your uncapped elemental resistance is lowest$",
        "2839e3f75e1b686d",
        &Mods([
            stat("LightningDamageTaken").inc(num().neg()).tags(&[
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("LightningResistTotal")),
                    ("thresholdStat", Str("ColdResistTotal")),
                    ("upper", Bool(true)),
                ]),
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("LightningResistTotal")),
                    ("thresholdStat", Str("FireResistTotal")),
                    ("upper", Bool(true)),
                ]),
            ]),
            stat("ColdDamageTaken").inc(num().neg()).tags(&[
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("ColdResistTotal")),
                    ("thresholdStat", Str("LightningResistTotal")),
                    ("upper", Bool(true)),
                ]),
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("ColdResistTotal")),
                    ("thresholdStat", Str("FireResistTotal")),
                    ("upper", Bool(true)),
                ]),
            ]),
            stat("FireDamageTaken").inc(num().neg()).tags(&[
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("FireResistTotal")),
                    ("thresholdStat", Str("LightningResistTotal")),
                    ("upper", Bool(true)),
                ]),
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("FireResistTotal")),
                    ("thresholdStat", Str("ColdResistTotal")),
                    ("upper", Bool(true)),
                ]),
            ]),
        ]),
    ),
    Binding::special(
        "^during f?l?a?s?k? ?effect, damage penetrates (%d+)%% o?f? ?resistance of each element for which your uncapped elemental resistance is highest$",
        "8f2bb9ee2fd1b2ce",
        &Mods([
            stat("LightningPenetration").base(num()).tags(&[
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("LightningResistTotal")),
                    ("thresholdStat", Str("ColdResistTotal")),
                ]),
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("LightningResistTotal")),
                    ("thresholdStat", Str("FireResistTotal")),
                ]),
            ]),
            stat("ColdPenetration").base(num()).tags(&[
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("ColdResistTotal")),
                    ("thresholdStat", Str("LightningResistTotal")),
                ]),
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("ColdResistTotal")),
                    ("thresholdStat", Str("FireResistTotal")),
                ]),
            ]),
            stat("FirePenetration").base(num()).tags(&[
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("FireResistTotal")),
                    ("thresholdStat", Str("LightningResistTotal")),
                ]),
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("FireResistTotal")),
                    ("thresholdStat", Str("ColdResistTotal")),
                ]),
            ]),
        ]),
    ),
    Binding::special(
        "^attacks have added (%a+) damage equal to (%d+)%% of maximum life$",
        "2c1dbd75139d37d6",
        &Mods([
            stat_upper("", Cap(1), "Min")
                .base(lit(1.0))
                .tags(LIFE_ATTACKS),
            stat_upper("", Cap(1), "Max")
                .base(lit(1.0))
                .tags(LIFE_ATTACKS),
        ]),
    ),
    Binding::special(
        "^has (%d+) to (%d+) (%a+) damage, %+(%d+) to %+(%d+) per boss's face broken$",
        "6138b44c4b55ae04",
        &Mods([
            stat_upper("Facebreaker", Cap(3), "Min").base(num()),
            stat_upper("Facebreaker", Cap(3), "Max").base(field(ToNumber(Cap(2)))),
            stat_upper("Facebreaker", Cap(3), "Min")
                .base(field(ToNumber(Cap(4))))
                .tag(FACE_BROKEN),
            stat_upper("Facebreaker", Cap(3), "Max")
                .base(field(ToNumber(Cap(5))))
                .tag(FACE_BROKEN),
        ]),
    ),
    Binding::special(
        "^storm and plant spells: deal (%d+)%% more damage cost (%d+)%% less have (%d+)%% less duration$",
        "75f12477de34aec7",
        &WILDSURGE,
    ),
    Binding::special(
        "^glorifying the defilement of (%d+) souls in tribute to (.+)$",
        "0682af852b995567",
        &conquered_by,
    ),
    Binding::special(
        "^remembrancing (%d+) songworthy deeds by the line of (.+)$",
        "07ee6d0df28d65b3",
        &conquered_by,
    ),
    Binding::special(
        "^(%a+) skills have %+(%d+) to limit$",
        "0295f9a30fa4e0de",
        &skill_limit_of_type,
    ),
    Binding::special(
        "^immobilise enemies at (%d+)%% buildup instead of (%d+)%%$",
        "40a488ddb442aa04",
        &poise_threshold,
    ),
    Binding::special(
        "^skills reserve (%d+)%% less (.+)$",
        "d8173a33599bbe8c",
        &reserved_less,
    ),
    Binding::special(
        "^warcries have (%d+)%% chance to empower (%d+) additional attacks?$",
        "abd91b00d0c1c091",
        &empowered_attacks,
    ),
];

/// No mods: a function that returns `nil`.
const NIL: ParseResult = ParseResult {
    mods: None,
    extra: None,
};

/// `function(num, _, name)`: `{ mod("JewelData", "LIST", { key = "conqueredBy", value = { id =
/// num, conqueror = conquerorList[name:lower()] } }) }`.
fn conquered_by(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let Arg::Text(name) = args.cap(2) else {
        return Err(HandlerError::Lua);
    };
    let id = match args.first() {
        Arg::Number(id) => Some(ModValue::Number(id)),
        Arg::Text(_) | Arg::Nil => None,
    };
    let name = str::from_utf8(name).map_err(|_| HandlerError::Unrepresentable)?;
    let conqueror = match cx.tables.conquerors.get(&*name.to_ascii_lowercase()) {
        Some(conqueror) => Some(ModValue::Table(fields([
            ("id", Some(ModValue::Number(f64::from(conqueror.id)))),
            ("type", Some(ModValue::Str(conqueror.kind.clone()))),
        ])?)),
        None => None,
    };
    let value = fields([("id", id), ("conqueror", conqueror)])?;
    let data = fields([
        ("key", Some(ModValue::Str("conqueredBy".into()))),
        ("value", Some(ModValue::Table(value))),
    ])?;
    let jewel_data = list_mod("JewelData", data, Box::default(), cx)?;
    Ok(ParseResult {
        mods: Some(vec![jewel_data]),
        extra: None,
    })
}

/// `function(_, radius)`: `{ mod("AllocateFromNodeRadius", "LIST", { from = "Keystone",
/// radiusIndex = index, to = { "Notable", "Normal" } }) }` for the first of `data.jewelRadius`
/// whose `label:lower()` is `radius`; `nil` when none is.
fn allocate_from_keystone_radius(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let Arg::Text(radius) = args.cap(1) else {
        return Err(HandlerError::Lua);
    };
    let labels = cx.tables.jewel_radius_labels.iter();
    let Some(index) = (1_u32..).zip(labels).find_map(|(index, label)| {
        let lower = label.bytes().map(|byte| byte.to_ascii_lowercase());
        lower.eq(radius.iter().copied()).then_some(index)
    }) else {
        return Ok(NIL);
    };
    let to = sequence(["Notable", "Normal"].map(|to| ModValue::Str(to.into())))?;
    let value = fields([
        ("from", Some(ModValue::Str("Keystone".into()))),
        ("radiusIndex", Some(ModValue::Number(f64::from(index)))),
        ("to", Some(ModValue::Table(to))),
    ])?;
    Ok(ParseResult {
        mods: Some(vec![list_mod(
            "AllocateFromNodeRadius",
            value,
            Box::default(),
            cx,
        )?]),
        extra: None,
    })
}

/// The one mod `modifier`, charged to the budget.
fn answer(modifier: Modifier, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    cx.budget.reserve_bytes(mod_bytes(&modifier))?;
    Ok(ParseResult {
        mods: Some(vec![modifier]),
        extra: None,
    })
}

/// `function(_, skillTypeMaybe, num)`: `{ mod("SkillLimit", "BASE", num, { type =
/// "SkillType", skillType = skillType }) }` for the storm, fissure and orb skill types the
/// dumped `SkillType` has; `nil` otherwise.
fn skill_limit_of_type(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let name = match args.cap(1) {
        Arg::Text(b"storm") => "Storm",
        Arg::Text(b"fissure") => "CreatesFissure",
        Arg::Text(b"orb") => "Orb",
        Arg::Text(_) | Arg::Number(_) | Arg::Nil => return Ok(NIL),
    };
    let skill_types = cx.tables.enums.get("SkillType");
    if skill_types.and_then(|types| types.get(name)).is_none() {
        return Ok(NIL);
    }
    Mods([stat("SkillLimit").base(cap(2)).tag(skill_type(name))]).apply(args, cx)
}

/// `function(num)`: `{ mod("EnemyModifier", "LIST", { mod = mod("PoiseThreshold", "MORE", num -
/// 100) }) }`.
fn poise_threshold(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let Arg::Number(num) = args.first() else {
        return Err(HandlerError::Lua);
    };
    Mods([stat("PoiseThreshold")
        .more(lit(num - 100.0))
        .inside("EnemyModifier")])
    .apply(args, cx)
}

/// `function(num, _, resource)`: `{ mod(string.gsub(" " .. resource, "%W%l", string.upper):sub(2)
/// .. "Reserved", "MORE", -num) }`: each lowercase letter after a non-alphanumeric byte, the
/// first included, is uppercased.
fn reserved_less(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let (Arg::Number(num), Arg::Text(resource)) = (args.first(), args.cap(2)) else {
        return Err(HandlerError::Lua);
    };
    let mut name = Vec::with_capacity(resource.len() + "Reserved".len());
    let mut after_word = false;
    for &byte in resource {
        name.push(if after_word {
            byte
        } else {
            byte.to_ascii_uppercase()
        });
        after_word = byte.is_ascii_alphanumeric();
    }
    name.extend_from_slice(b"Reserved");
    let name = String::from_utf8(name).map_err(|_| HandlerError::Unrepresentable)?;
    let reserved = Modifier {
        name: ModName::intern(&name, cx.budget)?,
        kind: ModKind::More,
        value: ModValue::Number(-num),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
        hidden_tags: HiddenTags::default(),
        source_slot: None,
    };
    answer(reserved, cx)
}

/// `function(num, _, var)`: `{ mod("ExtraEmpoweredAttacks", "BASE", (num * var / 100)) }`.
fn empowered_attacks(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let var = match args.cap(2) {
        Arg::Text(text) => tonumber(Scalar::String(text)),
        Arg::Number(number) => Some(number),
        Arg::Nil => None,
    };
    let (Arg::Number(num), Some(var)) = (args.first(), var) else {
        return Err(HandlerError::Lua);
    };
    Mods([stat("ExtraEmpoweredAttacks").base(lit(num * var / 100.0))]).apply(args, cx)
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::canon::{self, CanonValue};
    use tc_data::{Conqueror, ParserTables};

    use super::*;
    use crate::handlers::{GemData, bound_special};
    use crate::scan::Captured;

    /// The answer of `handler` for `captures`, with an orb skill type and a conqueror dumped.
    fn call(handler: &dyn SpecialHandler, captures: &[&str]) -> Result<ParseResult, HandlerError> {
        let mut tables = ParserTables::default();
        let skill_types = [
            ("Orb".into(), 101),
            ("Storm".into(), 254),
            ("Plant".into(), 270),
        ];
        tables
            .enums
            .insert("SkillType".into(), skill_types.into_iter().collect());
        let ulaman = Conqueror {
            id: 5,
            kind: "abyss".into(),
        };
        tables.conquerors.insert("ulaman".into(), ulaman);
        tables.jewel_radius_labels = ["Small", "Medium", "Large", "Medium"].map(Box::from).into();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures: Vec<_> = (captures.iter())
            .map(|text| Captured::Text(text.as_bytes().into()))
            .collect();
        handler.apply(&Args::special(&captures), &mut cx)
    }

    /// PoB's mods, in the L1 corpus's JSON form.
    fn pob(json: &str) -> Option<Vec<Modifier>> {
        let CanonValue::Array(mods) = canon::decode(json.as_bytes()).unwrap() else {
            panic!("a list of mods");
        };
        Some(
            mods.iter()
                .map(|m| Modifier::try_from(m).unwrap())
                .collect(),
        )
    }

    #[test]
    fn conquered_by_names_the_conqueror_the_table_has() {
        let got = call(&conquered_by, &["8000", "Ulaman"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"JewelData","type":"LIST",
            "value":{"key":"conqueredBy","value":{"conqueror":{"id":5,"type":"abyss"},"id":8000}}}]"#,
        );
        assert_eq!(got.mods, want);
        let unknown = call(&conquered_by, &["8000", "nobody"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"JewelData","type":"LIST",
            "value":{"key":"conqueredBy","value":{"id":8000}}}]"#,
        );
        assert_eq!(unknown.mods, want);
    }

    #[test]
    fn allocate_from_keystone_radius_indexes_the_dumped_radius_its_capture_names_or_answers_nil() {
        let got = call(&allocate_from_keystone_radius, &["medium"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"AllocateFromNodeRadius","type":"LIST",
            "value":{"from":"Keystone","radiusIndex":2,"to":["Notable","Normal"]}}]"#,
        );
        assert_eq!(got.mods, want);
        for radius in ["huge", "Medium", "mediu"] {
            let got = call(&allocate_from_keystone_radius, &[radius]).unwrap();
            assert_eq!(got, NIL, "{radius}");
        }
    }

    #[test]
    fn skill_limit_of_type_tags_a_mapped_dumped_type_or_answers_nil() {
        let got = call(&skill_limit_of_type, &["orb", "2"]).unwrap();
        let want = pob(r##"[{"flags":0,"keywordFlags":0,"name":"SkillLimit",
            "type":"BASE","value":"2","#1":{"skillType":101,"type":"SkillType"}}]"##);
        assert_eq!(got.mods, want);
        for kind in ["mark", "fissure"] {
            let got = call(&skill_limit_of_type, &[kind, "1"]).unwrap();
            assert_eq!(got, NIL, "{kind}");
        }
    }

    #[test]
    fn storm_skill_limit_and_a_conqueror_without_a_numeric_id_follow_pob() {
        let got = call(&skill_limit_of_type, &["storm", "1"]).unwrap();
        let want = pob(r##"[{"flags":0,"keywordFlags":0,"name":"SkillLimit",
            "type":"BASE","value":"1","#1":{"skillType":254,"type":"SkillType"}}]"##);
        assert_eq!(got.mods, want);
        let got = call(&conquered_by, &["x", "Ulaman"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"JewelData","type":"LIST",
            "value":{"key":"conqueredBy","value":{"conqueror":{"id":5,"type":"abyss"}}}}]"#,
        );
        assert_eq!(got.mods, want);
    }

    #[test]
    fn handlers_raise_as_lua_does_on_a_missing_or_non_numeric_capture() {
        let raises = |handler: &dyn SpecialHandler, captures: &[&str]| {
            matches!(call(handler, captures), Err(HandlerError::Lua))
        };
        assert!(raises(&conquered_by, &["8000"]));
        assert!(raises(&poise_threshold, &["x"]));
        assert!(raises(&reserved_less, &["10"]));
        assert!(raises(&empowered_attacks, &["15"]));
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [Captured::Text(b"15"[..].into()), Captured::Position(3)];
        let got = empowered_attacks(&Args::special(&captures), &mut cx).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"ExtraEmpoweredAttacks",
            "type":"BASE","value":0.45000000000000001}]"#,
        );
        assert_eq!(got.mods, want);
    }

    #[test]
    fn wildsurge_reads_each_capture_for_its_own_mod() {
        let got = call(&WILDSURGE, &["40", "30", "20"]).unwrap();
        let tag = r##""#1":{"skillTypeList":[254,270],"type":"SkillType"}"##;
        let want = pob(&format!(
            r#"[{{"flags":0,"keywordFlags":131072,"name":"Damage","type":"MORE","value":40,{tag}}},
            {{"flags":0,"keywordFlags":131072,"name":"Cost","type":"MORE","value":-30,{tag}}},
            {{"flags":0,"keywordFlags":131072,"name":"Duration","type":"MORE","value":-20,{tag}}}]"#
        ));
        assert_eq!(got.mods, want);
    }

    #[test]
    fn number_handlers_compute_their_values_as_lua_does() {
        let poise = call(&poise_threshold, &["70", "100"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"EnemyModifier","type":"LIST",
            "value":{"mod":{"flags":0,"keywordFlags":0,"name":"PoiseThreshold","type":"MORE",
            "value":-30}}}]"#,
        );
        assert_eq!(poise.mods, want);
        let empowered = call(&empowered_attacks, &["15", "3"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"ExtraEmpoweredAttacks",
            "type":"BASE","value":0.45000000000000001}]"#,
        );
        assert_eq!(empowered.mods, want);
        let words = call(&empowered_attacks, &["15", "three"]);
        assert!(matches!(words, Err(HandlerError::Lua)));
    }

    #[test]
    fn life_to_armour_takes_the_percentage_then_the_divisor() {
        let handler = bound_special(BINDINGS, "^convert ([%d%.]+)%% of maximum life to twice");
        let got = call(handler, &["25", "4"]).unwrap();
        let tag = r##""#1":{"div":4,"stat":"ChaosResist","type":"PerStat"}"##;
        let want = pob(&format!(
            r#"[{{"flags":0,"keywordFlags":0,"name":"LifeConvertToArmour","type":"BASE",
            "value":25,{tag}}},
            {{"flags":0,"keywordFlags":0,"name":"LifeGainAsArmour","type":"BASE","value":25,{tag}}}]"#
        ));
        assert_eq!(got.mods, want);
    }

    #[test]
    fn quality_and_cooldown_lines_take_their_number() {
        let range = call(bound_special(BINDINGS, "weapon range per 10"), &["3"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"AlternateQualityLocalWeaponRangePer10Quality",
            "type":"BASE","value":3}]"#,
        );
        assert_eq!(range.mods, want);
        let cooldown = call(bound_special(BINDINGS, "seconds to cooldown"), &["0.5"]).unwrap();
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"CooldownRecoveryFromTemporalis",
            "type":"BASE","value":-0.5}]"#,
        );
        assert_eq!(cooldown.mods, want);
    }

    #[test]
    fn reserved_less_uppercases_each_letter_after_a_non_alphanumeric_byte() {
        let names = ["spirit", "life and mana", "x-ray_vision 2nd"].map(|resource| {
            let got = call(&reserved_less, &["50", resource]).unwrap();
            let mods = got.mods.unwrap();
            assert_eq!(mods[0].value, ModValue::Number(-50.0));
            mods[0].name.to_pob()
        });
        assert_eq!(
            names,
            [
                "SpiritReserved",
                "Life And ManaReserved",
                "X-Ray_Vision 2ndReserved"
            ]
        );
    }
}
