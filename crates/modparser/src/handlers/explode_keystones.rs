//! The "Explode mods" to "Legacy support" sections of `specialModList`
//! (design note 0007 §7.4, M2-11).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 2324, 2333, 2342, 2354, 2360,
// 2366, 2369, 2372, 2375, 2386, 2395, 2400, 2401, 2407, 2411, 2440, 2456, 2457, 2458, 2459, 2460,
// 2493, 2502, 2503, 2550, 2577, 2593, 2608, 2611, 2615, 2633, 2641, 2644, 2651, 2652, 2653, 2672,
// 2682, 2686, 2690, 2691, 2692, 2693), parseLeechRateMod (line 2310) @
// 868135ae

use tc_core::ParseResult;
use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::{
    HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey, Tag,
};

use super::combinators::Field::{
    self, Arg as Param, Bool, SkillTypeUpper, Str, Table, ToNumber, Upper,
};
use super::combinators::Source::{self, Cap, First};
use super::combinators::{
    Mods, Num, Stat, StatName, TagLit, TagTable, field, flag, global, lit, num, skill_type, stat,
    stat_upper, table, while_,
};
use super::{Arg, Args, Binding, HandlerCx, HandlerError, SpecialHandler};
use crate::pipeline::mod_bytes;

/// `{ type = "ActorCondition", actor = "enemy", var = "Cursed" }`.
const CURSED: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Cursed"))]);

/// `{ type = "ActorCondition", actor = "enemy", var = "Shocked" }`.
const SHOCKED: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Shocked"))]);

/// `{ type = "ActorCondition", actor = "enemy", var = "Bleeding" }`.
const BLEEDING: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Bleeding"))]);

/// `{ type = "ActorCondition", actor = "enemy", var = "Burning" }`.
const BURNING: TagLit = table(&[ACTOR, ENEMY, ("var", Str("Burning"))]);

/// `type = "ActorCondition"`.
const ACTOR: (&str, Field) = ("type", Str("ActorCondition"));

/// `actor = "enemy"`.
const ENEMY: (&str, Field) = ("actor", Str("enemy"));

