//! The "Extra skill/support" to "Crit" sections of `specialModList`
//! (design note 0007 §7.4, M2-17).

// Behaviour reference: Modules/ModParser.lua grantedExtraSkill (lines 2224-2231) and
// specialModList "grants skill" (line 3675) @ 868135ae

use tc_core::ParseResult;
use tc_core::model::{
    KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Modifier, TableKey,
};

use super::{Arg, Args, Binding, HandlerCx, HandlerError};
use crate::pipeline::mod_bytes;

pub(super) const BINDINGS: &[Binding] = &[Binding::special(
    "^grants skill: (%D+)$",
    "f1f02d6ad41cc66c",
    &grants_skill,
)];

/// `function(_, skill) return grantedExtraSkill(skill, 1) end`.
fn grants_skill(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    granted_extra_skill(args.cap(1), 1.0, cx)
}

/// `grantedExtraSkill(name, level)`: an `ExtraSkill` mod for the gem PoB knows by `name`, less
/// any " skill", or no list.
fn granted_extra_skill(
    name: Arg<'_>,
    level: f64,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let Arg::Text(name) = name else {
        return Err(HandlerError::Lua);
    };
    let name = str::from_utf8(name).map_err(|_| HandlerError::Unrepresentable)?;
    let Some(skill_id) = cx.tables.gem_id_lookup.get(&*name.replace(" skill", "")) else {
        return Ok(ParseResult {
            mods: None,
            extra: None,
        });
    };
    let mut value = LuaTable::new();
    let fields = [
        ("skillId", ModValue::Str(skill_id.clone())),
        ("level", ModValue::Number(level)),
    ];
    for (key, field) in fields {
        (value.insert(TableKey::Str(key.into()), field))
            .map_err(|_| HandlerError::Unrepresentable)?;
    }
    let extra_skill = Modifier {
        name: ModName::from_pob("ExtraSkill"),
        kind: ModKind::List,
        value: ModValue::Table(value),
        flags: ModFlags::empty(),
        keyword_flags: KeywordFlags::empty(),
        source: None,
        tags: Box::default(),
    };
    cx.budget.reserve_bytes(mod_bytes(&extra_skill))?;
    Ok(ParseResult {
        mods: Some(vec![extra_skill]),
        extra: None,
    })
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_data::ParserTables;

    use super::*;
    use crate::scan::Captured;

    fn grants(name: &str) -> ParseResult {
        grants_within(name, &mut RequestBudget::default()).unwrap()
    }

    fn grants_within(name: &str, budget: &mut RequestBudget) -> Result<ParseResult, HandlerError> {
        let mut tables = ParserTables::default();
        tables
            .gem_id_lookup
            .insert("fireball".into(), "FireballPlayer".into());
        let mut cx = HandlerCx {
            budget,
            tables: &tables,
        };
        let captures = [Captured::Text(name.as_bytes().into())];
        grants_skill(&Args::special(&captures), &mut cx)
    }

    #[test]
    fn grants_skill_known_gem_less_skill_word_is_a_level_one_extra_skill() {
        let mut value = LuaTable::new();
        let fields = [
            ("skillId", ModValue::Str("FireballPlayer".into())),
            ("level", ModValue::Number(1.0)),
        ];
        for (key, field) in fields {
            value.insert(TableKey::Str(key.into()), field).unwrap();
        }
        let want = Modifier {
            name: ModName::from_pob("ExtraSkill"),
            kind: ModKind::List,
            value: ModValue::Table(value),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: Box::default(),
        };
        for name in ["fireball", "fireball skill", "fire skillball"] {
            assert_eq!(grants(name).mods, Some(vec![want.clone()]), "{name}");
            assert_eq!(grants(name).extra, None);
        }
    }

    #[test]
    fn grants_skill_charges_the_budget_for_its_mod() {
        let mods = grants("fireball").mods.unwrap();
        let bytes = mod_bytes(&mods[0]);
        let limits = |bytes| BudgetLimits::default().with(Counter::Memory, bytes);
        let mut enough = RequestBudget::new(limits(u64::try_from(bytes).unwrap()));
        assert!(grants_within("fireball", &mut enough).is_ok());
        let mut short = RequestBudget::new(limits(u64::try_from(bytes - 1).unwrap()));
        let got = grants_within("fireball", &mut short);
        assert!(matches!(
            got,
            Err(HandlerError::Request(crate::Error::Budget(_)))
        ));
    }

    #[test]
    fn grants_skill_unknown_gem_is_no_list() {
        let got = grants("fireballs");
        assert_eq!((got.mods, got.extra), (None, None));
    }
}
