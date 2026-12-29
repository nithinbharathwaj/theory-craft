// Behaviour reference: src/Classes/ItemsTab.lua baseSlots, ItemsTabClass:Init § socketOrder,
// Load, Save, IsItemValidForSlot, src/Classes/ItemSlotControl.lua Populate, SetSelItemId,
// src/Classes/TreeTab.lua SetActiveSpec § jewels, src/Classes/Item.lua BuildModList § Jewel,
// src/Modules/CalcSetup.lua itemHasResistModifier, calcs.initEnv (lines 1160-1162, 1237-1361,
// 1406-1460, 1462-1782, 1823, 1873-1891) @ 868135ae

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tc_build::{Build, ConfigValue, Element, Node as XmlNode};
use tc_core::ModSource;
use tc_core::calc::pob_math::lua::tostring;
use tc_core::model::{ModKind, ModName, ModValue, Modifier, Source, TableKey, TagKind, VarId};
use tc_data::{GameData, ItemBase, JewelSocket};
use tc_item::{Item, ItemData, ItemError, Limits, Rarity, Section, SlotMods, has_range};
use tc_moddb::QueryCfg;

use super::Setup;
use super::new_mod::NewMod;
use super::tree::{active_item_set, attr, key, lua_number};
use crate::loadout::{Loadout, LoadoutItem};
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, LineOrigin, LineProblem, OutFamily, Stage,
    StageCtx, StageId,
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Slot {
    name: &'static str,
    weapon_set: Option<f64>,
    base_name: &'static str,
    num: Option<u32>,
}

const fn slot(name: &'static str, num: Option<u32>) -> Slot {
    Slot {
        name,
        weapon_set: None,
        base_name: name,
        num,
    }
}

const fn weapon(name: &'static str, set: f64, base_name: &'static str, num: u32) -> Slot {
    Slot {
        name,
        weapon_set: Some(set),
        base_name,
        num: Some(num),
    }
}

const SLOTS: [Slot; 26] = [
    weapon("Weapon 1", 1.0, "Weapon 1", 1),
    weapon("Weapon 1 Swap", 2.0, "Weapon 1", 1),
    weapon("Weapon 1 Set 3", 3.0, "Weapon 1", 1),
    weapon("Weapon 2", 1.0, "Weapon 2", 2),
    weapon("Weapon 2 Swap", 2.0, "Weapon 2", 2),
    weapon("Weapon 2 Set 3", 3.0, "Weapon 2", 2),
    slot("Helmet", None),
    slot("Body Armour", None),
    slot("Gloves", None),
    slot("Boots", None),
    slot("Amulet", None),
    slot("Ring 1", Some(1)),
    slot("Ring 2", Some(2)),
    slot("Ring 3", Some(3)),
    slot("Belt", None),
    slot("Charm 1", Some(1)),
    slot("Charm 2", Some(2)),
    slot("Charm 3", Some(3)),
    slot("Flask 1", Some(1)),
    slot("Flask 2", Some(2)),
    slot("Arm 1", Some(1)),
    slot("Arm 2", Some(2)),
    slot("Leg 1", Some(1)),
    slot("Leg 2", Some(2)),
    slot("Prospero's Coin 1", Some(1)),
    slot("Prospero's Coin 2", Some(2)),
];

const TREE_EFFECTS: [&str; 9] = [
    "CannotGainSpiritFromEquipment",
    "AdditionalRingSlot",
    "EnableProsperosCoins",
    "ArcaneArchery",
    "AdditionalWeaponSet",
    "CanUseBonded",
    "SocketRunesOnCharacter",
    "EffectOfBonusesFromWand",
    "EffectOfBonusesFromFocus",
];

const SPECIAL_UNIQUES: [&str; 4] = [
    "Kalandra's Touch",
    "The Iron Mass",
    "The Dancing Dervish",
    "Grand Spectrum",
];

/// A jewel socket's slot: PoB names it `Jewel <node id>` and numbers it with the node id.
const JEWEL: Slot = slot("Jewel", None);

/// The mods of a jewel's data, which `initEnv` and the tree read beyond its mod list.
const JEWEL_DATA_MODS: [&str; 2] = ["JewelData", "AlternateClassStart"];

const NECROMANTIC_TALISMAN: u32 = 39935;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Items,
    Bonuses,
}