/// `{ type = "SkillType", skillType = SkillType[firstToUpper(x)] }`, `x` the first capture.
const NAMED_TYPE: TagLit = table(&[
    ("type", Str("SkillType")),
    ("skillType", SkillTypeUpper(Cap(1))),
]);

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
    Binding::special(
        "^lose (%d+)%% life per second while you have no runic ward during effect$",
        "df5ecedb1036381c",
        &Mods([stat("LifeDegenPercent")
            .base(num())
            .tags(&[while_("NoRunicWard"), while_("UsingFlask")])]),
    ),
    Binding::special(
        "^(%d+)%% faster dodge roll$",
        "1128c7fc5a53980d",
        &Mods([stat("DodgeRollSpeed").inc(num())]),
    ),
    Binding::special(
        "^(%d+) rage regenerated for every (%d+) mana regeneration per second$",
        "9ca1505abab01093",
        &Mods([
            stat("RageRegen").base(num()).tag(table(&[
                ("type", Str("PerStat")),
                ("stat", Str("ManaRegen")),
                ("div", ToNumber(Cap(2))),
            ])),
            flag("Condition:CanGainRage"),
        ]),
    ),
    Binding::special(
        "^(%w+) recovery from regeneration is not applied$",
        "f58386be519da229",
        &Mods([stat_upper("UnaffectedBy", Cap(1), "Regen").flag()]),
    ),
    Binding::special(
        "^leech (%d+)%% faster$",
        "ca20d186bd37b1d9",
        &Mods([
            stat("LifeLeechRate").inc(num()),
            stat("ManaLeechRate").inc(num()),
            stat("EnergyShieldLeechRate").inc(num()),
        ]),
    ),
    Binding::special(
        "^skills cost %+(%d+) rage$",
        "71b8ffa55659eb05",
        &Mods([stat("RageCostBase").base(num())]),
    ),
    Binding::special(
        "^skills have %+(%d+) to rage cost$",
        "78a89a3fa1c892b5",
        &Mods([
            stat("RageCostBase").base(num()),
            flag("Condition:CanGainRage"),
        ]),
    ),
    Binding::special(
        "^regenerate ([%d%.]+) life per second per maximum energy shield$",
        "783c388d44dc429e",
        &Mods([stat("LifeRegen").base(num()).tag(table(&[
            ("type", Str("PerStat")),
            ("stat", Str("MaximumEnergyShield")),
            ("div", Field::Num(1.0)),
        ]))]),
    ),
    Binding::special(
        "^while not on full life, sacrifice ([%d%.]+)%% of ?m?a?x?i?m?u?m? mana per second to recover that much life$",
        "0dcc73ba89abc039",
        &Mods([
            stat("ManaDegenPercent").base(num()).tag(table(&[
                ("type", Str("Condition")),
                ("var", Str("FullLife")),
                ("neg", Bool(true)),
            ])),
            stat("LifeRecovery").base(lit(1.0)).tags(&[
                table(&[
                    ("type", Str("PercentStat")),
                    ("stat", Str("Mana")),
                    ("percent", Param(First)),
                ]),
                table(&[
                    ("type", Str("Condition")),
                    ("var", Str("FullLife")),
                    ("neg", Bool(true)),
                ]),
            ]),
        ]),
    ),
    Binding::special(
        "^maximum (%a+) damage reduction is (%d+)%%$",
        "0a1cce25ee8c119e",
        &Mods([stat_upper("", Cap(1), "DamageReductionMax").max(field(ToNumber(Cap(2))))]),
    ),
    Binding::special(
        "^(%d+)%% life recovery from flasks also applies to runic ward$",
        "9322005c88c02ab5",
        &Mods([stat("LifeFlaskRecoveryAppliesToWard").base(num())]),
    ),
    Binding::special(
        "^iron grip$",
        "bf824f3f7ebb889a",
        &Mods([
            stat("Damage")
                .inc(lit(1.0))
                .flags(ModFlags::SPELL)
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("Str")),
                    ("div", Field::Num(2.0)),
                ])),
            flag("NoStrBonusToLife"),
        ]),
    ),
    Binding::special(
        "^iron will$",
        "8add34a8ac629063",
        &Mods([
            stat("Damage")
                .inc(lit(1.0))
                .flags(ModFlags::PROJECTILE.union(ModFlags::ATTACK))
                .tag(table(&[
                    ("type", Str("PerStat")),
                    ("stat", Str("Str")),
                    ("div", Field::Num(2.0)),
                ])),
            flag("NoStrBonusToLife"),
        ]),
    ),
    Binding::special(
        "^(%a+) damage from (%a+) spells contributes to flammability and ignite magnitudes$",
        "5cf3fc1f07af0098",
        &Mods([stat_upper("", Cap(1), "CanIgnite").flag().tags(&[
            skill_type("Spell"),
            table(&[
                ("type", Str("SkillType")),
                ("skillType", SkillTypeUpper(Cap(2))),
            ]),
        ])]),
    ),
    Binding::special(
        "^ignite inflicted with (%a+) spells deals chaos damage instead of fire damage$",
        "42383a573ffa4e22",
        &Mods([
            flag("IgniteToChaos").tags(&[
                skill_type("Spell"),
                table(&[
                    ("type", Str("SkillType")),
                    ("skillType", SkillTypeUpper(Cap(1))),
                ]),
            ]),
            stat("SkillData")
                .list(field(Table(&[
                    ("key", Str("IgniteToChaos")),
                    ("value", Bool(true)),
                ])))
                .tags(&[
                    skill_type("Spell"),
                    table(&[
                        ("type", Str("SkillType")),
                        ("skillType", SkillTypeUpper(Cap(1))),
                    ]),
                ]),
        ]),
    ),
    Binding::special(
        "^enemies you kill have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "c9fa9e786b580f13",
        &by_chance(&[]),
    ),
    Binding::special(
        "^enemies you kill with empowered attacks have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "0b28270ab8bda99f",
        &by_chance(&[]),
    ),
    Binding::special(
        "^cursed enemies killed by you, or by allies in your presence, have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "7d9f96abb441c6b0",
        &by_chance(&[CURSED]),
    ),
    Binding::special(
        "^causes enemies to explode on critical kill, for (%d+)%% of their life as (.+) damage$",
        "78c6b8baa1ac936c",
        &always(&[]),
    ),
    Binding::special(
        "^enemies killed with attack or spell hits explode, dealing (%d+)%% of their life as (.+) damage$",
        "298978ea69ea4dd0",
        &always(&[]),
    ),
    Binding::special(
        "^shocked enemies you kill explode, dealing (%d+)%% of their life as (.+) damage which cannot shock$",
        "b2a453ac217d65c3",
        &always(&[SHOCKED]),
    ),
    Binding::special(
        "^bleeding enemies you kill explode, dealing (%d+)%% of their maximum life as (.+) damage$",
        "3b6fdc040db2ac1d",
        &always(&[BLEEDING]),
    ),
    Binding::special(
        "^burning enemies you kill have a (%d+)%% chance to explode, dealing a (.+) of their maximum life as (.+) damage$",
        "c36f577fad370ce8",
        &by_chance(&[BURNING]),
    ),
    Binding::special(
        "^warcries explode corpses dealing (%d+)%% of their life as (.+) damage$",
        "cf728c332cd611d0",
        &always(&[]),
    ),
    Binding::special(
        "^(%d+)%% chance for enemies you kill to explode, dealing (%d+)%% of their maximum life as (.+) damage$",
        "8f565ea043552144",
        &by_chance(&[]),
    ),
    Binding::special(
        "^(%a+) skills convert (%d+)%% of (%a+) damage to (%a+) damage$",
        "3a4c4b796ede221f",
        &Converts(&[NAMED_TYPE]),
    ),
    Binding::special(
        "^(%a+) spells convert (%d+)%% of (%a+) damage to (%a+) damage$",
        "c38bffbcf2a55177",
        &Converts(&[skill_type("Spell"), NAMED_TYPE]),
    ),
    Binding::special(
        "^base (%a+) duration is (%d+) seconds?$",
        "c8ae973fb3879f2d",
        &base_duration,
    ),
];

