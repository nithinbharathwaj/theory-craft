//! The "Three Dragons" to "Warrior - Smith of Kitava" sections of `specialModList`
//! (design note 0007 §7.4, M2-14).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3130, 3133, 3136, 3163, 3248,
// 3250, 3261, 3268, 3318, 3320, 3364, 3380, 3383) @ 868135ae

use tc_core::ParseResult;
use tc_core::model::{ModFlags, ModValue, TableKey};

use super::combinators::Field::{Arg, Combine, Concat, Num, Str, Strs, Upper};
use super::combinators::Source::Cap;
use super::combinators::{
    Mods, flag, lit, num, skill_type, stat, stat_field, stat_upper, table, while_,
};
use super::{Args, Binding, HandlerCx, HandlerError, SpecialHandler};
use crate::pipeline::mod_bytes;

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^all damage from hits contributes to (%a+) magnitude$",
        "bc19e5d638c5203d",
        &Mods([stat_upper("Can", Cap(1), "").flag()]),
    ),
    Binding::special(
        "^all damage from hits with this weapon contributes to (%a+) magnitude$",
        "d32b5484bf63ddc6",
        &Mods([stat_upper("Can", Cap(1), "")
            .flag()
            .tag(while_("{Hand}Attack"))
            .tags(&[skill_type("Attack")])]),
    ),
    Binding::special(
        "^all damage from hits against (%a+) targets contributes to (%a+) magnitude$",
        "dc8b156a6fbf5ce3",
        &Mods([stat_upper("Can", Cap(2), "").flag().tag(table(&[
            ("type", Str("ActorCondition")),
            ("actor", Str("enemy")),
            ("var", Upper("", Cap(1), "")),
        ]))]),
    ),
    Binding::special(
        "^(%d+) passive skill points become weapon set skill points$",
        "c27b5d63cbf08bde",
        &Mods([stat("PassivePointsToWeaponSetPoints").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of evasion rating also grants elemental damage reduction$",
        "27fe99bba47f6de1",
        &Mods([
            stat("EvasionAppliesToFireDamageTaken").base(num()),
            stat("EvasionAppliesToColdDamageTaken").base(num()),
            stat("EvasionAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
    Binding::special(
        "^gain (%d+)%% base chance to block from equipped shield instead of the shield's value$",
        "b5d3623d88affd41",
        &Mods([stat("ReplaceShieldBlock")
            .override_(num())
            .tag(while_("UsingShield"))]),
    ),
    Binding::special(
        "^regenerate (%D+) equal to (%d+)%% of maximum (%D+) per second$",
        "831cbfc0a5fefadf",
        &Mods([stat_field(Concat(&[Combine(Cap(1)), Str("Regen")]))
            .base(lit(1.0))
            .tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Combine(Cap(3))),
                ("percent", Arg(Cap(2))),
            ]))]),
    ),
    Binding::special(
        "^offerings created by culling enemies have (%d+)%% increased effect per power of culled enemy$",
        "a562bde5b43975fd",
        &Mods([
            flag("UnwillingOffering"),
            stat("BuffEffect")
                .inc(num())
                .tag(table(&[
                    ("type", Str("Multiplier")),
                    ("var", Str("UnwillingOfferingPower")),
                    ("limit", Num(20.0)),
                ]))
                .inside_with(
                    "ExtraSkillMod",
                    &[table(&[
                        ("type", Str("SkillName")),
                        (
                            "skillNameList",
                            Strs(&["Bone Offering", "Pain Offering", "Soul Offering"]),
                        ),
                    ])],
                ),
        ]),
    ),
    Binding::special(
        "^spells for which this sacrifice was fully made deal (%d+)%% more damage$",
        "8e0550e36cfd5c3a",
        &Mods([
            flag("EldritchEmpowerment"),
            stat("Damage")
                .more(num())
                .flags(ModFlags::SPELL)
                .tag(while_("EldritchEmpowermentSacrifice")),
        ]),
    ),
    Binding::special(
        "^double the number of your poisons that targets can be affected by at the same time$",
        "79f91bdef3a66002",
        &Mods([
            flag("PoisonCanStack"),
            stat("PoisonStacks").more(lit(100.0)),
        ]),
    ),
    Binding::special(
        "^allies in your presence gain added attack damage equal to (%d+)%% of your main hand weapon's damage$",
        "60416cb2055981f5",
        &OnlyAllies(Mods([
            flag("GainMainHandDmgFromParent").inside("ExtraAura"),
            stat("Multiplier:MainHandDamageToAllies").base(num()),
        ])),
    ),
    Binding::special(
        "^body armour grants %+(%d+)%% of armour also applies to (%a+) damage$",
        "533c69341009158b",
        &Mods([stat_upper("ArmourAppliesTo", Cap(2), "DamageTaken")
            .base(num())
            .tag(table(&[
                ("type", Str("ItemCondition")),
                ("itemSlot", Str("Body Armour")),
                ("rarityCond", Str("NORMAL")),
            ]))]),
    ),
    Binding::special(
        "^body armour grants hits against you have (%d+)%% reduced critical damage bonus$",
        "76382583f785b51b",
        &Mods([stat("ReduceCritExtraDamage").base(num()).tag(table(&[
            ("type", Str("ItemCondition")),
            ("itemSlot", Str("Body Armour")),
            ("rarityCond", Str("NORMAL")),
        ]))]),
    ),
];

/// `mods` whose first is `mod(wrapper, "LIST", { onlyAllies = true, mod = … })`.
#[derive(Debug)]
struct OnlyAllies<const N: usize>(Mods<N>);

impl<const N: usize> SpecialHandler for OnlyAllies<N> {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let mut result = self.0.apply(args, cx)?;
        let Some(wrapper) = result.mods.as_mut().and_then(|mods| mods.first_mut()) else {
            return Err(HandlerError::Unrepresentable);
        };
        let before = mod_bytes(wrapper);
        let ModValue::Table(table) = &mut wrapper.value else {
            return Err(HandlerError::Unrepresentable);
        };
        let only = TableKey::Str("onlyAllies".into());
        (table.insert(only, ModValue::Bool(true))).map_err(|_| HandlerError::Unrepresentable)?;
        cx.budget
            .reserve_bytes(mod_bytes(wrapper).saturating_sub(before))?;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_data::ParserTables;

    use super::*;
    use crate::scan::Captured;

    #[test]
    fn only_allies_marks_the_first_wrapper_and_charges_its_growth() {
        static HANDLER: OnlyAllies<2> = OnlyAllies(Mods([
            flag("GainMainHandDmgFromParent").inside("ExtraAura"),
            stat("Multiplier:MainHandDamageToAllies").base(num()),
        ]));
        let tables = ParserTables::default();
        let mut budget = RequestBudget::default();
        let mut cx = HandlerCx {
            budget: &mut budget,
            tables: &tables,
        };
        let captures = [Captured::Text(b"30".as_slice().into())];
        let mods = (HANDLER.apply(&Args::special(&captures), &mut cx))
            .unwrap()
            .mods
            .unwrap();
        let ModValue::Table(table) = &mods[0].value else {
            panic!("ExtraAura holds a table");
        };
        let only = TableKey::Str("onlyAllies".into());
        assert_eq!(table.get(&only), Some(&ModValue::Bool(true)));
        assert!(table.nested_mod().is_some());
        assert_eq!(mods[1].value, ModValue::Number(30.0));
        let charged: usize = mods.iter().map(mod_bytes).sum();
        let used = budget.used(tc_core::budget::Counter::Memory);
        assert_eq!(used, u64::try_from(charged).unwrap());
    }

    #[test]
    fn only_allies_without_a_wrapper_is_unrepresentable() {
        static HANDLER: OnlyAllies<1> = OnlyAllies(Mods([stat("Life").base(num())]));
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
        };
        let captures = [Captured::Text(b"30".as_slice().into())];
        let got = HANDLER.apply(&Args::special(&captures), &mut cx);
        assert!(matches!(got, Err(HandlerError::Unrepresentable)));
    }
}
