//! The "Generic Ailments" to "Elemental Ailments" sections of `specialModList`
//! (design note 0007 §7.4, M2-18).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3869, 3876, 3882, 3892, 3910,
// 3920, 3923, 3926, 3929, 3990, 3992, 4001, 4002, 4038, 4043) @ 868135ae

use tc_core::ParseResult;
use tc_core::model::{KeywordFlags, ModFlags};

use super::combinators::Field::{
    Arg as Param, Bool, Camel, Concat, SkillType, Str, ToNumber, Upper,
};
use super::combinators::Source::{Cap, First};
use super::combinators::{Mods, flag, num, stat, stat_field, stat_upper, table, while_};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^damaging ailments deal damage (%d+)%% faster$",
        "f1ba5e06dce82dff",
        &Mods([
            stat("IgniteFaster").inc(num()),
            stat("BleedFaster").inc(num()),
            stat("PoisonFaster").inc(num()),
        ]),
    ),
    Binding::special(
        "^ignites you inflict deal damage (%d+)%% faster$",
        "b2909df0d77449d9",
        &Mods([stat("IgniteFaster").inc(num())]),
    ),
    Binding::special(
        "^targets can be affected by %+(%d+) of your poisons at the same time$",
        "cc9afbf218834f2a",
        &Mods([flag("PoisonCanStack"), stat("PoisonStacks").base(num())]),
    ),
    Binding::special(
        "^non%-channelling spells have (%d+)%% increased magnitude of ailments per (%d+) maximum life$",
        "21ac198bf503cb5d",
        &Mods([stat("AilmentMagnitude")
            .inc(num())
            .keyword(KeywordFlags::SPELL)
            .tag(table(&[
                ("type", Str("SkillType")),
                ("skillType", SkillType("Channel")),
                ("neg", Bool(true)),
            ]))
            .tags(&[table(&[
                ("type", Str("PerStat")),
                ("stat", Str("Life")),
                ("div", ToNumber(Cap(2))),
            ])])]),
    ),
    Binding::special(
        "^(%d+)%% (%a+) magnitude of elemental ailments you inflict with spells$",
        "9b34cd5c88a8bd15",
        &Direction {
            reduced: &Mods([
                stat("AilmentMagnitude").inc(num().neg()).keyword(
                    KeywordFlags::IGNITE
                        .union(KeywordFlags::SPELL)
                        .union(KeywordFlags::MATCH_ALL),
                ),
                stat("EnemyShockMagnitude")
                    .inc(num().neg())
                    .keyword(KeywordFlags::SPELL),
                stat("EnemyChillMagnitude")
                    .inc(num().neg())
                    .keyword(KeywordFlags::SPELL),
            ]),
            other: &Mods([
                stat("AilmentMagnitude").inc(num()).keyword(
                    KeywordFlags::IGNITE
                        .union(KeywordFlags::SPELL)
                        .union(KeywordFlags::MATCH_ALL),
                ),
                stat("EnemyShockMagnitude")
                    .inc(num())
                    .keyword(KeywordFlags::SPELL),
                stat("EnemyChillMagnitude")
                    .inc(num())
                    .keyword(KeywordFlags::SPELL),
            ]),
        },
    ),
    Binding::special(
        "^enemies take (%d+)%% increased damage for each elemental ailment type among your ailments on them$",
        "29376cfed50388f7",
        &Mods([
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Frozen")),
                ])],
            ),
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Chilled")),
                ])],
            ),
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Ignited")),
                ])],
            ),
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Shocked")),
                ])],
            ),
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Scorched")),
                ])],
            ),
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Brittle")),
                ])],
            ),
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Sapped")),
                ])],
            ),
            stat("DamageTaken").inc(num()).inside_with(
                "EnemyModifier",
                &[table(&[
                    ("type", Str("ActorCondition")),
                    ("actor", Str("enemy")),
                    ("var", Str("Electrocuted")),
                ])],
            ),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased damage for each type of elemental ailment on enemy$",
        "351c9839e0b34c5e",
        &Mods([
            stat("Damage").inc(num()).tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Electrocuted")),
            ])),
            stat("Damage").inc(num()).tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Frozen")),
            ])),
            stat("Damage").inc(num()).tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Chilled")),
            ])),
            stat("Damage").inc(num()).tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Ignited")),
            ])),
            stat("Damage").inc(num()).tag(table(&[
                ("type", Str("ActorCondition")),
                ("actor", Str("enemy")),
                ("var", Str("Shocked")),
            ])),
        ]),
    ),
    Binding::special(
        "^%+(%d+)%% to maximum effect of shock$",
        "628656d96cf1683d",
        &Mods([stat("ShockMax").base(num())]),
    ),
    Binding::special(
        "^(%a+) damage from hits ?a?l?s?o? contributes to (%a+%s*%a*) buildup$",
        "d0b8a40e57776e73",
        &Mods([stat_field(Concat(&[Upper("", Cap(1), "Can"), Camel(Cap(2))])).flag()]),
    ),
    Binding::special(
        "^all damage with this weapon causes (%a+%s*%a*) buildup$",
        "10ffd38dd0a75156",
        &Mods([stat_field(Concat(&[Str("Can"), Camel(Cap(1))]))
            .flag()
            .tag(while_("{Hand}Attack"))]),
    ),
    Binding::special(
        "^all damage from hits with this weapon contributes to (%a+%s*%a*) buildup$",
        "a9f9a65cdb47b1f5",
        &Mods([stat_field(Concat(&[Str("Can"), Camel(Cap(1))]))
            .flag()
            .tag(while_("{Hand}Attack"))]),
    ),
    Binding::special(
        "^(%a+) damage is pinning$",
        "907a9733be51f16e",
        &Mods([stat_upper("", Cap(1), "CanPin").flag()]),
    ),
    Binding::special(
        "^ignites you inflict with attacks deal damage (%d+)%% faster$",
        "3b80826dd0ee576f",
        &Mods([stat("IgniteFaster").inc(num()).flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^modifiers to stun buildup apply to freeze buildup instead for (%a+)$",
        "86cabc5c4fbc5235",
        &Mods([
            flag("FreezeBuildupInsteadOfStunBuildup").tag(table(&[
                ("type", Str("SkillName")),
                ("skillName", Upper("", Cap(1), "")),
                ("includeTransfigured", Bool(true)),
            ])),
            flag("CannotStun").tag(table(&[
                ("type", Str("SkillName")),
                ("skillName", Upper("", Cap(1), "")),
                ("includeTransfigured", Bool(true)),
            ])),
            flag("CannotHeavyStun").tag(table(&[
                ("type", Str("SkillName")),
                ("skillName", Upper("", Cap(1), "")),
                ("includeTransfigured", Bool(true)),
            ])),
        ]),
    ),
    Binding::special(
        "^immun[ei]t?y? to elemental ailments while on consecrated ground if you have at least (%d+) devotion$",
        "ea2d0c48b8667673",
        &Mods([flag("ElementalAilmentImmune")
            .tag(while_("OnConsecratedGround"))
            .tags(&[table(&[
                ("type", Str("StatThreshold")),
                ("stat", Str("Devotion")),
                ("threshold", Param(First)),
            ])])]),
    ),
];

/// `local val = dir == "reduced" and -num or num`, `dir` the second capture: the mods of
/// `reduced` for `reduced`, of `other` for any other.
struct Direction {
    reduced: &'static dyn SpecialHandler,
    other: &'static dyn SpecialHandler,
}

impl SpecialHandler for Direction {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let handler = match args.cap(2) {
            Arg::Text(b"reduced") => self.reduced,
            Arg::Text(_) | Arg::Number(_) | Arg::Nil => self.other,
        };
        handler.apply(args, cx)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::model::ModValue;
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::GemData;
    use crate::scan::Captured;

    #[test]
    fn direction_negates_for_reduced_only() {
        static HANDLER: Direction = Direction {
            reduced: &Mods([stat("Damage").inc(num().neg())]),
            other: &Mods([stat("Damage").inc(num())]),
        };
        let tables = ParserTables::default();
        let value = |direction: &str| {
            let mut cx = HandlerCx {
                budget: &mut RequestBudget::default(),
                tables: &tables,
                gems: &GemData::default(),
            };
            let captures = ["10", direction].map(|text| Captured::Text(text.as_bytes().into()));
            let got = HANDLER.apply(&Args::special(&captures), &mut cx).unwrap();
            got.mods.unwrap()[0].value.clone()
        };
        assert_eq!(value("reduced"), ModValue::Number(-10.0));
        assert_eq!(value("increased"), ModValue::Number(10.0));
        assert_eq!(value("Reduced"), ModValue::Number(10.0));
    }
}
