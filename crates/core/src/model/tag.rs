//! Mod tags: the fields PoB reads on every tag, and the tag's kind.
//!
//! No kind has a typed payload yet: every tag is kept raw, with the reason it is raw. The kinds
//! that M1 evaluates get typed payloads under the rules of design note 0001 §2.

// Behaviour reference: ModStore.lua ModStoreClass:EvalMod (global limits, lines 1071-1082),
// ModStoreClass:ScaleAddMod (unscalable, lines 84-88) @ 0ed218c5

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
        let reason = match limit_fault.or(unscalable_fault) {
            Some(field) => Fallback::UnexpectedShape {
                field: field.into(),
            },
            None if is_pob_tag_type(&table) => Fallback::Deferred,
            None => Fallback::UnrecognisedType,
        };
        Ok(Self {
            kind: TagKind::Unknown(RawTag { table, reason }),
            global_limit,
            unscalable,
        })
    }

    pub(crate) fn encode(&self) -> CanonValue {
        let TagKind::Unknown(raw) = &self.kind;
        let mut table = raw.table.clone();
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

fn key(name: &str) -> TableKey {
    TableKey::Str(name.into())
}

fn is_pob_tag_type(table: &LuaTable) -> bool {
    matches!(table.get(&key(TYPE)), Some(ModValue::Str(kind)) if POB_TAG_TYPES.contains(&&**kind))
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