pub(super) struct Gear<'d> {
    items: Option<&'d Element>,
    build: &'d Build,
    data: Option<ItemData<'d>>,
    setup: &'d Setup<'d>,
    source: &'d dyn ModSource,
    phase: Phase,
}

impl fmt::Debug for Gear<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gear")
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

impl<'d> Gear<'d> {
    pub(super) fn new(
        build: &'d Build,
        data: &'d GameData,
        setup: &'d Setup<'d>,
        source: &'d dyn ModSource,
        phase: Phase,
    ) -> Self {
        let items = build.items.as_ref();
        let has_items = items.is_some_and(|items| children(items, "Item").next().is_some());
        Self {
            items,
            build,
            data: has_items.then(|| ItemData::new(data)),
            setup,
            source,
            phase,
        }
    }
}

impl Stage for Gear<'_> {
    fn id(&self) -> StageId {
        match self.phase {
            Phase::Items => StageId::new("setup.items"),
            Phase::Bonuses => StageId::new("setup.item_bonuses"),
        }
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let (Some(items), Some(data)) = (self.items, &self.data) else {
            return Ok(());
        };
        let actor = invocation.actor;
        match self.phase {
            Phase::Items => {
                let equipped = self.equip(ctx, items, data, Report::Diagnose)?;
                ctx.set_loadout(actor, loadout(&equipped))?;
                self.add_items(ctx, actor, data, &equipped)
            }
            Phase::Bonuses => {
                let equipped = self.equip(ctx, items, data, Report::Quiet)?;
                if !equipped.is_empty() {
                    report_tree_effects(ctx, actor)?;
                }
                add_bonuses(ctx, actor, &equipped)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Report {
    Diagnose,
    Quiet,
}

#[derive(Debug)]
struct Equipped<'d> {
    slot: Slot,
    socket: Option<u32>,
    item: Item,
    base: &'d ItemBase,
    source: String,
    mods: Option<SlotMods>,
}

/// A jewel in an allocated tree socket, as `initEnv` equips it.
#[derive(Debug)]
pub(super) struct TreeJewel<'d> {
    pub(super) socket: u32,
    pub(super) item: Item,
    pub(super) base: &'d ItemBase,
    pub(super) mods: Vec<Modifier>,
}

/// An item in a hand slot of the active weapon set, PoB's `itemList["Weapon 1"]` or
/// `itemList["Weapon 2"]`.
#[derive(Debug)]
pub(super) struct Held<'d> {
    pub(super) item: Item,
    pub(super) base: &'d ItemBase,
}

impl<'d> Gear<'d> {
    /// The items in the main hand and the off hand slots, whatever the gear's phase.
    pub(super) fn hands(&self, ctx: &mut StageCtx<'_>) -> Result<[Option<Held<'d>>; 2], CalcError> {
        let (Some(items), Some(data)) = (self.items, &self.data) else {
            return Ok([None, None]);
        };
        let mut hands = [None, None];
        for equipped in self.equip(ctx, items, data, Report::Quiet)? {
            let hand = match equipped.slot.base_name {
                "Weapon 1" => &mut hands[0],
                "Weapon 2" => &mut hands[1],
                _ => continue,
            };
            *hand = Some(Held {
                item: equipped.item,
                base: equipped.base,
            });
        }
        Ok(hands)
    }

