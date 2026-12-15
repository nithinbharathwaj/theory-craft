// Behaviour reference: Modules/ModParser.lua parseMod, the value logic per form
// (lines 6795-6992) @ 868135ae

mod immune;

use std::borrow::Cow;
use std::collections::BTreeMap;

use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{
    ConditionTag, KeywordFlags, ModFlags, ModKind, ModName, ModValue, OneOrList, Tag, TagKind,
    VarId,
};
use tc_core::{ParseResult, RequestBudget};
use tc_data::{FlagType, Form, Fragment, NameEntry, TagSpec};

use crate::Rules;
use crate::assemble::{Formed, PerMod, assemble};
use crate::pipeline::{Scanned, Stop, early};
use crate::scan::{Captured, scan};

/// The form's value logic, then assembly; [`Stop::Unanswered`] for a form not implemented.
pub(crate) fn apply<'r>(
    rules: &'r Rules,
    scanned: &mut Scanned<'r>,
    budget: &mut RequestBudget,
) -> Result<ParseResult, Stop> {
    match formed(rules, scanned, budget)? {
        Some(formed) => assemble(scanned, &formed, budget),
        None => Err(early(Some(Vec::new()), &scanned.line, budget)),
    }
}

/// PoB's `modName`, `modType`, `modValue`, `modSuffix` and `modExtraTags` after the form's
/// branch; `None` when `modName` is `nil`.
fn formed<'r>(
    rules: &'r Rules,
    scanned: &mut Scanned<'r>,
    budget: &mut RequestBudget,
) -> Result<Option<Formed<'r>>, Stop> {
    let value = form_value(scanned.form_captures.first());
    let name = scanned.name;
    let (base, inc, more) = (ModKind::Base, ModKind::Inc, ModKind::More);
    Ok(match scanned.form {
        Form::Inc => named(name, inc, value?),
        Form::Red => named(name, inc, negate(value?.as_ref())?),
        Form::More => named(name, more, value?),
        Form::Less => named(name, more, negate(value?.as_ref())?),
        Form::Override => named(name, ModKind::Override, value?),
        Form::Chance | Form::Pen | Form::BaseCost | Form::TotalCost => named(name, base, value?),
        Form::Base | Form::Gain | Form::GrantsGlobal => {
            suffixed(rules, scanned, value?, None, budget)?
        }
        Form::Lose => suffixed(rules, scanned, negate(value?.as_ref())?, None, budget)?,
        Form::Grants => suffixed(rules, scanned, value?, Some(hand_attack()), budget)?,
        Form::Removes => {
            let value = negate(value?.as_ref())?;
            suffixed(rules, scanned, value, Some(hand_attack()), budget)?
        }
        Form::RegenPercent => by_capture(&rules.regens, scanned, value?, Some("Percent"))?,
        Form::RegenFlat => by_capture(&rules.regens, scanned, value?, None)?,
        Form::DegenPercent => by_capture(&rules.degens, scanned, value?, Some("Percent"))?,
        Form::DegenFlat => by_capture(&rules.degens, scanned, value?, None)?,
        Form::Degen => return degen(rules, scanned, value?, budget),
        Form::Flag => scanned.flag.map(flag),
        Form::Dmg => damage(rules, scanned, None, budget)?,
        Form::DmgAttacks => damage(rules, scanned, Some(keyword(KeywordFlags::ATTACK)), budget)?,
        Form::DmgSpells => damage(rules, scanned, Some(keyword(KeywordFlags::SPELL)), budget)?,
        Form::DmgBoth => {
            let both = keyword(KeywordFlags::ATTACK | KeywordFlags::SPELL);
            damage(rules, scanned, Some(both), budget)?
        }
        Form::DmgThorns => damage(rules, scanned, Some(thorns()), budget)?,
        Form::DmgThornsBase => thorns_base(rules, scanned, None, budget)?,
        Form::DmgThornsLife => {
            damage_type(rules, scanned, 0, budget)?;
            let percents = [2, 3].map(|n| capture_number(scanned.form_captures.get(n - 1)));
            let tags = percents.map(|percent| life_percent(percent).map(|tag| Box::from([tag])));
            let [first, second] = tags;
            let tags = TagSpec::PerMod(Box::from([first?, second?]));
            let extra = Fragment {
                tags,
                ..Fragment::default()
            };
            thorns_base(rules, scanned, Some(extra), budget)?
        }
        Form::Doubled => doubled(scanned.name, budget)?,
        Form::Immune => immune::immune(rules, scanned, budget)?,
    })
}

