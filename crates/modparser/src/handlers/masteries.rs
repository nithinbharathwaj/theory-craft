//! The "Masteries" to "Leech Related" sections of `specialModList`
//! (design note 0007 §7.4, M2-12).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2708, 2721, 2724, 2730, 2755,
// 2757, 2758, 2776, 2779, 2785, 2788, 2794, 2806, 2818) @ 868135ae

use tc_core::ParseResult;
use tc_core::model::ModFlags;

use super::combinators::Source::Cap;
use super::combinators::{Mods, Stat, flag, lit, num, stat, stat_upper, while_};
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
        "80814acdbee39f81",
        &ByResource([
            &Mods([stat_upper("LifeLeechBasedOn", Cap(2), "Damage").flag()]),
            &Mods([stat_upper("ManaLeechBasedOn", Cap(2), "Damage").flag()]),
            &Mods([stat_upper("EnergyShieldLeechBasedOn", Cap(2), "Damage").flag()]),
        ]),
    ),
    Binding::special(
        "^(%a+%s?%a*) leech recovers based on y?o?u?r? ?(%a+) damage instead of physical damage$",
        "cd16981d8cf2970b",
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
        "bb566d4782cfc432",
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
    use crate::scan::Captured;
    use crate::testing::list_mod;

    fn apply(handler: &dyn SpecialHandler, captures: &[&str]) -> Result<ParseResult, HandlerError> {
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
        };
        let captures: Vec<_> = (captures.iter())
            .map(|text| Captured::Text(text.as_bytes().into()))
            .collect();
        handler.apply(&Args::special(&captures), &mut cx)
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
