//! The "Buffs/debuffs" section of `specialModList`
//! (design note 0007 §7.4, M2-20).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4296, 4339, 4352, 4355, 4359,
// 4384, 4387, 4388, 4392, 4407, 4410, 4414, 4437, 4438, 4449, 4486, 4499, 4503, 4532, 4545, 4559,
// 4566, 4569, 4621, 4649, 4670, 4671, 4680, 4681, 4710, 4711) @ 868135ae

use tc_core::ParseResult;
use tc_core::model::{HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};

use super::combinators::Field::{
    self, Arg as Param, Bool, Camel, Concat, Div, GemId, Num, Over, OverTimes, SkillType, Str,
    Strs, Table, Title, ToNumber,
};
use super::combinators::Source::{Cap, First};
use super::combinators::{
    Mods, TagLit, TagTable, cap, field, fields, flag, list_mod, lit, num, per, skill_type, stat,
    stat_upper, table, while_,
};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^break (%d+)%% increased armour$",
        "3833f46e6d794655",
        &Mods([stat("ArmourBreakPerHit").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased life regeneration rate$",
        "ad6bd290a3a6587b",
        &Mods([stat("LifeRegen").inc(num())]),
    ),
    Binding::special(
        "^debuffs on you expire (%d+)%% faster$",
        "7a33bc29fac1b12c",
        &Mods([stat("SelfDebuffExpirationRate").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% chance for (%w*) ?damage with hits to be lucky$",
        "93b7b14a42eeee8a",
        &Mods([stat_upper("", Cap(2), "LuckyHitsChance").base(num())]),
    ),
    Binding::special(
        "^targets cursed by you have at least (%d+)%% of life reserved$",
        "2d9a5dc40912e309",
        &Mods([stat("LifeReservationPercent")
            .base(num())
            .tag(while_("Cursed"))
            .inside("EnemyModifier")]),
    ),
    Binding::special(
        "^buffs on you expire (%d+)%% slower$",
        "cff34cf1c6766e8e",
        &Mods([stat("Duration").inc(num()).tag(skill_type("Buff"))]),
    ),
    Binding::special(
        "^your curses have (%d+)%% increased effect if (%d+)%% of curse duration expired$",
        "840d227bd63be7f7",
        &Mods([stat("CurseEffect").inc(num()).tags(CURSE_EXPIRED)]),
    ),
    Binding::special(
        "^hits break (%d+)%% increased armour on targets with ailments$",
        "62f772ef2691676d",
        &Mods([stat("ArmourBreakPerHit").inc(num()).tag(ENEMY_AILING)]),
    ),
    Binding::special(
        "^enemies ignited or chilled by you have (%-%d+)%% to elemental resistances$",
        "3f9ac2db3532ad69",
        &Mods([(stat("ElementalResist").base(num())).inside_with(
            "EnemyModifier",
            &[table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("varList", Strs(&["Ignited", "Chilled"])),
            ])],
        )]),
    ),
    Binding::special(
        "^enemies in your presence have at least (%d+)%% of life reserved$",
        "e42ee551d4969186",
        &Mods([(stat("LifeReservationPercent").base(num()).tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("enemy")),
            ("var", Str("EnemyInPresence")),
        ])))
        .inside("EnemyModifier")]),
    ),
    Binding::special(
        "^your hits inflict decay, dealing (%d+) chaos damage per second for %d+ seconds$",
        "e997d9578d32bd39",
        &Mods([stat("SkillData").list(field(Table(&[
            ("key", Str("decay")),
            ("value", Param(First)),
            ("merge", Str("MAX")),
        ])))]),
    ),
    Binding::special(
        "^enemies you mark take (%d+)%% increased damage$",
        "0f5c63ddabff5e0a",
        &Mods([(stat("DamageTaken").inc(num())).inside_with(
            "EnemyModifier",
            &[table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Marked")),
            ])],
        )]),
    ),
    Binding::special(
        "^enemies you mark have (%d+)%% reduced accuracy rating$",
        "e8a6900f9c084b19",
        &Mods([(stat("Accuracy").inc(num().neg())).inside_with(
            "EnemyModifier",
            &[table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Marked")),
            ])],
        )]),
    ),
    Binding::special(
        "^you are cursed with (%D+)$",
        "3e357858c3cec846",
        &Mods([stat("ExtraCurse").list(field(Table(&[
            ("skillId", GemId(Cap(1))),
            ("level", Num(1.0)),
            ("applyToPlayer", Bool(true)),
        ])))]),
    ),
    Binding::special(
        "^nearby allies have %+(%d+)%% to critical damage bonus per (%d+) dexterity you have$",
        "5ca381c56467b279",
        &Mods([(stat("CritMultiplier").base(num())).inside_table(
            "ExtraAura",
            &[("onlyAllies", Bool(true))],
            &[table(&[
                ("type", Str("PerStat")),
                ("stat", Str("Dex")),
                ("div", ToNumber(Cap(2))),
            ])],
        )]),
    ),
    Binding::special(
        "^nearby allies have (%d+)%% increased cast speed per (%d+) intelligence you have$",
        "7f2c1159bde2053e",
        &Mods([
            (stat("Speed").inc(num()).flags(ModFlags::CAST)).inside_table(
                "ExtraAura",
                &[("onlyAllies", Bool(true))],
                &[table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("Int")),
                    ("div", ToNumber(Cap(2))),
                ])],
            ),
        ]),
    ),
    Binding::special(
        "^if you've warcried recently, you and nearby allies have (%d+)%% increased attack, cast and movement speed$",
        "7d7b667e026b3f80",
        &Mods([
            (stat("Speed").inc(num())).inside_with("ExtraAura", &[while_("UsedWarcryRecently")]),
            (stat("MovementSpeed").inc(num()))
                .inside_with("ExtraAura", &[while_("UsedWarcryRecently")]),
        ]),
    ),
    Binding::special(
        "^enemies take (%d+)%% increased elemental damage from your hits for each withered you have inflicted on them$",
        "85ba8bd182d8f5de",
        &Mods([(stat("ElementalDamageTaken")
            .inc(num())
            .tag(per("WitheredStack").limit(Num(15.0)).tag()))
        .inside("EnemyModifier")]),
    ),
    Binding::special(
        "^you take (%d+) chaos damage per second for 3 seconds on kill$",
        "a9d52d35a92ef137",
        &Mods([stat("ChaosDegen")
            .base(num())
            .tag(while_("KilledLast3Seconds"))]),
    ),
    Binding::special(
        "^(%d+)%% increased chance to inflict ailments against enemies affected by abyssal wasting$",
        "b8813c32dcb92b6b",
        &Mods([(stat("AilmentChance").inc(num())).inside_table(
            "AbyssalWastingAlsoGrants",
            &[("unscalable", Bool(true))],
            &[],
        )]),
    ),
    Binding::special(
        "^(%d+)%% increased immobilisation buildup against targets affected by abyssal wasting$",
        "d55c4615c0408bda",
        &Mods([
            (stat("EnemyImmobilisationBuildup").inc(num())).inside_table(
                "AbyssalWastingAlsoGrants",
                &[("unscalable", Bool(true))],
                &[],
            ),
        ]),
    ),
    Binding::special(
        "^inflict elemental exposure on hit, lowering total elemental resistances by (%d+)%%$",
        "b2de3ea1d980095b",
        &Mods([
            (stat("FireExposure").base(num())).inside("EnemyModifier"),
            (stat("ColdExposure").base(num())).inside("EnemyModifier"),
            (stat("LightningExposure").base(num())).inside("EnemyModifier"),
            flag("Condition:CanApplyFireExposure"),
            flag("Condition:CanApplyColdExposure"),
            flag("Condition:CanApplyLightningExposure"),
        ]),
    ),
    Binding::special(
        "^cold exposure you inflict lowers total cold resistance by an extra (%d+)%%$",
        "6b67bdf3e465617d",
        &Mods([stat("ExtraColdExposure").base(num())]),
    ),
    Binding::special(
        "^you [ac][ro][eu][ n][ct][o ][na]si?d?e?r?e?d? on low (%a+) while at (%d+)%% of maximum (%a+) or below ?i?n?s?t?e?a?d?$",
        "e0dbd7fb750ea270",
        &Mods([stat_upper("Low", Cap(1), "Percentage").base(field(Div(Cap(2), 100.0)))]),
    ),
    Binding::special(
        "^you [ac][ro][eu][ n][ct][o ][na]si?d?e?r?e?d? on full (%a+) while at (%d+)%% of maximum (%a+) or above ?i?n?s?t?e?a?d?$",
        "b94499e332807378",
        &Mods([stat_upper("Full", Cap(1), "Percentage").base(field(Div(Cap(2), 100.0)))]),
    ),
    Binding::special(
        "^require (%d+) fewer enemies to be surrounded$",
        "8c476130692b91ed",
        &Mods([stat("SurroundedMinimum").base(num().neg())]),
    ),
    Binding::special(
        "^infinite parry range$",
        "056806d80daf60a4",
        &Mods([
            stat("ParryRangeNonProj").inc(lit(f64::INFINITY)),
            stat("ParryRangeProj").inc(lit(f64::INFINITY)),
        ]),
    ),
    Binding::special(
        "^(%d+)%% of ([lm][ia][fn][ea]) leeched from targets affected by abyssal wasting is instant$",
        "8d144293dadc20db",
        &Mods([
            (stat_upper("Instant", Cap(2), "Leech").base(num())).inside_table(
                "AbyssalWastingAlsoGrants",
                &[("unscalable", Bool(true))],
                &[],
            ),
        ]),
    ),
    Binding::special(
        "^abyssal wasting also applies %-(%d+)%% to (%a+) resistance$",
        "18db3dff4e68189f",
        &abyssal_resistance,
    ),
    Binding::special(
        "^targets affected by abyssal wasting you inflict are (%a+)$",
        "c1ddef32ed8fada3",
        &abyssal_condition,
    ),
    Binding::special(
        "^(%w+) damage with hits is lucky$",
        "7e26e80ca0fdfcff",
        &lucky_hits,
    ),
    Binding::special(
        "^%+(%d+)%% chance to block attack damage if you have not blocked recently$",
        "fe1e873b3e19139a",
        &Mods([stat("BlockChance").base(num()).tag(NOT_BLOCKED_RECENTLY)]),
    ),
    Binding::special(
        "^%+(%d+)%% to off hand critical damage bonus per murderous eye jewel affecting you, up to a maximum of %+(%d+)%%$",
        "f0bddefb2fc28fbc",
        &Mods([stat("CritMultiplier").base(num()).tags(&[
            per("MurderousEyeJewel")
                .global_limit(ToNumber(Cap(2)), "TecrodGazeOffHand")
                .tag(),
            while_("OffHandAttack"),
        ])]),
    ),
    Binding::special(
        "^(%d+)%% chance to inflict cold exposure on hit with cold damage$",
        "fa3d3bfeae96e20d",
        &Mods([stat("ColdExposureChance").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased accuracy rating against enemies affected by abyssal wasting$",
        "4847f1b77258b835",
        &Mods([(stat("Accuracy").inc(num())).inside_table(
            "AbyssalWastingAlsoGrants",
            &[("unscalable", Bool(true))],
            &[],
        )]),
    ),
    Binding::special(
        "^(%d+)%% increased area of effect per power charge, up to a maximum of (%d+)%%$",
        "8a3970e4c0600500",
        &Mods([stat("AreaOfEffect").inc(num()).tag(
            per("PowerCharge")
                .global_limit(ToNumber(Cap(2)), "VastPower")
                .tag(),
        )]),
    ),
    Binding::special(
        "^(%d+)%% increased attack and cast speed if you've killed recently$",
        "317f8cceee678eb1",
        &Mods([
            (stat("Speed").inc(num()).flags(ModFlags::CAST)).tag(while_("KilledRecently")),
            (stat("Speed").inc(num()).flags(ModFlags::ATTACK)).tag(while_("KilledRecently")),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased chaos damage per (%d+) maximum mana, up to a maximum of (%d+)%%$",
        "4b40326e3d540a69",
        &Mods([stat("ChaosDamage").inc(num()).tag(table(&[
            ("type", Str("PerStat")),
            ("stat", Str("Mana")),
            ("div", ToNumber(Cap(2))),
            ("globalLimit", ToNumber(Cap(3))),
            ("globalLimitKey", Str("DarkIdeation")),
        ]))]),
    ),
    Binding::special(
        "^(%d+)%% increased defences while you have at least four linked targets$",
        "f3d448db5fb8be6d",
        &Mods([stat("Defences").inc(num()).tag(FOUR_LINKED)]),
    ),
    Binding::special(
        "^(%d+)%% increased effect of arcane surge on you per hypnotic eye jewel affecting you, up to a maximum of (%d+)%%$",
        "b2544e446824b3f1",
        &Mods([stat("ArcaneSurgeEffect").inc(num()).tag(
            per("HypnoticEyeJewel")
                .global_limit(ToNumber(Cap(2)), "KurgalGaze")
                .tag(),
        )]),
    ),
    Binding::special(
        "^(%d+)%% increased effect of non%-curse auras from your skills on enemies$",
        "31191b81a91b08c4",
        &Mods([
            stat("DebuffEffect").inc(num()).tags(&[
                skill_type("Aura"),
                table(&[
                    ("type", Str("SkillType")),
                    ("skillType", SkillType("AppliesCurse")),
                    ("neg", Bool(true)),
                ]),
            ]),
            stat("AuraEffect").inc(num()).tag(DEATH_AURA),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased main hand critical hit chance per murderous eye jewel affecting you, up to a maximum of (%d+)%%$",
        "058e4f22851d2288",
        &Mods([stat("CritChance").inc(num()).tags(&[
            per("MurderousEyeJewel")
                .global_limit(ToNumber(Cap(2)), "TecrodGazeMainHand")
                .tag(),
            while_("MainHandAttack"),
        ])]),
    ),
    Binding::special(
        "^(%d+)%% increased movement speed while on full life$",
        "4a2f0b38cfb89a48",
        &Mods([stat("MovementSpeed").inc(num()).tag(while_("FullLife"))]),
    ),
    Binding::special(
        "^(%d+)%% increased movement speed while you have at least two linked targets$",
        "9fcb5cc8df6e3cd6",
        &Mods([stat("MovementSpeed").inc(num()).tag(TWO_LINKED)]),
    ),
    Binding::special(
        "^(%d+)%% more maximum life if you have at least (%d+) life masteries allocated$",
        "2d6677989d703d64",
        &Mods([stat("Life").more(num()).tag(table(&[
            ("type", Str("MultiplierThreshold")),
            ("var", Str("AllocatedLifeMastery")),
            ("threshold", ToNumber(Cap(2))),
        ]))]),
    ),
    Binding::special(
        "^([%+%-]%d+) to maximum number of eaten souls$",
        "92377765dd4538f1",
        &Mods([stat("SoulEaterMax").base(num())]),
    ),
    Binding::special(
        "^([%+%-][%d%.]+) seconds to avian's flight duration$",
        "f783a18f889b212f",
        &Mods([stat("SecondaryDuration").base(num()).tag(AVIAN)]),
    ),
    Binding::special(
        "^([%+%-][%d%.]+) seconds to avian's might duration$",
        "ffa05d10a4717d85",
        &Mods([stat("PrimaryDuration").base(num()).tag(AVIAN)]),
    ),
    Binding::special(
        "^([%+%-][%d%.]+) seconds to cat's agility duration$",
        "61c4ca5047a5880b",
        &Mods([stat("SecondaryDuration").base(num()).tag(CAT)]),
    ),
    Binding::special(
        "^([%+%-][%d%.]+) seconds to cat's stealth duration$",
        "2582e9530a55c710",
        &Mods([stat("PrimaryDuration").base(num()).tag(CAT)]),
    ),
    Binding::special(
        "^([%a%s]+) has (%d+)%% increased effect$",
        "246b84aac3a12033",
        &Mods([stat("BuffEffect").inc(cap(2)).tag(table(&[
            ("type", Str("SkillId")),
            ("skillId", GemId(Cap(1))),
        ]))]),
    ),
    Binding::special(
        "^([%d%.]+)%% of evasion rating is regenerated as life per second while focus?sed$",
        "9d4a332ecb2ef330",
        &Mods([stat("LifeRegen").base(lit(1.0)).tags(&[
            table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("Evasion")),
                ("percent", Param(First)),
            ]),
            while_("Focused"),
        ])]),
    ),
    Binding::special(
        "^(physical|fire|cold|lightning|chaos) damage with hits is lucky$",
        "d3a3ae618404dc87",
        &Mods([stat_upper("", Cap(1), "LuckyHitsChance").base(lit(100.0))]),
    ),
    Binding::special(
        "^and nearby allies regenerate (%d+) life per second$",
        "15c109b9bb959920",
        &Mods([(stat("LifeRegen").base(num()))
            .inside_with("ExtraAura", &[while_("KilledPoisonedLast2Seconds")])]),
    ),
    Binding::special(
        "^aura buffs from skills have (%d+)%% increased effect on you for each herald affecting you$",
        "3e3afe696777cc1e",
        &Mods([stat("SkillAuraEffectOnSelf")
            .inc(num())
            .tag(per("Herald").tag())]),
    ),
    Binding::special(
        "^aura buffs from skills have (%d+)%% increased effect on you for each herald affecting you, up to (%d+)%%$",
        "b032427d6155f846",
        &Mods([stat("SkillAuraEffectOnSelf")
            .inc(num())
            .tag(PER_HERALD_UP_TO)]),
    ),
    Binding::special(
        "^auras from your skills have (%d+)%% increased effect on you for each herald affecting you, up to (%d+)%%$",
        "9a47b70af11d020c",
        &Mods([stat("SkillAuraEffectOnSelf")
            .inc(num())
            .tag(PER_HERALD_UP_TO)]),
    ),
    Binding::special(
        "^break (%d+)%% increased armour on enemies affected by ailments$",
        "a553dc32ebadef01",
        &Mods([stat("ArmourBreakPerHit").inc(num()).tag(ENEMY_AILING)]),
    ),
    Binding::special(
        "^cold exposure you inflict applies an extra (%-?%d+)%% to cold resistance$",
        "0fdcde6da61675cc",
        &Mods([stat("ExtraColdExposure").base(num().neg())]),
    ),
    Binding::special(
        "^cold skills have a (%d+)%% chance to apply cold exposure on hit$",
        "b713a16a1656975a",
        &Mods([stat("ColdExposureChance").base(num())]),
    ),
    Binding::special(
        "^consecrated ground you create while affected by zealotry causes enemies to take (%d+)%% increased damage$",
        "211fc77e71322d85",
        &Mods([
            (stat("DamageTakenConsecratedGround").inc(num())).inside_with(
                "EnemyModifier",
                &[ON_CONSECRATED_GROUND, while_("AffectedByZealotry")],
            ),
        ]),
    ),
    Binding::special(
        "^counterattacks have a (%d+)%% chance to debilitate on hit for (%d+) seconds?$",
        "85c3a4a9e0e1c087",
        &Mods([stat("DebilitateChance").base(num())]),
    ),
    Binding::special(
        "^curses on enemies in your chilling areas have (%d+)%% increased effect$",
        "dbe87213f8cf5bac",
        &Mods([stat("CurseEffect").inc(num()).tag(IN_CHILLING_AREA)]),
    ),
    Binding::special(
        "^enemies cursed by you have malediction if (%d+)%% of curse duration expired$",
        "abeed417cd7cb3fc",
        &Mods([flag("HasMalediction")
            .tags(&[
                table(&[
                    ("type", Str("MultiplierThreshold")),
                    ("var", Str("CurseExpired")),
                    ("threshold", ToNumber(First)),
                ]),
                table(&[("type", Str("ActorCondition")), ("var", Str("Cursed"))]),
            ])
            .inside("EnemyModifier")]),
    ),
    Binding::special(
        "^enemies in your chilling areas take (%d+)%% increased lightning damage$",
        "40eb283e4cd19ad1",
        &Mods([(stat("LightningDamageTaken").inc(num()))
            .inside_with("EnemyModifier", &[IN_CHILLING_AREA])]),
    ),
    Binding::special(
        "^enemies maimed by you take (%d+)%% increased damage over time$",
        "18a9fb8f71331467",
        &Mods([(stat("DamageTakenOverTime").inc(num())).inside_with("EnemyModifier", &[MAIMED])]),
    ),
    Binding::special(
        "^enemies taunted by your warcries take (%d+)%% increased damage$",
        "21a9ce6dbe0c4804",
        &Mods([(stat("DamageTaken").inc(num()).tag(while_("Taunted")))
            .inside_with("EnemyModifier", &[while_("UsedWarcryRecently")])]),
    ),
    Binding::special(
        "^enemies you apply incision to take (%d+)%% increased physical damage per incision$",
        "cb53eacf989fd665",
        &Mods([(stat("PhysicalDamageTaken")
            .inc(num())
            .tag(per("IncisionStack").tag()))
        .inside("EnemyModifier")]),
    ),
    Binding::special(
        "^exposure you inflict applies at least (%-%d+)%% to the affected resistance$",
        "fff348d2b56eb743",
        &Mods([stat("ExposureMin").override_(num().neg())]),
    ),
    Binding::special(
        "^fire exposure you inflict applies an extra (%-?%d+)%% to fire resistance$",
        "9c56d6a464951605",
        &Mods([stat("ExtraFireExposure").base(num().neg())]),
    ),
    Binding::special(
        "^fire exposure you inflict lowers total fire resistance by an extra (%d+)%%$",
        "e1c699527de2daaf",
        &Mods([stat("ExtraFireExposure").base(num())]),
    ),
    Binding::special(
        "^fire skills have a (%d+)%% chance to apply fire exposure on hit$",
        "0b8e1a562eac92de",
        &Mods([stat("FireExposureChance").base(num())]),
    ),
    Binding::special(
        "^gain arcane surge after spending a total of (%d+) life$",
        "ef1424a4ff25d78c",
        &Mods([flag("Condition:ArcaneSurge").inside_with(
            "ExtraAura",
            &[table(&[
                ("type", Str("MultiplierThreshold")),
                ("var", Str("LifeSpentRecently")),
                ("threshold", Param(First)),
            ])],
        )]),
    ),
    Binding::special(
        "^gain arcane surge after spending a total of (%d+) mana$",
        "02e03b1e9a133f2b",
        &Mods([flag("Condition:ArcaneSurge").inside_with(
            "ExtraAura",
            &[table(&[
                ("type", Str("MultiplierThreshold")),
                ("var", Str("ManaSpentRecently")),
                ("threshold", Param(First)),
            ])],
        )]),
    ),
    Binding::special(
        "^if you consumed a corpse recently, you and nearby allies regenerate (%d+)%% of life per second$",
        "57c54a77045235ba",
        &Mods([(stat("LifeRegenPercent").base(num()))
            .inside_with("ExtraAura", &[while_("ConsumedCorpseRecently")])]),
    ),
    Binding::special(
        "^if you have blocked recently, you and nearby allies regenerate (%d+)%% of life per second$",
        "08b3fd3788559db4",
        &Mods([(stat("LifeRegenPercent").base(num()))
            .inside_with("ExtraAura", &[while_("BlockedRecently")])]),
    ),
    Binding::special(
        "^inflict (%w+) exposure on hit, applying %-(%d+)%% to (%w+) resistance$",
        "53d7ca240a5e3e83",
        &Mods([
            (stat_upper("", Cap(1), "ExposureChance").base(lit(100.0))).tag(while_("Effective")),
            (stat_upper("", Cap(3), "Exposure").base(cap(2)))
                .inside_with("EnemyModifier", &[while_("Effective")]),
        ]),
    ),
    Binding::special(
        "^inflict decay on enemies you curse with hex or mark skills, dealing (%d+) chaos damage per second for %d+ seconds$",
        "753e6fd1cd656f25",
        &CURSED_DECAY,
    ),
    Binding::special(
        "^inflict decay on enemies you curse with hex skills, dealing (%d+) chaos damage per second for %d+ seconds$",
        "077b91b0f14f9a4f",
        &CURSED_DECAY,
    ),
    Binding::special(
        "^inflict withered for (%d+) seconds on hit if you've cast (.-) in the past (%d+) seconds$",
        "01dc1bbc3b53fe72",
        &Mods([flag("Condition:CanWither").tag(SELF_CAST)]),
    ),
    Binding::special(
        "^lightning exposure you inflict applies an extra (%-?%d+)%% to lightning resistance$",
        "318f0aa0d3a60b3f",
        &Mods([stat("ExtraLightningExposure").base(num().neg())]),
    ),
    Binding::special(
        "^lightning exposure you inflict lowers total lightning resistance by an extra (%d+)%%$",
        "70b0a6065ecb122e",
        &Mods([stat("ExtraLightningExposure").base(num())]),
    ),
    Binding::special(
        "^lightning skills have a (%d+)%% chance to apply lightning exposure on hit$",
        "40655dc2ab3b0f9e",
        &Mods([stat("LightningExposureChance").base(num())]),
    ),
    Binding::special(
        "^link skills have (%d+)%% increased buff effect if you have linked to a target recently$",
        "cbc51ca6e60d2df9",
        &Mods([stat("BuffEffect")
            .inc(num())
            .tags(&[skill_type("Link"), while_("LinkedRecently")])]),
    ),
    Binding::special(
        "^maximum (%d+) eaten souls$",
        "122912904e607243",
        &Mods([stat("SoulEaterMax").override_(num())]),
    ),
    Binding::special(
        "^minions have %+(%d+)%% to damage over time multiplier per ghastly eye jewel affecting you, up to a maximum of %+(%d+)%%$",
        "377a93c88a5abd28",
        &Mods([(stat("DotMultiplier").base(num()).tag(
            per("GhastlyEyeJewel")
                .actor("parent")
                .global_limit(ToNumber(Cap(2)), "AmanamuGaze")
                .tag(),
        ))
        .inside("MinionModifier")]),
    ),
    Binding::special(
        "^nearby allies have (%d+)%% increased defences per (%d+) strength you have$",
        "bc2a96d17433010f",
        &Mods([(stat("Defences").inc(num())).inside_table(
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
        "^nearby enemies have (%-%d+)%% to all resistances$",
        "8ee4baf2a0d81c33",
        &Mods([
            stat("ElementalResist").base(num()).inside("EnemyModifier"),
            stat("ChaosResist").base(num()).inside("EnemyModifier"),
        ]),
    ),
    Binding::special(
        "^nearby enemies have an additional (%d+)%% chance to receive a critical hit$",
        "49907b0ca9cccac5",
        &Mods([stat("SelfExtraCritChance")
            .base(num())
            .inside("EnemyModifier")]),
    ),
    Binding::special(
        "^non%-aura hexes expire upon reaching (%d+)%% of base effect non%-aura hexes gain (%d+)%% increased effect per second$",
        "9592b43df0578dcc",
        &Mods([stat("CurseEffect").inc(field(ToNumber(Cap(2)))).tags(&[
            per("CurseDurationExpired")
                .actor("enemy")
                .limit(ToNumber(First))
                .limit_total()
                .tag(),
            table(&[
                ("type", Str("SkillType")),
                ("skillType", SkillType("Aura")),
                ("neg", Bool(true)),
            ]),
            skill_type("Hex"),
        ])]),
    ),
    Binding::special(
        "^regenerate (%d+) life over 1 second for each spell you cast$",
        "4bfee2fb24455623",
        &Mods([stat("LifeRegen")
            .base(num())
            .tag(while_("CastLast1Seconds"))]),
    ),
    Binding::special(
        "^regenerate (%d+) life per second for each (%d+)%% uncapped fire resistance$",
        "46fcb0f92c023b79",
        &Mods([stat("LifeRegen").base(num()).tag(table(&[
            ("type", Str("PerStat")),
            ("stat", Str("FireResistTotal")),
            ("div", Over(1.0, Cap(2))),
        ]))]),
    ),
    Binding::special(
        "^regenerate (%d+)%% life over one second when hit while sane$",
        "6910c1d662b7a1e6",
        &Mods([stat("LifeRegenPercent").base(num()).tags(&[
            table(&[
                ("type", Str("Condition")),
                ("var", Str("Insane")),
                ("neg", Bool(true)),
            ]),
            while_("BeenHitRecently"),
        ])]),
    ),
    Binding::special(
        "^regenerate (%d+)%% of life per second for each different ailment affecting you$",
        "ad1a971a81249ed5",
        &Mods([
            stat("LifeRegenPercent").base(num()).tag(while_("Bleeding")),
            stat("LifeRegenPercent").base(num()).tag(while_("Ignited")),
            stat("LifeRegenPercent").base(num()).tag(while_("Scorched")),
            stat("LifeRegenPercent").base(num()).tag(while_("Chilled")),
            stat("LifeRegenPercent").base(num()).tag(while_("Frozen")),
            stat("LifeRegenPercent").base(num()).tag(while_("Brittle")),
            stat("LifeRegenPercent").base(num()).tag(while_("Shocked")),
            stat("LifeRegenPercent").base(num()).tag(while_("Sapped")),
            stat("LifeRegenPercent").base(num()).tag(while_("Poisoned")),
        ]),
    ),
    Binding::special(
        "^retaliation skills debilitate enemies for (%d+) seconds on hit$",
        "c4d5cbddf537c099",
        &Mods([stat("DebilitateChance").base(lit(100.0))]),
    ),
    Binding::special(
        "^temporal chains has (%d+)%% reduced effect on you$",
        "4b9779dea7a631b7",
        &Mods([stat("CurseEffectOnSelf")
            .inc(num().neg())
            .tag(TEMPORAL_CHAINS)]),
    ),
    Binding::special(
        "^warcries count as having (%d+) additional nearby enemies$",
        "da79c8acf85375a0",
        &Mods([stat("Multiplier:WarcryNearbyEnemies").base(num())]),
    ),
    Binding::special(
        "^warcries grant arcane surge to you and allies, with (%d+)%% increased effect per (%d+) power, up to (%d+)%%$",
        "5619f7daa587fa25",
        &Mods([
            flag("Condition:ArcaneSurge").inside_with("ExtraAura", &[while_("UsedWarcryRecently")]),
            stat("ArcaneSurgeEffect").inc(num()).tags(&[
                table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("WarcryPower")),
                    ("div", ToNumber(Cap(2))),
                    ("globalLimit", ToNumber(Cap(3))),
                    ("globalLimitKey", Str("Brinerot Flag")),
                ]),
                while_("UsedWarcryRecently"),
            ]),
        ]),
    ),
    Binding::special(
        "^while a pinnacle atlas boss is in your presence, inflict (%w+) exposure on hit, applying %-(%d+)%% to (%w+) resistance$",
        "457505b289665895",
        &Mods([
            (stat_upper("", Cap(1), "ExposureChance").base(lit(100.0)))
                .tags(&[PINNACLE_BOSS, while_("Effective")]),
            (stat_upper("", Cap(3), "Exposure")
                .base(cap(2))
                .tag(while_("PinnacleBoss")))
            .inside_with("EnemyModifier", &[while_("Effective")]),
        ]),
    ),
    Binding::special(
        "^while a unique enemy is in your presence, inflict (%w+) exposure on hit, applying %-(%d+)%% to (%w+) resistance$",
        "01ac30861b0f6156",
        &Mods([
            (stat_upper("", Cap(1), "ExposureChance").base(lit(100.0)))
                .tags(&[RARE_OR_UNIQUE, while_("Effective")]),
            (stat_upper("", Cap(3), "Exposure")
                .base(cap(2))
                .tag(while_("RareOrUnique")))
            .inside_with("EnemyModifier", &[while_("Effective")]),
        ]),
    ),
    Binding::special(
        "^you are cursed with level (%d+) (%D+)$",
        "4b0ade262fee4b4b",
        &Mods([stat("ExtraCurse").list(field(Table(&[
            ("skillId", GemId(Cap(2))),
            ("level", Param(First)),
            ("applyToPlayer", Bool(true)),
        ])))]),
    ),
    Binding::special(
        "^your curses have (%d+)%% increased magnitudes if (%d+)%% of curse duration expired$",
        "b70624a0551e12f4",
        &Mods([stat("Magnitude").inc(num()).tags(CURSE_EXPIRED)]),
    ),
    Binding::special(
        "^every (%d+) seconds, regenerate energy shield equal to (%d+)%% of evasion rating over (%d+) second$",
        "e28a66c04c22290f",
        &Mods([
            stat("EnergyShieldRegen")
                .base(lit(1.0))
                .tags(&[BURST_FULL, OF_EVASION]),
            stat("EnergyShieldRegen")
                .base(field(OverTimes(1.0, First, Cap(3))))
                .tags(&[BURST_AVG, OF_EVASION]),
        ]),
    ),
    Binding::special(
        "^every (%d+) seconds, regenerate life equal to (%d+)%% of armour and evasion rating over (%d+) second$",
        "03445a30599f7e58",
        &Mods([
            stat("LifeRegen")
                .base(lit(1.0))
                .tags(&[BURST_FULL, OF_ARMOUR]),
            stat("LifeRegen")
                .base(field(OverTimes(1.0, First, Cap(3))))
                .tags(&[BURST_AVG, OF_ARMOUR]),
            stat("LifeRegen")
                .base(lit(1.0))
                .tags(&[BURST_FULL, OF_EVASION]),
            stat("LifeRegen")
                .base(field(OverTimes(1.0, First, Cap(3))))
                .tags(&[BURST_AVG, OF_EVASION]),
        ]),
    ),
    Binding::special(
        "^i?n?f?l?i?c?t? ?(%a-) exposure on hit if you've cast (.-) in the past (%d+) seconds$",
        "58c5c27f4a3b5b5f",
        &Mods([(stat_upper("", Cap(1), "Exposure").base(lit(20.0)))
            .inside_with("EnemyModifier", &[SELF_CAST, while_("Effective")])
            .wrapper_flags(ModFlags::HIT)]),
    ),
    Binding::special(
        "^you are cursed with (%D+), with (%d+)%% increased effect$",
        "bace8dbf0b15be33",
        &Mods([
            stat("ExtraCurse").list(field(Table(&[
                ("skillId", GemId(Cap(1))),
                ("level", Num(1.0)),
                ("applyToPlayer", Bool(true)),
            ]))),
            stat("CurseEffectOnSelf")
                .inc(field(ToNumber(Cap(2))))
                .tag(table(&[
                    ("type", Str("SkillName")),
                    ("skillName", Title(Cap(1))),
                ])),
        ]),
    ),
];

/// `{ type = "ActorCondition", actor = "enemy", var = var }` for each `var`.
const fn enemy(var: Field) -> [(&'static str, Field); 3] {
    [
        ("type", Str("ActorCondition")),
        ("actor", Str("enemy")),
        ("var", var),
    ]
}

/// `{ type = "Condition", var = "LifeRegenBurstFull" }`.
const BURST_FULL: TagLit = while_("LifeRegenBurstFull");

/// `{ type = "Condition", var = "LifeRegenBurstAvg" }`.
const BURST_AVG: TagLit = while_("LifeRegenBurstAvg");

/// `{ type = "PercentStat", stat = "Armour", percent = percent }`.
const OF_ARMOUR: TagLit = table(&[
    ("type", Str("PercentStat")),
    ("stat", Str("Armour")),
    ("percent", Param(Cap(2))),
]);

/// `{ type = "PercentStat", stat = "Evasion", percent = percent }`.
const OF_EVASION: TagLit = table(&[
    ("type", Str("PercentStat")),
    ("stat", Str("Evasion")),
    ("percent", Param(Cap(2))),
]);

/// `{ type = "Condition", var = "SelfCast" .. curse:gsub(…) }`, the curse camel-cased.
const SELF_CAST: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Concat(&[Str("SelfCast"), Camel(Cap(2))])),
]);

