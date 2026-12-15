//! The values of the parser's form and name tables.

// Behaviour reference: ModParser.lua formList (line 30 on), modNameList, penTypes, the resource
// tables (lines 6479-6545), and the forms of parseMod (lines 6752-6990) @ 868135ae

use std::fmt;

use tc_core::canon::CanonValue;
use tc_core::model::{ModKind, ModName, OneOrList};

use crate::error::RecordProblem;
use crate::parser::fragment::{Fragment, only_fields, split};
use crate::read::{At, Problem};

macro_rules! forms {
    ($($variant:ident => $pob:literal,)*) => {
        /// The form of a mod line: how `parseMod` turns its value into mods (`formList`).
        ///
        /// A closed set: PoB fixes the forms in `parseMod`, so a name outside it fails to load.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Form {
            $(
                #[doc = concat!("`", $pob, "`.")]
                $variant,
            )*
        }

        impl Form {
            /// Every form, ascending by PoB's name.
            pub const ALL: [Self; 30] = [$(Self::$variant,)*];

            /// PoB's name of the form.
            #[must_use]
            pub fn pob_name(self) -> &'static str {
                match self {
                    $(Self::$variant => $pob,)*
                }
            }
        }
    };
}

forms! {
    Base => "BASE",
    BaseCost => "BASECOST",
    Chance => "CHANCE",
    Degen => "DEGEN",
    DegenFlat => "DEGENFLAT",
    DegenPercent => "DEGENPERCENT",
    Dmg => "DMG",
    DmgAttacks => "DMGATTACKS",
    DmgBoth => "DMGBOTH",
    DmgSpells => "DMGSPELLS",
    DmgThorns => "DMGTHORNS",
    DmgThornsBase => "DMGTHORNSBASE",
    DmgThornsLife => "DMGTHORNS_LIFE",
    Doubled => "DOUBLED",
    Flag => "FLAG",
    Gain => "GAIN",
    Grants => "GRANTS",
    GrantsGlobal => "GRANTS_GLOBAL",
    Immune => "IMMUNE",
    Inc => "INC",
    Less => "LESS",
    Lose => "LOSE",
    More => "MORE",
    Override => "OVERRIDE",
    Pen => "PEN",
    Red => "RED",
    RegenFlat => "REGENFLAT",
    RegenPercent => "REGENPERCENT",
    Removes => "REMOVES",
    TotalCost => "TOTALCOST",
}

impl Form {
    /// The form of PoB's name, matched exactly; `None` for any other string.
    #[must_use]
    pub fn from_pob(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|form| form.pob_name() == name)
    }

    pub(crate) fn decode(at: &At<'_>) -> Result<Self, Problem> {
        Self::from_pob(at.str()?).map_or_else(|| at.fail(RecordProblem::UnknownForm), Ok)
    }
}

impl fmt::Display for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.pob_name())
    }
}

/// The mod names a phrase gives, and what it adds to their mods (`modNameList`, `penTypes`, the
/// resource tables).
#[derive(Clone, Debug, PartialEq)]
pub struct NameEntry {
    /// A string is one name; a table's sequence is a list, one mod per name.
    pub names: OneOrList<ModName>,
    /// The table's other fields; the default for a string.
    pub fragment: Fragment,
}

impl NameEntry {
    /// Decodes a name or a table of names. Fails on any field `parseMod` does not read.
    pub(crate) fn decode(at: &At<'_>) -> Result<Self, Problem> {
        if let CanonValue::Str(name) = at.value() {
            return Ok(Self {
                names: OneOrList::One(ModName::from_pob(name)),
                fragment: Fragment::default(),
            });
        }
        let (items, fields) = split(at)?;
        let names = items
            .iter()
            .map(|item| item.str().map(ModName::from_pob))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            names: OneOrList::List(names),
            fragment: Fragment::from_fields(&fields, &[])?,
        })
    }
}

/// What a `FLAG` form's flag phrase sets (`flagTypes`).
#[derive(Clone, Debug, PartialEq)]
pub enum FlagType {
    /// A `FLAG` mod of this name.
    Name(ModName),
    /// This mod in place of a flag.
    Mod {
        /// The mod's name.
        name: ModName,
        /// The mod's type.
        kind: ModKind,
        /// The mod's value.
        value: f64,
    },
}

