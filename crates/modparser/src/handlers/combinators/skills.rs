//! Skills a line grants.

// Behaviour reference: Modules/ModParser.lua grantedExtraSkill (lines 2281-2301) @ 60e8e7c4

use tc_core::ParseResult;
use tc_core::model::ModValue;
use tc_data::ParserTables;

use super::super::{Arg, Args, GemData, HandlerCx, HandlerError, SpecialHandler};
use super::{Num, Source, fields, list_mod};

/// `grantedExtraSkill(name, level)`: an `ExtraSkill` mod at `tonumber(level)` for the skill
/// [`granted_skill`] finds; no list without one.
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
        let Some(skill_id) = granted_skill(&name.replace(" skill", ""), cx)? else {
            return Ok(ParseResult {
                mods: None,
                extra: None,
            });
        };
        let level = self.level.to_number(args, cx.tables)?;
        let value = fields([
            ("skillId", Some(ModValue::Str(skill_id.into()))),
            ("level", level.map(ModValue::Number)),
        ])?;
        Ok(ParseResult {
            mods: Some(vec![list_mod("ExtraSkill", value, Box::default(), cx)?]),
            extra: None,
        })
    }
}

/// The skill `grantedExtraSkill` grants for `name`, already without " skill": the gem PoB knows
/// by `name`, or by `name` less a leading "load " when that skill's base type is `name`; for a
/// support, the one item skill `itemSkillByName` has under its gem's secondary effect name, or
/// under the gem's name.
fn granted_skill<'a>(name: &str, cx: &HandlerCx<'a>) -> Result<Option<&'a str>, HandlerError> {
    let (tables, data): (&'a ParserTables, &'a GemData) = (cx.tables, cx.gems);
    let lookup = &tables.gem_id_lookup;
    let mut skill_id = lookup.get(name).map(|id| &**id);
    if skill_id.is_none()
        && let Some(ammo_id) = name.strip_prefix("load ").and_then(|ammo| lookup.get(ammo))
    {
        let ammo = data.skill(ammo_id).ok_or(HandlerError::Lua)?;
        let base_type = ammo.base_type_name.as_deref().map(str::to_ascii_lowercase);
        if base_type.as_deref() == Some(name) {
            skill_id = Some(ammo_id);
        }
    }
    let Some(skill_id) = skill_id else {
        return Ok(None);
    };
    if !data.skill(skill_id).ok_or(HandlerError::Lua)?.support {
        return Ok(Some(skill_id));
    }
    let gem = tables.gem_for_skill.get(skill_id);
    let gem = gem.and_then(|gem| data.gem(gem)).ok_or(HandlerError::Lua)?;
    let effect = gem.secondary_effect_name.as_deref().unwrap_or(&gem.name);
    Ok(tables.item_skill_by_name.get(effect).map(|id| &**id))
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::model::TableKey;

    use super::super::{cap, lit, num};
    use super::*;
    use crate::handlers::gem_data::{GemRecord, SkillRecord};
    use crate::scan::Captured;

    /// A gem id lookup and the skills and gems it reaches: Fireball, an ammunition skill whose
    /// base type is "Load Explosive Rounds", and supports whose gem names an item skill by its
    /// secondary effect, by its own name, or names none; one support has no gem.
    fn data() -> (ParserTables, GemData) {
        let mut tables = ParserTables::default();
        let lookup = [
            ("fireball", "FireballPlayer"),
            ("explosive rounds", "ExplosiveRoundsPlayer"),
            ("bone shrapnel", "SupportBoneShrapnelPlayer"),
            ("spire", "SupportSpirePlayer"),
            ("lonely", "SupportLonelyPlayer"),
            ("orphan", "SupportOrphanPlayer"),
        ];
        for (name, id) in lookup {
            tables.gem_id_lookup.insert(name.into(), id.into());
        }
        let gem_for_skill = [
            ("SupportBoneShrapnelPlayer", "Gems/Bone Shrapnel"),
            ("SupportSpirePlayer", "Gems/Spire"),
            ("SupportLonelyPlayer", "Gems/Lonely"),
        ];
        for (skill, gem) in gem_for_skill {
            tables.gem_for_skill.insert(skill.into(), gem.into());
        }
        let item_skills = [
            ("Bone Shrapnel Explosion", "BoneShrapnelExplosionPlayer"),
            ("Bone Shrapnel", "BoneShrapnelPlayer"),
            ("Spire", "SpirePlayer"),
        ];
        for (name, id) in item_skills {
            tables.item_skill_by_name.insert(name.into(), id.into());
        }
        let skill = |id: &str, support, base_type: Option<&str>| SkillRecord {
            id: id.into(),
            name: id.into(),
            support,
            base_type_name: base_type.map(Box::from),
        };
        let skills = [
            skill("FireballPlayer", false, None),
            skill(
                "ExplosiveRoundsPlayer",
                false,
                Some("Load Explosive Rounds"),
            ),
            skill("SupportBoneShrapnelPlayer", true, None),
            skill("SupportSpirePlayer", true, None),
            skill("SupportLonelyPlayer", true, None),
            skill("SupportOrphanPlayer", true, None),
        ];
        let gem = |name: &str, secondary: Option<&str>| GemRecord {
            id: format!("Gems/{name}").into(),
            name: name.into(),
            granted_effect: Box::default(),
            additional_granted_effects: Box::default(),
            secondary_effect_name: secondary.map(Box::from),
        };
        let gems = [
            gem("Bone Shrapnel", Some("Bone Shrapnel Explosion")),
            gem("Spire", None),
            gem("Lonely", None),
        ];
        (tables, GemData::from_records(&skills, &gems))
    }

    /// The mods `handler` gives for `captures` over [`data`].
    fn call(handler: ExtraSkill, captures: &[&str]) -> Result<ParseResult, HandlerError> {
        let (tables, gems) = data();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &gems,
        };
        let captures: Vec<_> = (captures.iter())
            .map(|capture| Captured::Text(capture.as_bytes().into()))
            .collect();
        handler.apply(&Args::special(&captures), &mut cx)
    }

    /// The `key` field of the one mod `handler` gives for `captures`, `None` without one.
    fn field(
        handler: ExtraSkill,
        captures: &[&str],
        key: &str,
    ) -> Result<Option<ModValue>, HandlerError> {
        let got = call(handler, captures)?;
        let Some(ModValue::Table(value)) = got
            .mods
            .and_then(|mods| mods.first().cloned())
            .map(|m| m.value)
        else {
            panic!("an ExtraSkill mod holds a table");
        };
        Ok(value.get(&TableKey::Str(key.into())).cloned())
    }

    fn level(handler: ExtraSkill, captures: &[&str]) -> Result<Option<ModValue>, HandlerError> {
        field(handler, captures, "level")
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

    #[test]
    fn extra_skill_grants_a_load_skill_by_its_ammunition_whose_base_type_it_names() {
        let grants = extra_skill(Source::Cap(1), lit(1.0));
        let id = |name| field(grants, &[name], "skillId").unwrap();
        let rounds = Some(ModValue::Str("ExplosiveRoundsPlayer".into()));
        assert_eq!(id("load explosive rounds"), rounds);
        assert_eq!(id("load explosive skill rounds"), rounds);
        assert_eq!(id("explosive rounds"), rounds);
        let nil = call(grants, &["load fireball"]).unwrap();
        assert_eq!(nil.mods, None);
    }

    #[test]
    fn extra_skill_grants_for_a_support_the_item_skill_its_gem_names() {
        let grants = extra_skill(Source::Cap(1), lit(1.0));
        let id = |name| field(grants, &[name], "skillId").unwrap();
        let skill = |id: &str| Some(ModValue::Str(id.into()));
        assert_eq!(id("bone shrapnel"), skill("BoneShrapnelExplosionPlayer"));
        assert_eq!(id("spire"), skill("SpirePlayer"));
        assert_eq!(call(grants, &["lonely"]).unwrap().mods, None);
        assert!(matches!(call(grants, &["orphan"]), Err(HandlerError::Lua)));
    }
}
