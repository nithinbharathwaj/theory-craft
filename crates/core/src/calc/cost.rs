//! A skill's cost in each resource, from the mod sums PoB reads, with PoB's rounding points
//! (design note 0010 §1, stage `offence.costs`).
//!
//! PoB walks its resources twice, in `costs.order`. The first pass builds each base cost and moves
//! costs between resources (mana to life or energy shield, mana and life to ward, souls to rage;
//! Mysticism moves a spell's whole mana cost to energy shield). The second scales each base cost by
//! the increases, the More multipliers and the cost efficiency, rounding after each step. The two
//! passes and their order are part of the result, so [`costs`] is one block; the stage queries the
//! sums it takes.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § calculate costs (lines 2344-2546);
// Data/Costs.lua (each resource's Divisor) @ 868135ae; costs.order with ESPercent (lines
// 2406-2426) and the energy shield Mysticism takes (lines 2485-2502) @ 60e8e7c4b

use std::ops::{Index, IndexMut};

use super::pob_math::helpers::{floor_to, round, round_to};
use super::pob_math::lua::{ceil, floor, max};

/// A resource a skill can cost, in PoB's `costs.order`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resource {
    /// `Mana`.
    Mana,
    /// `Life`.
    Life,
    /// `ES`.
    Es,
    /// `Ward`.
    Ward,
    /// `Soul`.
    Soul,
    /// `Rage`.
    Rage,
    /// `ManaPercent`.
    ManaPercent,
    /// `ESPercent`.
    EsPercent,
    /// `LifePercent`.
    LifePercent,
    /// `WardPercent`.
    WardPercent,
    /// `ManaPerMinute`.
    ManaPerMinute,
    /// `ESPerMinute`.
    EsPerMinute,
    /// `LifePerMinute`.
    LifePerMinute,
    /// `WardPerMinute`.
    WardPerMinute,
    /// `ManaPercentPerMinute`.
    ManaPercentPerMinute,
    /// `ESPercentPerMinute`.
    EsPercentPerMinute,
    /// `LifePercentPerMinute`.
    LifePercentPerMinute,
}

/// What a cost is paid from, PoB's `type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CostPool {
    /// `Mana`.
    Mana,
    /// `Life`.
    Life,
    /// `ES`.
    Es,
    /// `Ward`.
    Ward,
    /// `Soul`.
    Soul,
    /// `Rage`.
    Rage,
}

impl Resource {
    /// Every resource, in PoB's `costs.order`.
    pub const ALL: [Self; 17] = [
        Self::Mana,
        Self::Life,
        Self::Es,
        Self::Ward,
        Self::Soul,
        Self::Rage,
        Self::ManaPercent,
        Self::EsPercent,
        Self::LifePercent,
        Self::WardPercent,
        Self::ManaPerMinute,
        Self::EsPerMinute,
        Self::LifePerMinute,
        Self::WardPerMinute,
        Self::ManaPercentPerMinute,
        Self::EsPercentPerMinute,
        Self::LifePercentPerMinute,
    ];

