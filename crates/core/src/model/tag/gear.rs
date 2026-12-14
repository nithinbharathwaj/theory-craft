//! Typed payloads of the tag kinds that match the items and sockets a mod comes from:
//! `SocketedIn` and `ItemCondition` (design note 0001 §2).

// Behaviour reference: ModStore.lua isValidSocket (:477), ModStoreClass:EvalMod (ItemCondition
// :800, SocketedIn :857) @ 868135ae

use crate::model::tag::fields::{Misfit, Reader, Writer, required, sequence};
use crate::model::tag::skill::{index, index_value};
use crate::model::{LuaTable, ModValue};

/// `SocketedIn`: the mod applies to gems socketed in an item slot, filtered by gem keyword,
/// socket colour or socket. Without any of `slot_name`, `slot_type`, `keyword` and
/// `socket_color` it applies to nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct SocketedInTag {
    /// `slotName`, such as `{SlotName}` before the item parser fills it in.
    pub slot_name: Option<Box<str>>,
    /// `slotType`, which setup handles; `EvalMod` reads it as a match, ignoring `slot_name`.
    pub slot_type: Option<Box<str>>,
    /// `keyword`: a gem type the socketed gem must have.
    pub keyword: Option<Box<str>>,
    /// `socketColor`: `R`, `G` or `B`.
    pub socket_color: Option<Box<str>>,
    /// `sockets`: which sockets, or how many gems of the colour.
    pub sockets: Option<Sockets>,
    /// `neg`: inverts every match.
    pub neg: bool,
}

/// The `sockets` of a `SocketedIn` tag.
#[derive(Clone, Debug, PartialEq)]
pub enum Sockets {
    /// `"all"`: every socketed gem has the tag's colour.
    All,
    /// A list of socket numbers, one of which is the gem's socket.
    Numbered(Vec<u32>),
    /// A number: fewer gems of the tag's colour than this are socketed.
    Fewer(f64),
}

/// `ItemCondition`: the mod applies while the item in a slot (or slots) has a mod, a rarity or a
/// corruption state; with `neg`, while it has none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemConditionTag {
    /// `itemSlot`, such as `Body Armour` or `{SlotName}`.
    pub item_slot: Box<str>,
    /// Which slots the condition reads.
    pub slots: ItemSlots,
    /// `searchCond`: a mod the items must have.
    pub search: Option<ItemSearch>,
    /// `rarityCond`: the rarity the items must have, such as `NORMAL`.
    pub rarity: Option<Box<str>>,
    /// `corruptedCond`: whether the items must be corrupted.
    pub corrupted: Option<bool>,
    /// `neg`: inverts every match.
    pub neg: bool,
}

/// Which slots an `ItemCondition` tag reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemSlots {
    /// The item in `item_slot`.
    One,
    /// `bothSlots`: the items in `item_slot` 1 and 2, such as both rings.
    Both,
    /// `allSlots`: every equipped item.
    All,
}

/// The `searchCond` of an `ItemCondition` tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemSearch {
    /// `searchCond`: text the item's mods must contain.
    pub text: Box<str>,
    /// `excludeSelf`: skips the item in `item_slot` itself.
    pub exclude_self: bool,
}

impl SocketedInTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            slot_name: fields.name("slotName", |s| s.into())?,
            slot_type: fields.name("slotType", |s| s.into())?,
            keyword: fields.name("keyword", |s| s.into())?,
            socket_color: fields.name("socketColor", |s| s.into())?,
            sockets: fields.field("sockets", sockets)?,
            neg: fields.switch("neg")?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new("SocketedIn");
        fields.name("slotName", self.slot_name.as_deref());
        fields.name("slotType", self.slot_type.as_deref());
        fields.name("keyword", self.keyword.as_deref());
        fields.name("socketColor", self.socket_color.as_deref());
        if let Some(sockets) = &self.sockets {
            fields.value("sockets", sockets_value(sockets));
        }
        fields.switch("neg", self.neg);
        fields.finish()
    }
}

/// A `sockets` value: `"all"`, a sequence of socket numbers or a number.
fn sockets(value: &ModValue) -> Option<Sockets> {
    match value {
        ModValue::Str(text) if &**text == "all" => Some(Sockets::All),
        ModValue::Table(table) => sequence(table, index).map(Sockets::Numbered),
        ModValue::Number(x) => Some(Sockets::Fewer(*x)),
        _ => None,
    }
}

/// The Lua value of a `sockets` field.
fn sockets_value(sockets: &Sockets) -> ModValue {
    match sockets {
        Sockets::All => ModValue::Str("all".into()),
        Sockets::Numbered(numbers) => {
            ModValue::Table(LuaTable::sequence(numbers.iter().map(index_value)))
        }
        Sockets::Fewer(x) => ModValue::Number(*x),
    }
}

impl ItemConditionTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        let item_slot = required(fields.name("itemSlot", |s| s.into())?, "itemSlot")?;
        let slots = match (fields.switch("bothSlots")?, fields.switch("allSlots")?) {
            (false, false) => ItemSlots::One,
            (true, false) => ItemSlots::Both,
            (false, true) => ItemSlots::All,
            (true, true) => return Err("bothSlots".into()),
        };
        let text = fields.name("searchCond", |s| s.into())?;
        let exclude_self = fields.switch("excludeSelf")?;
        let search = match text {
            Some(text) => Some(ItemSearch { text, exclude_self }),
            None if exclude_self => return Err("excludeSelf".into()),
            None => None,
        };
        Ok(Self {
            item_slot,
            slots,
            search,
            rarity: fields.name("rarityCond", |s| s.into())?,
            corrupted: fields.field("corruptedCond", |value| match value {
                ModValue::Bool(b) => Some(*b),
                _ => None,
            })?,
            neg: fields.switch("neg")?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new("ItemCondition");
        fields.name("itemSlot", Some(&*self.item_slot));
        fields.switch("bothSlots", self.slots == ItemSlots::Both);
        fields.switch("allSlots", self.slots == ItemSlots::All);
        if let Some(search) = &self.search {
            fields.name("searchCond", Some(&*search.text));
            fields.switch("excludeSelf", search.exclude_self);
        }
        fields.name("rarityCond", self.rarity.as_deref());
        if let Some(corrupted) = self.corrupted {
            fields.value("corruptedCond", ModValue::Bool(corrupted));
        }
        fields.switch("neg", self.neg);
        fields.finish()
    }
}
