//! The modifier and its mod kinds, with the canon conversions of the mod table.

// Behaviour reference: ModTools.lua modLib.createMod (lines 57-91), ModStore.lua
// ModStoreClass:Combine (lines 182-195) @ 0ed218c5

use std::collections::BTreeMap;

use crate::Error;
use crate::canon::{CanonKey, CanonValue, IntKey};
use crate::error::ModProblem;
use crate::model::flags::{decode_bits, encode_bits};
use crate::model::heap::{Heap, slice};
use crate::model::{Fault, KeywordFlags, ModFlags, ModName, ModValue, Source, Tag, field};

pub(crate) const NAME: &str = "name";
const TYPE: &str = "type";
const VALUE: &str = "value";
pub(crate) const FLAGS: &str = "flags";
pub(crate) const KEYWORD_FLAGS: &str = "keywordFlags";
const SOURCE: &str = "source";
const SOURCE_SLOT: &str = "sourceSlot";
const SOURCE_SLOT_NUM: &str = "sourceSlotNum";
const PARSED_LINE: &str = "parsedLine";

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
    /// Its visible tags: the contiguous run of tag slots from slot 1, the only tags an
    /// `ipairs` walk in PoB reaches, and so the only ones evaluation reads.
    pub tags: Box<[Tag]>,
    /// The tag slots past the first empty one, which PoB keeps but no `ipairs` walk reaches.
    pub hidden_tags: HiddenTags,
    /// The equipment slot of the item it comes from, if set.
    pub source_slot: Option<Box<SourceSlot>>,
    /// The line a radius jewel's function shows the mod as, PoB's `parsedLine`, if set.
    pub parsed_line: Option<Box<Box<str>>>,
}

/// The equipment slot a mod's item sits in: PoB's `sourceSlot` and `sourceSlotNum`, each set
/// or not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceSlot {
    /// `sourceSlot`: the slot's name, such as `Ring 2`.
    pub name: Option<Box<str>>,
    /// `sourceSlotNum`: the slot's number, which PoB sets on the mods of a jewel in a socket
    /// that a node holds.
    pub num: Option<f64>,
}

/// The tag slots of a mod past its first empty slot: empty for every mod whose tags are numbered
/// `1..n`.
///
/// PoB's `createMod` builds `{ name = …, select(tagStart, ...) }`, so a `nil` flags or keyword
/// flags argument before the tags leaves slot 1 (or slots 1 and 2) empty (`ModParser.lua:3749`,
/// `:5625`; `CalcActiveSkill.lua:928`). The slots after the gap stay in the table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HiddenTags(Option<Box<Box<[Option<Tag>]>>>);

impl HiddenTags {
    /// Boxed twice so an ungapped mod, nearly every one, pays one pointer.
    fn new(slots: Vec<Option<Tag>>) -> Self {
        Self((!slots.is_empty()).then(|| Box::new(slots.into_boxed_slice())))
    }

    fn slots(&self) -> &[Option<Tag>] {
        self.0.as_deref().map_or(&[], |slots| slots)
    }

    fn into_vec(self) -> Vec<Option<Tag>> {
        self.0.map_or_else(Vec::new, |slots| slots.into_vec())
    }
}

impl Heap for HiddenTags {
    fn heap(&self) -> usize {
        self.0.as_ref().map_or(0, |slots| {
            size_of::<Box<[Option<Tag>]>>().saturating_add(slice(slots))
        })
    }
}

/// The most empty tag slots a decoded mod may hold; PoB's producers leave at most two.
const MAX_EMPTY_SLOTS: usize = 8;

impl Modifier {
    /// The visible tags: those PoB's `ipairs` walks reach, from slot 1 to the first empty slot.
    #[must_use]
    pub fn visible(&self) -> &[Tag] {
        &self.tags
    }

    /// Whether a tag slot past the visible tags is set, behind an empty slot.
    #[must_use]
    pub fn is_gapped(&self) -> bool {
        self.hidden_tags.0.is_some()
    }

    /// Every tag slot from slot 1 to the last set one, `None` for an empty slot.
    pub fn slots(&self) -> impl Iterator<Item = Option<&Tag>> {
        self.tags
            .iter()
            .map(Some)
            .chain(self.hidden_tags.slots().iter().map(Option::as_ref))
    }

    /// Sets the source, and the source of a nested mod (`value.mod`), as PoB's `modLib.setSource`
    /// does.
    pub fn set_source(&mut self, source: &str) {
        self.source = Some(Source::new(source));
        if let ModValue::Table(table) = &mut self.value
            && let Some(mut nested) = table.set_nested_mod(None)
        {
            nested.source = Some(Source::new(source));
            table.set_nested_mod(Some(nested));
        }
    }

    /// Lua's `#mod`: the tag count, for a mod without a gap. `None` for a gapped mod, whose
    /// length LuaJIT takes from the table's layout rather than its contents: `{ nil, A }` built
    /// by `createMod` has length 0, and a copy of it length 2.
    #[must_use]
    pub fn lua_len(&self) -> Option<usize> {
        (!self.is_gapped()).then_some(self.tags.len())
    }

    /// Sets tag slot 1 to `tag`, as PoB's `mod[1] = tag` does (`Item.lua:2718`); the slots
    /// after it up to the next empty one become visible.
    pub fn fill_first_slot(&mut self, tag: Tag) {
        let mut slots: Vec<Option<Tag>> = std::mem::take(&mut self.tags)
            .into_iter()
            .map(Some)
            .chain(std::mem::take(&mut self.hidden_tags).into_vec())
            .collect();
        match slots.first_mut() {
            Some(first) => *first = Some(tag),
            None => slots.push(Some(tag)),
        }
        self.set_slots(slots);
    }