    /// The resource's name in PoB's cost tables and mod names, such as `ESPerMinute`.
    #[must_use]
    pub const fn pob_name(self) -> &'static str {
        match self {
            Self::Mana => "Mana",
            Self::Life => "Life",
            Self::Es => "ES",
            Self::Ward => "Ward",
            Self::Soul => "Soul",
            Self::Rage => "Rage",
            Self::ManaPercent => "ManaPercent",
            Self::EsPercent => "ESPercent",
            Self::LifePercent => "LifePercent",
            Self::WardPercent => "WardPercent",
            Self::ManaPerMinute => "ManaPerMinute",
            Self::LifePerMinute => "LifePerMinute",
            Self::WardPerMinute => "WardPerMinute",
            Self::ManaPercentPerMinute => "ManaPercentPerMinute",
            Self::LifePercentPerMinute => "LifePercentPerMinute",
            Self::EsPerMinute => "ESPerMinute",
            Self::EsPercentPerMinute => "ESPercentPerMinute",
        }
    }

    /// What the cost is paid from.
    #[must_use]
    pub const fn pool(self) -> CostPool {
        match self {
            Self::Mana | Self::ManaPercent | Self::ManaPerMinute | Self::ManaPercentPerMinute => {
                CostPool::Mana
            }
            Self::Life | Self::LifePercent | Self::LifePerMinute | Self::LifePercentPerMinute => {
                CostPool::Life
            }
            Self::Es | Self::EsPercent | Self::EsPerMinute | Self::EsPercentPerMinute => {
                CostPool::Es
            }
            Self::Ward | Self::WardPercent | Self::WardPerMinute => CostPool::Ward,
            Self::Soul => CostPool::Soul,
            Self::Rage => CostPool::Rage,
        }
    }

    /// Whether the cost is paid on use, not per minute.
    #[must_use]
    pub const fn is_upfront(self) -> bool {
        !matches!(
            self,
            Self::ManaPerMinute
                | Self::LifePerMinute
                | Self::WardPerMinute
                | Self::ManaPercentPerMinute
                | Self::LifePercentPerMinute
                | Self::EsPerMinute
                | Self::EsPercentPerMinute
        )
    }

    /// Whether the cost is a percentage of its pool.
    #[must_use]
    pub const fn is_percent(self) -> bool {
        matches!(
            self,
            Self::ManaPercent
                | Self::EsPercent
                | Self::LifePercent
                | Self::WardPercent
                | Self::ManaPercentPerMinute
                | Self::LifePercentPerMinute
                | Self::EsPercentPerMinute
        )
    }

    /// Whether the generic `Cost` mods scale the cost; souls take only their own.
    #[must_use]
    pub const fn has_generic_mults(self) -> bool {
        !matches!(self, Self::Soul)
    }

    /// What a level's cost is divided by: a cost per minute becomes one per second.
    const fn divisor(self) -> f64 {
        if self.is_upfront() { 1.0 } else { 60.0 }
    }

    /// The mana resource a life or energy shield resource takes from: the same resource with
    /// `Life` or `ES` read as `Mana`.
    #[must_use]
    pub const fn mana(self) -> Self {
        match self {
            Self::Life | Self::Es => Self::Mana,
            Self::LifePercent | Self::EsPercent => Self::ManaPercent,
            Self::LifePerMinute | Self::EsPerMinute => Self::ManaPerMinute,
            Self::LifePercentPerMinute | Self::EsPercentPerMinute => Self::ManaPercentPerMinute,
            other => other,
        }
    }

    /// The resource's position in [`ALL`](Self::ALL).
    const fn position(self) -> usize {
        self as usize
    }
}

/// One `T` per [`Resource`], iterated in PoB's `costs.order`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResourceMap<T>([T; 17]);

impl<T> ResourceMap<T> {
    /// The map holding `value(resource)` for each resource, calling `value` in PoB's order.
    pub fn from_fn(mut value: impl FnMut(Resource) -> T) -> Self {
        Self(Resource::ALL.map(&mut value))
    }

    /// Each resource with its value, in PoB's order.
    pub fn iter(&self) -> impl Iterator<Item = (Resource, &T)> {
        Resource::ALL.into_iter().zip(&self.0)
    }
}

impl<T> Index<Resource> for ResourceMap<T> {
    type Output = T;

    #[expect(
        clippy::indexing_slicing,
        reason = "a resource's position is below 17, the array's length"
    )]
    fn index(&self, resource: Resource) -> &T {
        // INVARIANT: `Resource` has 17 variants, so its position is at most 16.
        &self.0[resource.position()]
    }
}

impl<T> IndexMut<Resource> for ResourceMap<T> {
    #[expect(
        clippy::indexing_slicing,
        reason = "a resource's position is below 17, the array's length"
    )]
    fn index_mut(&mut self, resource: Resource) -> &mut T {
        // INVARIANT: `Resource` has 17 variants, so its position is at most 16.
        &mut self.0[resource.position()]
    }
}

