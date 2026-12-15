//! The modifier and its mod kinds, with the canon conversions of the mod table.

// Behaviour reference: ModTools.lua modLib.createMod (lines 57-91), ModStore.lua
// ModStoreClass:Combine (lines 182-195) @ 0ed218c5

use std::collections::BTreeMap;

use crate::Error;
use crate::canon::{CanonKey, CanonValue, IntKey};
use crate::error::ModProblem;
use crate::model::flags::{decode_bits, encode_bits};
use crate::model::heap::Heap;
use crate::model::{Fault, KeywordFlags, ModFlags, ModName, ModValue, Source, Tag, field};

pub(crate) const NAME: &str = "name";
const TYPE: &str = "type";
const VALUE: &str = "value";
pub(crate) const FLAGS: &str = "flags";
pub(crate) const KEYWORD_FLAGS: &str = "keywordFlags";
const SOURCE: &str = "source";

/// How a mod combines with others of the same name: PoB's mod `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModKind {
    /// `BASE`: flat, added.
    Base,
    /// `INC`: increased or reduced, added.
    Inc,
    /// `MORE`: more or less, multiplied.
    More,
    /// `FLAG`: a boolean.
    Flag,
    /// `OVERRIDE`: replaces the calculated value.
    Override,
    /// `LIST`: a list of values.
    List,
    /// `MAX`: the largest value wins.
    Max,
    /// `MIN`: declared by PoB, unused at the pin.
    Min,
    /// `CHANCE`: a chance, summed.
    Chance,
    /// `DUMMY`: summed, for display only.
    Dummy,
    /// `Flag` (title case): a separate type, used only by the `CanNotUse*` item disablers.
    ItemDisableFlag,
}

impl ModKind {
    /// Every kind: PoB's complete set of mod types (`ModTools.lua:21`, `:50`).
    pub const ALL: [Self; 11] = [
        Self::Base,
        Self::Inc,
        Self::More,
        Self::Flag,
        Self::Override,
        Self::List,
        Self::Max,
        Self::Min,
        Self::Chance,
        Self::Dummy,
        Self::ItemDisableFlag,
    ];

    /// The kind for PoB's `type` string, matched exactly; `None` for any other string.
    #[must_use]
    pub fn from_pob(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.pob_name() == name)
    }

    /// PoB's `type` string.
    #[must_use]
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::Base => "BASE",
            Self::Inc => "INC",
            Self::More => "MORE",
            Self::Flag => "FLAG",
            Self::Override => "OVERRIDE",
            Self::List => "LIST",
            Self::Max => "MAX",
            Self::Min => "MIN",
            Self::Chance => "CHANCE",
            Self::Dummy => "DUMMY",
            Self::ItemDisableFlag => "Flag",
        }
    }
}

/// A PoB modifier.
///
/// It converts losslessly to and from the canon nested form: decoding with
/// [`TryFrom<&CanonValue>`] and encoding with [`From<&Modifier>`] gives back the same bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Modifier {
    /// What the mod modifies.
    pub name: ModName,
    /// How it combines.
    pub kind: ModKind,
    /// Its value.
    pub value: ModValue,
    /// What it applies to.
    pub flags: ModFlags,
    /// Which skill keywords it applies to.
    pub keyword_flags: KeywordFlags,
    /// Where it comes from, if set.
    pub source: Option<Source>,
    /// Its tags, in PoB's order.
    pub tags: Box<[Tag]>,
}

impl Modifier {
    /// The most heap bytes the mod owns beyond its inline size: its name, tags and their
    /// payloads, source, and string, function or table value, nested mods included. Shared
    /// names count as the mod's own, so the bound never falls short of what building the mod
    /// allocated.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        Heap::heap(self)
    }
}

impl TryFrom<&CanonValue> for Modifier {
    type Error = Error;

    /// Decodes a canon mod table.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidMod`] with the path of the first problem: a missing, unexpected or
    /// wrongly typed field, an unknown mod type, flags outside `[0, 2^53]`, or tags not
    /// numbered `1..n`.
    fn try_from(value: &CanonValue) -> Result<Self, Error> {
        Self::decode(value).map_err(Fault::into_error)
    }
}