/// PoB's `explodeFunc(chance, amount, type, ...)`: `{ mod("ExplodeMod", "LIST", { type =
/// firstToUpper(type), value = chance, amount = amountNumber, keyOfScaledMod = "value" }, ...),
/// flag("CanExplode") }`, where `amountNumber` is `tonumber(amount)`, or 10 for `tenth` and 25
/// for `quarter`; `nil` without one.
#[derive(Debug)]
struct Explode {
    /// The parameter passed as `amount`.
    amount: Source,
    /// The two mods, without `amount`.
    mods: Mods<2>,
}

/// `function(chance, _, amount, type) return explodeFunc(chance, amount, type, ...) end`.
const fn by_chance(tags: &'static [TagLit]) -> Explode {
    const FIELDS: TagTable = &[
        ("type", Upper("", Cap(3), "")),
        ("value", Param(First)),
        ("keyOfScaledMod", Str("value")),
    ];
    Explode {
        amount: Cap(2),
        mods: Mods([
            stat("ExplodeMod").list(field(Table(FIELDS))).tags(tags),
            flag("CanExplode"),
        ]),
    }
}

/// `function(amount, _, type) return explodeFunc(100, amount, type, ...) end`.
const fn always(tags: &'static [TagLit]) -> Explode {
    const FIELDS: TagTable = &[
        ("type", Upper("", Cap(2), "")),
        ("value", Field::Num(100.0)),
        ("keyOfScaledMod", Str("value")),
    ];
    Explode {
        amount: First,
        mods: Mods([
            stat("ExplodeMod").list(field(Table(FIELDS))).tags(tags),
            flag("CanExplode"),
        ]),
    }
}

