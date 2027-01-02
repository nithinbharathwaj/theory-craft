//! The "Projectiles" to "Defences" sections of `specialModList`
//! (design note 0007 §7.4, M2-22).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 5082, 5087, 5089, 5094, 5095,
// 5099, 5102, 5115, 5116, 5146, 5158, 5162, 5166, 5168, 5169, 5170, 5175, 5181, 5184, 5240, 5242,
// 5243, 5245, 5255, 5256, 5260, 5262, 5263, 5266, 5270, 5284, 5295, 5308, 5309, 5313, 5315, 5319,
// 5323, 5338, 5396, 5525, 5532, 5543, 5555, 5620, 5634, 5635, 5636, 5637, 5639) @ 60e8e7c4

use tc_core::ParseResult;
use tc_core::model::{KeywordFlags, ModFlags};

use super::combinators::Field::{Arg, Bool, ConditionVar, List, Num, Str, Upper};
use super::combinators::Source::{Cap, First};
use super::combinators::{Mods, flag, lit, num, skill_type, stat, stat_upper, table, while_};
use super::{Arg as Param, Args, Binding, HandlerCx, HandlerError, SpecialHandler};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^%+(%d+)%% surpassing chance to fire an additional projectile$",
        "664a8d74a5e98b8c",
        &Mods([stat("SurpassingProjectileChance").base(num())]),
    ),
    Binding::special(
        "^arrows gain critical damage bonus as they travel farther, up to (%d+)%% increased critical damage bonus after 7 metres$",
        "64df259d5bca8505",
        &Mods([stat("CritMultiplier")
            .inc(num())
            .keyword(KeywordFlags::ARROW)
            .tag(table(&[
                ("type", Str("DistanceRamp")),
                (
                    "ramp",
                    List(&[List(&[Num(35.0), Num(0.0)]), List(&[Num(70.0), Num(1.0)])]),
                ),
            ]))]),
    ),
    Binding::special(
        "^(%d+)%% increased bonuses gained from equipped quiver$",
        "84737ad14ab22e96",
        &Mods([stat("EffectOfBonusesFromQuiver").inc(num())]),
    ),
    Binding::special(
        "^(%d+)%% less bonuses gained from equipped wand$",
        "5cc65a4e2d0a036f",
        &Mods([stat("EffectOfBonusesFromWand").more(num().neg())]),
    ),
    Binding::special(
        "^(%d+)%% reduced bonuses gained from equipped focus$",
        "1a6705b76909b3da",
        &Mods([stat("EffectOfBonusesFromFocus").inc(num().neg())]),
    ),
    Binding::special(
        "^gain (%d+) life on dealing an opening blow$",
        "822a45fcc48e9695",
        &Mods([stat("LifeOnHit")
            .base(num())
            .flags(ModFlags::HIT)
            .tag(while_("OpeningBlow"))]),
    ),
    Binding::special(
        "^recover (%d+) life when you block$",
        "3985c003a166deb6",
        &Mods([stat("LifeOnBlock").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased maximum life, mana and energy shield$",
        "2c166c681616c95c",
        &Mods([
            stat("Life").inc(num()),
            stat("Mana").inc(num()),
            stat("EnergyShield").inc(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% of damage from hits is taken from your nearest totem's life before you$",
        "1e798b939b54677b",
        &Mods([stat("TakenFromTotemsBeforeYou")
            .base(num())
            .tag(while_("HaveTotem"))]),
    ),
    Binding::special(
        "^(%d+)%% of damage from hits is taken from your damageable companion's life before you$",
        "a2a5ed0e370af29c",
        &Mods([stat("TakenFromCompanionBeforeYou").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% chance for spell skills to fire 2 additional projectiles$",
        "a72d3cd77b7b45b7",
        &Mods([stat("TwoAdditionalProjectilesChance")
            .base(num())
            .flags(ModFlags::SPELL)]),
    ),
    Binding::special(
        "^recover (%d+)%% of ?m?a?x?i?m?u?m? life on kill$",
        "385866491ad9513b",
        &Mods([stat("LifeOnKill").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Life")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^recover (%d+)%% of ?m?a?x?i?m?u?m? mana on kill$",
        "176746f1c3a94ac8",
        &Mods([stat("ManaOnKill").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Mana")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^add (%d+)%% of maximum energy shield to your (%a+) threshold$",
        "a406418f19401f6a",
        &energy_shield_threshold,
    ),
    Binding::special(
        "^gain additional stun threshold equal to (%d+)%% of (i?t?e?m? ?)armour on equipped armour items$",
        "7f90d23c4e7dfdb6",
        &Mods([
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnHelmet")),
                ("percent", Arg(First)),
            ])),
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnGloves")),
                ("percent", Arg(First)),
            ])),
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnBoots")),
                ("percent", Arg(First)),
            ])),
            stat("StunThreshold").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("ArmourOnBody Armour")),
                ("percent", Arg(First)),
            ])),
        ]),
    ),
    Binding::special(
        "^stun threshold is based on (%d+)%% of your energy shield instead of life$",
        "44dd8f90eb6ccd5e",
        &Mods([
            flag("StunThresholdBasedOnEnergyShieldInsteadOfLife"),
            stat("StunThresholdEnergyShieldPercent").base(num()),
        ]),
    ),
    Binding::special(
        "^loads? (%d+) additional bolts?$",
        "cd714600294f9c7e",
        &Mods([stat("CrossbowBoltCount")
            .base(num())
            .flags(ModFlags::CROSSBOW)
            .tag(skill_type("CrossbowSkill"))]),
    ),
    Binding::special(
        "^grenades have (%d+)%% chance to activate a second time$",
        "150686cf18fcf37a",
        &Mods([stat("GrenadeActivateTwice")
            .base(num())
            .tag(skill_type("Grenade"))]),
    ),
    Binding::special(
        "^skills chain %+(%d) times$",
        "d6fe1fa1a60d78ec",
        &Mods([stat("ChainCountMax").base(num())]),
    ),
    Binding::special(
        "^attacks chain (%d+) additional times$",
        "c796908321400cf5",
        &Mods([stat("ChainCountMax").base(num()).flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^projectiles split towards %+(%d) targets$",
        "a275197f51f8d68f",
        &Mods([stat("SplitCount").base(num())]),
    ),
    Binding::special(
        "^bow attacks fire (%d+) additional arrows$",
        "d9706316af5da644",
        &Mods([stat("ProjectileCount")
            .base(num())
            .keyword(KeywordFlags::ARROW)]),
    ),
    Binding::special(
        "^projectiles pierce (%d+) additional targets?$",
        "e8c9f8a31e5a8b3f",
        &Mods([stat("PierceCount").base(num())]),
    ),
    Binding::special(
        "^projectiles pierce (%d+) additional targets while you have phasing$",
        "c0b7d076a39592aa",
        &Mods([stat("PierceCount").base(num()).tag(while_("Phasing"))]),
    ),
    Binding::special(
        "^(%d+)%% increased critical hit chance with arrows that fork$",
        "01f202c366b076d7",
        &Mods([stat("CritChance")
            .inc(num())
            .keyword(KeywordFlags::ARROW)
            .tags(&[
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("ForkRemaining")),
                    ("threshold", Num(1.0)),
                ]),
                table(&[
                    ("type", Str("StatThreshold")),
                    ("stat", Str("PierceCount")),
                    ("threshold", Num(0.0)),
                    ("upper", Bool(true)),
                ]),
            ])]),
    ),
    Binding::special(
        "^skills fire (%d+) additional projectiles for 4 seconds after you consume a total of 12 steel shards$",
        "da857b13d7a9328a",
        &Mods([stat("ProjectileCount")
            .base(num())
            .tag(while_("Consumed12SteelShardsRecently"))]),
    ),
    Binding::special(
        "^(%d+)%% increased bonuses gained from equipped rings$",
        "638fab7b160064ae",
        &Mods([
            stat("EffectOfBonusesFromRing 1").inc(num()),
            stat("EffectOfBonusesFromRing 2").inc(num()),
            stat("EffectOfBonusesFromRing 3").inc(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased bonuses gained from equipped rings and amulets$",
        "5c9145653cb5d87f",
        &Mods([
            stat("EffectOfBonusesFromRing 1").inc(num()),
            stat("EffectOfBonusesFromRing 2").inc(num()),
            stat("EffectOfBonusesFromRing 3").inc(num()),
            stat("EffectOfBonusesFromAmulet").inc(num()),
        ]),
    ),
    Binding::special(
        "^gain (%d+) life per cursed enemy hit with attacks$",
        "10f4ba1509e56430",
        &Mods([stat("LifeOnHit")
            .base(num())
            .flags(ModFlags::ATTACK.union(ModFlags::HIT))
            .tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Cursed")),
            ]))]),
    ),
    Binding::special(
        "^gain (%d+) mana per cursed enemy hit with attacks$",
        "e1d0c12acee8a83e",
        &Mods([stat("ManaOnHit")
            .base(num())
            .flags(ModFlags::ATTACK.union(ModFlags::HIT))
            .tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Cursed")),
            ]))]),
    ),
    Binding::special(
        "^recover (%d+)%% of ?m?a?x?i?m?u?m? life on kill if you[' ]h?a?ve used a life flask in the past %d+ seconds?$",
        "c426b135d0cc48b4",
        &Mods([stat("LifeOnKill").base(lit(1.0)).tags(&[
            table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("Life")),
                ("percent", Arg(First)),
            ]),
            while_("UsingLifeFlask"),
        ])]),
    ),
    Binding::special(
        "^(%d+)%% chance to recover all life when you kill an enemy$",
        "88099edd97ca92b4",
        &Mods([
            stat("LifeOnKill").base(lit(1.0)).tags(&[
                table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Life")),
                    ("percent", Arg(First)),
                ]),
                while_("AverageResourceGain"),
            ]),
            stat("LifeOnKill").base(lit(1.0)).tags(&[
                table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Life")),
                    ("percent", Num(100.0)),
                ]),
                while_("MaxResourceGain"),
            ]),
        ]),
    ),
    Binding::special(
        "^lose (%d+)%% of ?m?a?x?i?m?u?m? life on kill$",
        "d6520fc25b399473",
        &Mods([stat("LifeOnKill").base(lit(-1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Life")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^gain (%d+) life per ignited enemy killed$",
        "0982207c418c837f",
        &Mods([stat("LifeOnKill").base(num()).tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("enemy")),
            ("var", Str("Ignited")),
        ]))]),
    ),
    Binding::special(
        "^%+(%d+) mana gained on killing a frozen enemy$",
        "4eff22208730508b",
        &Mods([stat("ManaOnKill").base(num()).tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("enemy")),
            ("var", Str("Frozen")),
        ]))]),
    ),
    Binding::special(
        "^%+(%d+) energy shield gained on killing a shocked enemy$",
        "09667e5356745cb3",
        &Mods([stat("EnergyShieldOnKill").base(num()).tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("enemy")),
            ("var", Str("Shocked")),
        ]))]),
    ),
    Binding::special(
        "^you and your minions take (%d+)%% reduced reflected damage$",
        "ff275b71c0fdfc80",
        &Mods([
            stat("ReflectedDamageTaken").inc(num().neg()).tag(table(&[
                ("type", Str("GlobalEffect")),
                ("effectType", Str("Global")),
                ("unscalable", Bool(true)),
            ])),
            (stat("ReflectedDamageTaken").inc(num().neg()).tag(table(&[
                ("type", Str("GlobalEffect")),
                ("effectType", Str("Global")),
                ("unscalable", Bool(true)),
            ])))
            .inside("MinionModifier"),
        ]),
    ),
    Binding::special(
        "^maximum chance to evade is (%d+)%%$",
        "97b9a7ac95cc478c",
        &Mods([stat("EvadeChanceMax").max(num())]),
    ),
    Binding::special(
        "^recover (%d+) runic ward when you block$",
        "7c5c44fad7317f87",
        &Mods([stat("WardOnBlock").base(num())]),
    ),
    Binding::special(
        "^recover (%d+)%% of  ?m?a?x?i?m?u?m? life when you block$",
        "972ee91fbb890206",
        &Mods([stat("LifeOnBlock").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Life")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^recover (%d+)%% of your maximum mana when you block$",
        "467b2ea2654305de",
        &Mods([stat("ManaOnBlock").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Mana")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^recover energy shield equal to (%d+)%% of armour when you block$",
        "e6547a86a7fa985d",
        &Mods([stat("EnergyShieldOnBlock").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("Armour")),
            ("percent", Arg(First)),
        ]))]),
    ),
    Binding::special(
        "^damage taken recouped as (%a+) is also recouped as energy shield$",
        "a92cc8f4115807d0",
        &Mods([stat_upper("Add", Cap(1), "RecoupToEnergyShieldRecoup").flag()]),
    ),
    Binding::special(
        "^enemies you (%a+) cannot recharge energy shield$",
        "11621cee077f4734",
        &Mods([(flag("NoEnergyShieldRecharge")).inside_with(
            "EnemyModifier",
            &[table(&[
                ("type", Str("Condition")),
                ("var", ConditionVar(Cap(1))),
            ])],
        )]),
    ),
    Binding::special(
        "^your maximum resistances are (%d+)%%$",
        "d5e838ad55d8c263",
        &Mods([
            stat("FireResistMax").override_(num()),
            stat("ColdResistMax").override_(num()),
            stat("LightningResistMax").override_(num()),
            stat("ChaosResistMax").override_(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% of damage from hits is taken from your spectres' life before you$",
        "b86a0a22fbd8e6f7",
        &Mods([stat("TakenFromSpectresBeforeYou").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of damage from deflected hits is taken from damageable companion's life before you$",
        "42a0ccb248e3ca5c",
        &Mods([stat("TakenFromCompanionBeforeYouFromDeflected").base(num())]),
    ),
    Binding::special(
        "^your base energy shield recharge delay is (%d+) seconds$",
        "4c33832a35e8f9d0",
        &Mods([stat("EnergyShieldRechargeBase").override_(num())]),
    ),
    Binding::special(
        "^(%d+)%% increased bonuses gained from ([lr][ei][fg][th]t?) equipped ring$",
        "bb35d901a0a9bd75",
        &ring_bonuses,
    ),
    Binding::special(
        "^gain (%d+)%% of (%a+) ?r?a?t?i?n?g? as extra (%a+) threshold$",
        "ad727a1a8711ae0a",
        &Mods([stat_upper("", Cap(3), "Threshold")
            .base(lit(1.0))
            .tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Upper("", Cap(2), "")),
                ("percent", Arg(First)),
            ]))]),
    ),
];

