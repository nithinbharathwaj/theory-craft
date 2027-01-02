//! The conditions `doActorAttribsConditions` sets from the actor's equipped items and weapons.

// Behaviour reference: CalcPerform.lua doActorAttribsConditions (lines 473-570) @ 868135ae.
// The `AddedUsing<type>` keys PoB writes into a `countsAsAll1H` weapon are not modelled.

use tc_core::model::{ModValue, VarId};
use tc_data::{GameData, WeaponType};

use crate::{ActorRef, CalcError, Hand, StageCtx};

/// The weapon types a weapon that counts as every one-handed weapon makes the actor use.
const ALL_ONE_HANDED: [&str; 6] = [
    "UsingAxe",
    "UsingSword",
    "UsingDagger",
    "UsingMace",
    "UsingClaw",
    "UsingSpear",
];

const ARMOUR_SLOTS: [&str; 4] = ["Helmet", "Body Armour", "Gloves", "Boots"];

/// A weapon's type and whether it counts as every one-handed weapon.
struct Held<'a> {
    kind: Option<Box<str>>,
    all_one_handed: bool,
    info: Option<&'a WeaponType>,
}

impl<'a> Held<'a> {
    fn of(
        ctx: &StageCtx<'_>,
        actor: ActorRef,
        hand: Hand,
        data: &'a GameData,
    ) -> Result<Self, CalcError> {
        let weapon = ctx.state().weapon(actor, hand)?;
        let kind = match (hand, weapon) {
            (Hand::MainHand, None) => Some("None".into()),
            (_, weapon) => weapon.and_then(|weapon| weapon.weapon_type.clone()),
        };
        let all_one_handed = weapon.is_some_and(|weapon| {
            !matches!(
                weapon.extra.get("countsAsAll1H"),
                None | Some(ModValue::Bool(false))
            )
        });
        let info = kind.as_deref().and_then(|kind| data.weapon_type(kind));
        Ok(Self {
            kind,
            all_one_handed,
            info,
        })
    }

    fn is(&self, kind: &str) -> bool {
        self.kind.as_deref() == Some(kind)
    }

    fn label(&self) -> Option<&str> {
        let info = self.info?;
        Some(info.label.as_deref().unwrap_or(&info.name))
    }
}

/// Sets `actor`'s conditions from its off hand item, its weapons and its armour slots. A main
/// hand without a weapon counts as unarmed.
pub(super) fn set(
    ctx: &mut StageCtx<'_>,
    actor: ActorRef,
    data: &GameData,
) -> Result<(), CalcError> {
    let loadout = ctx.state().loadout(actor)?;
    let off_item = loadout.item("Weapon 2").map(|item| item.kind.clone());
    let martial = ["Weapon 1", "Weapon 2"]
        .iter()
        .any(|slot| loadout.item(slot).is_some_and(|item| item.weapon));
    let gloves = loadout.item("Gloves").is_some();
    let armour = ARMOUR_SLOTS.map(|slot| loadout.item(slot).is_some());
    let main = Held::of(ctx, actor, Hand::MainHand, data)?;
    let off = Held::of(ctx, actor, Hand::OffHand, data)?;
    let mut set: Vec<String> = Vec::new();
    match off_item.as_deref() {
        Some("Shield") => set.push("UsingShield".into()),
        Some("Focus") => set.push("UsingFocus".into()),
        Some(_) => {}
        None => set.push("OffHandIsEmpty".into()),
    }
    if main.is("None") {
        set.push("Unarmed".into());
        if off_item.is_none() && !gloves {
            set.push("Unencumbered".into());
        }
    } else {
        weapon(&main, &mut set);
        if martial {
            set.push("UsingMartialWeapon".into());
        }
    }
    for (slot, equipped) in ARMOUR_SLOTS.into_iter().zip(armour) {
        if equipped {
            set.push(format!("Using{slot}"));
        }
    }
    if off.kind.is_some() && !off.is("None") {
        weapon(&off, &mut set);
    }
    if main.kind.is_some() && off.kind.is_some() {
        dual_wielding(&main, &off, &mut set);
    }
    ctx.charge_iter(set.len())?;
    for var in set {
        ctx.set_condition(actor, VarId::from_pob(&var), true)?;
    }
    Ok(())
}

/// The conditions one held weapon sets: its type's, every one-handed type's when it counts as
/// all of them, and whether it is a melee weapon and one- or two-handed.
fn weapon(held: &Held<'_>, set: &mut Vec<String>) {
    let Some(info) = held.info else {
        return;
    };
    set.push(format!("Using{}", info.flag));
    if held.all_one_handed {
        set.extend(ALL_ONE_HANDED.map(String::from));
        set.push("WieldingDifferentWeaponTypes".into());
    }
    if info.melee {
        set.push("UsingMeleeWeapon".into());
    }
    set.push(if info.one_hand {
        "UsingOneHandedWeapon".into()
    } else {
        "UsingTwoHandedWeapon".into()
    });
}

/// The conditions two held weapons set.
fn dual_wielding(main: &Held<'_>, off: &Held<'_>, set: &mut Vec<String>) {
    set.push("DualWielding".into());
    let both = |kind: &str| {
        [main, off]
            .iter()
            .all(|held| held.is(kind) || held.all_one_handed)
    };
    if both("Claw") {
        set.push("DualWieldingClaws".into());
    }
    if both("Dagger") {
        set.push("DualWieldingDaggers".into());
    }
    let (Some(main_info), Some(off_info)) = (main.info, off.info) else {
        return;
    };
    if main.label() != off.label() && main_info.one_hand && off_info.one_hand {
        set.push("WieldingDifferentWeaponTypes".into());
    }
}
