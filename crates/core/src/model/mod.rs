//! The typed PoB modifier model (design note 0001 §2) and its lossless conversions to and from
//! the canon nested form ([`CanonValue`](crate::canon::CanonValue), note §3).
//!
//! The model types carry no serde derives: the canon codec is the only boundary.

// Behaviour reference: ModTools.lua modLib.createMod @ 0ed218c5

mod flags;
mod heap;
mod intern;
mod jewel;
mod mod_name;
mod modifier;
mod source;
mod tag;
mod template;
mod value;

pub use flags::{KeywordFlags, ModFlags};
pub use jewel::{JEWEL_FUNC_ARGS, JewelFunc, JewelFuncKind, JewelFuncStage};
pub use mod_name::{ModName, OutputName, StatId, VarId};
pub use modifier::{HiddenTags, ModKind, Modifier, SourceSlot};
pub use source::Source;
pub use tag::{
    ActorConditionTag, ActorLink, Amount, AnyOfTag, BaseFlagTag, ConditionTag, DistanceRampTag,
    EffectStack, EffectType, Fallback, GlobalEffectTag, GlobalLimit, ItemConditionTag, ItemSearch,
    ItemSlots, KeywordFlagAndTag, Limit, LimitMode, LimitTag, ModFlagOrTag, MultiplierTag,
    MultiplierThresholdTag, NameMatch, Number, Numeral, OneOrList, PerStatTag, PercentStatTag,
    RampPoint, RawTag, SkillIdTag, SkillNameTag, SkillTypeId, SkillTypeTag, SocketedInTag, Sockets,
    StatAmount, StatSet, StatThresholdTag, Tag, TagKind, VarSet,
};
pub use template::{ModTemplate, TemplateValue};
pub use value::{FnRef, LuaTable, ModValue, TableKey};

use crate::Error;
use crate::canon::{CanonKey, TypedPath};
use crate::error::ModProblem;

/// A decoding failure, with the keys from the failing value out to the mod table.
///
/// The path is assembled only on failure, so a successful decode builds no paths.
#[derive(Debug)]
pub(crate) struct Fault {
    keys_inner_first: Vec<CanonKey>,
    problem: ModProblem,
}

impl Fault {
    pub(crate) fn new(problem: ModProblem) -> Self {
        Self {
            keys_inner_first: Vec::new(),
            problem,
        }
    }

    /// The same fault, seen from the table that holds `key`.
    pub(crate) fn within(mut self, key: CanonKey) -> Self {
        self.keys_inner_first.push(key);
        self
    }

    pub(crate) fn into_error(self) -> Error {
        let path = self
            .keys_inner_first
            .iter()
            .rev()
            .fold(TypedPath::default(), |path, key| path.join(key));
        Error::InvalidMod {
            path,
            problem: self.problem,
        }
    }
}

/// The canon key of a named field.
pub(crate) fn field(name: &str) -> CanonKey {
    CanonKey::Str(name.to_owned())
}