    /// Stores `slots` as the visible tags and the hidden slots after them.
    fn set_slots(&mut self, mut slots: Vec<Option<Tag>>) {
        while slots.last().is_some_and(Option::is_none) {
            slots.pop();
        }
        let visible = slots.iter().take_while(|slot| slot.is_some()).count();
        let hidden = slots.split_off(visible);
        self.tags = slots.into_iter().flatten().collect();
        self.hidden_tags = HiddenTags::new(hidden);
    }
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
        if let Some(slot) = &modifier.source_slot {
            if let Some(name) = &slot.name {
                table.insert(field(SOURCE_SLOT), Self::Str(name.to_string()));
            }
            if let Some(num) = slot.num {
                table.insert(field(SOURCE_SLOT_NUM), Self::Number(num));
            }
        }
        if let Some(line) = &modifier.parsed_line {
            table.insert(field(PARSED_LINE), Self::Str(line.to_string()));
        }
        // A mod cannot hold 2^53 tag slots, so every index is a valid key.
        let tags = (1..).zip(modifier.slots()).filter_map(|(index, tag)| {
            let tag = tag?;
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
    pub(crate) source_slot: SourceSlot,
    pub(crate) parsed_line: Option<Box<Box<str>>>,
    /// Its tag slots from slot 1 to the last set one, `None` for an empty slot.
    pub(crate) slots: Vec<Option<Tag>>,
    empty_slots: usize,
}

impl Modifier {
    pub(crate) fn decode(value: &CanonValue) -> Result<Self, Fault> {
        let fields = Fields::read(value, ModValue::decode)?;
        let mut modifier = Self {
            name: fields.name.ok_or_else(|| missing(NAME))?,
            kind: fields.kind.ok_or_else(|| missing(TYPE))?,
            value: fields.value.ok_or_else(|| missing(VALUE))?,
            flags: ModFlags::from_bits_retain(fields.flags.ok_or_else(|| missing(FLAGS))?),
            keyword_flags: KeywordFlags::from_bits_retain(
                fields.keyword_flags.ok_or_else(|| missing(KEYWORD_FLAGS))?,
            ),
            source: fields.source,
            tags: Box::default(),
            hidden_tags: HiddenTags::default(),
            source_slot: fields.source_slot.into_option(),
            parsed_line: fields.parsed_line,
        };
        modifier.set_slots(fields.slots);
        Ok(modifier)
    }
}

impl<V> Fields<V> {
    /// Reads every key of the mod table `table`, its value with `decode_value`. Integer keys
    /// come first, in order, so each tag lands in its slot, any skipped slot left empty.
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
            source_slot: SourceSlot::default(),
            parsed_line: None,
            slots: Vec::new(),
            empty_slots: 0,
        };
        for (key, item) in entries {
            fields
                .read_key(key, item, &decode_value)
                .map_err(|fault| fault.within(key.clone()))?;
        }
        Ok(fields)
    }

    fn read_key(
        &mut self,
        key: &CanonKey,
        item: &CanonValue,
        decode_value: impl Fn(&CanonValue) -> Result<V, Fault>,
    ) -> Result<(), Fault> {
        let name = match key {
            CanonKey::Int(index) => return self.read_slot(index.get(), item),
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
            SOURCE_SLOT => self.source_slot.name = Some(string(item)?.into()),
            PARSED_LINE => self.parsed_line = Some(Box::new(string(item)?.into())),
            SOURCE_SLOT_NUM => match item {
                CanonValue::Number(num) => self.source_slot.num = Some(*num),
                _ => return Err(Fault::new(ModProblem::WrongType)),
            },
            _ => return Err(Fault::new(ModProblem::UnexpectedField)),
        }
        Ok(())
    }
}

impl<V> Fields<V> {
    /// Reads tag slot `index`, emptying the slots it skips.
    fn read_slot(&mut self, index: i64, item: &CanonValue) -> Result<(), Fault> {
        let gapped = || Fault::new(ModProblem::GappedTags);
        let skipped = usize::try_from(index)
            .ok()
            .and_then(|slot| slot.checked_sub(self.slots.len())?.checked_sub(1))
            .ok_or_else(gapped)?;
        self.empty_slots = self.empty_slots.saturating_add(skipped);
        if self.empty_slots > MAX_EMPTY_SLOTS {
            return Err(gapped());
        }
        self.slots
            .resize_with(self.slots.len().saturating_add(skipped), || None);
        self.slots.push(Some(Tag::decode(item)?));
        Ok(())
    }
}

/// The tags of `slots` when they are numbered exactly `1..n`; a [`ModProblem::GappedTags`]
/// fault at the first tag past an empty slot otherwise.
pub(crate) fn contiguous(slots: Vec<Option<Tag>>) -> Result<Box<[Tag]>, Fault> {
    let Some(gap) = slots.iter().position(Option::is_none) else {
        return Ok(slots.into_iter().flatten().collect());
    };
    let gapped = Fault::new(ModProblem::GappedTags);
    let after_gap = (1..)
        .zip(&slots)
        .skip(gap)
        .find_map(|(index, slot)| slot.as_ref().and_then(|_| IntKey::try_from(index).ok()));
    Err(match after_gap {
        Some(key) => gapped.within(CanonKey::Int(key)),
        None => gapped,
    })
}

impl SourceSlot {
    /// The slot, boxed, when either part is set.
    pub(crate) fn into_option(self) -> Option<Box<Self>> {
        (self.name.is_some() || self.num.is_some()).then(|| Box::new(self))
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