impl FlagType {
    /// Decodes a mod name, or a table of exactly `name`, `type` and a number `value`.
    pub(crate) fn decode(at: &At<'_>) -> Result<Self, Problem> {
        if let CanonValue::Str(name) = at.value() {
            return Ok(Self::Name(ModName::from_pob(name)));
        }
        only_fields(at, &["name", "type", "value"])?;
        let kind = at.field("type")?;
        Ok(Self::Mod {
            name: ModName::from_pob(at.field("name")?.str()?),
            kind: ModKind::from_pob(kind.str()?)
                .map_or_else(|| kind.fail(RecordProblem::WrongType), Ok)?,
            value: at.field("value")?.number()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use tc_core::canon;
    use tc_core::model::{KeywordFlags, Tag};

    use super::*;
    use crate::parser::TagSpec;

    fn read<T>(decode: fn(&At<'_>) -> Result<T, Problem>, text: &str) -> Result<T, String> {
        let value: CanonValue = canon::decode(text.as_bytes()).unwrap();
        decode(&At::root(&value)).map_err(|Problem { path, problem }| format!("{path} {problem}"))
    }

    fn name(text: &str) -> ModName {
        ModName::from_pob(text)
    }

    #[test]
    fn form_all_ascends_by_pob_name_and_round_trips() {
        let names = Form::ALL.map(Form::pob_name);
        assert!(names.is_sorted(), "{names:?}");
        for form in Form::ALL {
            assert_eq!(Form::from_pob(form.pob_name()), Some(form));
            assert_eq!(read(Form::decode, &format!(r#""{form}""#)), Ok(form));
        }
        assert_eq!(Form::from_pob("base"), None);
        assert_eq!(
            read(Form::decode, r#""BASES""#).unwrap_err(),
            " unknown form"
        );
        assert_eq!(read(Form::decode, "1").unwrap_err(), " wrong value type");
    }

    #[test]
    fn name_entry_is_a_name_or_a_list_with_a_fragment() {
        let one = read(NameEntry::decode, r#""Accuracy""#).unwrap();
        assert_eq!(one.names, OneOrList::One(name("Accuracy")));
        assert_eq!(one.fragment, Fragment::default());
        let list = read(NameEntry::decode, r#"["StunThreshold","AilmentThreshold"]"#).unwrap();
        let both = vec![name("StunThreshold"), name("AilmentThreshold")];
        assert_eq!(list.names, OneOrList::List(both));
        let tagged = read(
            NameEntry::decode,
            r##"{"#1":"AreaOfEffect","keywordFlags":2,"tag":{"type":"Condition","var":"X"}}"##,
        )
        .unwrap();
        assert_eq!(tagged.names, OneOrList::List(vec![name("AreaOfEffect")]));
        assert_eq!(
            tagged.fragment.keyword_flags,
            KeywordFlags::from_bits_retain(2)
        );
        let tag = Tag::try_from(&canon::decode(br#"{"type":"Condition","var":"X"}"#).unwrap());
        assert_eq!(tagged.fragment.tags, TagSpec::One(tag.unwrap()));
        let fails = [
            (r##"{"#1":"Life","name":"Mana"}"##, "/name unexpected field"),
            ("[1]", "/#1 wrong value type"),
            (r##"{"#2":"Life"}"##, "/#2 unexpected field"),
            ("true", " wrong value type"),
        ];
        for (text, want) in fails {
            assert_eq!(read(NameEntry::decode, text).unwrap_err(), want, "{text}");
        }
    }

    #[test]
    fn flag_type_is_a_name_or_exactly_one_mod() {
        assert_eq!(
            read(FlagType::decode, r#""Condition:Onslaught""#),
            Ok(FlagType::Name(name("Condition:Onslaught")))
        );
        let hexproof = r#"{"name":"CurseEffectOnSelf","type":"MORE","value":-100}"#;
        let want = FlagType::Mod {
            name: name("CurseEffectOnSelf"),
            kind: ModKind::More,
            value: -100.0,
        };
        assert_eq!(read(FlagType::decode, hexproof), Ok(want));
        let fails = [
            (hexproof.replace("MORE", "More"), "/type wrong value type"),
            (
                hexproof.replace("-100", r#""-100""#),
                "/value wrong value type",
            ),
            (
                hexproof.replace(r#","value":-100"#, ""),
                "/value missing field",
            ),
            (
                hexproof.replace("{", r#"{"flags":0,"#),
                "/flags unexpected field",
            ),
            (
                hexproof.replace("{", r##"{"#1":"X","##),
                "/#1 unexpected field",
            ),
        ];
        for (text, want) in fails {
            assert_eq!(read(FlagType::decode, &text).unwrap_err(), want, "{text}");
        }
    }
}
