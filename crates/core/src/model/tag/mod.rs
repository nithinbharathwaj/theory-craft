//! Mod tags: the fields PoB reads on every tag, and the tag's kind.
//!
//! The kinds with a typed payload decode into it when they fit exactly; every other tag is kept
//! raw, with the reason it is raw (design note 0001 §2).

// Behaviour reference: ModStore.lua ModStoreClass:EvalMod (global limits, lines 1071-1082),
// ModStoreClass:ScaleAddMod (unscalable, lines 84-88) @ 0ed218c5

mod effect;
mod fields;
mod gear;
mod payload;
mod scale;
mod skill;

pub use effect::{EffectStack, EffectType, GlobalEffectTag};
pub use gear::{ItemConditionTag, ItemSearch, ItemSlots, SocketedInTag, Sockets};
pub use payload::{
    ActorConditionTag, ActorLink, Amount, ConditionTag, Limit, LimitMode, MultiplierTag,
    MultiplierThresholdTag, Number, Numeral, OneOrList, PerStatTag, PercentStatTag, StatAmount,
    StatSet, StatThresholdTag, VarSet,
};
pub use scale::{DistanceRampTag, LimitTag, RampPoint};
pub use skill::{
    AnyOfTag, BaseFlagTag, KeywordFlagAndTag, ModFlagOrTag, NameMatch, SkillIdTag, SkillNameTag,
    SkillTypeId, SkillTypeTag,
};

use crate::canon::CanonValue;
use crate::model::value::{decode_table, encode_table};
use crate::model::{Fault, LuaTable, ModValue, TableKey};

const TYPE: &str = "type";
const GLOBAL_LIMIT: &str = "globalLimit";
const GLOBAL_LIMIT_KEY: &str = "globalLimitKey";
const UNSCALABLE: &str = "unscalable";

/// Every PoB tag type: the 25 of `ModTools.lua:23`, plus `Condition` and `PerStat`.
const POB_TAG_TYPES: [&str; 27] = [
    "ActorCondition",
    "BaseFlag",
    "Condition",
    "DisablesItem",
    "DistanceRamp",
    "GemTag",
    "Global",
    "GlobalEffect",
    "IgnoreCond",
    "InSlot",
    "ItemCondition",
    "KeywordFlagAnd",
    "Limit",
    "ModFlagOr",
    "MonsterTag",
    "Multiplier",
    "MultiplierThreshold",
    "PerStat",
    "PercentStat",
    "SkillId",
    "SkillName",
    "SkillPart",
    "SkillType",
    "SlotName",
    "SlotNumber",
    "SocketedIn",
    "StatThreshold",
];

/// A mod tag: a condition or scaling rule on the mod.
#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    /// The tag's type and payload.
    pub kind: TagKind,
    /// A cap shared by every mod with the same key, read on any tag type.
    pub global_limit: Option<GlobalLimit>,
    /// Whether the mod keeps its value when PoB scales it, read on any tag type.
    pub unscalable: bool,
}

/// A tag's `globalLimit` and `globalLimitKey`: mods with the same key add up to at most `limit`.
#[derive(Clone, Debug, PartialEq)]
pub struct GlobalLimit {
    /// The cap.
    pub limit: f64,
    /// The key that groups the capped mods.
    pub key: Box<str>,
}

/// A tag's type and payload.
#[derive(Clone, Debug, PartialEq)]
pub enum TagKind {
    /// `Condition`.
    Condition(ConditionTag),
    /// `ActorCondition`.
    ActorCondition(ActorConditionTag),
    /// `Multiplier`.
    Multiplier(Box<MultiplierTag>),
    /// `MultiplierThreshold`.
    MultiplierThreshold(Box<MultiplierThresholdTag>),
    /// `PerStat`.
    PerStat(Box<PerStatTag>),
    /// `PercentStat`.
    PercentStat(Box<PercentStatTag>),
    /// `StatThreshold`.
    StatThreshold(Box<StatThresholdTag>),
    /// `SkillType`.
    SkillType(SkillTypeTag),
    /// `SkillName`.
    SkillName(SkillNameTag),
    /// `SkillId`.
    SkillId(SkillIdTag),
    /// `SkillPart`: the skill part's number.
    SkillPart(AnyOfTag<u32>),
    /// `SlotName`: the item slot's name.
    SlotName(AnyOfTag<Box<str>>),
    /// `GemTag`: a tag of the skill's gem.
    GemTag(AnyOfTag<Box<str>>),
    /// `MonsterTag`: a monster tag of the minion.
    MonsterTag(AnyOfTag<Box<str>>),
    /// `BaseFlag`.
    BaseFlag(BaseFlagTag),
    /// `ModFlagOr`.
    ModFlagOr(ModFlagOrTag),
    /// `KeywordFlagAnd`.
    KeywordFlagAnd(KeywordFlagAndTag),
    /// `Limit`.
    Limit(LimitTag),
    /// `DistanceRamp`.
    DistanceRamp(DistanceRampTag),
    /// `SocketedIn`.
    SocketedIn(Box<SocketedInTag>),
    /// `ItemCondition`.
    ItemCondition(Box<ItemConditionTag>),
    /// `Global`: no payload. Any tag keeps an item's mod from being local, so this one only
    /// marks a mod global.
    Global,
    /// `GlobalEffect`: the buff, aura or other effect the mod belongs to. `EvalMod` ignores
    /// it (design note 0022 §2).
    GlobalEffect(Box<GlobalEffectTag>),
    /// `IgnoreCond`: no payload. Only PoB's config tab reads it.
    IgnoreCond,
    /// A tag kept as its raw table, with why it is not typed.
    Unknown(RawTag),
}