    /// The jewels of the allocated tree sockets, in socket order, whatever the gear's phase.
    pub(super) fn tree_jewels(
        &self,
        ctx: &mut StageCtx<'_>,
    ) -> Result<Vec<TreeJewel<'d>>, CalcError> {
        let (Some(items), Some(data)) = (self.items, &self.data) else {
            return Ok(Vec::new());
        };
        let equipped = self.equip(ctx, items, data, Report::Quiet)?;
        Ok((equipped.into_iter())
            .filter_map(|equipped| {
                Some(TreeJewel {
                    socket: equipped.socket?,
                    item: equipped.item,
                    base: equipped.base,
                    mods: equipped.mods.map(|mods| mods.mods).unwrap_or_default(),
                })
            })
            .collect())
    }

    fn equip(
        &self,
        ctx: &mut StageCtx<'_>,
        items: &Element,
        data: &ItemData<'d>,
        report: Report,
    ) -> Result<Vec<Equipped<'d>>, CalcError> {
        let saved = saved_items(items);
        let selected = selections(items);
        ctx.charge_iter(saved.len().saturating_add(selected.len()))?;
        let socketed = selected
            .iter()
            .any(|(name, id)| *id != 0.0 && !SLOTS.iter().any(|slot| slot.name == *name));
        let unlocked = selected.iter().any(|(name, id)| {
            (*name == "Ring 3" || name.starts_with("Prospero's Coin"))
                && saved.contains_key(&key(*id))
        });
        if report == Report::Diagnose {
            for (mechanic, used) in [("items.jewels", socketed), ("items.extra_slots", unlocked)] {
                if used {
                    ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
                }
            }
        }
        let active_set = self.setup.skills().weapon_set();
        let mut main_hand: Option<&'d ItemBase> = None;
        let mut equipped = Vec::new();
        for slot in &SLOTS {
            let other_set = slot
                .weapon_set
                .is_some_and(|set| set.total_cmp(&active_set).is_ne());
            if other_set || slot.name == "Ring 3" || slot.name.starts_with("Prospero's Coin") {
                continue;
            }
            let Some((id, element)) = selected
                .get(slot.name)
                .and_then(|&id| Some((id, *saved.get(&key(id))?)))
            else {
                continue;
            };
            let Some(item) = self.parse(ctx, element, data, report)? else {
                continue;
            };
            let Some(base) = data.bases.by_id(&item.base) else {
                continue;
            };
            if slot.base_name == "Weapon 1" {
                main_hand = Some(base);
            }
            let bow_wand = slot.base_name == "Weapon 2"
                && &*base.kind == "Wand"
                && main_hand.is_some_and(|main| &*main.kind == "Bow");
            if bow_wand || !fits(&item, base, slot, main_hand) {
                continue;
            }
            let source = format!("Item:{}:{}", tostring(id), item.name);
            let mods = match item.slot_mods(data, slot.num, &source) {
                Ok(mods) => mods,
                Err(error) => {
                    rejected(ctx, error, report)?;
                    continue;
                }
            };
            equipped.push(Equipped {
                slot: *slot,
                socket: None,
                item,
                base,
                source,
                mods,
            });
        }
        self.equip_jewels(ctx, &saved, data, report, &mut equipped)?;
        Ok(equipped)
    }

    /// Equips the jewel of each allocated tree socket, by node id after the item slots, as
    /// `initEnv` takes PoB's ordered slots: each socket holds the last saved jewel of its node
    /// whose item exists, and takes it only if `IsItemValidForSlot` holds and its `Limited to`
    /// count has room.
    fn equip_jewels(
        &self,
        ctx: &mut StageCtx<'_>,
        saved: &BTreeMap<u64, &Element>,
        data: &ItemData<'d>,
        report: Report,
        equipped: &mut Vec<Equipped<'d>>,
    ) -> Result<(), CalcError> {
        let jewels = &self.build.passive_spec.jewels;
        ctx.charge_iter(jewels.len())?;
        let mut sockets = BTreeMap::new();
        for jewel in jewels {
            if saved.contains_key(&key(f64::from(jewel.item))) {
                sockets.insert(jewel.node.0, jewel.item);
            }
        }
        let ignore_limits = !matches!(
            self.build.config.inputs.get("ignoreJewelLimits"),
            None | Some(ConfigValue::Boolean(false))
        );
        let mut limits: BTreeMap<String, f64> = BTreeMap::new();
        for (node_id, id) in sockets {
            let allocated = self.setup.allocated().iter();
            let Some(socket) = allocated
                .map(|allocated| allocated.node)
                .find(|node| node.id.get() == node_id)
                .and_then(|node| node.socket)
            else {
                continue;
            };
            let Some(element) = saved.get(&key(f64::from(id))) else {
                continue;
            };
            let Some(item) = self.parse(ctx, element, data, report)? else {
                continue;
            };
            let Some(base) = data.bases.by_id(&item.base) else {
                continue;
            };
            let unique = matches!(item.rarity, Rarity::Unique | Rarity::Relic);
            if !takes(socket, unique, &base.kind, base.sub_type.as_deref()) {
                continue;
            }
            if let Some(limit) = item.limit.filter(|_| !ignore_limits) {
                let name = if base.sub_type.as_deref() == Some("Timeless") {
                    Some("Historic")
                } else {
                    item.title.as_deref()
                };
                let Some(name) = name else {
                    if report == Report::Diagnose {
                        ctx.diagnose(DiagnosticKind::Unsupported {
                            mechanic: "items.jewel_effects",
                        })?;
                    }
                    continue;
                };
                let count = limits.entry(name.to_owned()).or_default();
                if *count >= limit {
                    continue;
                }
                *count += 1.0;
            }
            let source = format!("Item:{}:{}", tostring(f64::from(id)), item.name);
            let mods = match item.slot_mods(data, None, &source) {
                Ok(mods) => mods,
                Err(error) => {
                    rejected(ctx, error, report)?;
                    continue;
                }
            };
            equipped.push(Equipped {
                slot: JEWEL,
                socket: Some(node_id),
                item,
                base,
                source,
                mods,
            });
            if socket == JewelSocket::Contained && report == Report::Diagnose {
                ctx.diagnose(DiagnosticKind::Unsupported {
                    mechanic: "items.jewel_effects",
                })?;
            }
        }
        Ok(())
    }

    fn parse(
        &self,
        ctx: &mut StageCtx<'_>,
        element: &Element,
        data: &ItemData<'_>,
        report: Report,
    ) -> Result<Option<Item>, CalcError> {
        let text = element.children.iter().rev().find_map(|child| match child {
            XmlNode::Text(text) => Some(text.as_str()),
            XmlNode::Element(_) => None,
        });
        let Some(text) = text else {
            return Ok(None);
        };
        let limits = Limits::default();
        let item = match tc_item::parse(text, data, self.source, &limits, ctx.budget()) {
            Ok(item) => item,
            Err(ItemError::NoBase) => return Ok(None),
            Err(error) => {
                rejected(ctx, error, report)?;
                return Ok(None);
            }
        };
        if report == Report::Diagnose && !ranges_agree(&item, element) {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: "items.mod_range",
            })?;
        }
        Ok(Some(item))
    }

    fn add_items(
        &self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        data: &ItemData<'_>,
        equipped: &[Equipped<'_>],
    ) -> Result<(), CalcError> {
        let store = ctx.state().mod_db(actor)?;
        let names = [ModName::from_pob("CanNotUseHelm")];
        let no_helmet =
            ctx.query(|world, budget| world.flag(store, &QueryCfg::default(), &names, budget))?;
        let mut mechanics = BTreeSet::new();
        if no_helmet && !equipped.is_empty() {
            mechanics.insert("items.disablers");
        }
        for equipped in equipped {
            mechanics.extend(item_mechanics(self.setup, equipped));
            let Some(mods) = &equipped.mods else {
                continue;
            };
            for line in &equipped.item.unanswered {
                ctx.diagnose(DiagnosticKind::ModLine {
                    origin: LineOrigin::Item {
                        slot: equipped.slot.base_name,
                    },
                    line: line.clone(),
                    problem: LineProblem::NotInSource,
                })?;
            }
            for (name, value) in [("CharmLimit", mods.charm_limit), ("Spirit", mods.spirit)] {
                if let Some(value) = value {
                    let modifier = NewMod::new(name, ModKind::Base, value).source(&equipped.source);
                    ctx.add_mod(actor, modifier.build())?;
                }
            }
        }
        for mechanic in mechanics {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        for mods in equipped
            .iter()
            .filter_map(|equipped| equipped.mods.as_ref())
        {
            ctx.charge_iter(mods.mods.len())?;
            for modifier in &mods.mods {
                ctx.add_mod(actor, modifier.clone())?;
            }
        }
        set_counts(ctx, actor, data, equipped)
    }
}

fn loadout(equipped: &[Equipped<'_>]) -> Loadout {
    let items = equipped.iter().map(|equipped| LoadoutItem {
        slot: equipped.slot.base_name,
        kind: equipped.base.kind.clone(),
        weapon: equipped.base.weapon.is_some(),
        accuracy: (equipped.item.weapon.as_ref()).and_then(|weapon| weapon.base_accuracy),
    });
    Loadout::new(items.collect())
}

fn item_mechanics(setup: &Setup<'_>, equipped: &Equipped<'_>) -> Vec<&'static str> {
    let (item, base) = (&equipped.item, equipped.base);
    let mods = equipped.mods.as_ref().map_or(&[][..], |mods| &mods.mods);
    let talisman = &*base.kind == "Amulet"
        && setup
            .allocated()
            .iter()
            .any(|node| node.node.id.get() == NECROMANTIC_TALISMAN);
    [
        ("items.flasks", base.flask.is_some() || base.charm.is_some()),
        (
            "items.jewels",
            &*base.kind == "Jewel" && equipped.socket.is_none(),
        ),
        (
            "items.jewel_effects",
            mods.iter().any(|m| {
                JEWEL_DATA_MODS
                    .iter()
                    .any(|name| m.name == ModName::from_pob(name))
            }),
        ),
        (
            "items.special_uniques",
            talisman || SPECIAL_UNIQUES.iter().any(|name| item.name.contains(name)),
        ),
        ("items.disablers", mods.iter().any(disables_item)),
        (
            "items.explode",
            mods.iter()
                .any(|m| m.name == ModName::from_pob("CanExplode")),
        ),
        ("items.ties", !item.diagnostics.is_empty()),
    ]
    .into_iter()
    .filter_map(|(mechanic, used)| used.then_some(mechanic))
    .collect()
}

/// Whether a socket of kind `socket` takes an item of base `kind` and `sub_type`, unique or not,
/// PoB's `IsItemValidForSlot` for a jewel socket: only jewels; no unique in a sinister socket;
/// only plain non-unique jewels in a node that contains a socket; charm jewels in charm sockets
/// only.
fn takes(socket: JewelSocket, unique: bool, kind: &str, sub_type: Option<&str>) -> bool {
    let charm = sub_type == Some("Charm");
    kind == "Jewel"
        && match socket {
            JewelSocket::Jewel => !charm,
            JewelSocket::Sinister => !unique && !charm,
            JewelSocket::Contained => !unique && sub_type.is_none(),
            JewelSocket::Charm => charm,
            _ => false,
        }
}

fn disables_item(modifier: &Modifier) -> bool {
    modifier.tags.iter().any(|tag| match &tag.kind {
        TagKind::Unknown(raw) => matches!(
            raw.table.get(&TableKey::Str("type".into())),
            Some(ModValue::Str(kind)) if &**kind == "DisablesItem"
        ),
        _ => false,
    })
}

fn set_counts(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    data: &ItemData<'_>,
    equipped: &[Equipped<'_>],
) -> Result<(), CalcError> {
    let mut multipliers: BTreeMap<String, f64> = BTreeMap::new();
    let mut conditions: BTreeSet<String> = BTreeSet::new();
    let mut count = |name: String, by: f64| *multipliers.entry(name).or_default() += by;
    for equipped in equipped.iter().filter(|equipped| equipped.mods.is_some()) {
        let (item, base) = (&equipped.item, equipped.base);
        let slot = match equipped.socket {
            Some(node) => format!("{} {node}", equipped.slot.base_name),
            None => equipped.slot.base_name.to_owned(),
        };
        let socket_count = usize::try_from(item.sockets).unwrap_or(usize::MAX);
        let runes: Vec<&str> = item
            .runes
            .iter()
            .take(socket_count)
            .map(|rune| &**rune)
            .filter(|rune| *rune != "None")
            .collect();
        count(format!("RunesSocketedIn{slot}"), 0.0);
        for rune in runes {
            count(format!("RunesSocketedIn{slot}"), 1.0);
            match augment_kind(data, rune) {
                Some("Idol") => count("IdolsInEquipment".into(), 1.0),
                Some(_) => count("NonIdolAugmentsInEquipment".into(), 1.0),
                None => {}
            }
        }
        if let Some(class) = &item.class_restriction {
            let title = item.title.as_deref().unwrap_or(&item.name);
            if !class.is_empty() {
                conditions.insert(title.replace(' ', ""));
            }
        }
        if &*base.kind == "Jewel" {
            continue;
        }
        let rarity = match item.rarity {
            Rarity::Unique | Rarity::Relic => "UniqueItem",
            Rarity::Rare => "RareItem",
            Rarity::Magic => "MagicItem",
            Rarity::Normal => "NormalItem",
        };
        count(rarity.into(), 1.0);
        conditions.insert(format!("{rarity}In{slot}"));
        let corrupted = if item.state.corrupted {
            "CorruptedItem"
        } else {
            "NonCorruptedItem"
        };
        count(corrupted.into(), 1.0);
        count(format!("{}Item", type_key(&base.kind)), 1.0);
        for resist in ["Fire", "Cold", "Lightning", "Chaos"] {
            if has_resist_mod(item, resist) {
                count(format!("{resist}ResistModItem"), 1.0);
            }
        }
    }
    ctx.charge_iter(multipliers.len().saturating_add(conditions.len()))?;
    for (name, value) in multipliers {
        ctx.set_multiplier(actor, VarId::from_pob(&name), value)?;
    }
    for name in conditions {
        ctx.set_condition(actor, VarId::from_pob(&name), true)?;
    }
    Ok(())
}

fn augment_kind<'a>(data: &ItemData<'a>, name: &str) -> Option<&'a str> {
    data.runes
        .get(name)?
        .slots
        .values()
        .next()
        .map(|slot| &*slot.kind)
}