/// `{ type = "Condition", var = "BlockedRecently", neg = true }`.
const NOT_BLOCKED_RECENTLY: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("BlockedRecently")),
    ("neg", Bool(true)),
]);

/// `{ type = "MultiplierThreshold", var = "LinkedTargets", threshold = 4 }`.
const FOUR_LINKED: TagLit = table(&[
    ("type", Str("MultiplierThreshold")),
    ("var", Str("LinkedTargets")),
    ("threshold", Num(4.0)),
]);

/// `{ type = "MultiplierThreshold", var = "LinkedTargets", threshold = 2 }`.
const TWO_LINKED: TagLit = table(&[
    ("type", Str("MultiplierThreshold")),
    ("var", Str("LinkedTargets")),
    ("threshold", Num(2.0)),
]);

/// `{ type = "SkillName", skillName = "Aspect of the Avian" }`.
const AVIAN: TagLit = table(&[
    ("type", Str("SkillName")),
    ("skillName", Str("Aspect of the Avian")),
]);

/// `{ type = "SkillName", skillName = "Aspect of the Cat" }`.
const CAT: TagLit = table(&[
    ("type", Str("SkillName")),
    ("skillName", Str("Aspect of the Cat")),
]);

/// `{ type = "SkillName", skillName = "Death Aura" }`.
const DEATH_AURA: TagLit = table(&[("type", Str("SkillName")), ("skillName", Str("Death Aura"))]);