/// A mod of the scanned name, its table's fields merged first.
fn named<'r>(
    name: Option<&'r NameEntry>,
    kind: ModKind,
    value: Option<ModValue>,
) -> Option<Formed<'r>> {
    name.map(|name| Formed {
        name_fragment: Some(Cow::Borrowed(&name.fragment)),
        ..Formed::new(Cow::Borrowed(&name.names), kind, value)
    })
}

/// A `BASE` mod of the scanned name with the suffix `suffixTypes` gives, scanned plain.
fn suffixed<'r>(
    rules: &'r Rules,
    scanned: &mut Scanned<'r>,
    value: Option<ModValue>,
    extra_tags: Option<Fragment>,
    budget: &mut RequestBudget,
) -> Result<Option<Formed<'r>>, Stop> {
    let suffix = scan(&rules.suffixes, &mut scanned.line, budget)?.map(|hit| &**hit.value);
    Ok(
        named(scanned.name, ModKind::Base, value).map(|formed| Formed {
            suffix,
            extra_tags,
            ..formed
        }),
    )
}

/// A `BASE` mod named by `table[formCap[2]]`, the scanned name dropped.
fn by_capture<'r>(
    table: &'r BTreeMap<Box<str>, NameEntry>,
    scanned: &Scanned<'r>,
    value: Option<ModValue>,
    suffix: Option<&'r str>,
) -> Result<Option<Formed<'r>>, Stop> {
    let name = capture_key(scanned, 1)?.and_then(|key| table.get(key));
    Ok(named(name, ModKind::Base, value).map(|formed| Formed { suffix, ..formed }))
}

/// `dmgTypes[formCap[2]] .. "Degen"` with the empty suffix; `{}` and the line when the damage
/// type is unknown.
fn degen<'r>(
    rules: &'r Rules,
    scanned: &Scanned<'r>,
    value: Option<ModValue>,
    budget: &mut RequestBudget,
) -> Result<Option<Formed<'r>>, Stop> {
    let damage = damage_type(rules, scanned, 1, budget)?;
    let name = ModName::intern(&format!("{damage}Degen"), budget)?;
    Ok(Some(Formed {
        suffix: Some(""),
        ..Formed::new(Cow::Owned(OneOrList::One(name)), ModKind::Base, value)
    }))
}

/// `dmgTypes[formCap[n + 1]]`; `{}` and the line when it is unknown.
fn damage_type<'r>(
    rules: &'r Rules,
    scanned: &Scanned<'_>,
    n: usize,
    budget: &mut RequestBudget,
) -> Result<&'r str, Stop> {
    let damage = capture_key(scanned, n)?.and_then(|key| rules.damage_types.get(key));
    damage
        .map(|damage| &**damage)
        .ok_or_else(|| early(Some(Vec::new()), &scanned.line, budget))
}

/// `{ damageType.."Min", damageType.."Max" }` of `dmgTypes[formCap[3]]`, valued
/// `{ tonumber(formCap[1]), tonumber(formCap[2]) }`; `modFlag or default_flag`.
fn damage<'r>(
    rules: &'r Rules,
    scanned: &Scanned<'r>,
    default_flag: Option<Fragment>,
    budget: &mut RequestBudget,
) -> Result<Option<Formed<'r>>, Stop> {
    let damage = damage_type(rules, scanned, 2, budget)?;
    let number = |n| capture_number(scanned.form_captures.get(n)).map(ModValue::Number);
    Ok(Some(Formed {
        values: PerMod::Each(vec![number(0), number(1)]),
        default_mod_flag: default_flag,
        ..Formed::new(min_max(damage, budget)?, ModKind::Base, None)
    }))
}

