//! Upper bounds on the heap a model value owns, so a request can reserve a mod's memory before
//! it stores one.
//!
//! Every name counts as its own allocation, although clones share it, and a table counts the
//! most B-tree nodes its entries can fill: the bound never falls short.

use std::mem::size_of;

use super::{
    ActorConditionTag, Amount, AnyOfTag, BaseFlagTag, ConditionTag, DistanceRampTag, Fallback,
    FnRef, GlobalEffectTag, GlobalLimit, ItemConditionTag, ItemSearch, JewelFunc, JewelFuncStage,
    Limit, LimitTag, ModName, ModValue, Modifier, MultiplierTag, MultiplierThresholdTag, Number,
    OneOrList, OutputName, PerStatTag, PercentStatTag, RampPoint, RawTag, SkillIdTag, SkillNameTag,
    SkillTypeId, SkillTypeTag, SocketedInTag, Sockets, StatAmount, StatId, StatThresholdTag,
    TableKey, Tag, TagKind, VarId,
};

/// The most heap bytes a value owns, beyond its inline size.
pub(crate) trait Heap {
    fn heap(&self) -> usize;
}

/// Adds `parts`, saturating.
pub(crate) fn sum<const N: usize>(parts: [usize; N]) -> usize {
    parts.into_iter().fold(0, usize::saturating_add)
}

/// A shared string: its bytes and the reference counts, padded to the counts' alignment.
fn shared(text: &str) -> usize {
    let word = size_of::<usize>();
    text.len()
        .saturating_add(2 * word)
        .checked_next_multiple_of(word)
        .unwrap_or(usize::MAX)
}

/// A boxed `T`: its inline size and its heap.
fn boxed<T: Heap>(value: &T) -> usize {
    size_of::<T>().saturating_add(value.heap())
}

/// The heap of `items`, stored inline in one allocation.
pub(crate) fn slice<T: Heap>(items: &[T]) -> usize {
    items
        .iter()
        .fold(items.len().saturating_mul(size_of::<T>()), |bytes, item| {
            bytes.saturating_add(item.heap())
        })
}

impl<T: Heap> Heap for Option<T> {
    fn heap(&self) -> usize {
        self.as_ref().map_or(0, Heap::heap)
    }
}

impl Heap for Modifier {
    fn heap(&self) -> usize {
        let source = self
            .source
            .as_ref()
            .map_or(0, |source| source.as_str().len());
        sum([
            self.name.heap(),
            self.value.heap(),
            source,
            slice(&self.tags),
            self.hidden_tags.heap(),
            self.source_slot.as_ref().map_or(0, |slot| {
                size_of::<super::SourceSlot>()
                    .saturating_add(slot.name.as_ref().map_or(0, |name| name.len()))
            }),
            (self.parsed_line.as_ref())
                .map_or(0, |line| size_of::<Box<str>>().saturating_add(line.len())),
        ])
    }
}

impl Heap for ModName {
    fn heap(&self) -> usize {
        match self {
            Self::Stat(stat) => stat.heap(),
            Self::Condition(var) | Self::Multiplier(var) => var.heap(),
        }
    }
}

impl Heap for StatId {
    fn heap(&self) -> usize {
        shared(self.pob_name())
    }
}

impl Heap for VarId {
    fn heap(&self) -> usize {
        shared(self.pob_name())
    }
}

impl Heap for OutputName {
    fn heap(&self) -> usize {
        shared(self.pob_name())
    }
}

impl Heap for ModValue {
    fn heap(&self) -> usize {
        match self {
            Self::Number(_) | Self::Bool(_) => 0,
            Self::Str(text) => text.len(),
            Self::Function(function) => function.heap(),
            Self::JewelFunc(jewel) => size_of::<JewelFunc>().saturating_add(jewel.heap()),
            Self::Table(table) => table.heap(),
        }
    }
}

impl Heap for JewelFunc {
    fn heap(&self) -> usize {
        let captures = match &self.stage {
            JewelFuncStage::Entry => 0,
            JewelFuncStage::Called { captures } => (captures.iter().flatten())
                .map(|capture| capture.len())
                .fold(0, usize::saturating_add),
        };
        sum([self.entry.len(), self.site.len(), captures])
    }
}

impl Heap for FnRef {
    fn heap(&self) -> usize {
        self.site.len().saturating_add(self.key.len())
    }
}

impl Heap for TableKey {
    fn heap(&self) -> usize {
        match self {
            Self::Int(_) => 0,
            Self::Str(text) => text.len(),
        }
    }
}

impl Heap for Tag {
    fn heap(&self) -> usize {
        self.kind.heap().saturating_add(self.global_limit.heap())
    }
}

impl Heap for GlobalLimit {
    fn heap(&self) -> usize {
        self.key.len()
    }
}

impl Heap for TagKind {
    fn heap(&self) -> usize {
        match self {
            Self::Condition(tag) => tag.heap(),
            Self::ActorCondition(tag) => tag.heap(),
            Self::Multiplier(tag) => boxed(&**tag),
            Self::MultiplierThreshold(tag) => boxed(&**tag),
            Self::PerStat(tag) => boxed(&**tag),
            Self::PercentStat(tag) => boxed(&**tag),
            Self::StatThreshold(tag) => boxed(&**tag),
            Self::SkillType(tag) => tag.heap(),
            Self::SkillName(tag) => tag.heap(),
            Self::SkillId(tag) => tag.heap(),
            Self::SkillPart(tag) => tag.heap(),
            Self::SlotName(tag) | Self::GemTag(tag) | Self::MonsterTag(tag) => tag.heap(),
            Self::BaseFlag(tag) => tag.heap(),
            Self::ModFlagOr(_) | Self::KeywordFlagAnd(_) | Self::Global | Self::IgnoreCond => 0,
            Self::GlobalEffect(tag) => boxed(&**tag),
            Self::Limit(tag) => tag.heap(),
            Self::DistanceRamp(tag) => tag.heap(),
            Self::SocketedIn(tag) => boxed(&**tag),
            Self::ItemCondition(tag) => boxed(&**tag),
            Self::Unknown(tag) => tag.heap(),
        }
    }
}

