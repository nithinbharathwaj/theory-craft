//! The "Extra skill/support" to "Crit" sections of `specialModList`
//! (design note 0007 §7.4, M2-17).

// Behaviour reference: Modules/ModParser.lua extraSupport (lines 2324-2358) and specialModList
// (lines 3794, 3795, 3797, 3798) @ 60e8e7c4

use tc_core::ParseResult;
use tc_core::canon::CanonValue;
use tc_core::model::ModValue;

use super::combinators::Source::Cap;
use super::combinators::{extra_skill, fields, list_mod, lit, num};
use super::{Arg, Args, Binding, HandlerCx, HandlerError};
use crate::tag::lua_tag;

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^grants skill: (%D+)$",
        "5377823aa98489ee",
        &extra_skill(Cap(1), lit(1.0)),
    ),
    Binding::special(
        "^grants skill: level (%d+) (.+)$",
        "89d56fb6c1c3215d",
        &extra_skill(Cap(2), num()),
    ),
    Binding::special(
        "^socketed [%a+]* ?gems a?r?e? ?supported by level (%d+) (.+)$",
        "e6f2aef413f37abd",
        &socketed_supported,
    ),
    Binding::special(
        "^skills from equipped (.+) are supported by level (%d+) (.+)$",
        "41fbfbf97165c909",
        &equipped_supported,
    ),
];

/// `function(num, _, support) return extraSupport(support, num) end`.
fn socketed_supported(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    extra_support(args.cap(2), args.first(), Arg::Nil, cx)
}

/// `function(_, slot, level, support) return extraSupport(support, level, slot) end`.
fn equipped_supported(
    args: &Args<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    extra_support(args.cap(3), args.cap(2), args.cap(1), cx)
}

/// `extraSupport(name, level, slot)`: for the skill PoB knows by `name` (or by `name` less a
/// leading "increased " or a trailing " support"), an `ExtraSupport` mod in `slot`'s sockets of
/// its support gem's skill, and of each of that gem's additional skills (an `ExtraSkill` for an
/// active one); of the skill itself when no support gem has its name. No list for an unknown
/// name. The global `itemSlotName` is `nil` while parsing a line.
fn extra_support(
    name: Arg<'_>,
    level: Arg<'_>,
    slot: Arg<'_>,
    cx: &mut HandlerCx<'_>,
) -> Result<ParseResult, HandlerError> {
    let Arg::Text(name) = name else {
        return Err(HandlerError::Lua);
    };
    let name = utf8(name)?;
    let slot = match slot {
        Arg::Text(slot) => capitalise_words(utf8(slot)?),
        Arg::Nil => "{SlotName}".to_owned(),
        Arg::Number(_) => return Err(HandlerError::Unrepresentable),
    };
    let level = level.to_number();
    let (tables, data) = (cx.tables, cx.gems);
    let gems = &tables.gem_id_lookup;
    let skill_id = (gems.get(name))
        .or_else(|| gems.get(name.strip_prefix("increased ").unwrap_or(name)))
        .or_else(|| gems.get(name.strip_suffix(" support").unwrap_or(name)));
    let Some(skill_id) = skill_id else {
        return Ok(ParseResult {
            mods: None,
            extra: None,
        });
    };
    let skill = data.skill(skill_id).ok_or(HandlerError::Lua)?;
    let support_name = format!("{} Support", skill.name).to_ascii_lowercase();
    let socketed = || {
        let fields = [("type", "SocketedIn"), ("slotName", slot.as_str())];
        let fields = fields.map(|(key, value)| (key, CanonValue::Str(value.into())));
        lua_tag(fields)
            .map(|tag| Box::from([tag]))
            .ok_or(HandlerError::Unrepresentable)
    };
    let payload = |skill_id: &str| {
        fields([
            ("skillId", Some(ModValue::Str(skill_id.into()))),
            ("level", level.map(ModValue::Number)),
        ])
    };
    let Some(gem_id) = tables.gem_for_base_name.get(support_name.as_str()) else {
        let support = list_mod("ExtraSupport", payload(skill_id)?, socketed()?, cx)?;
        return Ok(ParseResult {
            mods: Some(vec![support]),
            extra: None,
        });
    };
    let gem = data.gem(gem_id).ok_or(HandlerError::Lua)?;
    let granted = payload(&gem.granted_effect)?;
    let mut mods = vec![list_mod("ExtraSupport", granted, socketed()?, cx)?];
    let ids = gem.additional_granted_effects.iter();
    let additional = ids.clone().filter_map(|id| data.skill(id));
    for (additional, id) in additional.zip(ids) {
        let modifier = if additional.support {
            list_mod("ExtraSupport", payload(id)?, socketed()?, cx)?
        } else {
            list_mod("ExtraSkill", payload(id)?, Box::default(), cx)?
        };
        mods.push(modifier);
    }
    Ok(ParseResult {
        mods: Some(mods),
        extra: None,
    })
}