/// Thorns damage of `dmgTypes[formCap[1]]` valued `{ 1, 1 }`, its name table and default flag
/// both `ModFlag.Thorns`.
fn thorns_base<'r>(
    rules: &'r Rules,
    scanned: &Scanned<'r>,
    extra_tags: Option<Fragment>,
    budget: &mut RequestBudget,
) -> Result<Option<Formed<'r>>, Stop> {
    let damage = damage_type(rules, scanned, 0, budget)?;
    let one = Some(ModValue::Number(1.0));
    Ok(Some(Formed {
        name_fragment: Some(Cow::Owned(thorns())),
        values: PerMod::Each(vec![one.clone(), one]),
        extra_tags,
        default_mod_flag: Some(thorns()),
        ..Formed::new(min_max(damage, budget)?, ModKind::Base, None)
    }))
}

fn min_max<'r>(
    damage: &str,
    budget: &mut RequestBudget,
) -> Result<Cow<'r, OneOrList<ModName>>, Stop> {
    let min = ModName::intern(&format!("{damage}Min"), budget)?;
    let max = ModName::intern(&format!("{damage}Max"), budget)?;
    Ok(Cow::Owned(OneOrList::List(vec![min, max])))
}

fn keyword(keyword_flags: KeywordFlags) -> Fragment {
    Fragment {
        keyword_flags,
        ..Fragment::default()
    }
}

fn thorns() -> Fragment {
    Fragment {
        flags: ModFlags::THORNS,
        ..Fragment::default()
    }
}

/// `{ type = "PercentStat", stat = "Life", percent = percent }`; without a percent the model
/// holds no such tag.
fn life_percent(percent: Option<f64>) -> Result<Tag, Stop> {
    let percent = percent.ok_or(Stop::Unanswered)?;
    tag([
        ("type", CanonValue::Str("PercentStat".into())),
        ("stat", CanonValue::Str("Life".into())),
        ("percent", CanonValue::Number(percent)),
    ])
}

/// The scanned name and `Multiplier:<name>Doubled`, a `MORE` 100 and an `OVERRIDE` 1, the
/// first tagged by the multiplier with a global limit of 100. PoB writes the second name into
/// the `modNameList` entry; this builds a new list instead.
fn doubled<'r>(
    name: Option<&'r NameEntry>,
    budget: &mut RequestBudget,
) -> Result<Option<Formed<'r>>, Stop> {
    let Some(name) = name else {
        return Ok(None);
    };
    let mut names = match &name.names {
        OneOrList::One(first) => vec![first.clone()],
        OneOrList::List(names) => names.clone(),
    };
    let base = names.first().ok_or(Stop::Unanswered)?.to_pob();
    let multiplier = ModName::intern(&format!("Multiplier:{base}Doubled"), budget)?;
    match names.get_mut(1) {
        Some(second) => *second = multiplier,
        None => names.push(multiplier),
    }
    let limit = tag([
        ("type", CanonValue::Str("Multiplier".into())),
        ("var", CanonValue::Str(format!("{base}Doubled"))),
        ("globalLimit", CanonValue::Number(100.0)),
        (
            "globalLimitKey",
            CanonValue::Str(format!("{base}DoubledLimit")),
        ),
    ])?;
    let extra = Fragment {
        tags: TagSpec::PerMod(Box::from([Box::from([limit])])),
        ..Fragment::default()
    };
    let number = |value| Some(ModValue::Number(value));
    Ok(Some(Formed {
        name_fragment: Some(Cow::Borrowed(&name.fragment)),
        kinds: PerMod::Each(vec![ModKind::More, ModKind::Override]),
        values: PerMod::Each(vec![number(100.0), number(1.0)]),
        extra_tags: Some(extra),
        ..Formed::new(Cow::Owned(OneOrList::List(names)), ModKind::More, None)
    }))
}

/// The tag of a PoB tag table; one the model cannot hold is unanswered.
fn tag<const N: usize>(fields: [(&str, CanonValue); N]) -> Result<Tag, Stop> {
    let table = fields
        .into_iter()
        .map(|(key, value)| (CanonKey::Str(key.into()), value))
        .collect();
    Tag::try_from(&CanonValue::Object(table)).map_err(|_| Stop::Unanswered)
}

