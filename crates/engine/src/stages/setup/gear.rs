// Behaviour reference: src/Classes/ItemsTab.lua baseSlots, ItemsTabClass:Load, Save,
// IsItemValidForSlot, src/Classes/ItemSlotControl.lua Populate, src/Modules/CalcSetup.lua
// itemHasResistModifier, calcs.initEnv (lines 1160-1162, 1237-1361, 1406-1460, 1462-1782, 1823,
// 1873-1891) @ 868135ae
// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1786-1829) @ 60e8e7c4, for
// the order of the item CharmLimit and Spirit mods and the AffinityItem multipliers.
// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1518-1530, 1838-1859)
// @ 60e8e7c4, for the Wildwood empowerments of the equipped charms.
// Behaviour reference: src/Modules/ItemTools.lua getCharacterMeleeSkillClass (lines 14-33),
// src/Classes/ItemsTab.lua IsItemValidForSlot (line 2900) @ 60e8e7c4, for the shield and
// quarterstaff types that replace `Shield` and `Staff`.
// Behaviour reference: src/Modules/ItemTools.lua getDisplaySkill (lines 45-63) @ 60e8e7c4.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tc_build::{Element, Node as XmlNode};
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::pob_math::helpers::round;
use tc_core::calc::pob_math::lua::tostring;
use tc_core::model::{ModKind, ModName, ModValue, Modifier, Source, TableKey, TagKind, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_data::{GameData, ItemBase, SkillDisplay};
use tc_item::{
    ArmourData, Item, ItemData, ItemError, Limits, ModLine, Rarity, Section, SlotMods, has_range,
};
use tc_moddb::{KindFilter, QueryCfg};

use super::Setup;
use super::item_list::{is_listed, report_searches, set_item_list};
use super::new_mod::NewMod;
use super::tree::{active_item_set, attr, key, lua_number};
use crate::loadout::{Held, Loadout, WeaponBaseStats, WeaponTraits, Worn, base_accuracy};
use crate::weapon::HitRange;
use crate::{
    ActorRef, ArmourPiece, ArmourSlot, CalcError, DiagnosticKind, InvocationId, LineOrigin,
    LineProblem, OutFamily, Stage, StageCtx, StageId,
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

const SPECIAL_UNIQUES: [&str; 3] = ["Kalandra's Touch", "The Iron Mass", "The Dancing Dervish"];

const NECROMANTIC_TALISMAN: u32 = 39935;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Items,
    Bonuses,
}

pub(super) struct Gear<'d> {
    items: Option<&'d Element>,
    data: Option<ItemData<'d>>,
    game: &'d GameData,
    setup: &'d Setup<'d>,
    source: &'d dyn ModSource,
    phase: Phase,
    level: f64,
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
        items: Option<&'d Element>,
        data: &'d GameData,
        setup: &'d Setup<'d>,
        source: &'d dyn ModSource,
        phase: Phase,
        level: u8,
    ) -> Self {
        let has_items = items.is_some_and(|items| children(items, "Item").next().is_some());
        Self {
            items,
            data: has_items.then(|| ItemData::new(data)),
            game: data,
            setup,
            source,
            phase,
            level: f64::from(level),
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
                equip_armour(ctx, actor, self.level, &equipped)?;
                let listed = (equipped.iter()).map(|e| (e.slot.base_name, &e.item, e.base));
                set_item_list(ctx, actor, listed)?;
                let loadout = loadout(ctx, data, &equipped)?;
                ctx.set_loadout(actor, loadout)?;
                self.add_items(ctx, actor, data, &equipped)
            }
            Phase::Bonuses => {
                let equipped = self.equip(ctx, items, data, Report::Quiet)?;
                if !equipped.is_empty() {
                    report_tree_effects(ctx, actor)?;
                }
                if equipped.iter().any(|equipped| is_listed(equipped.base)) {
                    report_searches(ctx, actor)?;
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
    item: Item,
    base: &'d ItemBase,
    source: String,
    mods: Option<SlotMods>,
}

/// An item in a hand slot of the active weapon set, PoB's `itemList["Weapon 1"]` or
/// `itemList["Weapon 2"]`.
#[derive(Debug)]
pub(super) struct HandItem<'d> {
    pub(super) item: Item,
    pub(super) base: &'d ItemBase,
}

impl<'d> Gear<'d> {
    /// The items in the main hand and the off hand slots, whatever the gear's phase.
    pub(super) fn hands(
        &self,
        ctx: &mut StageCtx<'_>,
    ) -> Result<[Option<HandItem<'d>>; 2], CalcError> {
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
            *hand = Some(HandItem {
                item: equipped.item,
                base: equipped.base,
            });
        }
        Ok(hands)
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
                item,
                base,
                source,
                mods,
            });
        }
        Ok(equipped)
    }

    fn parse(
        &self,
        ctx: &mut StageCtx<'_>,
        element: &Element,
        data: &ItemData<'_>,
        report: Report,
    ) -> Result<Option<Item>, CalcError> {
        let Some(text) = item_text(element) else {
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
            if equipped.mods.is_none() {
                continue;
            }
            for line in &equipped.item.unanswered {
                ctx.diagnose(DiagnosticKind::ModLine {
                    origin: LineOrigin::Item {
                        slot: equipped.slot.base_name,
                    },
                    line: line.clone(),
                    problem: LineProblem::NotInSource,
                })?;
            }
        }
        for mechanic in mechanics {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        for equipped in equipped {
            let Some(mods) = &equipped.mods else {
                continue;
            };
            ctx.charge_iter(mods.mods.len())?;
            for modifier in &mods.mods {
                ctx.add_mod(actor, modifier.clone())?;
            }
            for (name, value) in [("CharmLimit", mods.charm_limit), ("Spirit", mods.spirit)] {
                if let Some(value) = value {
                    let modifier = NewMod::new(name, ModKind::Base, value).source(&equipped.source);
                    ctx.add_mod(actor, modifier.build())?;
                }
            }
        }
        self.add_empowerments(ctx, actor, equipped)?;
        set_counts(ctx, actor, data, equipped)
    }

    fn add_empowerments(
        &self,
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        equipped: &[Equipped<'_>],
    ) -> Result<(), CalcError> {
        let Some(source) = wildwood_source(ctx, actor, equipped)? else {
            return Ok(());
        };
        let mut charms = BTreeMap::new();
        for charm in equipped.iter().filter(|e| &*e.base.kind == "Charm") {
            charms
                .entry(empowerment_key(&charm.item))
                .or_insert(charm.slot.base_name);
        }
        for (name, slot) in charms {
            let lines = self.game.charm_empowerments(&name);
            ctx.charge_iter(lines.len())?;
            for line in lines {
                match ctx.parse(self.source, line)? {
                    Some(ParseResult {
                        mods: Some(mods),
                        extra: None,
                    }) => {
                        for mut modifier in mods {
                            modifier.set_source(&source);
                            ctx.add_mod(actor, modifier)?;
                        }
                    }
                    Some(_) => {}
                    None => ctx.diagnose(DiagnosticKind::ModLine {
                        origin: LineOrigin::Item { slot },
                        line: line.clone(),
                        problem: LineProblem::NotInSource,
                    })?,
                }
            }
        }
        Ok(())
    }
}

fn empowerment_key(item: &Item) -> String {
    let name = match (item.rarity, &item.title) {
        (Rarity::Unique | Rarity::Relic, Some(title)) => title,
        _ => &item.base_name,
    };
    name.to_ascii_lowercase()
}

fn wildwood_source(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    equipped: &[Equipped<'_>],
) -> Result<Option<String>, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    let names = [ModName::from_pob("WildwoodEmpowermentsFromCharms")];
    let sources = ctx.query(|world, budget| {
        let rows = world.tabulate(
            store,
            KindFilter::Only(ModKind::Flag),
            &QueryCfg::default(),
            &names,
            budget,
        )?;
        Ok(rows
            .iter()
            .map(|row| row.modifier.source.as_ref().map(|s| s.as_str().to_owned()))
            .collect::<Vec<_>>())
    })?;
    ctx.charge_iter(sources.len())?;
    let from_item = |source: &&Option<String>| {
        source
            .as_ref()
            .is_some_and(|source| equipped.iter().any(|e| e.source == *source))
    };
    let first = sources.iter().find(from_item).or(sources.first());
    Ok(first.cloned().flatten())
}

fn loadout(
    ctx: &mut StageCtx<'_>,
    data: &ItemData<'_>,
    equipped: &[Equipped<'_>],
) -> Result<Loadout, CalcError> {
    let in_slot = |slot: &str| {
        equipped
            .iter()
            .find(|equipped| equipped.slot.base_name == slot)
    };
    let main = in_slot("Weapon 1");
    let main_hand = main
        .map(|main| held(ctx, data, main, main, 1))
        .transpose()?;
    let dual = main_hand
        .as_ref()
        .and_then(|held| held.weapon)
        .is_some_and(|weapon| weapon.counts_as_dual_wielding);
    let off_hand = in_slot("Weapon 2")
        .map(|off| held(ctx, data, off, main.filter(|_| dual).unwrap_or(off), 2))
        .transpose()?;
    Ok(Loadout {
        main_hand,
        off_hand,
        worn: Worn::ALL
            .into_iter()
            .filter(|worn| in_slot(worn.slot()).is_some())
            .collect(),
    })
}

fn held(
    ctx: &mut StageCtx<'_>,
    data: &ItemData<'_>,
    equipped: &Equipped<'_>,
    weapon_data: &Equipped<'_>,
    hand: u32,
) -> Result<Held, CalcError> {
    let weapon = equipped.item.weapon.as_ref().map(|weapon| {
        let truthy = |key: &str| {
            weapon
                .extra
                .get(key)
                .is_some_and(|value| !matches!(value, ModValue::Bool(false)))
        };
        WeaponTraits {
            counts_as_all_1h: truthy("countsAsAll1H"),
            counts_as_dual_wielding: truthy("countsAsDualWielding"),
        }
    });
    let base_stats = match weapon {
        Some(_) => base_stats(ctx, data, equipped, weapon_data, hand)?,
        None => None,
    };
    Ok(Held {
        kind: equipped.base.kind.clone(),
        weapon,
        base_stats,
    })
}

fn base_stats(
    ctx: &mut StageCtx<'_>,
    data: &ItemData<'_>,
    equipped: &Equipped<'_>,
    weapon_data: &Equipped<'_>,
    hand: u32,
) -> Result<Option<WeaponBaseStats>, CalcError> {
    let lines = equipped.item.lines.len();
    ctx.charge_iter(lines.saturating_add(weapon_data.item.lines.len()))?;
    let weapon = match hand {
        1 => weapon_data.item.weapon.clone(),
        _ => weapon_data.item.weapon_in_slot(data, hand).ok().flatten(),
    };
    let mods = equipped.item.base_mods(data, &equipped.source).ok();
    let accuracy = mods.as_deref().and_then(base_accuracy);
    let (Some(weapon), Some(accuracy)) = (weapon, accuracy) else {
        return Ok(None);
    };
    let mut damage = DamageTypeMap::<HitRange>::default();
    for (kind, hit) in DamageType::ALL.into_iter().zip(weapon.damage) {
        damage[kind] = HitRange {
            min: hit.min,
            max: hit.max,
        };
    }
    Ok(Some(WeaponBaseStats { damage, accuracy }))
}

/// Gives `actor` the armour data of each item in a slot the defence stages read, at the
/// character's `level` (`item:GetArmourDataValue(name, level)`).
fn equip_armour(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    level: f64,
    equipped: &[Equipped<'_>],
) -> Result<(), CalcError> {
    for equipped in equipped.iter().filter(|equipped| equipped.mods.is_some()) {
        let slot = ArmourSlot::from_name(equipped.slot.base_name);
        if let (Some(slot), Some(data)) = (slot, &equipped.item.armour) {
            ctx.equip_armour(actor, slot, armour_piece(data, level))?;
        }
    }
    Ok(())
}

fn armour_piece(data: &ArmourData, level: f64) -> ArmourPiece {
    let value = |base: Option<f64>, per_level: Option<f64>| {
        base.unwrap_or(0.0) + round(per_level.unwrap_or(0.0) * level)
    };
    ArmourPiece {
        armour: value(data.armour, None),
        evasion: value(data.evasion, data.evasion_per_level),
        energy_shield: value(data.energy_shield, data.energy_shield_per_level),
        ward: value(data.ward, data.ward_per_level),
        block_chance: data.block_chance,
    }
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
        ("items.jewels", &*base.kind == "Jewel"),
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
        ("skills.item_granted", item.grants_skill()),
        (
            "items.bonded_idols",
            equipped.mods.as_ref().is_some_and(|mods| mods.bonded_idols),
        ),
    ]
    .into_iter()
    .filter_map(|(mechanic, used)| used.then_some(mechanic))
    .collect()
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
        let (item, base, slot) = (&equipped.item, equipped.base, equipped.slot.base_name);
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
        for tag in affinity_tags(item) {
            count(format!("AffinityItem{tag}"), 1.0);
        }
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

fn own_lines(item: &Item) -> impl Iterator<Item = &ModLine> {
    item.lines
        .iter()
        .filter(|line| line.active && matches!(line.section, Section::Implicit | Section::Explicit))
}

fn affinity_tags(item: &Item) -> BTreeSet<&str> {
    own_lines(item)
        .flat_map(|line| &line.tags)
        .map(|tag| &**tag)
        .collect()
}

fn has_resist_mod(item: &Item, resist: &str) -> bool {
    let own = ModName::from_pob(&format!("{resist}Resist"));
    let all = ModName::from_pob("ElementalResist");
    own_lines(item)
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

/// `defaultAttackSlots`: the main-hand and off-hand slot of each weapon set.
pub(super) const DEFAULT_ATTACK_SLOTS: [[&str; 2]; 3] = [
    ["Weapon 1", "Weapon 2"],
    ["Weapon 1 Swap", "Weapon 2 Swap"],
    ["Weapon 1 Set 3", "Weapon 2 Set 3"],
];

/// The weapon set of the weapon slot named `name`.
pub(super) fn slot_weapon_set(name: &str) -> Option<f64> {
    SLOTS
        .iter()
        .find(|slot| slot.name == name)
        .and_then(|slot| slot.weapon_set)
}

pub(super) fn base_weapon_slot_name(name: &str) -> String {
    name.replace(" Swap", "").replace(" Set 3", "")
}

/// What the weapon slots of each weapon set hold, as skill setup reads them.
#[derive(Debug)]
pub(super) struct Weapons<'d> {
    /// The item selected in each slot of [`DEFAULT_ATTACK_SLOTS`].
    pub(super) held: [[Wielded<'d>; 2]; 3],
    /// Whether an item in the set's slots grants a skill (`ExtraSkill`, `ExtraSkillVariant`).
    pub(super) grant_skills: [bool; 3],
}

/// An item in a weapon slot, as `getDefaultSkills` reads it.
#[derive(Clone, Debug)]
pub(super) struct Wielded<'d> {
    /// `getCharacterMeleeSkillClass` of the item.
    pub(super) class: &'d str,
    /// Whether the item's base is a shield.
    pub(super) shield: bool,
    /// `getDisplaySkill` without the item's granted skills, which skill setup reports: the
    /// skill the item's implicit lines show, and whether its line is disabled, else the skill
    /// its base's implicit lines show.
    pub(super) display: Option<(&'d SkillDisplay, bool)>,
    /// The item's `modSource`, `Item:<id>:<name>`.
    pub(super) source: Option<Box<str>>,
}

impl Wielded<'_> {
    /// An empty slot.
    pub(super) const NONE: Self = Self {
        class: "Unarmed",
        shield: false,
        display: None,
        source: None,
    };

    /// The slots of a weapon set without items.
    const NONE_SET: [Self; 2] = [Self::NONE; 2];
}

/// Reads the items selected in each weapon set's slots, in the active item set. An item that
/// does not parse counts as none, and a wand beside a bow grants no skill; the items stage
/// reports what it ignores.
pub(super) fn read_weapons<'d>(
    items: Option<&Element>,
    data: &'d GameData,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Weapons<'d>, CalcError> {
    let mut weapons = Weapons {
        held: [Wielded::NONE_SET; 3],
        grant_skills: [false; 3],
    };
    let Some(items) = items else {
        return Ok(weapons);
    };
    let saved = saved_items(items);
    let selected = selections(items);
    budget.charge_iter(tc_core::budget::Counter::Iterations, selected.len())?;
    let mut item_data = None;
    let sets = DEFAULT_ATTACK_SLOTS
        .iter()
        .zip(&mut weapons.held)
        .zip(&mut weapons.grant_skills);
    for ((slots, held), grants) in sets {
        let mut main_hand: Option<&ItemBase> = None;
        for (slot, wielded) in slots.iter().zip(held) {
            let Some((id, element)) = selected
                .get(slot)
                .and_then(|&id| Some((id, *saved.get(&key(id))?)))
            else {
                continue;
            };
            let item_data = item_data.get_or_insert_with(|| ItemData::new(data));
            let Some(item) = parse_quiet(element, item_data, source, budget)? else {
                continue;
            };
            let Some(base) = item_data.bases.by_id(&item.base) else {
                continue;
            };
            *wielded = Wielded {
                class: melee_class(base),
                shield: base.has_tag("shield"),
                display: display_skill(&item, base, data.skill_displays()),
                source: Some(format!("Item:{}:{}", tostring(id), item.name).into()),
            };
            let bow_wand =
                &*base.kind == "Wand" && main_hand.is_some_and(|main| &*main.kind == "Bow");
            main_hand = main_hand.or(Some(base));
            *grants |= !bow_wand && item.grants_skill();
        }
    }
    Ok(weapons)
}

/// `getDisplaySkill` of `item` on `base` without its granted skills.
fn display_skill<'d>(
    item: &Item,
    base: &ItemBase,
    displays: &'d [SkillDisplay],
) -> Option<(&'d SkillDisplay, bool)> {
    item.implicit_display(displays, &base.kind).or_else(|| {
        base.implicit_lines.iter().find_map(|line| {
            SkillDisplay::find(displays, &base.kind, &line.to_ascii_lowercase())
                .map(|display| (display, false))
        })
    })
}

/// `getCharacterMeleeSkillClass` of an item on `base`: its shield, quarterstaff or trap class,
/// else `Buckler` for a buckler, a weapon's `subType` or `type`, else `Unarmed`.
fn melee_class(base: &ItemBase) -> &str {
    match &*base.kind {
        "Buckler" => "Buckler",
        "Targe" => "Targe",
        "Crest Shield" => "CrestShield",
        "Tower Shield" => "TowerShield",
        "Quarterstaff" => "Warstaff",
        "Trap" => "TrapTool",
        _ if base.has_tag("buckler") => "Buckler",
        kind if base.weapon.is_some() => base.sub_type.as_deref().unwrap_or(kind),
        _ => "Unarmed",
    }
}

/// Reads `element`'s item, if it parses, without reporting.
fn parse_quiet(
    element: &Element,
    data: &ItemData<'_>,
    source: &dyn ModSource,
    budget: &mut RequestBudget,
) -> Result<Option<Item>, CalcError> {
    let Some(text) = item_text(element) else {
        return Ok(None);
    };
    match tc_item::parse(text, data, source, &Limits::default(), budget) {
        Ok(item) => Ok(Some(item)),
        Err(ItemError::Budget(exceeded)) => Err(CalcError::BudgetExceeded(exceeded)),
        Err(ItemError::Parse(tc_core::Error::BudgetExceeded(exceeded))) => {
            Err(CalcError::BudgetExceeded(exceeded))
        }
        Err(ItemError::Parse(source)) => Err(CalcError::ModSource {
            stage: StageId::new("setup.items"),
            source,
        }),
        Err(_) => Ok(None),
    }
}

/// The item text of a saved `Item` element: its last text child.
fn item_text(element: &Element) -> Option<&str> {
    element.children.iter().rev().find_map(|child| match child {
        XmlNode::Text(text) => Some(text.as_str()),
        XmlNode::Element(_) => None,
    })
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
            open && (base.is_shield()
                || matches!(kind, "Focus" | "Sceptre")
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
    fn melee_class_of_old_and_new_shield_and_staff_bases_is_pobs_class() {
        const WEAPON: &str = r#","weapon":{"AttackRateBase":1.4,"CritChanceBase":10,"PhysicalMax":10,"PhysicalMin":6,"Range":13}"#;
        let cases = [
            (
                "Shield",
                Some("Evasion"),
                r#","tags":{"buckler":true}"#,
                "Buckler",
            ),
            (
                "Shield",
                Some("Armour"),
                r#","tags":{"shield":true}"#,
                "Unarmed",
            ),
            ("Staff", Some("Warstaff"), WEAPON, "Warstaff"),
            ("Staff", None, "", "Unarmed"),
            ("Buckler", Some("Evasion"), "", "Buckler"),
            ("Targe", Some("Armour/Evasion"), "", "Targe"),
            (
                "Crest Shield",
                Some("Armour/Energy Shield"),
                "",
                "CrestShield",
            ),
            ("Tower Shield", Some("Armour"), "", "TowerShield"),
            ("Quarterstaff", None, WEAPON, "Warstaff"),
            ("Trap", None, WEAPON, "TrapTool"),
            ("One Hand Mace", None, WEAPON, "One Hand Mace"),
        ];
        for (kind, sub_type, rest, want) in cases {
            let sub_type = sub_type.map_or(String::new(), |sub| format!(r#","subType":"{sub}""#));
            let text = format!(r#"{{"id":"B","name":"B","type":"{kind}"{sub_type}{rest}}}"#);
            let base: ItemBase = serde_json::from_str(&text).unwrap();
            assert_eq!(melee_class(&base), want, "{text}");
        }
    }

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
}
