//! The "Explode mods" to "Legacy support" sections of `specialModList`
//! (design note 0007 §7.4, M2-11).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2401, 2440, 2456, 2457, 2458,
// 2459, 2493, 2577, 2593, 2615, 2633, 2641, 2652, 2653, 2672), parseLeechRateMod (line 2310) @
// 868135ae

use tc_core::ParseResult;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};

use super::combinators::Field::{Arg as Param, Str};
use super::combinators::Source::{Cap, First};
use super::combinators::{
    Mods, Num, Stat, StatName, global, lit, num, stat, stat_upper, table, while_,
};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^convert (%d+)%% of maximum energy shield to maximum mana$",
        "753f82a0f1a88a6c",
        &Mods([stat("EnergyShieldConvertToMana").base(num())]),
    ),
    Binding::special(
        "^you take (%d+)%% of damage from blocked hits$",
        "3637886e1201e30f",
        &Mods([stat("BlockEffect").base(num())]),
    ),
    Binding::special(
        "^(%d+)%% of damage taken bypasses energy shield$",
        "93db24aeaac56535",
        &Mods([
            stat("PhysicalEnergyShieldBypass").base(num()),
            stat("LightningEnergyShieldBypass").base(num()),
            stat("ColdEnergyShieldBypass").base(num()),
            stat("FireEnergyShieldBypass").base(num()),
            stat("ChaosEnergyShieldBypass").base(num()),
        ]),
    ),
    Binding::special(
        "^(%d+)%% increased maximum energy shield$",
        "99518a3258caba27",
        &Mods([stat("EnergyShield").inc(num()).tag(global())]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour (a?l?s?o? ?)applies to elemental damage$",
        "3f8da8444c3da033",
        &Mods([
            stat("ArmourAppliesToFireDamageTaken").base(num()),
            stat("ArmourAppliesToColdDamageTaken").base(num()),
            stat("ArmourAppliesToLightningDamageTaken").base(num()),
        ]),
    ),
    Binding::special(
        "^using a mana flask grants guard equal to (%d+)%% of flask's recovery amount for 4 seconds$",
        "505431a740cd7e1e",
        &Mods([stat("GuardFromManaFlaskRecovery").base(num())]),
    ),
    Binding::special(
        "^life flasks applied to you grant guard for 4 seconds equal to (%d+)%% of the life recovery they apply$",
        "f280618638b68f30",
        &Mods([stat("GuardFromLifeFlaskRecovery").base(num())]),
    ),
    Binding::special(
        "^take (%d+)%% less damage from hits while dodge rolling$",
        "dea7f5b91428da6c",
        &Mods([stat("DamageTakenWhenHit")
            .more(num().neg())
            .tag(while_("InDodgeRoll"))]),
    ),
    Binding::special(
        "^(%d+)%% increased blind effect$",
        "fb35825d3b07cb57",
        &Mods([stat("BlindEffect").inc(num()).inside("EnemyModifier")]),
    ),
    Binding::special(
        "^%+?(%d+)%% of armour also applies to (%a+) damage$",
        "e5f6df0428e451dd",
        &Mods([stat_upper("ArmourAppliesTo", Cap(2), "DamageTaken").base(num())]),
    ),
    Binding::special(
        "^gain armour equal to (%d+)%% of total strength requirements of equipped boots, gloves and helmet$",
        "81993890a9db49c8",
        &Mods([
            stat("Armour").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("StrRequirementsOnBoots")),
                ("percent", Param(First)),
            ])),
            stat("Armour").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("StrRequirementsOnGloves")),
                ("percent", Param(First)),
            ])),
            stat("Armour").base(lit(1.0)).tag(table(&[
                ("type", Str("PercentStat")),
                ("stat", Str("StrRequirementsOnHelmet")),
                ("percent", Param(First)),
            ])),
        ]),
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% faster$",
        "e1c1a806073bfde5",
        &LeechRate {
            of: StatName::inc,
            negate: false,
        },
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% slower$",
        "9906229883bde40d",
        &LeechRate {
            of: StatName::inc,
            negate: true,
        },
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% more quickly$",
        "062e25e85532f736",
        &LeechRate {
            of: StatName::more,
            negate: false,
        },
    ),
    Binding::special(
        "^leech ([%a ]+) (%d+)%% less quickly$",
        "6518013164af6585",
        &LeechRate {
            of: StatName::more,
            negate: true,
        },
    ),
];

/// PoB's `parseLeechRateMod(resStr, numStr, modType, neg)`, called as
/// `function(_, resStr, numStr)`: `{ mod(combineToUpper(resStr) .. "LeechRate", modType, num) }`,
/// `num` negated when `neg`, for life, mana or energy shield; `nil` otherwise.
#[derive(Debug)]
struct LeechRate {
    /// `modType`, as the builder of the mod's type.
    of: fn(StatName, Num) -> Stat,
    /// `neg`.
    negate: bool,
}

impl SpecialHandler for LeechRate {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let Arg::Text(number) = args.cap(2) else {
            return Err(HandlerError::Lua);
        };
        let name = match args.cap(1) {
            Arg::Text(b"life") => Some("LifeLeechRate"),
            Arg::Text(b"mana") => Some("ManaLeechRate"),
            Arg::Text(b"energy shield") => Some("EnergyShieldLeechRate"),
            Arg::Text(_) | Arg::Number(_) | Arg::Nil => None,
        };
        let (Some(number), Some(name)) = (tonumber(Scalar::String(number)), name) else {
            return Ok(ParseResult {
                mods: None,
                extra: None,
            });
        };
        let value = if self.negate { -number } else { number };
        Mods([(self.of)(stat(name), lit(value))]).apply(args, cx)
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

    fn leech(handler: &LeechRate, resource: &str, number: &str) -> ParseResult {
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures = [resource, number].map(|text| Captured::Text(text.as_bytes().into()));
        handler.apply(&Args::special(&captures), &mut cx).unwrap()
    }

    #[test]
    fn leech_rate_names_the_resource_and_signs_the_number_or_answers_nil() {
        let slower = LeechRate {
            of: StatName::inc,
            negate: true,
        };
        let less = LeechRate {
            of: StatName::more,
            negate: true,
        };
        let rate = |name, kind, value| list_mod(name, kind, ModValue::Number(value));
        let life = leech(&slower, "life", "10");
        assert_eq!(
            life.mods,
            Some(vec![rate("LifeLeechRate", ModKind::Inc, -10.0)])
        );
        let shield = leech(&less, "energy shield", "5");
        let want = rate("EnergyShieldLeechRate", ModKind::More, -5.0);
        assert_eq!(shield.mods, Some(vec![want]));
        let nil = ParseResult {
            mods: None,
            extra: None,
        };
        assert_eq!(leech(&slower, "rage", "10"), nil);
        assert_eq!(leech(&slower, "life and mana", "10"), nil);
    }
}