/// `{ type = "SkillName", skillName = "Temporal Chains" }`.
const TEMPORAL_CHAINS: TagLit = table(&[
    ("type", Str("SkillName")),
    ("skillName", Str("Temporal Chains")),
]);

/// `{ type = "Multiplier", var = "Herald", globalLimit = tonumber(limit), globalLimitKey =
/// "PurposefulHarbinger" }`.
const PER_HERALD_UP_TO: TagLit = per("Herald")
    .global_limit(ToNumber(Cap(2)), "PurposefulHarbinger")
    .tag();

/// The ailments of `break (%d+)%% increased armour on enemies affected by ailments`.
const ENEMY_AILING: TagLit = table(&[
    ("type", Str("ActorCondition")),
    ("actor", Str("enemy")),
    (
        "varList",
        Strs(&[
            "Frozen",
            "Chilled",
            "Shocked",
            "Electrocuted",
            "Ignited",
            "Poisoned",
            "Bleeding",
        ]),
    ),
]);

/// The enemy is on consecrated ground.
const ON_CONSECRATED_GROUND: TagLit = table(&enemy(Str("OnConsecratedGround")));

/// The enemy is maimed.
const MAIMED: TagLit = table(&enemy(Str("Maimed")));

/// The enemy is in a chilling area.
const IN_CHILLING_AREA: TagLit = table(&enemy(Str("InChillingArea")));

