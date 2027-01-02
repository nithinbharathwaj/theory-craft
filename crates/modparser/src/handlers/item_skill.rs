//! The "Item local modifiers" to "Self hit dmg" sections of `specialModList`
//! (design note 0007 §7.4, M2-16).

// Behaviour reference: Modules/ModParser.lua specialModList (lines 3684, 3716, 3750, 3751, 3752,
// 3753, 3754, 3755, 3757, 3758) @ 60e8e7c4

use tc_core::ParseResult;
use tc_core::model::{ModFlags, ModValue};

use super::combinators::{Mods, fields, list_mod, num, sequence, skill_type, stat, while_};
use super::{Arg, Args, Binding, HandlerCx, HandlerError};

pub(super) const BINDINGS: &[Binding] = &[
    Binding::special(
        "^hits with this weapon shock enemies as though dealing (%d+)%% more damage$",
        "c7c8ef118677d9fa",
        &Mods([stat("ShockAsThoughDealing")
            .more(num())
            .flags(ModFlags::HIT)
            .tags(&[while_("{Hand}Attack"), skill_type("Attack")])]),
    ),
    Binding::special(
        "^meta skills gain (%d+)%% increased energy$",
        "8ca85f6f9229968a",
        &Mods([stat("EnergyGenerated").inc(num()).tag(skill_type("Meta"))]),
    ),
    Binding::special(
        "^meta skills gain (%d+)%% reduced energy$",
        "597b8bd82c7f78e7",
        &Mods([stat("EnergyGenerated")
            .inc(num().neg())
            .tag(skill_type("Meta"))]),
    ),
    Binding::special(
        "^meta skills gain (%d+)%% more energy$",
        "6c5da64f5fb01e66",
        &Mods([stat("EnergyGenerated").more(num()).tag(skill_type("Meta"))]),
    ),
    Binding::special(
        "^meta skills gain (%d+)%% increased energy if you've dealt a critical hit recently$",
        "dbe52eb10735f383",
        &Mods([stat("EnergyGenerated")
            .inc(num())
            .tags(&[skill_type("Meta"), while_("CritRecently")])]),
    ),
    Binding::special(
        "^meta skills gain (%d+)%% increased energy while on full mana$",
        "35af7adb19aeef1d",
        &Mods([stat("EnergyGenerated")
            .inc(num())
            .tags(&[skill_type("Meta"), while_("FullMana")])]),
    ),
    Binding::special(
        "^(%d+)%% chance for trigger skills to refund half of energy spent$",
        "b739bd18676d8b7c",
        &Mods([stat("EnergyRefundChance")
            .base(num())
            .tag(skill_type("Triggers"))]),
    ),
    Binding::special(
        "^invocated skills have (%d+)%% increased maximum energy$",
        "3d9a7b7787ca2909",
        &Mods([stat("MaximumEnergy")
            .inc(num())
            .tag(skill_type("Invocation"))]),
    ),
    Binding::special(
        "^invocated spells have (%d+)%% chance to consume half as much energy$",
        "548db6cf038994b9",
        &Mods([stat("EnergyConsumeHalfChance")
            .base(num())
            .tag(skill_type("Invocation"))]),
    ),
    Binding::special(
        "^([%+%-]%d+)%%? to (%a+) of all ?([%a%-' ]*) skills? ?w?i?t?h? ?a?n? ?(%a+) ?r?e?q?u?i?r?e?m?e?n?t?$",
        "28c6e14cc2c3e897",
        &gem_property,
    ),
];

/// `function(num, _, property, type, gemReq)`: a `GemProperty` mod raising `property` of the
/// gems `type` names (`level` of the one gem PoB knows by that name), limited to gems with a
/// requirement in `gemReq`'s attribute.
fn gem_property(args: &Args<'_>, cx: &mut HandlerCx<'_>) -> Result<ParseResult, HandlerError> {
    let text = |n| match args.cap(n) {
        Arg::Text(text) => str::from_utf8(text).map_err(|_| HandlerError::Unrepresentable),
        Arg::Number(_) | Arg::Nil => Err(HandlerError::Lua),
    };
    let (property, kind, requirement) = (text(2)?, text(3)?, text(4)?);
    let kind = if kind.is_empty() { "all" } else { kind };
    let requirement = match requirement {
        "intelligence" => Some("reqInt"),
        "dexterity" => Some("reqDex"),
        "strength" => Some("reqStr"),
        _ => None,
    };
    let requirements = (requirement
        .map(|requirement| fields([(requirement, Some(ModValue::Number(1.0)))])))
    .transpose()?
    .map(ModValue::Table);
    let value = match args.first() {
        Arg::Number(number) => Some(ModValue::Number(number)),
        Arg::Nil => None,
        Arg::Text(_) => return Err(HandlerError::Lua),
    };
    let gems = &cx.tables.gem_id_lookup;
    let known = [
        kind.to_owned(),
        format!("load {kind}"),
        format!("{kind} minion"),
    ]
    .iter()
    .any(|name| gems.contains_key(name.as_str()));
    let words: Vec<_> = (kind.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|word| !word.is_empty())
        .collect();
    let text = |text: &str| ModValue::Str(text.into());
    let (keywords, key) = match words.as_slice() {
        _ if known => (("keyword", text(kind)), "level"),
        [word] => (("keyword", text(word)), property),
        _ => {
            let list = sequence(words.iter().map(|word| text(word)))?;
            (("keywordList", ModValue::Table(list)), property)
        }
    };
    let value = fields([
        (keywords.0, Some(keywords.1)),
        ("key", Some(text(key))),
        ("value", value),
        ("keyOfScaledMod", Some(text("value"))),
        ("gemRequirements", requirements),
    ])?;
    Ok(ParseResult {
        mods: Some(vec![list_mod("GemProperty", value, Box::default(), cx)?]),
        extra: None,
    })
}