/// The `FLAG` form: the flag type's name, type and value, or a `FLAG` mod set to `true`.
fn flag(flag: &FlagType) -> Formed<'_> {
    let (name, kind, value) = match flag {
        FlagType::Name(name) => (name, ModKind::Flag, ModValue::Bool(true)),
        FlagType::Mod { name, kind, value } => (name, *kind, ModValue::Number(*value)),
    };
    Formed::new(Cow::Owned(OneOrList::One(name.clone())), kind, Some(value))
}

/// `formCap[n + 1]` as a table key: its text, `None` for `nil` or a position (a number key no
/// table holds).
fn capture_key<'s>(scanned: &'s Scanned<'_>, n: usize) -> Result<Option<&'s str>, Stop> {
    match scanned.form_captures.get(n) {
        Some(Captured::Text(text)) => str::from_utf8(text).map(Some).map_err(|_| Stop::Unanswered),
        Some(Captured::Position(_)) | None => Ok(None),
    }
}

/// `{ tag = { type = "Condition", var = "{Hand}Attack" } }`, the extra tags of the local forms.
fn hand_attack() -> Fragment {
    let condition = ConditionTag {
        actor: None,
        vars: OneOrList::One(VarId::from_pob("{Hand}Attack")),
        neg: false,
    };
    Fragment {
        tags: TagSpec::One(Tag {
            kind: TagKind::Condition(condition),
            global_limit: None,
            unscalable: false,
        }),
        ..Fragment::default()
    }
}

/// `tonumber(formCap[1]) or formCap[1]`; `None` for `nil`.
fn form_value(capture: Option<&Captured>) -> Result<Option<ModValue>, Stop> {
    Ok(match capture {
        None => None,
        Some(Captured::Position(at)) => Some(ModValue::Number(position(*at)?)),
        Some(Captured::Text(text)) => Some(match tonumber(Scalar::String(text)) {
            Some(number) => ModValue::Number(number),
            None => ModValue::Str(str::from_utf8(text).map_err(|_| Stop::Unanswered)?.into()),
        }),
    })
}

/// `tonumber(capture)`.
fn capture_number(capture: Option<&Captured>) -> Option<f64> {
    match capture? {
        Captured::Text(text) => tonumber(Scalar::String(text)),
        Captured::Position(at) => position(*at).ok(),
    }
}

/// A position capture as a Lua number.
fn position(at: usize) -> Result<f64, Stop> {
    u32::try_from(at)
        .map(f64::from)
        .map_err(|_| Stop::Unanswered)
}