impl Heap for RawTag {
    fn heap(&self) -> usize {
        let reason = match &self.reason {
            Fallback::UnexpectedShape { field } => field.len(),
            Fallback::UnrecognisedType | Fallback::Deferred => 0,
        };
        self.table.heap().saturating_add(reason)
    }
}

impl<T: Heap> Heap for OneOrList<T> {
    fn heap(&self) -> usize {
        match self {
            Self::One(item) => item.heap(),
            Self::List(items) => {
                let spare = items.capacity() - items.len();
                slice(items).saturating_add(spare.saturating_mul(size_of::<T>()))
            }
        }
    }
}

impl Heap for Number {
    fn heap(&self) -> usize {
        match self {
            Self::Value(_) => 0,
            Self::Numeral(numeral) => numeral.as_str().len(),
        }
    }
}

impl Heap for Amount {
    fn heap(&self) -> usize {
        match self {
            Self::Value(number) => number.heap(),
            Self::Var(var) => var.heap(),
        }
    }
}

impl Heap for StatAmount {
    fn heap(&self) -> usize {
        match self {
            Self::Value(number) => number.heap(),
            Self::Stat(stat) => stat.heap(),
        }
    }
}

impl Heap for Limit {
    fn heap(&self) -> usize {
        self.amount.heap()
    }
}

impl Heap for GlobalEffectTag {
    fn heap(&self) -> usize {
        let stack =
            (self.stack.as_ref()).map_or(0, |s| s.var.heap().saturating_add(s.limit.heap()));
        [
            self.effect_name.heap(),
            self.cond.heap(),
            self.enemy_cond.heap(),
            self.mod_cond.heap(),
            stack,
        ]
        .into_iter()
        .fold(0, usize::saturating_add)
    }
}

impl Heap for ConditionTag {
    fn heap(&self) -> usize {
        self.vars.heap()
    }
}

impl Heap for ActorConditionTag {
    fn heap(&self) -> usize {
        self.vars.heap()
    }
}

impl Heap for MultiplierTag {
    fn heap(&self) -> usize {
        sum([
            self.vars.heap(),
            self.div.heap(),
            self.div_var.heap(),
            self.limit.heap(),
            self.base.heap(),
            self.scalar.heap(),
        ])
    }
}

impl Heap for MultiplierThresholdTag {
    fn heap(&self) -> usize {
        sum([self.vars.heap(), self.threshold.heap(), self.scalar.heap()])
    }
}

impl Heap for PerStatTag {
    fn heap(&self) -> usize {
        sum([
            self.stats.heap(),
            self.div.heap(),
            self.div_var.heap(),
            self.limit.heap(),
            self.base.heap(),
        ])
    }
}

impl Heap for PercentStatTag {
    fn heap(&self) -> usize {
        sum([
            self.stats.heap(),
            self.percent.heap(),
            self.limit.heap(),
            self.base.heap(),
        ])
    }
}

impl Heap for StatThresholdTag {
    fn heap(&self) -> usize {
        sum([
            self.stats.heap(),
            self.threshold.heap(),
            self.threshold_percent.heap(),
        ])
    }
}

impl Heap for Box<str> {
    fn heap(&self) -> usize {
        self.len()
    }
}

impl Heap for u32 {
    fn heap(&self) -> usize {
        0
    }
}

impl Heap for SkillTypeId {
    fn heap(&self) -> usize {
        0
    }
}

impl<T: Heap> Heap for AnyOfTag<T> {
    fn heap(&self) -> usize {
        self.items.heap()
    }
}

impl Heap for SkillTypeTag {
    fn heap(&self) -> usize {
        self.types.heap()
    }
}

impl Heap for SkillNameTag {
    fn heap(&self) -> usize {
        self.names.heap()
    }
}

impl Heap for SkillIdTag {
    fn heap(&self) -> usize {
        self.skill_id.heap()
    }
}

impl Heap for BaseFlagTag {
    fn heap(&self) -> usize {
        self.flag.heap()
    }
}

impl Heap for LimitTag {
    fn heap(&self) -> usize {
        self.amount.heap()
    }
}

impl Heap for DistanceRampTag {
    fn heap(&self) -> usize {
        self.ramp.capacity().saturating_mul(size_of::<RampPoint>())
    }
}

impl Heap for SocketedInTag {
    fn heap(&self) -> usize {
        sum([
            self.slot_name.heap(),
            self.slot_type.heap(),
            self.keyword.heap(),
            self.socket_color.heap(),
            self.sockets.heap(),
        ])
    }
}

impl Heap for Sockets {
    fn heap(&self) -> usize {
        match self {
            Self::All | Self::Fewer(_) => 0,
            Self::Numbered(numbers) => numbers.capacity().saturating_mul(size_of::<u32>()),
        }
    }
}

impl Heap for ItemConditionTag {
    fn heap(&self) -> usize {
        sum([
            self.item_slot.heap(),
            self.search.heap(),
            self.rarity.heap(),
        ])
    }
}

impl Heap for ItemSearch {
    fn heap(&self) -> usize {
        self.text.heap()
    }
}