/// The mod sums of one resource, `<r>` its PoB name and `<type>` its pool's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResourceSums {
    /// The base cost: `Base<r>CostOverride`, else the granted effect level's cost, if any.
    pub skill_cost: Option<f64>,
    /// `<r>CostNoMult` BASE: cost no multiplier scales.
    pub no_mult: f64,
    /// `<r>CostBase` BASE; read for an upfront resource only.
    pub cost_base: f64,
    /// `<r>Cost` and `Cost` BASE; read for an upfront resource only.
    pub total: f64,
    /// `<r>Cost` BASE alone; read for an upfront mana resource when life or energy shield pays
    /// for mana.
    pub own_total: f64,
    /// `calcLib.mod` of `<type>CostEfficiency` and `CostEfficiency`.
    pub efficiency: f64,
    /// `<type>Cost` More.
    pub more: f64,
    /// `<type>Cost` INC, and `Cost` INC when the resource has generic multipliers.
    pub inc: f64,
}

impl Default for ResourceSums {
    /// No cost, every multiplier 1.
    fn default() -> Self {
        Self {
            skill_cost: None,
            no_mult: 0.0,
            cost_base: 0.0,
            total: 0.0,
            own_total: 0.0,
            efficiency: 1.0,
            more: 1.0,
            inc: 0.0,
        }
    }
}

/// Every mod sum a skill's costs read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CostSums {
    /// `SupportManaMultiplier` More.
    pub support_more: f64,
    /// `Cost` More.
    pub more_cost: f64,
    /// `BaseManaCostAsLifeCost` BASE / 100.
    pub additional_life: f64,
    /// `ManaCostAsEnergyShieldCost` BASE / 100.
    pub additional_es: f64,
    /// `HybridManaAndLifeCost_Life` BASE, capped at 100, / 100.
    pub hybrid_life: f64,
    /// `WardCostAsPercentOfLifeCost` BASE / 100.
    pub ward_of_life: f64,
    /// `WardCostAsPercentOfManaCost` BASE / 100.
    pub ward_of_mana: f64,
    /// `CostLifeInsteadOfMana`.
    pub life_instead_of_mana: bool,
    /// `SpellCostESInsteadOfMana` (Mysticism), set only for a spell: energy shield resources take
    /// the cost of their mana resources, leaving mana none, in `costs.order`.
    pub es_instead_of_mana: bool,
    /// `CostRageInsteadOfSouls`.
    pub rage_instead_of_souls: bool,
    /// Each resource's own sums.
    pub resources: ResourceMap<ResourceSums>,
}

impl Default for CostSums {
    /// No cost, every multiplier 1.
    fn default() -> Self {
        Self {
            support_more: 1.0,
            more_cost: 1.0,
            additional_life: 0.0,
            additional_es: 0.0,
            hybrid_life: 0.0,
            ward_of_life: 0.0,
            ward_of_mana: 0.0,
            life_instead_of_mana: false,
            es_instead_of_mana: false,
            rage_instead_of_souls: false,
            resources: ResourceMap::default(),
        }
    }
}

/// The mana reservation that becomes part of the mana cost, for a skill of type
/// `ReservationBecomesCost`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReservedMana {
    /// The flat mana reserved (`manaReservationFlat`, else 0).
    pub flat: f64,
    /// The percentage of maximum mana reserved (`manaReservationPercent`, else 0).
    pub percent: f64,
    /// The actor's maximum mana (`output.Mana`, else 0).
    pub mana: f64,
}

/// One resource's cost, as PoB writes it to the output.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    /// `<r>HasCost`.
    pub has_cost: bool,
    /// `<r>Cost`.
    pub cost: f64,
    /// `<r>CostRaw`, the cost before its rounding, for a resource with a raw base: mana, and
    /// every mana resource whose cost life or energy shield pays instead.
    pub raw: Option<f64>,
}

/// One resource's running totals in PoB's first pass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Base {
    base: f64,
    total: f64,
    no_mult: f64,
    final_base: f64,
    raw: Option<f64>,
}