/// Lua's unary minus: IEEE negation of a number; on `nil`, or a string `tonumber` already
/// refused, Lua raises.
fn negate(value: Option<&ModValue>) -> Result<Option<ModValue>, Stop> {
    match value {
        Some(ModValue::Number(number)) => Ok(Some(ModValue::Number(-number))),
        _ => Err(Stop::Unanswered),
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_core::model::Modifier;
    use tc_data::Misc;
    use tc_luapat::Search;

    use super::*;
    use crate::handlers::Bound;
    use crate::testing::{answer, fragment, list_mod, name, parse, rules, table};

    fn damage(kind: ModKind, value: ModValue) -> Option<ParseResult> {
        answer(Some(vec![list_mod("Damage", kind, value)]), None)
    }

    #[test]
    fn apply_numeric_forms_set_the_kind_and_negate_the_reductions() {
        let mut rules = rules();
        let forms = [
            ("^(%d+)%% increased", Form::Inc),
            ("^(%d+)%% reduced", Form::Red),
            ("^(%d+)%% more", Form::More),
            ("^(%d+)%% less", Form::Less),
            ("^(%d+)%% chance", Form::Chance),
            ("^(%d+)%% override", Form::Override),
        ];
        rules.forms = table(forms.to_vec(), Search::Pattern);
        let cases = [
            ("increased", ModKind::Inc, 10.0),
            ("reduced", ModKind::Inc, -10.0),
            ("more", ModKind::More, 10.0),
            ("less", ModKind::More, -10.0),
            ("chance", ModKind::Base, 10.0),
            ("override", ModKind::Override, 10.0),
        ];
        for (word, kind, value) in cases {
            let line = format!("10% {word} Damage");
            assert_eq!(
                parse(&rules, &line),
                damage(kind, ModValue::Number(value)),
                "{line}"
            );
        }
        let zero = parse(&rules, "0% reduced Damage").unwrap().mods.unwrap();
        assert!(
            matches!(zero[0].value, ModValue::Number(x) if x.to_bits() == (-0.0_f64).to_bits())
        );
    }

    #[test]
    fn apply_cost_forms_are_base_mods_of_their_own_table_name() {
        for form in [Form::Pen, Form::BaseCost, Form::TotalCost] {
            let mut rules = rules();
            rules.forms = table(vec![("^(%d+) cost ", form)], Search::Pattern);
            let own = table(vec![("mana", name("ManaCost"))], Search::Plain);
            match form {
                Form::Pen => rules.penetrations = own,
                Form::BaseCost => rules.base_costs = own,
                _ => rules.costs = own,
            }
            let want = list_mod("ManaCost", ModKind::Base, ModValue::Number(5.0));
            let got = parse(&rules, "5 cost Mana Damage");
            assert_eq!(got, answer(Some(vec![want]), None), "{form}");
        }
    }

    fn base(name: &str, value: f64, tags: &[Tag]) -> Modifier {
        let mut base = list_mod(name, ModKind::Base, ModValue::Number(value));
        base.tags = tags.into();
        base
    }

    fn one(modifier: Modifier) -> Option<ParseResult> {
        answer(Some(vec![modifier]), None)
    }

    fn suffix_misc(names: &[&str], suffix: &str) -> NameEntry {
        let misc = Misc {
            mod_suffix: Some(suffix.into()),
            ..Misc::default()
        };
        NameEntry {
            names: OneOrList::List(names.iter().map(|name| ModName::from_pob(name)).collect()),
            fragment: Fragment {
                misc,
                ..Fragment::default()
            },
        }
    }

    #[test]
    fn apply_suffix_forms_scan_suffix_types_and_the_local_ones_add_the_hand_tag() {
        let mut rules = rules();
        let forms = [
            ("^(%d+) base ", Form::Base),
            ("^(%d+) gain ", Form::Gain),
            ("^(%d+) global ", Form::GrantsGlobal),
            ("^(%d+) lose ", Form::Lose),
            ("^(%d+) grants ", Form::Grants),
            ("^(%d+) removes ", Form::Removes),
        ];
        rules.forms = table(forms.to_vec(), Search::Pattern);
        rules.suffixes = table(vec![("taken", Box::from("Taken"))], Search::Plain);
        let life = suffix_misc(&["Life"], "Regen");
        rules.mod_names = table(
            vec![("damage", name("Damage")), ("life", life)],
            Search::Plain,
        );
        let hand = [hand_attack_tag()];
        let cases = [
            ("5 base Damage Taken", base("DamageTaken", 5.0, &[])),
            ("5 gain Damage Taken", base("DamageTaken", 5.0, &[])),
            ("5 global Damage Taken", base("DamageTaken", 5.0, &[])),
            ("5 lose Damage Taken", base("DamageTaken", -5.0, &[])),
            ("5 grants Damage Taken", base("DamageTaken", 5.0, &hand)),
            ("5 removes Damage Taken", base("DamageTaken", -5.0, &hand)),
            ("5 base Life Taken", base("LifeTaken", 5.0, &[])),
            ("5 base Life", base("LifeRegen", 5.0, &[])),
        ];
        for (line, want) in cases {
            assert_eq!(parse(&rules, line), one(want), "{line}");
        }
    }

    fn hand_attack_tag() -> Tag {
        let TagSpec::One(tag) = hand_attack().tags else {
            panic!("the hand tag is one tag");
        };
        assert_eq!(
            tag,
            Tag::try_from(&canon::decode(br#"{"type":"Condition","var":"{Hand}Attack"}"#).unwrap())
                .unwrap()
        );
        tag
    }

    #[test]
    fn apply_regen_and_degen_forms_name_the_mod_by_the_second_capture() {
        let mut rules = rules();
        let forms = [
            ("^(%d+) (%a+) regen%%", Form::RegenPercent),
            ("^(%d+) (%a+) regen", Form::RegenFlat),
            ("^(%d+) (%a+) degen%%", Form::DegenPercent),
            ("^(%d+) (%a+) degen", Form::DegenFlat),
            ("^(%d+) (%a+) burn", Form::Degen),
        ];
        rules.forms = table(forms.to_vec(), Search::Pattern);
        rules.regens = BTreeMap::from([("life".into(), name("LifeRegen"))]);
        rules.degens = BTreeMap::from([("life".into(), name("LifeDegen"))]);
        rules.damage_types = BTreeMap::from([("fire".into(), "Fire".into())]);
        let pre = Fragment {
            misc: suffix_misc(&[], "X").fragment.misc,
            ..Fragment::default()
        };
        rules.pre_flags = table(vec![("^taken ", Bound::Static(pre))], Search::Pattern);
        let cases = [
            ("5 Life regen%", base("LifeRegenPercent", 5.0, &[])),
            ("5 Life regen", base("LifeRegen", 5.0, &[])),
            ("5 Life degen%", base("LifeDegenPercent", 5.0, &[])),
            ("5 Life degen", base("LifeDegen", 5.0, &[])),
            ("5 Fire burn", base("FireDegen", 5.0, &[])),
            ("Taken 5 Fire burn", base("FireDegen", 5.0, &[])),
            ("Taken 5 Life degen", base("LifeDegenX", 5.0, &[])),
        ];
        for (line, want) in cases {
            assert_eq!(parse(&rules, line), one(want), "{line}");
        }
        assert_eq!(
            parse(&rules, "5 Mana regen"),
            answer(Some(vec![]), Some(" "))
        );
        assert_eq!(
            parse(&rules, "5 Cold burn"),
            answer(Some(vec![]), Some(" "))
        );
    }

    #[test]
    fn apply_flag_form_sets_the_flag_or_the_flag_type_mod() {
        let mut rules = rules();
        let curse = FlagType::Mod {
            name: ModName::from_pob("CurseEffectOnSelf"),
            kind: ModKind::More,
            value: -100.0,
        };
        let onslaught = FlagType::Name(ModName::from_pob("Condition:Onslaught"));
        rules.flag_types = table(
            vec![("hexproof", curse), ("onslaught", onslaught)],
            Search::Pattern,
        );
        let flag = list_mod("Condition:Onslaught", ModKind::Flag, ModValue::Bool(true));
        assert_eq!(parse(&rules, "You have Onslaught"), one(flag));
        let more = list_mod("CurseEffectOnSelf", ModKind::More, ModValue::Number(-100.0));
        assert_eq!(parse(&rules, "You have Hexproof"), one(more));
    }

    fn decoded(json: &str) -> Tag {
        Tag::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
    }

    fn flagged(mut modifier: Modifier, flags: u64, keyword_flags: u64, tags: &[Tag]) -> Modifier {
        modifier.flags = ModFlags::from_bits_retain(flags);
        modifier.keyword_flags = KeywordFlags::from_bits_retain(keyword_flags);
        modifier.tags = tags.into();
        modifier
    }

    #[test]
    fn apply_damage_forms_give_min_and_max_with_the_form_default_flag() {
        let mut rules = rules();
        let forms = [
            ("^(%d+)-(%d+) (%a+) dmg", Form::Dmg),
            ("^(%d+)-(%d+) (%a+) atk", Form::DmgAttacks),
            ("^(%d+)-(%d+) (%a+) spl", Form::DmgSpells),
            ("^(%d+)-(%d+) (%a+) both", Form::DmgBoth),
            ("^(%d+)-(%d+) (%a+) thorns", Form::DmgThorns),
            ("^(%a+) base thorns", Form::DmgThornsBase),
            ("^(%a+) life thorns (%d+) (%d+)", Form::DmgThornsLife),
        ];
        rules.forms = table(forms.to_vec(), Search::Pattern);
        rules.damage_types = BTreeMap::from([("fire".into(), "Fire".into())]);
        rules.mod_flags = table(vec![("with axes", fragment(16))], Search::Plain);
        let pair = |min: f64, max: f64, flags: u64, keyword: u64, tags: [&[Tag]; 2]| {
            let min = flagged(base("FireMin", min, &[]), flags, keyword, tags[0]);
            let max = flagged(base("FireMax", max, &[]), flags, keyword, tags[1]);
            answer(Some(vec![min, max]), None)
        };
        let (attack, spell, thorns) = (65_536, 131_072, 32);
        let cases = [
            ("1-2 Fire dmg", pair(1.0, 2.0, 0, 0, [&[], &[]])),
            ("1-2 Fire atk", pair(1.0, 2.0, 0, attack, [&[], &[]])),
            ("1-2 Fire spl", pair(1.0, 2.0, 0, spell, [&[], &[]])),
            (
                "1-2 Fire both",
                pair(1.0, 2.0, 0, attack | spell, [&[], &[]]),
            ),
            ("1-2 Fire thorns", pair(1.0, 2.0, thorns, 0, [&[], &[]])),
            ("1-2 Fire atk with Axes", pair(1.0, 2.0, 16, 0, [&[], &[]])),
            ("Fire base thorns", pair(1.0, 1.0, thorns, 0, [&[], &[]])),
            (
                "Fire base thorns with Axes",
                pair(1.0, 1.0, thorns | 16, 0, [&[], &[]]),
            ),
        ];
        for (line, want) in cases {
            assert_eq!(parse(&rules, line), want, "{line}");
        }
        let life = |percent: u32| {
            decoded(&format!(
                r#"{{"percent":{percent},"stat":"Life","type":"PercentStat"}}"#
            ))
        };
        let want = pair(1.0, 1.0, thorns, 0, [&[life(5)], &[life(10)]]);
        assert_eq!(parse(&rules, "Fire life thorns 5 10"), want);
        assert_eq!(
            parse(&rules, "1-2 Cold dmg"),
            answer(Some(vec![]), Some(" "))
        );
    }

    #[test]
    fn apply_doubled_form_adds_a_limited_multiplier_without_touching_the_table() {
        let mut rules = rules();
        rules.forms = table(vec![("^doubled ", Form::Doubled)], Search::Pattern);
        let three = suffix_misc(&["Life", "Mana", "Spirit"], "");
        let names = vec![("damage", name("Damage")), ("three", three)];
        rules.mod_names = table(names, Search::Plain);
        let limit = decoded(
            r#"{"globalLimit":100,"globalLimitKey":"DamageDoubledLimit","type":"Multiplier","var":"DamageDoubled"}"#,
        );
        let mut more = list_mod("Damage", ModKind::More, ModValue::Number(100.0));
        more.tags = Box::from([limit]);
        let mark = list_mod(
            "Multiplier:DamageDoubled",
            ModKind::Override,
            ModValue::Number(1.0),
        );
        assert_eq!(
            parse(&rules, "Doubled Damage"),
            answer(Some(vec![more.clone(), mark.clone()]), None)
        );
        assert_eq!(
            parse(&rules, "Doubled Damage"),
            answer(Some(vec![more, mark]), None)
        );
        assert_eq!(parse(&rules, "Doubled Three"), None);
        assert_eq!(
            parse(&rules, "Doubled Life"),
            answer(Some(vec![]), Some("Life "))
        );
    }

    #[test]
    fn apply_value_is_a_number_a_lua_position_or_the_captured_text() {
        let mut rules = rules();
        let forms = [
            ("^at ()", Form::Inc),
            ("^(%a+) inc", Form::Inc),
            ("^(%a+) red", Form::Red),
            ("^plain ", Form::Inc),
        ];
        rules.forms = table(forms.to_vec(), Search::Pattern);
        assert_eq!(
            parse(&rules, "At Damage"),
            damage(ModKind::Inc, ModValue::Number(4.0))
        );
        let text = ModValue::Str("big".into());
        assert_eq!(parse(&rules, "Big inc Damage"), damage(ModKind::Inc, text));
        assert_eq!(parse(&rules, "Big red Damage"), None);
        assert_eq!(parse(&rules, "Plain Damage"), None);
        assert_eq!(
            parse(&rules, "Plain Life"),
            answer(Some(vec![]), Some("Life "))
        );
    }
}
