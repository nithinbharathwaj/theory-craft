// Behaviour reference: src/Modules/ModTools.lua modLib.parseTags (lines 95-121),
// modLib.parseFormattedSourceMod (lines 123-142) @ 868135ae

use std::collections::BTreeMap;

use tc_core::calc::pob_math::lua::{Scalar, tonumber};
use tc_core::canon::{CanonKey, CanonValue};
use tc_core::model::{
    Fallback, HiddenTags, KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, Source,
    Tag, TagKind,
};

use super::text::{lua_fields, pieces};

/// One field of a tag as `parseTags` stores it: a string, `true`, or a `threshold` number.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TagField {
    Str(String),
    True,
    Number(f64),
}

/// A tag table as `parseTags` builds it, field by field.
pub(crate) type TagTable = BTreeMap<String, TagField>;

/// A mod line as `parseFormattedSourceMod` reads it, before it is typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FormattedMod {
    pub(crate) value: ModValue,
    pub(crate) source: Option<String>,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) flags: u64,
    pub(crate) keyword_flags: u64,
    pub(crate) tags: Vec<TagTable>,
}

/// Why a read mod has no typed form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Untyped {
    /// Its type is not one of PoB's mod types.
    Kind,
    /// A tag the typed model cannot hold as PoB holds it.
    Tag,
}

/// PoB's `ModFlag` and `KeywordFlag` tables, by name.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FlagNames<'d> {
    mod_flags: Option<&'d BTreeMap<CanonKey, CanonValue>>,
    keyword_flags: Option<&'d BTreeMap<CanonKey, CanonValue>>,
}

impl<'d> FlagNames<'d> {
    /// The tables of the data's enums.
    pub(crate) fn new(enums: &'d CanonValue) -> Self {
        let table = |name: &str| match enums {
            CanonValue::Object(tables) => match tables.get(&CanonKey::Str(name.to_owned())) {
                Some(CanonValue::Object(table)) => Some(table),
                _ => None,
            },
            _ => None,
        };
        Self {
            mod_flags: table("ModFlag"),
            keyword_flags: table("KeywordFlag"),
        }
    }

    /// `table[name] or 0`.
    fn bits(table: Option<&BTreeMap<CanonKey, CanonValue>>, name: Option<&str>) -> u64 {
        let value = name.and_then(|name| table?.get(&CanonKey::Str(name.to_owned())));
        match value {
            Some(CanonValue::Number(bits)) => exact_bits(*bits),
            _ => 0,
        }
    }
}

/// A flag table's number as bits; data whose flags are not integers in `[0, 2^53]` reads as 0.
fn exact_bits(bits: f64) -> u64 {
    const MAX: f64 = 9_007_199_254_740_992.0;
    if (0.0..=MAX).contains(&bits) && bits.fract() == 0.0 {
        #[expect(clippy::cast_possible_truncation, reason = "an integer in [0, 2^53]")]
        let bits = bits as u64;
        bits
    } else {
        0
    }
}

impl FormattedMod {
    /// `modLib.parseFormattedSourceMod(line)`: `None` when the line has fewer than four `|`
    /// fields.
    pub(crate) fn read(line: &str, flags: FlagNames<'_>) -> Option<Self> {
        let fields: Vec<&str> = lua_fields(line, '|').collect();
        let [value, source, name, kind, ..] = fields.as_slice() else {
            return None;
        };
        let field = |at: usize| fields.get(at).copied();
        Some(Self {
            value: read_value(value),
            source: Some((*source).to_owned()),
            name: (*name).to_owned(),
            kind: (*kind).to_owned(),
            flags: FlagNames::bits(flags.mod_flags, field(4)),
            keyword_flags: FlagNames::bits(flags.keyword_flags, field(5)),
            tags: field(6).map(read_tags).unwrap_or_default(),
        })
    }