/// Every resource's cost from `sums`, with `reserved` added to the mana cost.
///
/// ```
/// use tc_core::calc::cost::{CostSums, Resource, costs};
///
/// let mut sums = CostSums::default();
/// sums.resources[Resource::Mana].skill_cost = Some(9.0);
/// sums.resources[Resource::Mana].inc = 50.0;
/// sums.resources[Resource::Mana].efficiency = 1.5;
/// // floor(1.5 * 9) = 13, then round(13 / 1.5) = 9.
/// assert_eq!(costs(&sums, None)[Resource::Mana].cost, 9.0);
/// ```
#[must_use]
pub fn costs(sums: &CostSums, reserved: Option<ReservedMana>) -> ResourceMap<Cost> {
    let bases = base_costs(sums, reserved);
    ResourceMap::from_fn(|resource| {
        scaled(
            resource,
            &bases[resource],
            &sums.resources[resource],
            sums.more_cost,
            sums.hybrid_life,
        )
    })
}

/// PoB's first pass, in `costs.order`. The support multiplier is floored to four decimals; the
/// souls-for-rage swap sets it to 1 for every resource after rage.
fn base_costs(sums: &CostSums, reserved: Option<ReservedMana>) -> ResourceMap<Base> {
    let mut mult = floor_to(sums.support_more, 4.0);
    let mut bases = ResourceMap::<Base>::default();
    bases[Resource::Mana].raw = Some(0.0);
    for resource in Resource::ALL {
        let own = &sums.resources[resource];
        let skill_cost = own.skill_cost.map_or(0.0, |cost| cost / resource.divisor());
        let mut base = round_to(skill_cost, 2.0);
        let mut correction = 0.0;
        if resource.is_upfront() {
            base += own.cost_base;
            bases[resource].total = own.total;
            if resource == Resource::Mana
                && let Some(reserved) = reserved
            {
                base += reserved.flat;
                base += floor(reserved.mana * reserved.percent / 100.0);
                let scaled = reserved.mana * reserved.percent / 100.0 * mult;
                correction = round(scaled) - floor(scaled);
            }
        }
        let entry = &mut bases[resource];
        entry.base += base;
        entry.no_mult += own.no_mult;
        let final_raw = entry.base * mult + entry.no_mult + correction;
        entry.final_base = floor(final_raw);
        entry.raw = entry.raw.map(|_| final_raw);
        match resource.pool() {
            CostPool::Life => life_from_mana(&mut bases, resource, sums, final_raw, mult),
            CostPool::Es if sums.es_instead_of_mana => take_mana(&mut bases, resource, sums),
            CostPool::Es if sums.additional_es > 0.0 => {
                let mana = bases[resource.mana()];
                let entry = &mut bases[resource];
                entry.base = mana.base;
                entry.final_base = round(final_raw + round(mana.final_base * sums.additional_es));
            }
            CostPool::Ward if resource == Resource::Ward => {
                ward_from_mana_and_life(&mut bases, sums)
            }
            CostPool::Rage if sums.rage_instead_of_souls => {
                rage_from_souls(&mut bases);
                mult = 1.0;
            }
            CostPool::Mana | CostPool::Es | CostPool::Ward | CostPool::Soul | CostPool::Rage => {}
        }
    }
    bases
}

/// A life resource's share of its mana resource: all of it when life pays instead of mana, else
/// the converted parts.
fn life_from_mana(
    bases: &mut ResourceMap<Base>,
    life: Resource,
    sums: &CostSums,
    final_raw: f64,
    mult: f64,
) {
    let from = life.mana();
    let mana = bases[from];
    let mana_total = sums.resources[from].own_total;
    if sums.life_instead_of_mana {
        take_mana(bases, life, sums);
    } else if sums.additional_life > 0.0 || sums.hybrid_life > 0.0 {
        let entry = &mut bases[life];
        entry.base = mana.base;
        entry.final_base = round(
            final_raw
                + round(mana.final_base * sums.hybrid_life)
                + floor(entry.base * mult) * sums.additional_life,
        );
        if life.is_upfront() && sums.hybrid_life > 0.0 {
            entry.total += round(max(0.0, mana_total) * sums.hybrid_life);
        }
    }
}