/// `string.gsub(" " .. slot, "%W%l", string.upper):sub(2)`: each lowercase ASCII letter that
/// starts `slot` or follows a character other than an ASCII letter or digit, in upper case.
fn capitalise_words(slot: &str) -> String {
    let mut after_alphanumeric = false;
    (slot.chars())
        .map(|c| {
            let upper = !after_alphanumeric && c.is_ascii_lowercase();
            after_alphanumeric = c.is_ascii_alphanumeric();
            if upper { c.to_ascii_uppercase() } else { c }
        })
        .collect()
}

/// `text` as a string; a line that is not UTF-8 has no answer.
fn utf8(text: &[u8]) -> Result<&str, HandlerError> {
    str::from_utf8(text).map_err(|_| HandlerError::Unrepresentable)
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::budget::{BudgetLimits, Counter};
    use tc_core::model::{
        HiddenTags, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, Modifier, TableKey,
    };
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::gem_data::{GemRecord, SkillRecord};
    use crate::handlers::{GemData, bound_special};
    use crate::pipeline::mod_bytes;
    use crate::scan::Captured;

    fn grants(name: &str) -> ParseResult {
        grants_within(name, &mut RequestBudget::default()).unwrap()
    }

    /// A gem id lookup of Fireball, and its skill.
    fn fireball() -> (ParserTables, GemData) {
        let mut tables = ParserTables::default();
        tables
            .gem_id_lookup
            .insert("fireball".into(), "FireballPlayer".into());
        let skill = SkillRecord {
            id: "FireballPlayer".into(),
            name: "Fireball".into(),
            support: false,
            base_type_name: None,
        };
        (tables, GemData::from_records(&[skill], &[]))
    }

    fn grants_within(name: &str, budget: &mut RequestBudget) -> Result<ParseResult, HandlerError> {
        let (tables, gems) = fireball();
        let mut cx = HandlerCx {
            budget,
            tables: &tables,
            gems: &gems,
        };
        let captures = [Captured::Text(name.as_bytes().into())];
        let grants = bound_special(BINDINGS, "^grants skill: (%D+)$");
        grants.apply(&Args::special(&captures), &mut cx)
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
            hidden_tags: HiddenTags::default(),
            source_slot: None,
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
    fn grants_skill_level_passes_the_level_of_its_first_capture() {
        let (tables, gems) = fireball();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &gems,
        };
        let captures = ["20", "fireball skill"].map(|text| Captured::Text(text.as_bytes().into()));
        let grants = bound_special(BINDINGS, "^grants skill: level");
        let got = grants.apply(&Args::special(&captures), &mut cx).unwrap();
        let level = TableKey::Str("level".into());
        let ModValue::Table(value) = &got.mods.unwrap()[0].value else {
            panic!("ExtraSkill holds a table");
        };
        assert_eq!(value.get(&level), Some(&ModValue::Number(20.0)));
    }

    #[test]
    fn grants_skill_unknown_gem_is_no_list() {
        let got = grants("fireballs");
        assert_eq!((got.mods, got.extra), (None, None));
    }

    fn supported(captures: &[&str], equipped: bool) -> Result<ParseResult, HandlerError> {
        let mut tables = ParserTables::default();
        let lookups = [
            ("arc", "ArcPlayer"),
            ("zap", "ZapPlayer"),
            ("bolt", "BoltPlayer"),
        ];
        for (name, id) in lookups {
            tables.gem_id_lookup.insert(name.into(), id.into());
        }
        let gem = ("arc support".into(), "Gems/ArcSupport".into());
        tables.gem_for_base_name.insert(gem.0, gem.1);
        let skills = [
            ("ArcPlayer", "Arc", false),
            ("SupportArcPlayer", "Arc", true),
            ("ArcEchoSupport", "Echo", true),
            ("ArcNova", "Nova", false),
            ("ZapPlayer", "Zap", false),
        ];
        let skills = skills.map(|(id, name, support)| SkillRecord {
            id: id.into(),
            name: name.into(),
            support,
            base_type_name: None,
        });
        let gem = GemRecord {
            id: "Gems/ArcSupport".into(),
            name: "Arc".into(),
            granted_effect: "SupportArcPlayer".into(),
            additional_granted_effects: ["ArcEchoSupport", "ArcMissing", "ArcNova"]
                .map(Box::from)
                .into(),
            secondary_effect_name: None,
        };
        let gems = GemData::from_records(&skills, &[gem]);
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &gems,
        };
        let captures: Vec<_> = (captures.iter())
            .map(|text| Captured::Text(text.as_bytes().into()))
            .collect();
        let args = Args::special(&captures);
        if equipped {
            equipped_supported(&args, &mut cx)
        } else {
            socketed_supported(&args, &mut cx)
        }
    }

    fn extra(name: &str, skill_id: &str, level: f64, slot: Option<&str>) -> Modifier {
        let fields = [
            ("skillId", Some(ModValue::Str(skill_id.into()))),
            ("level", Some(ModValue::Number(level))),
        ];
        let tag = slot.map(|slot| {
            let fields = [("type", "SocketedIn"), ("slotName", slot)];
            lua_tag(fields.map(|(key, value)| (key, CanonValue::Str(value.into())))).unwrap()
        });
        Modifier {
            name: ModName::from_pob(name),
            kind: ModKind::List,
            value: ModValue::Table(super::fields(fields).unwrap()),
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source: None,
            tags: tag.into_iter().collect(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        }
    }

    #[test]
    fn extra_support_of_a_support_gem_is_each_skill_of_the_gem_in_its_index_order() {
        let slot = Some("{SlotName}");
        let want = vec![
            extra("ExtraSupport", "SupportArcPlayer", 20.0, slot),
            extra("ExtraSupport", "ArcEchoSupport", 20.0, slot),
            extra("ExtraSkill", "ArcMissing", 20.0, None),
        ];
        let got = supported(&["20", "arc"], false).unwrap();
        assert_eq!((got.mods, got.extra), (Some(want), None));
    }

    #[test]
    fn extra_support_without_a_support_gem_is_the_skill_in_the_capitalised_slot() {
        for name in ["zap", "increased zap", "zap support"] {
            let want = extra("ExtraSupport", "ZapPlayer", 3.0, Some("Main Hand"));
            let got = supported(&["main hand", "3", name], true).unwrap();
            assert_eq!(got.mods, Some(vec![want]), "{name}");
        }
        let got = supported(&["20", "increased zap support"], false).unwrap();
        assert_eq!((got.mods, got.extra), (None, None));
        let got = supported(&["20", "bolt"], false);
        assert!(matches!(got, Err(HandlerError::Lua)));
    }

    #[test]
    fn capitalise_words_uppers_lowercase_letters_after_no_letter_or_digit() {
        let cases = [
            ("body armour", "Body Armour"),
            ("off-hand", "Off-Hand"),
            ("a1b cD", "A1b CD"),
            ("\u{e9}t\u{e9} x", "\u{e9}T\u{e9} X"),
        ];
        for (slot, want) in cases {
            assert_eq!(capitalise_words(slot), want, "{slot}");
        }
    }
}