    /// The mod, typed: `Err` when PoB holds a mod the model cannot.
    pub(crate) fn typed(&self) -> Result<Modifier, Untyped> {
        let kind = ModKind::from_pob(&self.kind).ok_or(Untyped::Kind)?;
        let tags = self
            .tags
            .iter()
            .map(typed_tag)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Modifier {
            name: ModName::from_pob(&self.name),
            kind,
            value: self.value.clone(),
            flags: ModFlags::from_bits_retain(self.flags),
            keyword_flags: KeywordFlags::from_bits_retain(self.keyword_flags),
            source: self.source.as_deref().map(Source::new),
            tags: tags.into_boxed_slice(),
            hidden_tags: HiddenTags::default(),
            source_slot: None,
        })
    }
}

/// `(field == "true" and true) or tonumber(field) or 0`.
fn read_value(field: &str) -> ModValue {
    if field == "true" {
        return ModValue::Bool(true);
    }
    ModValue::Number(tonumber(Scalar::String(field.as_bytes())).unwrap_or(0.0))
}

/// `modLib.parseTags(field)`: `-` and the empty field have no tags; each `,` group is a tag of
/// `/`-separated `name=value` pairs whose name is letters only. A group with no valid pair is
/// still a tag, an empty one.
fn read_tags(field: &str) -> Vec<TagTable> {
    if field == "-" {
        return Vec::new();
    }
    pieces(field, ',')
        .map(|group| {
            let mut table = TagTable::new();
            for pair in pieces(group, '/') {
                let Some((name, value)) = tag_pair(pair) else {
                    continue;
                };
                match tag_value(name, value) {
                    Some(value) => table.insert(name.to_owned(), value),
                    None => table.remove(name),
                };
            }
            table
        })
        .collect()
}

/// `tag:match("^(%a+)=(.+)")`.
fn tag_pair(pair: &str) -> Option<(&str, &str)> {
    let letters = pair.bytes().take_while(u8::is_ascii_alphabetic).count();
    let name = pair.get(..letters).filter(|name| !name.is_empty())?;
    let value = pair.get(letters..)?.strip_prefix('=')?;
    (!value.is_empty()).then_some((name, value))
}

/// The value `parseTags` stores: `threshold` as `tonumber` reads it, nil when that fails;
/// `true` for `"true"`; else the string.
fn tag_value(name: &str, value: &str) -> Option<TagField> {
    if name == "threshold" {
        return tonumber(Scalar::String(value.as_bytes())).map(TagField::Number);
    }
    Some(if value == "true" {
        TagField::True
    } else {
        TagField::Str(value.to_owned())
    })
}

/// The tag fields that name another actor.
const ACTOR_FIELDS: [&str; 3] = ["actor", "limitActor", "thresholdActor"];