/// The enemy is a pinnacle boss.
const PINNACLE_BOSS: TagLit = table(&enemy(Str("PinnacleBoss")));

/// The enemy is rare or unique.
const RARE_OR_UNIQUE: TagLit = table(&enemy(Str("RareOrUnique")));

/// The tags of the curse-duration specials.
const CURSE_EXPIRED: &[TagLit] = &[
    table(&[
        ("type", Str("MultiplierThreshold")),
        ("actor", Str("enemy")),
        ("var", Str("CurseExpired")),
        ("threshold", ToNumber(Cap(2))),
    ]),
    skill_type("AppliesCurse"),
];

/// `{ mod("SkillData", "LIST", { key = "decay", value = num, merge = "MAX" }, { type =
/// "ActorCondition", actor = "enemy", var = "Cursed" }) }`.
static CURSED_DECAY: Mods<1> = Mods([stat("SkillData")
    .list(field(Table(&[
        ("key", Str("decay")),
        ("value", Param(First)),
        ("merge", Str("MAX")),
    ])))
    .tag(table(&enemy(Str("Cursed"))))]);

/// No mods: a function that returns `nil`.
const NIL: ParseResult = ParseResult {
    mods: None,
    extra: None,
};

/// `function(n, _, res)`: `{ mod("AbyssalWastingAlsoGrants", "LIST", { mod =
/// mod(dmgTypes[res] .. "Resist", "BASE", -n), applyToEnemy = true }) }`, `nil` for a `res`
/// `dmgTypes` lacks.
fn abyssal_resistance(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let damage_type = match args.cap(2) {
        Arg::Text(res) => str::from_utf8(res)
            .ok()
            .and_then(|res| cx.tables.damage_types.get(res)),
        Arg::Number(_) | Arg::Nil => None,
    };
    let Some(damage_type) = damage_type else {
        return Ok(NIL);
    };
    let Arg::Number(n) = args.first() else {
        return Err(HandlerError::Lua);
    };
    let resist = Modifier {
        name: ModName::intern(&format!("{damage_type}Resist"), cx.budget)?,
        kind: ModKind::Base,
        value: ModValue::Number(-n),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
        hidden_tags: HiddenTags::default(),
    };
    let mut grant = fields([("applyToEnemy", Some(ModValue::Bool(true)))])?;
    grant.set_nested_mod(Some(resist));
    let grants = list_mod("AbyssalWastingAlsoGrants", grant, Box::default(), cx)?;
    Ok(ParseResult {
        mods: Some(vec![grants]),
        extra: None,
    })
}

