//! The "Buffs/debuffs" section of `specialModList`
//! (design note 0007 §7.4, M2-20).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 4296, 4339, 4352, 4355, 4359,
// 4384, 4387, 4388, 4392, 4407, 4410, 4414, 4437, 4438, 4449, 4486, 4499, 4503, 4532, 4545, 4559,
// 4566, 4569, 4621, 4649, 4670, 4671, 4680, 4681, 4710, 4711) @ 868135ae

use tc_core::ParseResult;
use tc_core::model::{HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier};

use super::combinators::Field::{
    self, Arg as Param, Bool, Div, GemId, Num, Str, Strs, Table, ToNumber,
};
use super::combinators::Source::{Cap, First};
use super::combinators::{
    Mods, TagTable, field, fields, flag, list_mod, lit, num, per, skill_type, stat, stat_upper,
    table, while_,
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
        &Mods([stat("CurseEffect").inc(num()).tags(&[
            table(&[
                ("type", Str("MultiplierThreshold")),
                ("actor", Str("enemy")),
                ("var", Str("CurseExpired")),
                ("threshold", ToNumber(Cap(2))),
            ]),
            skill_type("AppliesCurse"),
        ])]),
    ),
    Binding::special(
        "^hits break (%d+)%% increased armour on targets with ailments$",
        "62f772ef2691676d",
        &Mods([stat("ArmourBreakPerHit").inc(num()).tag(table(&[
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
        ]))]),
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
];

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
        source_slot: None,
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
        let full = call(bound_special(BINDINGS, "on full"), &["life", "90", "mana"]);
        let want = pob(r#"[{"flags":0,"keywordFlags":0,"name":"FullLifePercentage",
            "type":"BASE","value":0.9}]"#);
        assert_eq!(full, want);
        let low = call(bound_special(BINDINGS, "on low"), &["mana", "35", "life"]);
        let want = pob(r#"[{"flags":0,"keywordFlags":0,"name":"LowManaPercentage",
            "type":"BASE","value":0.35}]"#);
        assert_eq!(low, want);
    }

    /// What `handler` gives for `captures`, against the committed tables.
    fn answer(
        handler: &dyn SpecialHandler,
        captures: &[Captured],
    ) -> Result<ParseResult, HandlerError> {
        let (_, tables) = load(&committed_files());
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        handler.apply(&Args::special(captures), &mut cx)
    }

    #[test]
    fn abyssal_resistance_and_lucky_hits_answer_nil_or_raise_as_lua_on_captures_of_no_text() {
        let text = |text: &str| Captured::Text(text.as_bytes().into());
        let position = answer(&abyssal_resistance, &[text("13"), Captured::Position(4)]);
        assert_eq!(position.unwrap().mods, None);
        let got = answer(&abyssal_resistance, &[text("x"), text("lightning")]);
        assert!(matches!(got, Err(HandlerError::Lua)));
        let got = answer(&lucky_hits, &[Captured::Position(1)]);
        assert!(matches!(got, Err(HandlerError::Lua)));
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
