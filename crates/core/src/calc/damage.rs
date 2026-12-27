//! The five damage types and a map holding one value per type, iterated in PoB's order
//! (design note 0010 §2).
//!
//! PoB loops over `dmgTypeList` wherever offence sums or converts per type, so the order of
//! those loops is part of the result. A [`DamageTypeMap`] iterates in that order and is the only
//! per-type container offence uses, so no result depends on a hash map's order.

// Behaviour reference: Modules/CalcOffence.lua dmgTypeList, isElemental (lines 32-35) @ 868135ae

use std::fmt;
use std::ops::{Index, IndexMut};

/// A damage type, in PoB's `dmgTypeList` order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageType {
    /// `Physical`.
    Physical,
    /// `Lightning`.
    Lightning,
    /// `Cold`.
    Cold,
    /// `Fire`.
    Fire,
    /// `Chaos`.
    Chaos,
}

impl DamageType {
    /// Every type, in PoB's `dmgTypeList` order.
    pub const ALL: [Self; 5] = [
        Self::Physical,
        Self::Lightning,
        Self::Cold,
        Self::Fire,
        Self::Chaos,
    ];

    /// The type's name in PoB's stat and mod names, such as `Fire` in `FireMin`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Physical => "Physical",
            Self::Lightning => "Lightning",
            Self::Cold => "Cold",
            Self::Fire => "Fire",
            Self::Chaos => "Chaos",
        }
    }

    /// Whether the type is elemental: lightning, cold or fire.
    #[must_use]
    pub const fn is_elemental(self) -> bool {
        matches!(self, Self::Lightning | Self::Cold | Self::Fire)
    }
}

impl fmt::Display for DamageType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// One `T` per [`DamageType`], iterated in PoB's `dmgTypeList` order.
///
/// ```
/// use tc_core::calc::damage::{DamageType, DamageTypeMap};
///
/// let mut map = DamageTypeMap::from_fn(|kind| kind.name().len());
/// map[DamageType::Fire] += 1;
/// let names: Vec<_> = map.iter().map(|(kind, len)| (kind.name(), *len)).collect();
/// assert_eq!(names[0], ("Physical", 8));
/// assert_eq!(names[3], ("Fire", 5));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DamageTypeMap<T> {
    physical: T,
    lightning: T,
    cold: T,
    fire: T,
    chaos: T,
}

impl<T> DamageTypeMap<T> {
    /// The map holding `value(kind)` for each type, calling `value` in PoB's order.
    pub fn from_fn(mut value: impl FnMut(DamageType) -> T) -> Self {
        Self {
            physical: value(DamageType::Physical),
            lightning: value(DamageType::Lightning),
            cold: value(DamageType::Cold),
            fire: value(DamageType::Fire),
            chaos: value(DamageType::Chaos),
        }
    }

    /// Each type with its value, in PoB's order.
    pub fn iter(&self) -> impl Iterator<Item = (DamageType, &T)> {
        DamageType::ALL
            .into_iter()
            .map(move |kind| (kind, &self[kind]))
    }

    /// The map of `value(kind, current)` for each type, calling `value` in PoB's order.
    pub fn map<U>(&self, mut value: impl FnMut(DamageType, &T) -> U) -> DamageTypeMap<U> {
        DamageTypeMap::from_fn(|kind| value(kind, &self[kind]))
    }
}

impl<T> Index<DamageType> for DamageTypeMap<T> {
    type Output = T;

    fn index(&self, kind: DamageType) -> &T {
        match kind {
            DamageType::Physical => &self.physical,
            DamageType::Lightning => &self.lightning,
            DamageType::Cold => &self.cold,
            DamageType::Fire => &self.fire,
            DamageType::Chaos => &self.chaos,
        }
    }
}

impl<T> IndexMut<DamageType> for DamageTypeMap<T> {
    fn index_mut(&mut self, kind: DamageType) -> &mut T {
        match kind {
            DamageType::Physical => &mut self.physical,
            DamageType::Lightning => &mut self.lightning,
            DamageType::Cold => &mut self.cold,
            DamageType::Fire => &mut self.fire,
            DamageType::Chaos => &mut self.chaos,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_the_types_in_pob_order_with_their_names() {
        let names = DamageType::ALL.map(DamageType::name);
        assert_eq!(names, ["Physical", "Lightning", "Cold", "Fire", "Chaos"]);
        assert_eq!(DamageType::Cold.to_string(), "Cold");
    }

    #[test]
    fn is_elemental_holds_for_lightning_cold_and_fire_only() {
        let elemental: Vec<_> = DamageType::ALL
            .into_iter()
            .filter(|kind| kind.is_elemental())
            .collect();
        assert_eq!(
            elemental,
            [DamageType::Lightning, DamageType::Cold, DamageType::Fire]
        );
    }

    #[test]
    fn from_fn_and_map_call_in_pob_order_and_index_reaches_each_type() {
        let mut calls = Vec::new();
        let map = DamageTypeMap::from_fn(|kind| {
            calls.push(kind);
            calls.len()
        });
        assert_eq!(calls, DamageType::ALL);
        for (position, kind) in DamageType::ALL.into_iter().enumerate() {
            assert_eq!(map[kind], position + 1);
        }
        let mut order = Vec::new();
        let doubled = map.map(|kind, value| {
            order.push(kind);
            value * 2
        });
        assert_eq!(order, DamageType::ALL);
        assert_eq!(doubled[DamageType::Chaos], 10);
    }
}
