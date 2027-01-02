//! The "Masteries" to "Leech Related" sections of `specialModList`
//! (design note 0007 §7.4, M2-12).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2794, 2802, 2807, 2810, 2813,
// 2816, 2841, 2843, 2844, 2869, 2872, 2878, 2881, 2893, 2905, 2917) @ 60e8e7c4

use tc_core::ParseResult;
use tc_core::model::ModFlags;

use super::combinators::Field::{Bool, Str};
use super::combinators::Source::Cap;
use super::combinators::{Mods, Stat, TagLit, flag, lit, num, stat, stat_upper, table, while_};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^hits have (%d+)%% chance to treat enemy monster elemental resistance values as inverted$",
        "a54d2858b7bbb198",
        &OfNum(|num| stat("HitsInvertEleResChance").chance(lit(num / 100.0))),
    ),
    Binding::special(
        "^defend with (%d+)%% of armour$",
        "a1533c8baea82d78",
        &OfNum(|num| stat("ArmourDefense").max(lit(num - 100.0))),
    ),
    Binding::special(
        "^defend with (%d+)%% of armour during effect$",
        "0b289c9b37d6592a",
        &OfNum(|num| stat("ArmourDefense").max(lit(num - 100.0))),
    ),
    Binding::special(
        "^(%d+)%% chance to defend with (%d+)%% of armour$",
        "3cfd0ad34e0e051d",
        &ChanceToDefend,
    ),
    Binding::special(
        "^defend with (%d+)%% of armour while not on low energy shield$",
        "46a89ea12a34d371",
        &OfNum(|num| {
            (stat("ArmourDefense").max(lit(num - 100.0)))
                .source("Armour and Energy Shield Mastery")
                .tag(table(&[
                    ("type", Str("Condition")),
                    ("var", Str("LowEnergyShield")),
                    ("neg", Bool(true)),
                ]))
        }),
    ),
    Binding::special(
        "^defend with (%d+)%% of armour while you have energy shield$",
        "90d6adf3b81cb57b",
        &OfNum(|num| (stat("ArmourDefense").max(lit(num - 100.0))).tag(while_("HaveEnergyShield"))),
    ),
    Binding::special(
        "^ancestrally boosted attacks deal (%d+)%% increased damage$",
        "efdff64c6c2620a3",
        &Mods([stat("AncestralBoostDamage")
            .inc(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^(%d+)%% increased area of effect of ancestrally boosted attacks$",
        "5f60cf4c19bc628a",
        &Mods([stat("AncestralBoostAreaOfEffect")
            .inc(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^empowered attacks deal (%d+)%% increased damage$",
        "a86ca630b1d0e174",
        &Mods([stat("EmpoweredIncrease")
            .inc(num())
            .flags(ModFlags::ATTACK)
            .tag(while_("Empowered"))]),
    ),
    Binding::special(
        "^leeches ([%d%.]+)%% of (%a+) damage as mana$",
        "898df351d40c0277",
        &Mods([stat_upper("", Cap(2), "DamageManaLeech")
            .base(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^leeches ([%d%.]+)%% of (%a+) damage as life$",
        "5fb70ff30e7b8d5b",
        &Mods([stat_upper("", Cap(2), "DamageLifeLeech")
            .base(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^leeche?s? ([%d%.]+)%% of (%a+) attack damage as mana$",
        "1f26352018b6f6fd",
        &Mods([stat_upper("", Cap(2), "DamageManaLeech")
            .base(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^leeche?s? ([%d%.]+)%% of (%a+) attack damage as life$",
        "6b3f1e4c48a57a6b",
        &Mods([stat_upper("", Cap(2), "DamageLifeLeech")
            .base(num())
            .flags(ModFlags::ATTACK)]),
    ),
    Binding::special(
        "^(%a+%s?%a*) leech recovers based on y?o?u?r? ?(%a+) damage as well as physical damage$",
        "fdd4c0226c81bb8b",
        &ByResource([
            &Mods([stat_upper("LifeLeechBasedOn", Cap(2), "Damage").flag()]),
            &Mods([stat_upper("ManaLeechBasedOn", Cap(2), "Damage").flag()]),
            &Mods([stat_upper("EnergyShieldLeechBasedOn", Cap(2), "Damage").flag()]),
        ]),
    ),
    Binding::special(
        "^(%a+%s?%a*) leech recovers based on y?o?u?r? ?(%a+) damage instead of physical damage$",
        "e36b3a73c49a05c2",
        &ByResource([
            &Mods([
                stat_upper("LifeLeechBasedOn", Cap(2), "Damage").flag(),
                flag("Condition:NoLifeLeechFromPhysicalDamage"),
            ]),
            &Mods([
                stat_upper("ManaLeechBasedOn", Cap(2), "Damage").flag(),
                flag("Condition:NoManaLeechFromPhysicalDamage"),
            ]),
            &Mods([
                stat_upper("EnergyShieldLeechBasedOn", Cap(2), "Damage").flag(),
                flag("Condition:NoEnergyShieldLeechFromPhysicalDamage"),
            ]),
        ]),
    ),
    Binding::special(
        "^leech recovers based on y?o?u?r? ?(%a+) damage as well as physical damage$",
        "8f7d8b51b286b41b",
        &Mods([
            stat_upper("LifeLeechBasedOn", Cap(1), "Damage").flag(),
            stat_upper("ManaLeechBasedOn", Cap(1), "Damage").flag(),
            stat_upper("EnergyShieldLeechBasedOn", Cap(1), "Damage").flag(),
        ]),
    ),
];

/// `function(num) return { mod(…) } end` whose mod computes with `num`: Lua's arithmetic raises
/// on `nil`.
struct OfNum(fn(f64) -> Stat);

impl SpecialHandler for OfNum {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let Arg::Number(num) = args.first() else {
            return Err(HandlerError::Lua);
        };
        Mods([(self.0)(num)]).apply(args, cx)
    }
}

/// `{ type = "Condition", var = "ArmourMax", neg = true }`.
const NOT_MAX: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("ArmourMax")),
    ("neg", Bool(true)),
]);

/// `{ type = "Condition", var = "ArmourAvg", neg = true }`.
const NOT_AVERAGE: TagLit = table(&[
    ("type", Str("Condition")),
    ("var", Str("ArmourAvg")),
    ("neg", Bool(true)),
]);

/// `function(numChance, _, numArmourMultiplier)`: the armour bonus `tonumber(multiplier) - 100`
/// for the maximum, scaled by `math.min(numChance / 100, 1.0)` for the average and by
/// `math.min(math.floor(numChance / 100), 1.0)` for the minimum calculation.
#[derive(Debug)]
struct ChanceToDefend;

impl SpecialHandler for ChanceToDefend {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let (Arg::Number(chance), Some(multiplier)) = (args.first(), args.cap(2).to_number())
        else {
            return Err(HandlerError::Lua);
        };
        let bonus = multiplier - 100.0;
        let share = chance / 100.0;
        Mods([
            (stat("ArmourDefense").max(lit(bonus)))
                .source("Armour Mastery: Max Calc")
                .tag(while_("ArmourMax")),
            (stat("ArmourDefense").max(lit(share.min(1.0) * bonus)))
                .source("Armour Mastery: Average Calc")
                .tag(while_("ArmourAvg")),
            (stat("ArmourDefense").max(lit(share.floor().min(1.0) * bonus)))
                .source("Armour Mastery: Min Calc")
                .tag(NOT_MAX)
                .tags(&[NOT_AVERAGE]),
        ])
        .apply(args, cx)
    }
}

/// `resourceTable[resource]` of the leech functions, `resource` the first capture: the mods of
/// life, mana and energy shield in that order, and `{ nil }`, no mods, for any other.
struct ByResource([&'static dyn SpecialHandler; 3]);

impl SpecialHandler for ByResource {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let [life, mana, energy_shield] = self.0;
        let handler = match args.cap(1) {
            Arg::Text(b"life") => life,
            Arg::Text(b"mana") => mana,
            Arg::Text(b"energy shield") => energy_shield,
            Arg::Text(_) | Arg::Number(_) | Arg::Nil => {
                return Ok(ParseResult {
                    mods: Some(Vec::new()),
                    extra: None,
                });
            }
        };
        handler.apply(args, cx)
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::model::{ModKind, ModValue};
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::GemData;
    use crate::scan::Captured;
    use crate::testing::list_mod;

    fn apply(handler: &dyn SpecialHandler, captures: &[&str]) -> Result<ParseResult, HandlerError> {
        let tables = ParserTables::default();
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

    /// The mod `{ type = "Condition", var = var, neg = neg }` tags.
    fn condition(var: &str, neg: bool) -> tc_core::model::Tag {
        tc_core::model::Tag {
            kind: tc_core::model::TagKind::Condition(tc_core::model::ConditionTag {
                actor: None,
                vars: tc_core::model::OneOrList::One(tc_core::model::VarId::from_pob(var)),
                neg,
            }),
            global_limit: None,
            unscalable: false,
        }
    }

    #[test]
    fn the_inverted_resistance_and_defend_with_armour_entries_write_pobs_mods() {
        let bound = |part| crate::handlers::bound_special(BINDINGS, part);
        let armour = |value| list_mod("ArmourDefense", ModKind::Max, ModValue::Number(value));
        let mods = |part, num| apply(bound(part), &[num]).unwrap().mods.unwrap();
        let inverted = list_mod(
            "HitsInvertEleResChance",
            ModKind::Chance,
            ModValue::Number(0.25),
        );
        assert_eq!(mods("as inverted$", "25"), [inverted]);
        assert_eq!(
            mods("^defend with (%d+)%% of armour$", "150"),
            [armour(50.0)]
        );
        assert_eq!(mods("of armour during effect$", "120"), [armour(20.0)]);
        let mut low = armour(30.0);
        low.source = Some(tc_core::model::Source::new(
            "Armour and Energy Shield Mastery",
        ));
        low.tags = Box::new([condition("LowEnergyShield", true)]);
        assert_eq!(mods("while not on low energy shield$", "130"), [low]);
        let mut shield = armour(40.0);
        shield.tags = Box::new([condition("HaveEnergyShield", false)]);
        assert_eq!(mods("while you have energy shield$", "140"), [shield]);
    }

    #[test]
    fn of_num_computes_the_mod_from_num_and_raises_on_nil() {
        let handler = OfNum(|num| stat("ArmourDefense").max(lit(num - 100.0)));
        let got = apply(&handler, &["150"]).unwrap();
        let want = list_mod("ArmourDefense", ModKind::Max, ModValue::Number(50.0));
        assert_eq!(got.mods, Some(vec![want]));
        assert!(matches!(apply(&handler, &["x"]), Err(HandlerError::Lua)));
    }

    #[test]
    fn chance_to_defend_scales_the_bonus_for_the_average_and_minimum() {
        let values = |chance, multiplier| {
            let mods = apply(&ChanceToDefend, &[chance, multiplier])
                .unwrap()
                .mods
                .unwrap();
            mods.iter()
                .map(|m| (m.value.clone(), m.source.clone().unwrap()))
                .collect::<Vec<_>>()
        };
        let value = |number| ModValue::Number(number);
        let source = tc_core::model::Source::new;
        assert_eq!(
            values("25", "300"),
            [
                (value(200.0), source("Armour Mastery: Max Calc")),
                (value(50.0), source("Armour Mastery: Average Calc")),
                (value(0.0), source("Armour Mastery: Min Calc")),
            ]
        );
        let certain = values("150", "200");
        assert_eq!(
            certain.iter().map(|(v, _)| v.clone()).collect::<Vec<_>>(),
            [value(100.0), value(100.0), value(100.0)]
        );
        assert!(matches!(
            apply(&ChanceToDefend, &["x", "200"]),
            Err(HandlerError::Lua)
        ));
    }

    #[test]
    fn by_resource_picks_the_mods_of_the_captured_resource_or_none() {
        static HANDLER: ByResource = ByResource([
            &Mods([flag("Life")]),
            &Mods([flag("Mana")]),
            &Mods([flag("EnergyShield")]),
        ]);
        let names = |resource| {
            let mods = apply(&HANDLER, &[resource, "fire"]).unwrap().mods.unwrap();
            mods.iter().map(|m| m.name.to_pob()).collect::<Vec<_>>()
        };
        assert_eq!(names("life"), ["Life"]);
        assert_eq!(names("mana"), ["Mana"]);
        assert_eq!(names("energy shield"), ["EnergyShield"]);
        assert!(names("rage").is_empty());
        assert!(names("energy  shield").is_empty());
    }
}
