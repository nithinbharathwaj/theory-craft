//! The player's weapons, PoB's `weaponData1` and `weaponData2`, from the items in its hand
//! slots, and the view of each that the weapon flags read (design note 0015 §1).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 2186-2219);
// src/Classes/Item.lua ItemClass:BuildModListsForSlots (lines 2883-2892) @ 868135ae.
// An item's `weaponData[2]` is its `weaponData[1]` unless a line keeps to one slot, which
// reports `items.slot_weapon_data`.

use tc_core::model::{LuaTable, ModValue, TableKey, VarId};
use tc_data::GameData;

use super::Unsupported;
use super::build::{flag, has_keystone};
use super::flags::Weapon;
use crate::stages::setup::gear::HandItem;
use crate::{ActorRef, CalcError, Hand, StageCtx, WeaponSource};

const AS_THOUGH_USING: &str = "asThoughUsing";
const COUNTS_AS_DUAL_WIELDING: &str = "countsAsDualWielding";
const COUNTS_AS_ALL_1H: &str = "countsAsAll1H";

/// What the skills read of the player's hands: each weapon's view and the hand slots' items.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Hands<'d> {
    /// The views of `weaponData1` and `weaponData2`.
    pub(super) weapons: [Weapon<'d>; 2],
    /// Whether the main hand slot holds an item with a weapon base.
    pub(super) main_hand_weapon: bool,
    /// Whether the off hand slot holds a shield.
    pub(super) shield: bool,
}

/// Sets `actor`'s weapons from `held`, the items in its main and off hand slots, as `initEnv`
/// does, and returns their views. With no main hand item the class's unarmed weapon takes its
/// place; with an empty off hand slot, Hollow Palm Technique puts the unarmed weapon there too,
/// each attacking as though with a staff, and `CanAttackAsOneHandMaceUnarmed` lets the main
/// hand attack as though with a one-handed mace.
pub(super) fn set_weapons<'d>(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    data: &'d GameData,
    class: u32,
    held: [Option<HandItem<'_>>; 2],
    unsupported: &mut Unsupported,
) -> Result<Hands<'d>, CalcError> {
    let store = ctx.state().mod_db(actor)?;
    let unarmed = data.unarmed_weapon(class).ok_or(CalcError::MissingData {
        table: "unarmedWeaponData",
        key: "classId",
    })?;
    let [main_item, off_item] = held;
    let mut main = main_item
        .as_ref()
        .and_then(|held| held.item.weapon.as_ref())
        .map_or_else(|| WeaponSource::unarmed(unarmed), WeaponSource::from);
    let off = if truthy(main.extra.get(COUNTS_AS_DUAL_WIELDING)) {
        main_item
            .as_ref()
            .map(|held| second_slot(held, unsupported))
    } else if let Some(held) = &off_item {
        Some(second_slot(held, unsupported))
    } else if main_item.is_none() {
        let mut off = None;
        if has_keystone(ctx, store, "Hollow Palm Technique")? {
            let mut second = WeaponSource::unarmed(unarmed);
            for weapon in [&mut main, &mut second] {
                use_as_though(weapon, data.quarterstaff_type());
            }
            off = Some(second);
            ctx.set_condition(actor, VarId::from_pob("HollowPalm"), true)?;
        }
        if flag(ctx, store, "CanAttackAsOneHandMaceUnarmed")? {
            use_as_though(&mut main, "One Hand Mace");
        }
        if flag(ctx, store, "UseFacebreakerItemDamage")? {
            unsupported.add("skills.facebreaker_damage");
        }
        off
    } else {
        None
    };
    let off = off.unwrap_or_default();
    let hands = Hands {
        weapons: [view(&main, data), view(&off, data)],
        main_hand_weapon: main_item.is_some_and(|held| held.base.weapon.is_some()),
        shield: off_item.is_some_and(|held| held.base.is_shield()),
    };
    ctx.set_weapon(actor, Hand::MainHand, main)?;
    ctx.set_weapon(actor, Hand::OffHand, off)?;
    Ok(hands)
}

/// An item's `weaponData[2]`, or `{}` for an item without a weapon base.
fn second_slot(held: &HandItem<'_>, unsupported: &mut Unsupported) -> WeaponSource {
    let Some(weapon) = &held.item.weapon else {
        return WeaponSource::default();
    };
    if held.item.keeps_to_a_slot() {
        unsupported.add("items.slot_weapon_data");
    }
    WeaponSource::from(weapon)
}

/// Sets `asThoughUsing[kind]` of `weapon` to `true`.
fn use_as_though(weapon: &mut WeaponSource, kind: &str) {
    let entry = (weapon.extra)
        .entry(AS_THOUGH_USING.into())
        .or_insert_with(|| ModValue::Table(LuaTable::new()));
    if let ModValue::Table(table) = entry {
        let _ = table.insert(TableKey::Str(kind.into()), ModValue::Bool(true));
    }
}

/// What `getWeaponFlags` reads of `weapon`: its type's info, the types it attacks as though
/// using and `countsAsAll1H`.
fn view<'d>(weapon: &WeaponSource, data: &'d GameData) -> Weapon<'d> {
    let info = (weapon.weapon_type.as_deref())
        .and_then(|name| data.weapon_type(name))
        .map(|info| (&*info.name, info));
    let as_though = match weapon.extra.get(AS_THOUGH_USING) {
        Some(ModValue::Table(table)) => table
            .iter()
            .filter_map(|(key, value)| match key {
                TableKey::Str(kind) if truthy(Some(value)) => Some(kind.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Weapon {
        info,
        as_though,
        counts_as_all_1h: truthy(weapon.extra.get(COUNTS_AS_ALL_1H)),
    }
}

/// Whether `value` is Lua truthy: set and not `false`.
fn truthy(value: Option<&ModValue>) -> bool {
    !matches!(value, None | Some(ModValue::Bool(false)))
}