fn type_key(kind: &str) -> String {
    let joined = kind.replace(' ', "");
    match joined.rfind("Handed") {
        Some(at) if at > 0 => joined.get(at + "Handed".len()..).unwrap_or_default().into(),
        _ => joined,
    }
}

fn has_resist_mod(item: &Item, resist: &str) -> bool {
    let own = ModName::from_pob(&format!("{resist}Resist"));
    let all = ModName::from_pob("ElementalResist");
    item.lines
        .iter()
        .filter(|line| line.active && matches!(line.section, Section::Implicit | Section::Explicit))
        .flat_map(|line| &line.mods)
        .any(|m| m.kind == ModKind::Base && (m.name == own || (resist != "Chaos" && m.name == all)))
}

fn report_tree_effects(ctx: &mut StageCtx<'_>, actor: ActorRef) -> Result<(), CalcError> {
    let store = ctx.state().mod_db(actor)?;
    let names: Vec<ModName> = TREE_EFFECTS
        .iter()
        .map(|name| ModName::from_pob(name))
        .collect();
    let used = ctx.query(|world, budget| {
        for name in &names {
            for kind in [ModKind::Flag, ModKind::Inc, ModKind::More] {
                let one = std::slice::from_ref(name);
                if world.has_mod(store, kind, &QueryCfg::default(), one, budget)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })?;
    if used {
        ctx.diagnose(DiagnosticKind::Unsupported {
            mechanic: "items.tree_effects",
        })?;
    }
    Ok(())
}

fn add_bonuses(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    equipped: &[Equipped<'_>],
) -> Result<(), CalcError> {
    for (slot, kind) in [("Weapon 2", "Quiver"), ("Amulet", "Amulet")] {
        let found = equipped
            .iter()
            .find(|equipped| equipped.slot.base_name == slot && &*equipped.base.kind == kind);
        let Some(mods) = found.and_then(|equipped| equipped.mods.as_ref()) else {
            continue;
        };
        let store = ctx.state().mod_db(actor)?;
        let names = [ModName::from_pob(&format!("EffectOfBonusesFrom{kind}"))];
        let inc = ctx.query(|world, budget| {
            world.sum(store, ModKind::Inc, &QueryCfg::default(), &names, budget)
        })?;
        let effect = inc / 100.0;
        let source = format!(
            "Many Sources:^x88FFFF{}% {kind} Bonus Effect",
            tostring(effect * 100.0)
        );
        ctx.charge_iter(mods.mods.len())?;
        for modifier in &mods.mods {
            let mut copy = modifier.clone();
            copy.source = Some(Source::new(&source));
            ctx.scale_add_mod(actor, copy, effect)?;
        }
    }
    Ok(())
}

fn rejected(ctx: &mut StageCtx<'_>, error: ItemError, report: Report) -> Result<(), CalcError> {
    match error {
        ItemError::Budget(exceeded) => Err(CalcError::BudgetExceeded(exceeded)),
        ItemError::Parse(source) => Err(ctx.source_error(source)),
        _ if report == Report::Diagnose => ctx.diagnose(DiagnosticKind::Unsupported {
            mechanic: "items.rejected",
        }),
        _ => Ok(()),
    }
}

fn children<'e>(element: &'e Element, name: &'static str) -> impl Iterator<Item = &'e Element> {
    element
        .children
        .iter()
        .filter_map(move |child| match child {
            XmlNode::Element(child) if child.name == name => Some(child),
            _ => None,
        })
}

fn saved_items(items: &Element) -> BTreeMap<u64, &Element> {
    children(items, "Item")
        .filter_map(|element| Some((key(lua_number(attr(element, "id"))?), element)))
        .collect()
}

fn selections(items: &Element) -> BTreeMap<&str, f64> {
    let set = active_item_set(items).unwrap_or(items);
    children(set, "Slot")
        .filter_map(|slot| {
            let id = lua_number(attr(slot, "itemId"))?;
            Some((attr(slot, "name").unwrap_or_default(), id))
        })
        .collect()
}

fn ranges_agree(item: &Item, element: &Element) -> bool {
    let lines: Vec<_> = [Section::Enchant, Section::Implicit, Section::Explicit]
        .into_iter()
        .flat_map(|section| {
            item.lines
                .iter()
                .filter(move |line| line.section == section)
        })
        .collect();
    children(element, "ModRange").all(|range| {
        let id = lua_number(attr(range, "id")).unwrap_or(0.0);
        let value = lua_number(attr(range, "range")).unwrap_or(1.0);
        let line = lines
            .iter()
            .zip(1_u32..)
            .find_map(|(line, at)| f64::from(at).total_cmp(&id).is_eq().then_some(line));
        line.is_none_or(|line| line.range == Some(value) || !has_range(&line.text))
    })
}

fn fits(item: &Item, base: &ItemBase, slot: &Slot, main_hand: Option<&ItemBase>) -> bool {
    let slot_type = slot
        .name
        .rsplit_once(' ')
        .filter(|(head, number)| {
            !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
                && head
                    .bytes()
                    .all(|b| b.is_ascii_alphabetic() || b == b' ' || b == b'\'')
        })
        .map_or(slot.name, |(head, _)| head);
    let kind = &*base.kind;
    if kind == "Flask" && slot_type == "Flask" {
        return (base.name.contains("Life Flask") && slot.name.contains("Flask 1"))
            || (base.name.contains("Mana Flask") && slot.name.contains("Flask 2"));
    }
    match (base.sub_type.as_deref(), slot_type) {
        (Some("Transcendent Arm"), "Arm") | (Some("Transcendent Leg"), "Leg") => return true,
        _ => {}
    }
    if kind == slot_type {
        return true;
    }
    match slot.base_name {
        "Weapon 1" => base.has_tag("onehand") || base.has_tag("twohand"),
        "Weapon 2" => fits_off_hand(item, base, main_hand),
        _ => false,
    }
}

fn fits_off_hand(item: &Item, base: &ItemBase, main_hand: Option<&ItemBase>) -> bool {
    let kind = &*base.kind;
    let unique = matches!(item.rarity, Rarity::Unique | Rarity::Relic);
    let heavy =
        |base: &ItemBase| base.has_tag("axe") || base.has_tag("mace") || base.has_tag("sword");
    match main_hand.map(|main| &*main.kind) {
        Some("Bow") => matches!(kind, "Quiver" | "Wand"),
        Some("Talisman") => kind == "Sceptre" && !unique,
        Some("Staff") => kind == "Focus",
        main_kind => {
            let open = main_hand.is_none_or(|main| main.has_tag("onehand") || heavy(main));
            open && (matches!(kind, "Shield" | "Focus" | "Sceptre")
                || (base.has_tag("one_hand_weapon")
                    && !matches!(main_kind, Some("Wand" | "Sceptre"))
                    && kind != "Spear")
                || heavy(base))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_key_joins_words_and_drops_a_handed_prefix() {
        for (kind, want) in [
            ("Body Armour", "BodyArmour"),
            ("Two Hand Mace", "TwoHandMace"),
            ("One Handed Sword", "Sword"),
            ("Handed", "Handed"),
            ("Ring", "Ring"),
        ] {
            assert_eq!(type_key(kind), want, "{kind}");
        }
    }

    #[test]
    fn takes_follows_pob_s_socket_rules() {
        use JewelSocket::{Charm, Contained, Jewel, Sinister};
        let cases = [
            (Jewel, false, "Jewel", None, true),
            (Jewel, true, "Jewel", Some("Radius"), true),
            (Jewel, false, "Ring", None, false),
            (Jewel, false, "Jewel", Some("Charm"), false),
            (Sinister, false, "Jewel", Some("Radius"), true),
            (Sinister, true, "Jewel", None, false),
            (Sinister, false, "Jewel", Some("Charm"), false),
            (Contained, false, "Jewel", None, true),
            (Contained, true, "Jewel", None, false),
            (Contained, false, "Jewel", Some("Radius"), false),
            (Charm, false, "Jewel", Some("Charm"), true),
            (Charm, false, "Jewel", None, false),
        ];
        for (socket, unique, kind, sub_type, want) in cases {
            let got = takes(socket, unique, kind, sub_type);
            assert_eq!(got, want, "{socket:?} {unique} {kind} {sub_type:?}");
        }
    }
}
