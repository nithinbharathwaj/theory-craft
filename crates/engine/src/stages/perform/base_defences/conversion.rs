//! The conversions and gains between the defences, life and mana: each resource's base before
//! its increases, after what it converts away and what others convert or add to it.

// Behaviour reference: CalcDefence.lua calcs.defence § Primary defences, resourceList
// (lines 1355-1455) @ 868135ae

use std::slice;

use tc_core::calc::pob_math::{helpers, lua};
use tc_core::model::{ModKind, ModName};

use super::super::db::Db;
use crate::stages::setup::new_mod::NewMod;
use crate::{Armour, ArmourSlot, CalcError, Defence, OutStat, StageCtx};

/// PoB's `resourceList`, in its order: each resource's name, the mod names its base and
/// increases are read from, and the defence it is, if any. Life and mana are not: their share
/// goes to `Extra…` and `…Total` mods, which the pool calculation reads.
const RESOURCES: [(&str, &[&str], Option<Defence>); 6] = [
    (
        "Armour",
        &["Armour", "ArmourAndEvasion", "Defences"],
        Some(Defence::Armour),
    ),
    (
        "Evasion",
        &["Evasion", "ArmourAndEvasion", "Defences"],
        Some(Defence::Evasion),
    ),
    (
        "EnergyShield",
        &["EnergyShield", "Defences"],
        Some(Defence::EnergyShield),
    ),
    ("Life", &["Life"], None),
    ("Mana", &["Mana"], None),
    ("Ward", &["Ward", "Defences"], Some(Defence::Ward)),
];

/// One resource of the conversion, with the mod names it reads.
#[derive(Debug)]
pub(super) struct Resource {
    defence: Option<Defence>,
    /// `Extra<name>` and `<name>Total`, the pool mods' names.
    pool_mods: [String; 2],
    mods: Box<[ModName]>,
    total: ModName,
    cannot_convert: ModName,
    /// `<name>ConvertTo<each>`, in resource order.
    convert_to: Box<[ModName]>,
    /// `<name>GainAs<each>`, in resource order.
    gain_as: Box<[ModName]>,
}

impl Resource {
    pub(super) fn all() -> [Self; 6] {
        RESOURCES.map(|(name, mods, defence)| {
            let to = |verb: &str| -> Box<[ModName]> {
                let targets = RESOURCES.iter().map(|(target, ..)| target);
                targets
                    .map(|target| ModName::from_pob(&format!("{name}{verb}{target}")))
                    .collect()
            };
            Self {
                defence,
                pool_mods: [format!("Extra{name}"), format!("{name}Total")],
                mods: mods.iter().map(|name| ModName::from_pob(name)).collect(),
                total: ModName::from_pob(&format!("{name}Total")),
                cannot_convert: ModName::from_pob(&format!("{name}CannotBeConverted")),
                convert_to: to("ConvertTo"),
                gain_as: to("GainAs"),
            }
        })
    }

    /// The defence, or `None` for life and mana.
    pub(super) fn defence(&self) -> Option<Defence> {
        self.defence
    }

    /// The defence's output, or `None` for life and mana.
    pub(super) fn output(&self) -> Option<OutStat> {
        self.defence.map(Defence::output)
    }

    /// The names its base, override and increases are read from.
    pub(super) fn mods(&self) -> &[ModName] {
        &self.mods
    }

    /// Every mod name the conversion reads for it.
    pub(super) fn names(&self) -> impl Iterator<Item = &ModName> {
        let own = [&self.total, &self.cannot_convert];
        let rates = self.convert_to.iter().chain(self.gain_as.iter());
        self.mods.iter().chain(own).chain(rates)
    }
}

/// A resource's base after the conversion: each armour slot's base and the global base, which
/// its increases scale, and the `…Total` base added after them.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Base {
    /// By slot, in [`ArmourSlot::ALL`] order. Only a defence has slot bases.
    pub(super) slots: [f64; 5],
    pub(super) global: f64,
    pub(super) total: f64,
}

/// Every resource's [`Base`], in resource order.
#[derive(Debug)]
pub(super) struct Totals([Base; 6]);

impl Totals {
    pub(super) fn iter(&self) -> slice::Iter<'_, Base> {
        self.0.iter()
    }
}

/// What a resource converts to each other, capped at 100 each, and its total conversion, at most
/// 100. PoB's rescaling of rates whose sum passes 100 iterates its name-keyed table with
/// `ipairs`, which visits nothing, so the rates stay as they are.
#[derive(Clone, Copy, Debug, Default)]
struct Rates {
    to: [f64; 6],
    total: f64,
}

fn rates(ctx: &mut StageCtx<'_>, db: Db, resource: &Resource) -> Result<Rates, CalcError> {
    let cannot = db.flag_names(ctx, slice::from_ref(&resource.cannot_convert))?;
    let mut rates = Rates::default();
    for (rate, name) in rates.to.iter_mut().zip(resource.convert_to.iter()) {
        let sum = if cannot {
            0.0
        } else {
            db.sum_names(ctx, ModKind::Base, slice::from_ref(name))?
        };
        *rate = lua::min(sum, 100.0);
        rates.total += *rate;
    }
    if rates.total > 100.0 {
        rates.total = 100.0;
    }
    Ok(rates)
}