/// `function(num, _, statType)`: `{ mod("FreezeThreshold", "BASE", 1, { type = "PercentStat", stat
/// = "EnergyShield", percent = num }) }` for `freeze`, else `{ mod(firstToUpper(statType) ..
/// "ThresholdFromEnergyShield", "BASE", num) }`.
fn energy_shield_threshold(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    if args.cap(2) == Param::Text(b"freeze") {
        Mods([stat("FreezeThreshold").base(lit(1.0)).tag(table(&[
            ("type", Str("PercentStat")),
            ("stat", Str("EnergyShield")),
            ("percent", Arg(First)),
        ]))])
        .apply(args, cx)
    } else {
        Mods([stat_upper("", Cap(2), "ThresholdFromEnergyShield").base(num())]).apply(args, cx)
    }
}

/// `function(num, _, side)`: `{ mod("EffectOfBonusesFromRing" .. (side == "left" and " 1" or
/// " 2"), "INC", num) }`.
fn ring_bonuses(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let ring = if args.cap(2) == Param::Text(b"left") {
        "EffectOfBonusesFromRing 1"
    } else {
        "EffectOfBonusesFromRing 2"
    };
    Mods([stat(ring).inc(num())]).apply(args, cx)
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::GemData;
    use crate::scan::Captured;

    #[test]
    fn ring_bonuses_number_the_left_ring_one_and_any_other_two() {
        let tables = ParserTables::default();
        let names = ["left", "right", "rift"].map(|side| {
            let mut cx = HandlerCx {
                budget: &mut RequestBudget::default(),
                tables: &tables,
                gems: &GemData::default(),
            };
            let captures = ["30", side].map(|text| Captured::Text(text.as_bytes().into()));
            let got = ring_bonuses(&Args::special(&captures), &mut cx).unwrap();
            got.mods.unwrap()[0].name.to_pob()
        });
        assert_eq!(
            names,
            [
                "EffectOfBonusesFromRing 1",
                "EffectOfBonusesFromRing 2",
                "EffectOfBonusesFromRing 2"
            ]
        );
    }
}