/// The conditions of `targets affected by abyssal wasting you inflict are (%a+)`, by capture.
static IMPLIED: [(&[u8], Mods<1>); 3] = [
    (
        b"debilitated",
        implies(&[("condition", Str("Debilitated")), ON_ENEMY]),
    ),
    (
        b"hindered",
        implies(&[("condition", Str("Hindered")), ON_ENEMY]),
    ),
    (
        b"blinded",
        implies(&[("condition", Str("Blinded")), ON_ENEMY]),
    ),
];

/// `applyToEnemy = true`.
const ON_ENEMY: (&str, Field) = ("applyToEnemy", Bool(true));

/// `{ mod("AbyssalWastingImpliesCondition", "LIST", fields) }`.
const fn implies(fields: TagTable) -> Mods<1> {
    Mods([stat("AbyssalWastingImpliesCondition").list(field(Table(fields)))])
}

/// `function(_, cond)`: the [`IMPLIED`] condition of `cond`, `nil` for any other.
fn abyssal_condition(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let implied = (IMPLIED.iter()).find(|(cond, _)| args.cap(1) == Arg::Text(cond));
    implied.map_or(Ok(NIL), |(_, mods)| mods.apply(args, cx))
}

/// `function(_, damageType)`: `{ mod(firstToUpper(damageType) .. "LuckyHitsChance", "BASE",
/// 100) }` for the five damage types, `nil` for any other.
fn lucky_hits(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let Arg::Text(damage_type) = args.cap(1) else {
        return Err(HandlerError::Lua);
    };
    let mut upper = damage_type.to_vec();
    if let Some(first) = upper.first_mut() {
        first.make_ascii_uppercase();
    }
    let valid: [&[u8]; 5] = [b"Physical", b"Fire", b"Cold", b"Lightning", b"Chaos"];
    if !valid.contains(&&*upper) {
        return Ok(NIL);
    }
    Mods([stat_upper("", Cap(1), "LuckyHitsChance").base(lit(100.0))]).apply(args, cx)
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::canon::{self, CanonValue};

    use super::*;
    use crate::handlers::{GemData, bound_special};
    use crate::scan::Captured;
    use crate::testing::{committed_files, load};

    /// The answer of `handler` for `captures`, against the committed tables.
    fn call(handler: &dyn SpecialHandler, captures: &[&str]) -> Option<Vec<Modifier>> {
        let (_, tables) = load(&committed_files());
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures: Vec<_> = (captures.iter())
            .map(|text| Captured::Text(text.as_bytes().into()))
            .collect();
        handler
            .apply(&Args::special(&captures), &mut cx)
            .unwrap()
            .mods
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
    fn abyssal_handlers_name_a_known_type_or_condition_and_answer_nil_otherwise() {
        let resist = call(&abyssal_resistance, &["13", "lightning"]);
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"AbyssalWastingAlsoGrants",
            "type":"LIST","value":{"applyToEnemy":true,"mod":{"flags":0,"keywordFlags":0,
            "name":"LightningResist","type":"BASE","value":-13}}}]"#,
        );
        assert_eq!(resist, want);
        assert_eq!(call(&abyssal_resistance, &["13", "elemental"]), None);
        let blinded = call(&abyssal_condition, &["blinded"]);
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"AbyssalWastingImpliesCondition",
            "type":"LIST","value":{"applyToEnemy":true,"condition":"Blinded"}}]"#,
        );
        assert_eq!(blinded, want);
        assert_eq!(call(&abyssal_condition, &["frozen"]), None);
    }

    #[test]
    fn low_and_full_name_the_first_resource_and_scale_the_percentage() {
        let full = call(
            bound_special(BINDINGS, "on full ("),
            &["life", "90", "mana"],
        );
        let want = pob(r#"[{"flags":0,"keywordFlags":0,"name":"FullLifePercentage",
            "type":"BASE","value":0.9}]"#);
        assert_eq!(full, want);
        let low = call(bound_special(BINDINGS, "on low ("), &["mana", "35", "life"]);
        let want = pob(r#"[{"flags":0,"keywordFlags":0,"name":"LowManaPercentage",
            "type":"BASE","value":0.35}]"#);
        assert_eq!(low, want);
    }

    #[test]
    fn lucky_hits_take_the_five_damage_types_only() {
        let fire = call(&lucky_hits, &["fire"]);
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"FireLuckyHitsChance",
            "type":"BASE","value":100}]"#,
        );
        assert_eq!(fire, want);
        for other in ["elemental", "fIRE", ""] {
            assert_eq!(call(&lucky_hits, &[other]), None, "{other}");
        }
    }
}
