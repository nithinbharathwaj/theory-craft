//! Stat-map mod templates: the mods of a skill's stat map, whose value the stat fills in.

// Behaviour reference: Data.lua makeSkillMod (lines 58-66), CalcActiveSkill.lua mergeLevelMod
// (lines 21-49) @ 868135ae

use crate::Error;
use crate::canon::{CanonKey, CanonValue};
use crate::error::ModProblem;
use crate::model::modifier::{FLAGS, Fields, KEYWORD_FLAGS, NAME, contiguous, missing};
use crate::model::value::MOD_KEY;
use crate::model::{
    Fault, KeywordFlags, LuaTable, ModFlags, ModKind, ModName, ModValue, Source, Tag,
};

/// A mod of a skill's stat map, PoB's `mod(name, type, nil, …)`, before the skill fills in its
/// value from the stat.
///
/// Unlike a [`Modifier`](crate::model::Modifier), its value may be absent, and so may its type:
/// PoB writes a template with either left nil.
#[derive(Clone, Debug, PartialEq)]
pub struct ModTemplate {
    /// What the mod modifies.
    pub name: ModName,
    /// How it combines, if PoB gives a type.
    pub kind: Option<ModKind>,
    /// Its value, if PoB gives one.
    pub value: Option<TemplateValue>,
    /// What it applies to.
    pub flags: ModFlags,
    /// Which skill keywords it applies to.
    pub keyword_flags: KeywordFlags,
    /// Where it comes from, if set.
    pub source: Option<Source>,
    /// Its tags, in PoB's order.
    pub tags: Box<[Tag]>,
}

/// The value a [`ModTemplate`] gives.
#[derive(Clone, Debug, PartialEq)]
pub enum TemplateValue {
    /// A value of its own, such as `true` or a `SkillData` table `{ key = "radius" }`.
    Value(ModValue),
    /// A table whose key `mod` holds another template, such as a `MinionModifier` payload.
    Nested {
        /// The table's other keys.
        table: LuaTable,
        /// The template at key `mod`.
        template: Box<ModTemplate>,
    },
}

impl TryFrom<&CanonValue> for ModTemplate {
    type Error = Error;

    /// Decodes a canon stat-map mod table.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidMod`] with the path of the first problem, as for a
    /// [`Modifier`](crate::model::Modifier), except that `type` and `value` may be absent.
    fn try_from(value: &CanonValue) -> Result<Self, Error> {
        Self::decode(value).map_err(Fault::into_error)
    }
}

impl ModTemplate {
    fn decode(value: &CanonValue) -> Result<Self, Fault> {
        let fields = Fields::read(value, TemplateValue::decode)?;
        if fields.source_slot.name.is_some()
            || fields.source_slot.num.is_some()
            || fields.parsed_line.is_some()
        {
            return Err(Fault::new(ModProblem::UnexpectedField));
        }
        Ok(Self {
            name: fields.name.ok_or_else(|| missing(NAME))?,
            kind: fields.kind,
            value: fields.value,
            flags: ModFlags::from_bits_retain(fields.flags.ok_or_else(|| missing(FLAGS))?),
            keyword_flags: KeywordFlags::from_bits_retain(
                fields.keyword_flags.ok_or_else(|| missing(KEYWORD_FLAGS))?,
            ),
            source: fields.source,
            tags: contiguous(fields.slots)?,
        })
    }
}

impl TemplateValue {
    /// Decodes a value; a table with key `mod` holds a template there.
    fn decode(value: &CanonValue) -> Result<Self, Fault> {
        let CanonValue::Object(entries) = value else {
            return ModValue::decode(value).map(Self::Value);
        };
        let mut table = LuaTable::new();
        let mut template = None;
        for (key, item) in entries {
            let read = match key {
                CanonKey::Str(name) if name == MOD_KEY => {
                    ModTemplate::decode(item).map(|nested| template = Some(Box::new(nested)))
                }
                _ => table.decode_entry(key, item),
            };
            read.map_err(|fault| fault.within(key.clone()))?;
        }
        Ok(match template {
            Some(template) => Self::Nested { table, template },
            None => Self::Value(ModValue::Table(table)),
        })
    }
}
