//! Skills a line grants.

// Behaviour reference: Modules/ModParser.lua grantedExtraSkill (lines 2224-2231) @ 868135ae

use tc_core::ParseResult;
use tc_core::model::ModValue;

use super::super::{Arg, Args, HandlerCx, HandlerError, SpecialHandler};
use super::{Num, Source, fields, list_mod};

/// `grantedExtraSkill(name, level)`: an `ExtraSkill` mod for the gem PoB knows by `name`, less
/// any " skill", at `tonumber(level)`; no list for a name PoB does not know.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ExtraSkill {
    name: Source,
    level: Num,
}

/// `grantedExtraSkill(name, level)`.
pub(crate) const fn extra_skill(name: Source, level: Num) -> ExtraSkill {
    ExtraSkill { name, level }
}

impl SpecialHandler for ExtraSkill {
    fn apply(&self, args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
        let Arg::Text(name) = self.name.arg(args) else {
            return Err(HandlerError::Lua);
        };
        let name = str::from_utf8(name).map_err(|_| HandlerError::Unrepresentable)?;
        let Some(skill_id) = cx.tables.gem_id_lookup.get(&*name.replace(" skill", "")) else {
            return Ok(ParseResult {
                mods: None,
                extra: None,
            });
        };
        let level = self.level.to_number(args, cx.tables)?;
        let value = fields([
            ("skillId", Some(ModValue::Str(skill_id.clone()))),
            ("level", level.map(ModValue::Number)),
        ])?;
        Ok(ParseResult {
            mods: Some(vec![list_mod("ExtraSkill", value, Box::default(), cx)?]),
            extra: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::model::TableKey;
    use tc_data::ParserTables;

    use super::super::{cap, lit, num};
    use super::*;
    use crate::handlers::GemData;
    use crate::scan::Captured;

    /// The `level` field of the mod `handler` gives for `captures`, `None` without one.
    fn level(handler: ExtraSkill, captures: &[&str]) -> Result<Option<ModValue>, HandlerError> {
        let mut tables = ParserTables::default();
        let gem = ("fireball".into(), "FireballPlayer".into());
        tables.gem_id_lookup.insert(gem.0, gem.1);
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures: Vec<_> = (captures.iter())
            .map(|capture| Captured::Text(capture.as_bytes().into()))
            .collect();
        let got = handler.apply(&Args::special(&captures), &mut cx)?;
        let Some(ModValue::Table(value)) = got
            .mods
            .and_then(|mods| mods.first().cloned())
            .map(|m| m.value)
        else {
            panic!("an ExtraSkill mod holds a table");
        };
        Ok(value.get(&TableKey::Str("level".into())).cloned())
    }

    #[test]
    fn extra_skill_level_is_tonumber_of_its_value_and_nil_leaves_it_out() {
        let name = Source::Cap(1);
        let cases = [
            (extra_skill(name, lit(1.0)), &["fireball"][..], Some(1.0)),
            (
                extra_skill(name, cap(2)),
                &["fireball", " 0x10 "],
                Some(16.0),
            ),
            (extra_skill(name, cap(2)), &["fireball", "high"], None),
            (extra_skill(name, cap(2)), &["fireball"], None),
            (extra_skill(name, num()), &["fireball"], None),
        ];
        for (handler, captures, want) in cases {
            let got = level(handler, captures).unwrap();
            assert_eq!(got, want.map(ModValue::Number), "{captures:?}");
        }
    }

    #[test]
    fn extra_skill_name_that_is_not_a_string_raises() {
        let got = level(extra_skill(Source::Cap(2), lit(1.0)), &["fireball"]);
        assert!(matches!(got, Err(HandlerError::Lua)));
    }
}
