// Behaviour reference: Modules/ModParser.lua parseMod, the value logic per form
// (lines 6795-6992) @ 868135ae

use std::borrow::Cow;
use std::collections::BTreeMap;

use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::{ConditionTag, ModKind, ModName, ModValue, OneOrList, Tag, TagKind, VarId};
use tc_core::{ParseResult, RequestBudget};
use tc_data::{FlagType, Form, Fragment, NameEntry, TagSpec};

use crate::Rules;
use crate::assemble::{Formed, assemble};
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
        Form::Dmg
        | Form::DmgAttacks
        | Form::DmgBoth
        | Form::DmgSpells
        | Form::DmgThorns
        | Form::DmgThornsBase
        | Form::DmgThornsLife
        | Form::Doubled
        | Form::Immune => return Err(Stop::Unanswered),
    })
}

/// A mod of the scanned name, its table's fields merged first.
fn named<'r>(
    name: Option<&'r NameEntry>,
    kind: ModKind,
    value: Option<ModValue>,
) -> Option<Formed<'r>> {
    name.map(|name| Formed {
        names: Cow::Borrowed(&name.names),
        name_fragment: Some(&name.fragment),
        kind,
        value,
        suffix: None,
        extra_tags: None,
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
    let name = second_capture(scanned)?.and_then(|key| table.get(key));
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
    let damage = second_capture(scanned)?.and_then(|key| rules.damage_types.get(key));
    let Some(damage) = damage else {
        return Err(early(Some(Vec::new()), &scanned.line, budget));
    };
    let name = ModName::intern(&format!("{damage}Degen"), budget)?;
    Ok(Some(Formed {
        names: Cow::Owned(OneOrList::One(name)),
        name_fragment: None,
        kind: ModKind::Base,
        value,
        suffix: Some(""),
        extra_tags: None,
    }))
}

/// The `FLAG` form: the flag type's name, type and value, or a `FLAG` mod set to `true`.
fn flag(flag: &FlagType) -> Formed<'_> {
    let (name, kind, value) = match flag {
        FlagType::Name(name) => (name, ModKind::Flag, ModValue::Bool(true)),
        FlagType::Mod { name, kind, value } => (name, *kind, ModValue::Number(*value)),
    };
    Formed {
        names: Cow::Owned(OneOrList::One(name.clone())),
        name_fragment: None,
        kind,
        value: Some(value),
        suffix: None,
        extra_tags: None,
    }
}

/// `formCap[2]` as a table key: its text, `None` for `nil` or a position (a number key no
/// table holds).
fn second_capture<'s>(scanned: &'s Scanned<'_>) -> Result<Option<&'s str>, Stop> {
    match scanned.form_captures.get(1) {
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
    use tc_data::{Entry, Misc};
    use tc_luapat::Search;

    use super::*;
    use crate::testing::{answer, list_mod, name, parse, rules, table};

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
        rules.pre_flags = table(vec![("^taken ", Entry::Static(pre))], Search::Pattern);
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