/// A tag table kept whole, `type` included, so it encodes back byte for byte.
#[derive(Clone, Debug, PartialEq)]
pub struct RawTag {
    /// The tag table, without the shared fields that decoded into [`Tag`].
    pub table: LuaTable,
    /// Why the tag is raw. Never encoded.
    pub reason: Fallback,
}

/// Why a tag is kept raw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// The tag's `type` is not a PoB tag type, or is missing.
    UnrecognisedType,
    /// A PoB tag type whose payload is not typed yet.
    Deferred,
    /// A field that does not fit the typed shape, such as half a `globalLimit` pair.
    UnexpectedShape {
        /// The first field that does not fit.
        field: Box<str>,
    },
}

impl Tag {
    /// Decodes a tag: the shared fields first, then the kind (design note 0001 §2).
    pub(crate) fn decode(value: &CanonValue) -> Result<Self, Fault> {
        let mut table = decode_table(value)?;
        let (global_limit, limit_fault) = take_global_limit(&mut table);
        let (unscalable, unscalable_fault) = take_unscalable(&mut table);
        let kind = match limit_fault.or(unscalable_fault) {
            Some(field) => raw(
                table,
                Fallback::UnexpectedShape {
                    field: field.into(),
                },
            ),
            None => classify(table),
        };
        Ok(Self {
            kind,
            global_limit,
            unscalable,
        })
    }

    pub(crate) fn encode(&self) -> CanonValue {
        let mut table = payload::encode(&self.kind);
        if let Some(limit) = &self.global_limit {
            table.insert_field(GLOBAL_LIMIT, ModValue::Number(limit.limit));
            table.insert_field(GLOBAL_LIMIT_KEY, ModValue::Str(limit.key.clone()));
        }
        if self.unscalable {
            table.insert_field(UNSCALABLE, ModValue::Bool(true));
        }
        encode_table(&table)
    }
}

impl Tag {
    /// Whether the tag's type is `GlobalEffect`, typed or kept raw (PoB's
    /// `tag.type == "GlobalEffect"`).
    #[must_use]
    pub fn is_global_effect(&self) -> bool {
        match &self.kind {
            TagKind::GlobalEffect(_) => true,
            TagKind::Unknown(raw) => effect::is_raw_global_effect(&raw.table),
            _ => false,
        }
    }
}

impl TryFrom<&CanonValue> for Tag {
    type Error = crate::Error;

    /// Decodes a canon tag table, as a mod's tags decode.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidMod`](crate::Error::InvalidMod) with the path of the first problem: a
    /// value that is not a table, or a key or value no Lua table can hold.
    fn try_from(value: &CanonValue) -> Result<Self, Self::Error> {
        Self::decode(value).map_err(Fault::into_error)
    }
}

fn key(name: &str) -> TableKey {
    TableKey::Str(name.into())
}

fn raw(table: LuaTable, reason: Fallback) -> TagKind {
    TagKind::Unknown(RawTag { table, reason })
}

/// The typed kind of a tag table without shared fields, or the raw table and why it is raw.
fn classify(table: LuaTable) -> TagKind {
    let Some(ModValue::Str(kind)) = table.get(&key(TYPE)) else {
        return raw(table, Fallback::UnrecognisedType);
    };
    match payload::decode(kind, &table) {
        Some(Ok(typed)) => typed,
        Some(Err(field)) => raw(table, Fallback::UnexpectedShape { field }),
        None if POB_TAG_TYPES.contains(&&**kind) => raw(table, Fallback::Deferred),
        None => raw(table, Fallback::UnrecognisedType),
    }
}

/// Moves a well-formed `globalLimit` pair out of `table`; a malformed one stays and is named.
fn take_global_limit(table: &mut LuaTable) -> (Option<GlobalLimit>, Option<&'static str>) {
    let limit = table.get(&key(GLOBAL_LIMIT));
    let limit_key = table.get(&key(GLOBAL_LIMIT_KEY));
    match (limit, limit_key) {
        (None, None) => (None, None),
        (Some(ModValue::Number(limit)), Some(ModValue::Str(limit_key))) => {
            let global = GlobalLimit {
                limit: *limit,
                key: limit_key.clone(),
            };
            table.remove(&key(GLOBAL_LIMIT));
            table.remove(&key(GLOBAL_LIMIT_KEY));
            (Some(global), None)
        }
        (Some(ModValue::Number(_)), _) => (None, Some(GLOBAL_LIMIT_KEY)),
        _ => (None, Some(GLOBAL_LIMIT)),
    }
}

/// Moves `unscalable = true` out of `table`; any other value stays and is named.
fn take_unscalable(table: &mut LuaTable) -> (bool, Option<&'static str>) {
    match table.get(&key(UNSCALABLE)) {
        None => (false, None),
        Some(ModValue::Bool(true)) => {
            table.remove(&key(UNSCALABLE));
            (true, None)
        }
        Some(_) => (false, Some(UNSCALABLE)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canon;

    #[test]
    fn tag_try_from_decodes_a_tag_table_and_rejects_anything_else() {
        let table = canon::decode(br#"{"type":"Condition","var":"FullLife"}"#).unwrap();
        let tag = Tag::try_from(&table).unwrap();
        assert!(matches!(tag.kind, TagKind::Condition(_)), "{tag:?}");
        assert_eq!(tag.encode(), table);
        let err = Tag::try_from(&CanonValue::Str("FullLife".into())).unwrap_err();
        assert!(matches!(err, crate::Error::InvalidMod { .. }), "{err}");
    }
}