#[cfg(test)]
mod tests {
    use tc_core::RequestBudget;
    use tc_core::model::{LuaTable, TableKey};
    use tc_data::ParserTables;

    use super::*;
    use crate::handlers::GemData;
    use crate::scan::Captured;

    /// The payload of `+1 to <property> of all <kind> skills? <requirement>` with a gem known
    /// by its name, one by `load <name>` and one by `<name> minion`.
    fn payload(property: &str, kind: &str, requirement: &str) -> LuaTable {
        let mut tables = ParserTables::default();
        let gems = [
            ("lightning arrow", "LightningArrow"),
            ("load shield charge", "ShieldCharge"),
            ("raise zombie minion", "RaiseZombie"),
        ];
        for (name, id) in gems {
            tables.gem_id_lookup.insert(name.into(), id.into());
        }
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures =
            ["+1", property, kind, requirement].map(|text| Captured::Text(text.as_bytes().into()));
        let got = gem_property(&Args::special(&captures), &mut cx).unwrap();
        let [modifier] = <[_; 1]>::try_from(got.mods.unwrap()).unwrap();
        let ModValue::Table(table) = modifier.value else {
            panic!("GemProperty holds a table");
        };
        table
    }

    fn field<'t>(table: &'t LuaTable, key: &str) -> Option<&'t ModValue> {
        table.get(&TableKey::Str(key.into()))
    }

    fn text(text: &str) -> Option<ModValue> {
        Some(ModValue::Str(text.into()))
    }

    #[test]
    fn gem_property_keys_by_known_gem_one_word_or_word_list() {
        for kind in ["lightning arrow", "shield charge", "raise zombie"] {
            let known = payload("quality", kind, "s");
            assert_eq!(field(&known, "keyword").cloned(), text(kind), "{kind}");
            assert_eq!(field(&known, "key").cloned(), text("level"), "{kind}");
        }
        let known = payload("quality", "raise zombie", "s");
        assert_eq!(field(&known, "value"), Some(&ModValue::Number(1.0)));
        assert_eq!(field(&known, "keyOfScaledMod").cloned(), text("value"));
        let all = payload("level", "", "intelligence");
        assert_eq!(field(&all, "keyword").cloned(), text("all"));
        let requirement = [("reqInt", Some(ModValue::Number(1.0)))];
        let requirement = ModValue::Table(fields(requirement).unwrap());
        assert_eq!(field(&all, "gemRequirements"), Some(&requirement));
        let words = payload("quality", "fire-and cold's", "s");
        let list = ["fire", "and", "cold", "s"].map(|word| ModValue::Str(word.into()));
        let list = ModValue::Table(sequence(list).unwrap());
        assert_eq!(field(&words, "keywordList"), Some(&list));
        assert_eq!(field(&words, "keyword"), None);
        assert_eq!(field(&words, "key").cloned(), text("quality"));
        assert_eq!(field(&words, "gemRequirements"), None);
    }

    #[test]
    fn gem_property_limits_to_dexterity_and_strength_gems_and_refuses_text_lua_cannot_hold() {
        for (requirement, key) in [("dexterity", "reqDex"), ("strength", "reqStr")] {
            let want = ModValue::Table(fields([(key, Some(ModValue::Number(1.0)))]).unwrap());
            let got = payload("level", "", requirement);
            assert_eq!(field(&got, "gemRequirements"), Some(&want), "{requirement}");
        }
        let tables = ParserTables::default();
        let mut cx = HandlerCx {
            budget: &mut RequestBudget::default(),
            tables: &tables,
            gems: &GemData::default(),
        };
        let captures =
            [&b"+1"[..], b"level", b"\xff", b"s"].map(|text| Captured::Text(text.into()));
        let got = gem_property(&Args::special(&captures), &mut cx);
        assert!(matches!(got, Err(HandlerError::Unrepresentable)));
    }
}