impl SpecialHandler for Explode {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let amount = match self.amount {
            First => args.first(),
            Cap(n) => args.cap(n),
        };
        let amount = match amount {
            Arg::Number(number) => Some(number),
            Arg::Text(text) => tonumber(Scalar::String(text)).or(match text {
                b"tenth" => Some(10.0),
                b"quarter" => Some(25.0),
                _ => None,
            }),
            Arg::Nil => None,
        };
        let Some(amount) = amount else {
            return Ok(ParseResult {
                mods: None,
                extra: None,
            });
        };
        let mut got = self.mods.apply(args, cx)?;
        let Some(explode) = got.mods.as_mut().and_then(|mods| mods.first_mut()) else {
            return Err(HandlerError::Unrepresentable);
        };
        let before = mod_bytes(explode);
        let ModValue::Table(table) = &mut explode.value else {
            return Err(HandlerError::Unrepresentable);
        };
        (table.insert(TableKey::Str("amount".into()), ModValue::Number(amount)))
            .map_err(|_| HandlerError::Unrepresentable)?;
        cx.budget
            .reserve_bytes(mod_bytes(explode).saturating_sub(before))?;
        Ok(got)
    }
}

/// `function(_, skillType, num, fromType, toType)`: `{ mod(firstToUpper(fromType) ..
/// "DamageConvertTo" .. firstToUpper(toType), "BASE", num, …) }`, with these tags.
#[derive(Debug)]
struct Converts(&'static [TagLit]);

impl SpecialHandler for Converts {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let from = first_to_upper(args.cap(3))?;
        let to = first_to_upper(args.cap(4))?;
        let tags = (self.0.iter())
            .map(|tag| tag.tag(args, cx.tables))
            .collect::<Result<_, _>>()?;
        let name = format!("{from}DamageConvertTo{to}");
        named(&name, ModKind::Base, args.cap(2), tags, cx)
    }
}

/// `function(_, ailment, num)`: `{ mod(firstToUpper(ailment:gsub("ing", "")) ..
/// "DurationBase", "OVERRIDE", num) }`.
fn base_duration(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let Arg::Text(ailment) = args.cap(1) else {
        return Err(HandlerError::Lua);
    };
    let ailment = str::from_utf8(ailment).map_err(|_| HandlerError::Unrepresentable)?;
    let ailment = ailment.replace("ing", "");
    let name = format!(
        "{}DurationBase",
        first_to_upper(Arg::Text(ailment.as_bytes()))?
    );
    named(&name, ModKind::Override, args.cap(2), Box::default(), cx)
}

/// PoB's `firstToUpper(x)`: a leading ASCII lowercase letter uppercased; raises on anything
/// but a string.
fn first_to_upper(text: Arg<'_>) -> Result<String, HandlerError> {
    let Arg::Text(text) = text else {
        return Err(HandlerError::Lua);
    };
    let mut text = str::from_utf8(text)
        .map_err(|_| HandlerError::Unrepresentable)?
        .to_owned();
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    Ok(text)
}