/// `to` takes the whole cost of its mana resource, which then costs nothing.
fn take_mana(bases: &mut ResourceMap<Base>, to: Resource, sums: &CostSums) {
    let from = to.mana();
    let mana = bases[from];
    let mana_total = sums.resources[from].own_total;
    let upfront = to.is_upfront();
    let entry = &mut bases[to];
    entry.base += mana.base;
    entry.no_mult += mana.no_mult;
    entry.final_base += mana.final_base;
    if upfront {
        entry.total += max(0.0, mana_total);
    }
    let mana = &mut bases[from];
    if upfront {
        mana.total -= mana_total;
    }
    mana.base = 0.0;
    mana.raw = Some(0.0);
    mana.final_base = 0.0;
    mana.no_mult = 0.0;
}

/// The ward cost's rounded shares of the final mana and life base costs.
fn ward_from_mana_and_life(bases: &mut ResourceMap<Base>, sums: &CostSums) {
    let mut converted = 0.0;
    if sums.ward_of_mana != 0.0 {
        converted += round(bases[Resource::Mana].final_base * sums.ward_of_mana);
    }
    if sums.ward_of_life != 0.0 {
        converted += round(bases[Resource::Life].final_base * sums.ward_of_life);
    }
    if converted > 0.0 {
        let ward = &mut bases[Resource::Ward];
        ward.base += converted;
        ward.final_base += converted;
    }
}

/// Rage takes the soul cost's unmultiplied base, and souls cost nothing.
fn rage_from_souls(bases: &mut ResourceMap<Base>) {
    let soul = bases[Resource::Soul];
    let rage = &mut bases[Resource::Rage];
    rage.base = soul.base;
    rage.no_mult += soul.no_mult;
    rage.final_base = soul.base;
    let soul = &mut bases[Resource::Soul];
    soul.base = 0.0;
    soul.no_mult = 0.0;
    soul.final_base = 0.0;
}

/// PoB's second pass for one resource: the increases, the More multipliers and the efficiency,
/// each rounded where PoB rounds, then the flat total.
fn scaled(
    resource: Resource,
    base: &Base,
    sums: &ResourceSums,
    more_cost: f64,
    hybrid_life: f64,
) -> Cost {
    let has_cost =
        base.base > 0.0 || base.total > 0.0 || base.no_mult > 0.0 || base.final_base > 0.0;
    let increase = 1.0 + sums.inc / 100.0;
    let efficiency = sums.efficiency;
    let rounded = |cost: f64| {
        if resource.is_upfront() && !resource.is_percent() {
            round(cost)
        } else {
            cost
        }
    };
    if !resource.has_generic_mults() {
        let mut cost = floor(base.base + base.no_mult);
        cost = max(0.0, increase * cost);
        cost = max(0.0, sums.more * cost);
        cost = max(0.0, cost / efficiency);
        cost = max(0.0, rounded(cost) + base.total);
        let raw = base.raw.map(|raw| {
            let scaled = increase * (raw + base.no_mult) * sums.more / efficiency;
            max(0.0, max(0.0, scaled) + base.total)
        });
        return Cost {
            has_cost,
            cost,
            raw,
        };
    }
    let mut raw = base.raw.map(|raw| {
        let scaled = increase * raw * sums.more * more_cost / efficiency;
        max(0.0, max(0.0, scaled) + base.total)
    });
    let mut cost = scale_rounded(base.final_base, increase, sums.inc < 0.0);
    cost = scale_rounded(cost, sums.more, sums.more < 1.0);
    cost = scale_rounded(cost, more_cost, more_cost < 1.0);
    cost = max(0.0, cost / efficiency);
    cost = max(0.0, rounded(cost) + base.total);
    if resource.pool() == CostPool::Mana && hybrid_life > 0.0 {
        cost = max(0.0, floor((1.0 - hybrid_life) * cost));
        raw = raw.map(|raw| max(0.0, (1.0 - hybrid_life) * raw));
    }
    Cost {
        has_cost,
        cost,
        raw,
    }
}

/// `cost` scaled by `factor`: rounded up when the factor reduces the cost, else down, and never
/// below 0.
fn scale_rounded(cost: f64, factor: f64, reduces: bool) -> f64 {
    let scaled = factor * cost;
    max(0.0, if reduces { ceil(scaled) } else { floor(scaled) })
}

#[cfg(test)]
mod tests;
