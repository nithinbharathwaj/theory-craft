// Behaviour reference: Modules/ModParser.lua parseMod, the value logic per form
// (lines 6795-6992) @ 868135ae

use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::model::{ModKind, ModValue};
use tc_core::{ParseResult, RequestBudget};
use tc_data::Form;

use crate::assemble::{Formed, assemble};
use crate::pipeline::{Scanned, Stop, early};
use crate::scan::Captured;

/// The form's value logic, then assembly; [`Stop::Unanswered`] for a form not implemented.
pub(crate) fn apply(
    scanned: &Scanned<'_>,
    budget: &mut RequestBudget,
) -> Result<ParseResult, Stop> {
    let value = || form_value(scanned.form_captures.first());
    let (kind, value) = match scanned.form {
        Form::Inc => (ModKind::Inc, value()?),
        Form::Red => (ModKind::Inc, negate(value()?.as_ref())?),
        Form::More => (ModKind::More, value()?),
        Form::Less => (ModKind::More, negate(value()?.as_ref())?),
        Form::Override => (ModKind::Override, value()?),
        Form::Chance | Form::Pen | Form::BaseCost | Form::TotalCost => (ModKind::Base, value()?),
        Form::Base
        | Form::Degen
        | Form::DegenFlat
        | Form::DegenPercent
        | Form::Dmg
        | Form::DmgAttacks
        | Form::DmgBoth
        | Form::DmgSpells
        | Form::DmgThorns
        | Form::DmgThornsBase
        | Form::DmgThornsLife
        | Form::Doubled
        | Form::Flag
        | Form::Gain
        | Form::Grants
        | Form::GrantsGlobal
        | Form::Immune
        | Form::Lose
        | Form::RegenFlat
        | Form::RegenPercent
        | Form::Removes => return Err(Stop::Unanswered),
    };
    let Some(name) = scanned.name else {
        return Err(early(Some(Vec::new()), &scanned.line, budget));
    };
    let formed = Formed {
        names: &name.names,
        name_fragment: &name.fragment,
        kind,
        value,
        suffix: None,
    };
    assemble(scanned, &formed, budget)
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