/// The typed tag of `table`; `Err` when the typed shape rejects a field, or a field names the
/// party actor, which the engine has no ModDB for.
fn typed_tag(table: &TagTable) -> Result<Tag, Untyped> {
    let party = |field: &&str| matches!(table.get(*field), Some(TagField::Str(actor)) if actor == "partyMembers");
    if ACTOR_FIELDS.iter().any(party) {
        return Err(Untyped::Tag);
    }
    let canon = if table.is_empty() {
        CanonValue::Empty
    } else {
        let fields = table.iter().map(|(name, value)| {
            let value = match value {
                TagField::Str(text) => CanonValue::Str(text.clone()),
                TagField::True => CanonValue::Bool(true),
                TagField::Number(number) => CanonValue::Number(*number),
            };
            (CanonKey::Str(name.clone()), value)
        });
        CanonValue::Object(fields.collect())
    };
    let tag = Tag::try_from(&canon).map_err(|_| Untyped::Tag)?;
    match &tag.kind {
        TagKind::Unknown(raw) if matches!(raw.reason, Fallback::UnexpectedShape { .. }) => {
            Err(Untyped::Tag)
        }
        _ => Ok(tag),
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn enums() -> CanonValue {
        canon::decode(br#"{"KeywordFlag":{"Aura":1},"ModFlag":{"Attack":1,"Hit":4}}"#).unwrap()
    }

    fn read(line: &str) -> Option<FormattedMod> {
        FormattedMod::read(line, FlagNames::new(&enums()))
    }

    fn encoded(line: &str) -> String {
        let modifier = read(line).unwrap().typed().unwrap();
        canon::encode(&CanonValue::from(&modifier))
    }

    #[test]
    fn read_needs_four_fields_and_counts_the_trailing_empty_one() {
        let short = read("1|src|Life").unwrap();
        assert_eq!(short.kind, "");
        assert_eq!(short.typed(), Err(Untyped::Kind));
        assert_eq!(read("1|src"), None);
        assert_eq!(read("1|src|"), None);
    }

    #[test]
    fn read_values_are_true_a_lua_number_or_zero() {
        let value = |text: &str| read(&format!("{text}|s|Life|BASE")).unwrap().value;
        assert_eq!(value("true"), ModValue::Bool(true));
        assert_eq!(value(" 0x10 "), ModValue::Number(16.0));
        assert_eq!(value("1e2"), ModValue::Number(100.0));
        assert_eq!(value("false"), ModValue::Number(0.0));
        assert_eq!(value("{a=1}"), ModValue::Number(0.0));
    }

    #[test]
    fn read_flags_take_a_single_name_and_read_a_list_of_names_as_zero() {
        let flags = |text: &str| {
            let read = read(&format!("1|s|Life|BASE|{text}|Aura")).unwrap();
            (read.flags, read.keyword_flags)
        };
        assert_eq!(flags("Hit"), (4, 1));
        assert_eq!(flags("Attack,Hit"), (0, 1));
        assert_eq!(flags("-"), (0, 1));
        assert_eq!(flags("Unknown"), (0, 1));
    }

    #[test]
    fn read_tags_keep_strings_true_and_a_threshold_number() {
        let tags = read("1|s|Life|BASE|-|-|type=Multiplier/var=Rage/div=2/neg=true,type=MultiplierThreshold/threshold=5/var=x,bad,,type=StatThreshold/threshold=x").unwrap().tags;
        let str = |text: &str| TagField::Str(text.to_owned());
        let table = |fields: &[(&str, TagField)]| -> TagTable {
            fields
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect()
        };
        assert_eq!(
            tags,
            [
                table(&[
                    ("type", str("Multiplier")),
                    ("var", str("Rage")),
                    ("div", str("2")),
                    ("neg", TagField::True)
                ]),
                table(&[
                    ("type", str("MultiplierThreshold")),
                    ("threshold", TagField::Number(5.0)),
                    ("var", str("x"))
                ]),
                TagTable::new(),
                table(&[("type", str("StatThreshold"))]),
            ]
        );
    }

    #[test]
    fn tag_pair_needs_letters_an_equals_sign_and_a_value() {
        assert_eq!(tag_pair("var=a=b"), Some(("var", "a=b")));
        assert_eq!(tag_pair("v1=a"), None);
        assert_eq!(tag_pair("=a"), None);
        assert_eq!(tag_pair("var="), None);
    }

    #[test]
    fn typed_encodes_back_to_the_mod_pob_holds() {
        assert_eq!(
            encoded(
                "10|Skill:X|Damage|INC|Hit|-|type=Condition/var=FullLife,type=GlobalEffect/effectName=Wrath/effectType=Aura/unscalable=true"
            ),
            r##"{"#1":{"type":"Condition","var":"FullLife"},"#2":{"effectName":"Wrath","effectType":"Aura","type":"GlobalEffect","unscalable":true},"flags":4,"keywordFlags":0,"name":"Damage","source":"Skill:X","type":"INC","value":10}"##
        );
        assert_eq!(
            encoded("true|s|Onslaught|FLAG|-|-|bad"),
            r##"{"#1":{"$t":"empty"},"flags":0,"keywordFlags":0,"name":"Onslaught","source":"s","type":"FLAG","value":true}"##
        );
    }

    #[test]
    fn typed_rejects_tags_the_model_cannot_hold_as_pob_does() {
        for tags in [
            "type=SkillType/skillType=12",
            "type=Condition/var=X/neg=false",
            "type=Condition/varList={a,b}",
            "type=ActorCondition/actor=partyMembers/var=X",
            "type=Multiplier/var=X/limitActor=partyMembers",
        ] {
            let read = read(&format!("1|s|Life|BASE|-|-|{tags}")).unwrap();
            assert_eq!(read.typed(), Err(Untyped::Tag), "{tags}");
        }
        let read = read("1|s|Life|BASE|-|-|type=Multiplier/var=Rage/div=2").unwrap();
        assert!(read.typed().is_ok());
    }
}