/// Runs the conversion in PoB's order. Each defence's output starts at 0 first, and its slot
/// bases are what its armour pieces have of it. A resource's global base is its `BASE` sum (or
/// override) plus what earlier resources gave it; it gives each other resource its rate plus
/// gain of that base, and of its `…Total` base, rounded when it is life or mana. A defence first
/// gives the same share of each slot base, to that slot of a defence or to the global base of
/// life or mana, and keeps what it did not convert of the slot base for each resource it gives
/// to, so a second recipient takes its share of what the first left. A defence then keeps what
/// it did not convert of its global and `…Total` bases. What a later resource gives an earlier
/// one is added after the earlier one's own share is fixed.
pub(super) fn convert(
    ctx: &mut StageCtx<'_>,
    db: Db,
    resources: &[Resource; 6],
    armour: &Armour,
) -> Result<Totals, CalcError> {
    let mut bases = [Base::default(); 6];
    let mut all_rates = [Rates::default(); 6];
    for ((resource, base), rates_of) in resources.iter().zip(&mut bases).zip(&mut all_rates) {
        if let Some(out) = resource.output() {
            ctx.set_stat(db.actor, out, 0.0)?;
        }
        *rates_of = rates(ctx, db, resource)?;
        if let Some(defence) = resource.defence {
            base.slots = slot_bases(ctx, db, defence, armour)?;
        }
        base.total = db.sum_names(ctx, ModKind::Base, slice::from_ref(&resource.total))?;
    }
    for (index, (resource, rates)) in resources.iter().zip(&all_rates).enumerate() {
        let own = bases.get(index).copied().unwrap_or_default();
        let mut own_slots = own.slots;
        let sum = db.sum_names(ctx, ModKind::Base, &resource.mods)?;
        let global = match db.override_number_names(ctx, &resource.mods)? {
            Some(global) => global,
            None => sum + own.global,
        };
        let total = own.total;
        let targets = resources.iter().zip(&rates.to).zip(resource.gain_as.iter());
        for (target, (((receiver, rate), gain), base)) in targets.zip(bases.iter_mut()).enumerate()
        {
            if target == index {
                continue;
            }
            let gain = db.sum_names(ctx, ModKind::Base, slice::from_ref(gain))?;
            let rate = rate + gain;
            if rate > 0.0 {
                let share = |value: f64| value * rate / 100.0;
                let (global, total) = match resource.defence {
                    Some(_) => {
                        give_slots(&mut own_slots, receiver, base, rate, rates.total);
                        (share(global), share(total))
                    }
                    None => (helpers::round(share(global)), helpers::round(share(total))),
                };
                base.global += global;
                base.total += total;
            }
        }
        if resource.defence.is_some()
            && let Some(base) = bases.get_mut(index)
        {
            let kept = |value: f64| value * (100.0 - rates.total) / 100.0;
            *base = Base {
                slots: own_slots,
                global: kept(global),
                total: kept(total),
            };
        }
    }
    Ok(Totals(bases))
}

/// What each armour slot's piece has of `defence`; a body armour's ward is doubled under
/// `DoubleBodyArmourDefence`.
fn slot_bases(
    ctx: &mut StageCtx<'_>,
    db: Db,
    defence: Defence,
    armour: &Armour,
) -> Result<[f64; 5], CalcError> {
    let mut slots = [0.0; 5];
    for (slot, base) in ArmourSlot::ALL.into_iter().zip(&mut slots) {
        let Some(piece) = armour.get(slot) else {
            continue;
        };
        *base = piece.defence(defence);
        if defence == Defence::Ward
            && slot == ArmourSlot::BodyArmour
            && db.flag(ctx, "DoubleBodyArmourDefence")?
        {
            *base *= 2.0;
        }
    }
    Ok(slots)
}

/// A defence's gift of `rate` percent of each positive slot base in `own` to `receiver`: to the
/// same slot when the receiver is a defence, else to its global base. Each such slot base then
/// keeps what the giver does not convert (`converted` percent in all), once per receiver, as
/// PoB does.
fn give_slots(own: &mut [f64; 5], receiver: &Resource, base: &mut Base, rate: f64, converted: f64) {
    let Base { slots, global, .. } = base;
    for (base, given) in own.iter_mut().zip(slots.iter_mut()) {
        if *base > 0.0 {
            let share = *base * rate / 100.0;
            if receiver.defence.is_some() {
                *given += share;
            } else {
                *global += share;
            }
            *base = *base * (100.0 - converted) / 100.0;
        }
    }
}

/// The source of the pool mods [`add_pool_mods`] adds.
pub(in crate::stages::perform) const POOL_MODS_SOURCE: &str = "Conversion";

/// The `Extra…` and `…Total` `BASE` mods of life and mana, from `Conversion`, which PoB adds
/// whatever their values. Returns whether any is not 0: the pool stage, which runs earlier, did
/// not see them.
pub(super) fn add_pool_mods(
    ctx: &mut StageCtx<'_>,
    db: Db,
    resources: &[Resource; 6],
    totals: &Totals,
) -> Result<bool, CalcError> {
    let mut nonzero = false;
    for (resource, base) in resources.iter().zip(totals.iter()) {
        if resource.defence.is_some() {
            continue;
        }
        let [extra, total] = &resource.pool_mods;
        for (stat, value) in [(extra, base.global), (total, base.total)] {
            nonzero |= value != 0.0;
            let modifier = NewMod::new(stat, ModKind::Base, value).source(POOL_MODS_SOURCE);
            ctx.add_mod(db.actor, modifier.build())?;
        }
    }
    Ok(nonzero)
}