/// The one mod `mod(name, kind, value, tags…)`, its name interned and the mod charged.
fn named(
    name: &str,
    kind: ModKind,
    value: Arg<'_>,
    tags: Box<[Tag]>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let value = match value {
        Arg::Number(number) => ModValue::Number(number),
        Arg::Text(text) => ModValue::Str(
            str::from_utf8(text)
                .map_err(|_| HandlerError::Unrepresentable)?
                .into(),
        ),
        Arg::Nil => return Err(HandlerError::Unrepresentable),
    };
    let modifier = Modifier {
        name: ModName::intern(name, cx.budget)?,
        kind,
        value,
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags,
        hidden_tags: HiddenTags::default(),
        source_slot: None,
        parsed_line: None,
    };
    cx.budget.reserve_bytes(mod_bytes(&modifier))?;
    Ok(ParseResult {
        mods: Some(vec![modifier]),
        extra: None,
    })
}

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
    use tc_core::canon::{self, CanonValue};
    use tc_core::model::{ModKind, ModValue};
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::{GemData, bound_special};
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

    /// The answer of `handler` for `captures`, with three skill types dumped.
    fn call(handler: &dyn SpecialHandler, captures: &[&str]) -> Option<Vec<Modifier>> {
        let mut tables = ParserTables::default();
        let skill_types = [("Spell".into(), 2), ("Cold".into(), 9), ("Fire".into(), 28)];
        tables
            .enums
            .insert("SkillType".into(), skill_types.into_iter().collect());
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
    fn explode_reads_the_amount_as_a_number_or_a_fraction_word() {
        static BURNING_KILLS: Explode = by_chance(&[BURNING]);
        let quarter = call(&BURNING_KILLS, &["18", "quarter", "fire"]);
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"ExplodeMod","type":"LIST",
            "value":{"type":"Fire","value":18,"amount":25,"keyOfScaledMod":"value"},
            "#1":{"type":"ActorCondition","actor":"enemy","var":"Burning"}},
            {"flags":0,"keywordFlags":0,"name":"CanExplode","type":"FLAG","value":true}]"##,
        );
        assert_eq!(quarter, want);
        let tenth = call(&BURNING_KILLS, &["18", "tenth", "fire"]).unwrap();
        let ModValue::Table(table) = &tenth[0].value else {
            panic!("ExplodeMod holds a table");
        };
        let amount = table.get(&TableKey::Str("amount".into()));
        assert_eq!(amount, Some(&ModValue::Number(10.0)));
        assert_eq!(call(&BURNING_KILLS, &["18", "half", "fire"]), None);
        static ALWAYS: Explode = always(&[]);
        let hundred = call(&ALWAYS, &["5", "physical"]);
        let want = pob(
            r#"[{"flags":0,"keywordFlags":0,"name":"ExplodeMod","type":"LIST",
            "value":{"type":"Physical","value":100,"amount":5,"keyOfScaledMod":"value"}},
            {"flags":0,"keywordFlags":0,"name":"CanExplode","type":"FLAG","value":true}]"#,
        );
        assert_eq!(hundred, want);
    }

    #[test]
    fn converts_and_base_duration_name_their_mod_from_the_captures() {
        let spells = bound_special(BINDINGS, "^(%a+) spells convert");
        let cold = call(spells, &["cold", "100", "fire", "chaos"]);
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"FireDamageConvertToChaos",
            "type":"BASE","value":"100","#1":{"skillType":2,"type":"SkillType"},
            "#2":{"skillType":9,"type":"SkillType"}}]"##,
        );
        assert_eq!(cold, want);
        let skills = bound_special(BINDINGS, "^(%a+) skills convert");
        let fire = call(skills, &["fire", "40", "cold", "lightning"]);
        let want = pob(
            r##"[{"flags":0,"keywordFlags":0,"name":"ColdDamageConvertToLightning",
            "type":"BASE","value":"40","#1":{"skillType":28,"type":"SkillType"}}]"##,
        );
        assert_eq!(fire, want);
        let bleed = call(&base_duration, &["bleeding", "1"]);
        let want = pob(r#"[{"flags":0,"keywordFlags":0,"name":"BleedDurationBase",
            "type":"OVERRIDE","value":"1"}]"#);
        assert_eq!(bleed, want);
        let poison = call(&base_duration, &["poison", "2"]).unwrap();
        assert_eq!(poison[0].name.to_pob(), "PoisonDurationBase");
    }
}