impl From<&Modifier> for CanonValue {
    fn from(modifier: &Modifier) -> Self {
        let mut table = BTreeMap::from([
            (field(NAME), Self::Str(modifier.name.to_pob())),
            (field(TYPE), Self::Str(modifier.kind.pob_name().to_owned())),
            (field(VALUE), modifier.value.encode()),
            (field(FLAGS), encode_bits(modifier.flags.bits())),
            (
                field(KEYWORD_FLAGS),
                encode_bits(modifier.keyword_flags.bits()),
            ),
        ]);
        if let Some(source) = &modifier.source {
            table.insert(field(SOURCE), Self::Str(source.as_str().to_owned()));
        }
        // A mod cannot hold 2^53 tags, so every index is a valid key.
        let tags = (1..).zip(&modifier.tags).filter_map(|(index, tag)| {
            IntKey::try_from(index)
                .ok()
                .map(|key| (CanonKey::Int(key), tag.encode()))
        });
        table.extend(tags);
        Self::Object(table)
    }
}

/// The fields of a mod table, filled while reading its keys; `V` is the type of its value.
pub(crate) struct Fields<V> {
    pub(crate) name: Option<ModName>,
    pub(crate) kind: Option<ModKind>,
    pub(crate) value: Option<V>,
    pub(crate) flags: Option<u64>,
    pub(crate) keyword_flags: Option<u64>,
    pub(crate) source: Option<Source>,
    pub(crate) tags: Vec<Tag>,
}

impl Modifier {
    pub(crate) fn decode(value: &CanonValue) -> Result<Self, Fault> {
        let fields = Fields::read(value, ModValue::decode)?;
        Ok(Self {
            name: fields.name.ok_or_else(|| missing(NAME))?,
            kind: fields.kind.ok_or_else(|| missing(TYPE))?,
            value: fields.value.ok_or_else(|| missing(VALUE))?,
            flags: ModFlags::from_bits_retain(fields.flags.ok_or_else(|| missing(FLAGS))?),
            keyword_flags: KeywordFlags::from_bits_retain(
                fields.keyword_flags.ok_or_else(|| missing(KEYWORD_FLAGS))?,
            ),
            source: fields.source,
            tags: fields.tags.into_boxed_slice(),
        })
    }
}

impl<V> Fields<V> {
    /// Reads every key of the mod table `table`, its value with `decode_value`. Integer keys
    /// come first, in order, so tags must be exactly `1..n`.
    pub(crate) fn read(
        table: &CanonValue,
        decode_value: impl Fn(&CanonValue) -> Result<V, Fault>,
    ) -> Result<Self, Fault> {
        let CanonValue::Object(entries) = table else {
            return Err(Fault::new(ModProblem::WrongType));
        };
        let mut fields = Self {
            name: None,
            kind: None,
            value: None,
            flags: None,
            keyword_flags: None,
            source: None,
            tags: Vec::new(),
        };
        let mut next_tag = 1;
        for (key, item) in entries {
            fields
                .read_key(key, item, &mut next_tag, &decode_value)
                .map_err(|fault| fault.within(key.clone()))?;
        }
        Ok(fields)
    }

    fn read_key(
        &mut self,
        key: &CanonKey,
        item: &CanonValue,
        next_tag: &mut i64,
        decode_value: impl Fn(&CanonValue) -> Result<V, Fault>,
    ) -> Result<(), Fault> {
        let name = match key {
            CanonKey::Int(index) if index.get() == *next_tag => {
                self.tags.push(Tag::decode(item)?);
                *next_tag += 1;
                return Ok(());
            }
            CanonKey::Int(_) => return Err(Fault::new(ModProblem::GappedTags)),
            CanonKey::Str(name) => name.as_str(),
        };
        match name {
            NAME => self.name = Some(ModName::from_pob(string(item)?)),
            TYPE => {
                let kind = ModKind::from_pob(string(item)?);
                self.kind = Some(kind.ok_or(Fault::new(ModProblem::UnknownModKind))?);
            }
            VALUE => self.value = Some(decode_value(item)?),
            FLAGS => self.flags = Some(decode_bits(item)?),
            KEYWORD_FLAGS => self.keyword_flags = Some(decode_bits(item)?),
            SOURCE => self.source = Some(Source::new(string(item)?)),
            _ => return Err(Fault::new(ModProblem::UnexpectedField)),
        }
        Ok(())
    }
}

/// The fault for the absent mod field `name`.
pub(crate) fn missing(name: &str) -> Fault {
    Fault::new(ModProblem::MissingField).within(field(name))
}

fn string(value: &CanonValue) -> Result<&str, Fault> {
    match value {
        CanonValue::Str(s) => Ok(s),
        _ => Err(Fault::new(ModProblem::WrongType)),
    }
}
